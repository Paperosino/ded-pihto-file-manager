//! Review all destinations before creating any. Each publication owns its own engine transaction.
use super::*;
use crate::copy_sources::Source;
use hics_fm_backend_archive::{Archive, Extraction, ExtractionOptions};
use serde_json::json;
use std::{
    collections::HashSet,
    fs,
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
    path::Path,
};

type Outcome<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;
struct Job {
    item: Source,
    target: Uri,
    stamp: (u64, i64, i64, i64, i64),
    paths: Vec<String>,
}
fn revision(path: &Path) -> Outcome<(u64, i64, i64, i64, i64)> {
    let m = fs::symlink_metadata(path)?;
    if !m.is_file() {
        return Err("not an archive file".into());
    }
    Ok((m.len(), m.mtime(), m.mtime_nsec(), m.ctime(), m.ctime_nsec()))
}

fn plan(item: &Source, ctx: &OpContext) -> Outcome<Extraction> {
    let archive =
        Archive::selected_container(&item.uri, &item.expected.ok_or("missing identity")?, ctx)?;
    if archive.truncated() {
        return Err("damaged archive".into());
    }
    Ok(archive.plan(ExtractionOptions::default(), ctx)?)
}

fn paths(plan: &Extraction) -> Outcome<Vec<String>> {
    plan.steps()
        .iter()
        .map(|s| {
            let mut path = std::str::from_utf8(s.path())?.to_owned();
            if s.directory() {
                path.push('/');
            }
            Ok(path)
        })
        .collect()
}

fn destination(path: &Path, reserved: &mut HashSet<Vec<u8>>, ctx: &OpContext) -> Outcome<Uri> {
    let stem = EntryName::new(path.file_stem().ok_or("no archive name")?.as_bytes().to_vec())?;
    for n in 1..=100_000 {
        ctx.check()?;
        let name =
            if n == 1 { stem.clone() } else { stem.numbered(n, 255).ok_or("suffix too long")? };
        let candidate = path.with_file_name(std::ffi::OsStr::from_bytes(name.as_bytes()));
        let raw = candidate.as_os_str().as_bytes();
        if reserved.contains(raw) {
            continue;
        }
        match fs::symlink_metadata(&candidate) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                reserved.insert(raw.to_vec());
                return Ok(Uri::from_absolute_bytes(raw)?);
            },
            Err(e) => return Err(e.into()),
            Ok(_) => (),
        }
    }
    Err("too many destination collisions".into())
}

fn prepare(items: Vec<Source>, ctx: &OpContext) -> Outcome<(Vec<Option<Job>>, String)> {
    let mut reserved = HashSet::new();
    let mut rows = Vec::new();
    let mut jobs = Vec::new();
    let mut bytes = 0usize;
    for item in items {
        ctx.check()?;
        let path = local_path_of(&item.uri).ok_or("local archives required")?;
        let source = item.uri.as_str().to_owned();
        let prepared = (|| -> Outcome<_> {
            let stamp = revision(&path)?;
            let archive = plan(&item, ctx)?;
            let target = destination(&path, &mut reserved, ctx)?;
            let paths = paths(&archive)?;
            if revision(&path)? != stamp {
                return Err("archive changed".into());
            }
            let row = json!({"source":source,"target":target.as_str(),"root":archive.common_folder().map(std::str::from_utf8).transpose()?,"paths":paths,"bytes":archive.bytes()});
            Ok((Job { item, target, stamp, paths }, row))
        })();
        let (job, row) = match prepared {
            Ok((job, row)) => (Some(job), row),
            Err(_) => (None, json!({"source":source,"paths":[],"status":"invalid"})),
        };
        bytes = bytes.saturating_add(row.to_string().len());
        if bytes > 8 * 1024 * 1024 {
            return Err("preview exceeds memory budget".into());
        }
        jobs.push(job);
        rows.push(row);
    }
    ctx.check()?;
    Ok((jobs, json!({"phase":"ready","rows":rows}).to_string()))
}

async fn publish(job: Job, flatten: bool, ctx: OpContext) -> Outcome<()> {
    let child = ctx.child();
    let (target, archive) = tokio::task::spawn_blocking(move || -> Outcome<_> {
        let path = local_path_of(&job.item.uri).ok_or("invalid path")?;
        let mut archive = plan(&job.item, &child)?;
        if revision(&path)? != job.stamp || paths(&archive)? != job.paths {
            return Err("preview expired".into());
        }
        if flatten {
            archive.omit_common_folder();
        }
        Ok((job.target, archive))
    })
    .await??;
    if !matches!(
        LocalBackend
            .stat(&target, hics_fm_vfs::Follow::NoFollow, StatSync::Refresh, ctx.child())
            .await,
        Err(VfsError::NotFound { .. })
    ) {
        return Err("target already occupied".into());
    }
    let engine = crate::operations::engine().await?;
    engine
        .stage_extraction(
            target,
            ctx,
            |_, _| Ok(()),
            move |root, child, _, _| {
                archive.write(root, child, |_| Ok(())).map_err(|error| {
                    hics_fm_ops::StageError::Writer(hics_fm_vfs::WorkerCause::new(error))
                })
            },
        )
        .await?;
    Ok(())
}

async fn run(
    items: Vec<Source>,
    ctx: OpContext,
    confirm: tokio::sync::oneshot::Receiver<bool>,
    send: impl Fn(String),
) -> Outcome<()> {
    let child = ctx.child();
    let (jobs, preview) = tokio::task::spawn_blocking(move || prepare(items, &child)).await??;
    send(preview);
    let flatten =
        tokio::select! {value=confirm=>value?,()=ctx.cancellation.cancelled()=>return Ok(())};
    for (index, job) in jobs.into_iter().enumerate() {
        if ctx.cancellation.is_cancelled() {
            break;
        }
        let Some(job) = job else { continue };
        send(update(index, "running"));
        let status =
            if publish(job, flatten, ctx.child()).await.is_ok() { "saved" } else { "failed" };
        send(update(index, status));
    }
    Ok(())
}
fn update(index: usize, status: &str) -> String {
    json!({"phase":"step","index":index,"status":status}).to_string()
}

impl qobject::FolderModel {
    pub fn plan_batch_extraction(mut self: Pin<&mut Self>, snapshot: &QString) -> bool {
        if self.rust().archive_job.is_some() {
            return false;
        }
        let Some(runtime) = crate::runtime_handle() else { return false };
        let Ok(items) = strict_tree_sources(&snapshot.to_string()) else { return false };
        if items.len() < 2 || items.iter().any(|s| !s.uri.is_local()) {
            return false;
        }
        let ctx = OpContext::new(DirGeneration(self.rust().generation));
        let token = ctx.cancellation.clone();
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.as_mut().rust_mut().archive_job = Some(token.clone());
        self.as_mut().rust_mut().batch_confirm = Some(tx);
        let qt = self.qt_thread();
        let updates = qt.clone();
        runtime.spawn(async move {
            let job = run(items, ctx, rx, move |text| {
                crate::delivery(updates.queue(move |mut model| {
                    crate::require_gui_thread();
                    model.as_mut().batch_extraction_update(&QString::from(&text));
                }));
            });
            let result = crate::worker::recover_worker("archive.batch", job).await;
            let phase = if token.is_cancelled() {
                "cancelled"
            } else if matches!(result, Ok(Ok(()))) {
                "done"
            } else {
                "error"
            };
            let text = json!({"phase":phase}).to_string();
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                model.as_mut().rust_mut().archive_job = None;
                model.as_mut().rust_mut().batch_confirm = None;
                model.as_mut().batch_extraction_update(&QString::from(&text));
            }));
        });
        true
    }
    pub fn confirm_batch_extraction(mut self: Pin<&mut Self>, flatten: bool) {
        if let Some(tx) = self.as_mut().rust_mut().batch_confirm.take() {
            let _sent = tx.send(flatten);
        }
    }
}
