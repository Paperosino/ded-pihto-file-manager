//! Window-owned extraction outlives navigation and reports only bounded details.
use super::*;
use hics_fm_backend_archive::{Archive, ExtractionOptions};
use serde_json::json;
use std::time::{Duration, Instant};
type ResultBox<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

#[derive(Default)]
struct Report {
    weak_encryption: bool,
    stage: Option<String>,
    total: usize,
    processed: usize,
    failed: usize,
    details: Vec<String>,
    damaged: bool,
}

async fn extraction_phase(
    work: impl std::future::Future<Output = ResultBox<bool>>,
    token: &CancellationToken,
) -> &'static str {
    let Ok(result) = crate::worker::recover_worker("extraction", work).await else {
        // Publication may have reached disk. Never advertise a retry or undo.
        token.cancel();
        return "uncertain";
    };
    match result {
        Ok(true) => "complete",
        Ok(false) => "occupied",
        Err(ref e)
            if matches!(
                e.downcast_ref::<hics_fm_backend_archive::Error>(),
                Some(hics_fm_backend_archive::Error::Invalid("archive password required"))
            ) =>
        {
            "password"
        },
        Err(ref e)
            if matches!(
                e.downcast_ref::<hics_fm_backend_archive::Error>(),
                Some(hics_fm_backend_archive::Error::Invalid("password or integrity check failed"))
            ) =>
        {
            "retry"
        },
        Err(ref e)
            if matches!(
                e.downcast_ref::<hics_fm_ops::OperationError>(),
                Some(hics_fm_ops::OperationError::Uncertain { .. })
            ) =>
        {
            "uncertain"
        },
        Err(_) if token.is_cancelled() => "cancelled",
        Err(_) => "failed",
    }
}

impl qobject::FolderModel {
    pub fn check_fuse(self: Pin<&mut Self>) {
        let Some(runtime) = crate::runtime_handle() else { return };
        let qt = self.qt_thread();
        runtime.spawn_blocking(move || {
            use std::os::unix::fs::{FileTypeExt, OpenOptionsExt};
            let available = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
                .open("/dev/fuse")
                .and_then(|f| f.metadata())
                .is_ok_and(|m| m.file_type().is_char_device());
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                model.as_mut().set_fuse_unavailable(!available);
            }));
        });
    }
    pub fn start_extraction(
        mut self: Pin<&mut Self>,
        snapshot: &QString,
        temporary: bool,
        password: &QString,
    ) -> bool {
        if self.rust().archive_job.is_some() {
            return false;
        }
        let Some(runtime) = crate::runtime_handle() else { return false };
        let Ok(items) = strict_tree_sources(&snapshot.to_string()) else { return false };
        let [item] = items.as_slice() else { return false };
        let Some(path) = local_path_of(&item.uri) else { return false };
        let Some(id) = item.expected else { return false };
        let source = item.uri.clone();
        let Some(stem) = path.file_stem() else { return false };
        let destination = path.with_file_name(stem);
        if !temporary && destination == path {
            return false;
        }
        let Ok(target) = Uri::from_absolute_bytes(std::os::unix::ffi::OsStrExt::as_bytes(
            destination.as_os_str(),
        )) else {
            return false;
        };
        let ctx = OpContext::new(DirGeneration(self.rust().generation));
        self.as_mut().rust_mut().archive_job = Some(ctx.cancellation.clone());
        let qt = self.qt_thread();
        let password = zeroize::Zeroizing::new(password.to_string());
        let job = async move {
            // LOCK: Extraction and its progress callback must see one coherent report.
            let report = Arc::new(std::sync::Mutex::new(Report::default()));
            let token = ctx.cancellation.clone();
            let mut destination_uri = None;
            let work = async {
                #[cfg(test)]
                crate::worker::progress_fault().await;
                let child = ctx.child();
                let details = Arc::clone(&report);
                let (plan, damaged, target) =
                    tokio::task::spawn_blocking(move || -> ResultBox<_> {
                        let archive = Archive::selected_container(&source, &id, &child)?;
                        let damaged = archive.truncated();
                        let legacy = archive.legacy_password_required();
                        let plan = if legacy || archive.aes_password_required() {
                            details
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner)
                                .weak_encryption = legacy;
                            if password.is_empty() {
                                return Err(hics_fm_backend_archive::Error::Invalid(
                                    "archive password required",
                                )
                                .into());
                            }
                            archive.plan_with_password(
                                ExtractionOptions::default(),
                                &child,
                                password.as_bytes(),
                            )?
                        } else if password.is_empty() {
                            archive.plan(ExtractionOptions::default(), &child)?
                        } else {
                            return Err("archive encryption changed".into());
                        };
                        drop(password);
                        let target = if temporary {
                            hics_fm_ops::OperationEngine::temporary_extraction_target()?
                        } else {
                            target
                        };
                        Ok((plan, damaged, target))
                    })
                    .await??;
                destination_uri = Some(target.to_string());
                let total = plan.count();
                {
                    let mut r = report.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    r.total = total;
                    r.damaged = damaged;
                }
                let engine = crate::operations::engine().await?;
                if !matches!(
                    LocalBackend
                        .stat(
                            &target,
                            hics_fm_vfs::Follow::NoFollow,
                            StatSync::Refresh,
                            ctx.child()
                        )
                        .await,
                    Err(VfsError::NotFound { .. })
                ) {
                    return Ok(false);
                }
                let state = report.clone();
                let updates = qt.clone();
                let progress_token = token.clone();
                engine.stage_extraction(target,ctx,|op,_|{
                    report.lock().unwrap_or_else(std::sync::PoisonError::into_inner).stage=Some(op.to_string());
                    Ok(())
                },move |root,child,_,_|{
                    let mut last=None;
                    plan.write_report(root,child,|step,verified|{
                        let mut r=state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                        r.processed+=1;
                        if !verified{
                            r.failed+=1;
                            if r.details.len()<100{
                                let parts=step.path().split(|b|*b==b'/').filter_map(|p|EntryName::new(p.to_vec()).ok().map(|n|n.display_one_line().into_owned())).collect::<Vec<_>>();
                                r.details.push(hics_fm_core::isolate_name(&parts.join("/")));
                            }
                        }
                        if last.is_none_or(|t:Instant|t.elapsed()>=Duration::from_millis(100)){
                            last=Some(Instant::now());
                            let update=json!({"phase":"running","total":total,"processed":r.processed,"failed":r.failed,"damaged":damaged}).to_string();
                            let progress = progress_token.clone();
                            crate::delivery(updates.queue(move |mut model| {
                                crate::require_gui_thread();
                                if !progress.is_cancelled() {
                                    model.as_mut().extraction_update(&QString::from(&update));
                                }
                            }));
                        }
                        Ok(())
                    }).map_err(|error| hics_fm_ops::StageError::Writer(hics_fm_vfs::WorkerCause::new(error)))?;
                    Ok(())
                }).await?;
                Ok(true)
            };
            let phase = extraction_phase(work, &token).await;
            let r = report.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let published = destination_uri.filter(|_| phase == "complete");
            let update=json!({"phase":phase,"weakEncryption":r.weak_encryption,"folder":published,"temporary":published.as_ref().filter(|_|temporary),"total":r.total,"processed":r.processed,"failed":r.failed,"damaged":r.damaged,"details":r.details,"op":if matches!(phase,"complete"|"uncertain"){None}else{r.stage.as_ref()}}).to_string();
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                model.as_mut().rust_mut().archive_job = None;
                model.as_mut().extraction_update(&QString::from(&update));
            }));
        };
        runtime.spawn(job);
        true
    }

    pub fn undo_extraction(mut self: Pin<&mut Self>, op: &QString) -> bool {
        if self.rust().archive_job.is_some() {
            return false;
        }
        let Ok(id) = hics_fm_ops::OpId::try_from(op.to_string()) else { return false };
        let Some(runtime) = crate::runtime_handle() else { return false };
        let ctx = OpContext::new(DirGeneration(self.rust().generation));
        self.as_mut().rust_mut().archive_job = Some(ctx.cancellation.clone());
        let qt = self.qt_thread();
        let job = async move {
            let ok = crate::worker::recover_worker("undo_extraction", async {
                match crate::operations::engine().await {
                    Ok(engine) => engine.undo_extraction(id, ctx).await.is_ok(),
                    Err(_) => false,
                }
            })
            .await
            .unwrap_or(false);
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                model.as_mut().rust_mut().archive_job=None;
                let result=json!({"phase":if ok{"undone"}else{"undoFailed"},"op":if ok{None}else{Some(id.to_string())}});
                model.as_mut().extraction_update(&QString::from(&result.to_string()));
            }));
        };
        runtime.spawn(job);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn extraction_panic_ends_progress_without_claiming_publication() {
        let token = CancellationToken::new();
        let writer = token.child_token();
        let phase = extraction_phase(
            async {
                tokio::task::yield_now().await;
                std::panic::resume_unwind(Box::new("extraction fixture"))
            },
            &token,
        )
        .await;
        assert_eq!(phase, "uncertain");
        assert!(writer.is_cancelled(), "writer survived interrupted extraction");
        let next = CancellationToken::new();
        assert_eq!(extraction_phase(async { Ok(true) }, &next).await, "complete");
        assert!(!next.is_cancelled(), "next extraction cancelled");
    }
}
