//! Headless adapters. The operation engine owns all filesystem mutations.
use super::extract::{absolute, emit, journal};
use hics_fm_backend_archive::{Address, Archive, ArchiveBackend};
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_ops::{Limits, Mutation, OperationEngine, OperationError};
use hics_fm_vfs::{
    BackendRegistry, CopyFileOptions, EntryKind, Follow, OpContext, StatSync, StreamDestination,
    VfsBackend, VfsError,
};
use serde_json::json;
use std::{
    ffi::{OsStr, OsString},
    os::unix::ffi::OsStrExt,
    path::Path,
    process::ExitCode,
    sync::Arc,
    time::Instant,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
enum Job {
    Reported,
    Probe(Vec<Uri>),
    Search(Uri, String, bool),
    Bench(Uri, u16),
    Files { kind: String, sources: Vec<Uri>, dst: Option<Uri>, dry: bool },
}

fn path(uri: &Uri) -> &Path {
    Path::new(OsStr::from_bytes(uri.local_bytes()))
}

fn operand(value: &OsStr) -> Result<Uri> {
    if value.as_bytes().starts_with(b"archive://") {
        Ok(Uri::parse(value.to_str().ok_or("invalid archive URI")?)?)
    } else {
        absolute(value)
    }
}

fn has_leaf(uri: &Uri) -> bool {
    if uri.is_archive() {
        Path::new(OsStr::from_bytes(&uri.path_bytes())).file_name().is_some()
    } else {
        path(uri).file_name().is_some()
    }
}
fn parse(cmd: OsString, mut args: Vec<OsString>) -> Result<Job> {
    args.retain(|a| a != "--json");
    if cmd == "--probe" {
        if args.is_empty() {
            return Err("expected directory".into());
        }
        return Ok(Job::Probe(args.iter().map(|arg| absolute(arg)).collect::<Result<_>>()?));
    }
    if cmd == "--search" {
        let walk = args.last().is_some_and(|a| a == "--walk");
        if walk {
            args.pop();
        }
        let [query, flag, directory] = args.as_slice() else {
            return Err("expected QUERY --path DIRECTORY [--walk]".into());
        };
        if flag != "--path" {
            return Err("expected QUERY --path DIRECTORY [--walk]".into());
        }
        let query = query
            .to_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or("expected nonempty UTF-8 query")?;
        return Ok(Job::Search(absolute(directory)?, query.to_owned(), walk));
    }
    if cmd == "--bench" {
        let n = match args.as_slice() {
            [_, _] => 1,
            [_, _, flag, count] if flag == "--iterations" => {
                count.to_str().ok_or("invalid count")?.parse()?
            },
            _ => return Err("expected archive ZIP [--iterations N]".into()),
        };
        let [kind, archive, ..] = args.as_slice() else { return Err("missing archive".into()) };
        if kind != "archive" || !(1..=1000).contains(&n) {
            return Err("expected archive with 1 to 1000 iterations".into());
        }
        return Ok(Job::Bench(absolute(archive)?, n));
    }
    let kind = args.first().and_then(|a| a.to_str()).ok_or("missing operation")?.to_owned();
    let dry = args.iter().any(|a| a == "--dry-run");
    let trash = args.iter().any(|a| a == "--trash");
    if trash != (kind == "delete") {
        return Err("delete requires --trash".into());
    }
    let mut operands: Vec<_> =
        args.into_iter().skip(1).filter(|a| a != "--dry-run" && a != "--trash").collect();
    let dst = match kind.as_str() {
        "copy" | "move" if operands.len() >= 2 => {
            Some(absolute(&operands.pop().ok_or("missing destination")?)?)
        },
        "rename" if operands.len() == 2 => {
            let name = operands.pop().ok_or("missing name")?;
            if name.as_bytes().starts_with(b"--") {
                return Err("ambiguous option as name".into());
            }
            let src = absolute(operands.first().ok_or("missing source")?)?;
            Some(absolute(path(&src).parent().ok_or("root")?.as_os_str())?.join(name.as_bytes())?)
        },
        "delete" if !operands.is_empty() => None,
        _ => return Err("unknown operation or wrong argument count".into()),
    };
    let sources = operands.iter().map(|p| operand(p)).collect::<Result<Vec<_>>>()?;
    if sources.iter().any(|u| !has_leaf(u)) {
        return Err("cannot operate on root".into());
    }
    Ok(Job::Files { kind, sources, dst, dry })
}

async fn prepare(
    kind: &str,
    source: Uri,
    dst: Option<&Uri>,
    multiple: bool,
    ctx: &OpContext,
) -> Result<Mutation> {
    let archive = source.is_archive();
    if archive && kind != "copy" {
        return Err("archive source supports copy only".into());
    }
    let stat = if archive {
        None
    } else {
        Some(LocalBackend.stat(&source, Follow::NoFollow, StatSync::Refresh, ctx.child()).await?)
    };
    let expected = match &stat {
        Some(stat) => Some(stat.local_identity.ok_or("source identity unavailable")?),
        None => None,
    };
    let Some(dst) = dst else {
        let expected = expected.ok_or("source identity unavailable")?;
        use hics_fm_backend_local::trash;
        trash::install_data_home(
            trash::environment_data_home().ok_or("missing trash data directory")?,
        )?;
        return Ok(Mutation::Trash { source, expected });
    };
    let container =
        match LocalBackend.stat(dst, Follow::NoFollow, StatSync::Refresh, ctx.child()).await {
            Ok(s) if s.kind == EntryKind::Directory && kind != "rename" => true,
            Ok(_) => return Err("destination exists".into()),
            Err(VfsError::NotFound { .. }) if !multiple => false,
            Err(e) => return Err(e.into()),
        };
    let leaf = if archive {
        Path::new(OsStr::from_bytes(&source.path_bytes()))
            .file_name()
            .ok_or("missing leaf")?
            .to_os_string()
    } else {
        path(&source).file_name().ok_or("missing leaf")?.to_os_string()
    };
    let target = if container { dst.join(leaf.as_bytes())? } else { dst.clone() };
    if container {
        match LocalBackend.stat(&target, Follow::NoFollow, StatSync::Refresh, ctx.child()).await {
            Err(VfsError::NotFound { .. }) => {},
            Err(e) => return Err(e.into()),
            Ok(_) => return Err("destination exists".into()),
        }
    }
    let parent = absolute(path(&target).parent().ok_or("missing parent")?.as_os_str())?;
    let directory = super::extract::identity(&parent, ctx).await?;
    if kind != "copy" {
        let expected = expected.ok_or("source identity unavailable")?;
        let stat = stat.ok_or("source identity unavailable")?;
        if (directory.device_major, directory.device_minor)
            != (expected.device_major, expected.device_minor)
            || directory.mount_id.zip(expected.mount_id).is_some_and(|(a, b)| a != b)
        {
            return Err("cross-mount move requires recovery support".into());
        }
        if stat.kind == EntryKind::Directory && path(&target).starts_with(path(&source)) {
            return Err("cannot move a directory into itself".into());
        }
        return Ok(Mutation::Rename { source, target, expected_source: Some(expected) });
    }
    if !archive && stat.as_ref().is_some_and(|stat| stat.kind != EntryKind::File) {
        return Err("copy requires a regular file".into());
    }
    let mut options = CopyFileOptions::private_data();
    if archive {
        options.expected_source = None;
    } else {
        options.expected_source = Some(expected.ok_or("source identity unavailable")?);
        options.preserve_mode = true;
        options.preserve_owner = true;
        options.preserve_times = true;
        options.preserve_xattrs = true;
        options.preserve_acl = true;
    }
    options.expected_target_parent = Some(directory);
    options.allow_metadata_warnings = true;
    options.strict_durability = true;
    Ok(Mutation::CopyFile { source, target, options })
}

async fn files(
    kind: &str,
    sources: Vec<Uri>,
    dst: Option<Uri>,
    dry: bool,
    ctx: &OpContext,
    changed: &mut bool,
) -> Result<u8> {
    let total = sources.len();
    let mut plans = Vec::with_capacity(total);
    let mut claimed = std::collections::BTreeSet::new();
    for source in sources {
        ctx.check()?;
        let plan = prepare(kind, source.clone(), dst.as_ref(), total > 1, ctx).await;
        let plan = plan.and_then(|m| {
            let destination = match &m {
                Mutation::CopyFile { target, .. } | Mutation::Rename { target, .. } => target,
                Mutation::Trash { source, .. } => source,
                _ => return Err("unexpected mutation".into()),
            };
            if !claimed.insert(path(destination).to_path_buf()) {
                return Err("duplicate batch destination".into());
            }
            Ok(m)
        });
        plans.push((source, plan));
    }
    let engine = if dry || plans.iter().all(|(_, p)| p.is_err()) {
        None
    } else {
        let mut registry = BackendRegistry::default();
        registry.register("archive", "archive", 0, Arc::new(ArchiveBackend::default()))?;
        registry.register("file", "local", 0, Arc::new(LocalBackend))?;
        Some(
            OperationEngine::open_with_providers(
                journal()?,
                Arc::new(LocalBackend),
                Arc::new(registry),
                Some(Arc::new(LocalBackend) as Arc<dyn StreamDestination>),
                Limits::default(),
            )
            .await?,
        )
    };
    let mut group = ctx.child();
    if engine.is_some()
        && kind == "copy"
        && total > 1
        && plans.iter().all(|(src, _)| src.is_local())
    {
        if let Some(directory) = dst.filter(Uri::is_local) {
            group.batch_directory =
                hics_fm_backend_local::batch_directory(directory.clone(), ctx.child())
                    .await
                    .map(|fd| (directory, fd));
        }
    }
    let mut done = 0usize;
    for (index, (source, plan)) in plans.into_iter().enumerate() {
        ctx.check()?;
        emit(json!({"event":"progress","index":index+1,"total":total,"source":source.as_str()}))?;
        let mutation = match plan {
            Ok(m) => m,
            Err(e) => {
                let code =
                    e.downcast_ref::<VfsError>().map_or("operation.preflight", VfsError::code);
                emit(
                    json!({"event":"refused","source":source.as_str(),"index":index+1,"code":code,"reason":e.to_string()}),
                )?;
                continue;
            },
        };
        if let Some(engine) = &engine {
            match engine.execute(mutation, group.child()).await {
                Ok(receipt) => {
                    *changed = true;
                    emit(
                        json!({"event":"committed","source":source.as_str(),"index":index+1,"op":receipt.op.to_string(),"target":receipt.target.as_str(),"bytes":receipt.copied.map(|r|r.logical_bytes)}),
                    )?;
                },
                Err(OperationError::Uncertain { op, detail }) => {
                    *changed = true;
                    emit(
                        json!({"event":"uncertain","index":index+1,"source":source.as_str(),"op":op.to_string(),"code":"operation.uncertain","reason":detail}),
                    )?;
                    break;
                },
                Err(e) => {
                    let code = match &e {
                        OperationError::Backend(error) => error.code(),
                        OperationError::Journal(_) => "operation.journal",
                        OperationError::Busy => "operation.busy",
                        OperationError::RecoveryRequired => "operation.recovery_required",
                        _ => "operation.failed",
                    };
                    emit(
                        json!({"event":"refused","source":source.as_str(),"index":index+1,"code":code,"reason":e.to_string()}),
                    )?;
                    continue;
                },
            }
        } else {
            let destination = match &mutation {
                Mutation::CopyFile { target, .. } | Mutation::Rename { target, .. } => {
                    Some(target.as_str())
                },
                _ => None,
            };
            emit(
                json!({"event":"planned","index":index+1,"source":source.as_str(),"target":destination}),
            )?;
        }
        done += 1;
    }
    let status = if done == total {
        0
    } else if done > 0 || *changed {
        1
    } else {
        3
    };
    emit(
        json!({"event":"result","status":status,"dry_run":dry,"successful":done,"incomplete":total-done}),
    )?;
    Ok(status)
}

async fn execute(job: Job, ctx: OpContext, changed: &mut bool) -> Result<u8> {
    match job {
        Job::Reported => {},
        Job::Probe(roots) => {
            for root in roots {
                let dir = path(&root).to_owned();
                let worker = ctx.clone();
                let (caps, mount, cached) =
                    tokio::task::spawn_blocking(move || LocalBackend.probe_volume(&dir, &worker))
                        .await??;
                emit(
                    json!({"uri":root.to_string(),"mount":mount,"cached":cached,"reflink":caps.reflink,"sparse":caps.sparse,"btime":caps.btime,"xattr":caps.xattr,"acl":caps.acl}),
                )?;
            }
        },
        Job::Files { kind, sources, dst, dry } => {
            return files(&kind, sources, dst, dry, &ctx, changed).await;
        },
        Job::Search(root, query, walk) => {
            let result = tokio::task::spawn_blocking(move || {
                let result = hics_fm_search::search(
                    &hics_fm_search::SearchPaths::from_environment()?,
                    root.as_str(),
                    &query,
                    walk,
                    || ctx.check().is_err(),
                )?;
                ctx.check()?;
                Ok::<_, Box<dyn std::error::Error + Send + Sync>>(result)
            })
            .await??;
            let report: serde_json::Value = serde_json::from_str(&result)?;
            let partial = ["partial", "needsIndex", "cleanupFailed"]
                .iter()
                .any(|key| report.get(*key).and_then(serde_json::Value::as_bool) == Some(true));
            emit(report)?;
            return Ok(u8::from(partial));
        },
        Job::Bench(src, n) => {
            tokio::task::spawn_blocking(move||->Result<()>{
                for i in 1..=n{
                    ctx.check()?;
                    let address=Address::parse(&format!("archive://{}!/",src.as_str().strip_prefix("file://").ok_or("expected a local archive")?),2)?;
                    let start=Instant::now();
                    let archive=Archive::open(address)?;
                    let open=start.elapsed();
                    let start=Instant::now();
                    let entries=archive.list()?;
                    let list=start.elapsed();
                    emit(json!({"event":"sample","iteration":i,"entries":entries.len(),"open_us":open.as_micros(),"list_us":list.as_micros()}))?;
                }
                Ok(())
            }).await??;
        },
    }
    Ok(0)
}

pub(super) fn run(
    factory: crate::RuntimeFactory,
    command: OsString,
    mut args: Vec<OsString>,
) -> ExitCode {
    if command == "--op" && args.first().is_some_and(|s| s == "undo-extract") {
        return super::extract::undo(factory, &args.split_off(1));
    }
    if command == "--op" && args.first().is_some_and(|s| s == "extract") {
        return super::extract::run(factory, args.split_off(1));
    }
    let job = if command == "--saved" {
        match saved(args) {
            Ok(job) => job,
            Err(e) => {
                crate::report_failure(json!({"event":"failed","reason":e.to_string()}));
                return ExitCode::from(if e.is::<crate::Usage>() { 2 } else { 3 });
            },
        }
    } else {
        match parse(command, args) {
            Ok(job) => job,
            Err(e) => {
                crate::report_failure(json!({"event":"usage","reason":e.to_string()}));
                return ExitCode::from(2);
            },
        }
    };
    let mut changed = false;
    let result = (|| -> Result<u8> {
        if matches!(job, Job::Search(..)) {
            hics_fm_search::limit_index_heap()?;
        }
        // The archive provider schedules the pinned stream on the VFS blocking
        // pool. Its admission task must run on a worker, not the command thread.
        let mode = match &job {
            Job::Files { sources, .. } if sources.iter().any(Uri::is_archive) => {
                crate::RuntimeMode::Parallel
            },
            _ => crate::RuntimeMode::Local,
        };
        let rt = factory(mode)?;
        rt.block_on(async {
            let ctx = OpContext::new(DirGeneration(1));
            let token = ctx.cancellation.clone();
            let work = execute(job, ctx, &mut changed);
            tokio::pin!(work);
            tokio::select! {
                result=&mut work=>result,
                _=tokio::signal::ctrl_c()=>{token.cancel();work.await}
            }
        })
    })();
    match result {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            crate::report_failure(json!({"event":"failed","reason":e.to_string()}));
            ExitCode::from(if changed { 1 } else { 3 })
        },
    }
}

fn saved(args: Vec<OsString>) -> Result<Job> {
    use hics_fm_search::saved::{self, SavedSearch};
    let paths = hics_fm_search::SearchPaths::from_environment()?;
    use std::io::{self, Write};
    let args = args
        .iter()
        .filter(|a| *a != "--json")
        .map(|a| a.to_str().ok_or("expected UTF-8"))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let find = |id: &str| -> Result<SavedSearch> {
        saved::list(&paths)?.into_iter().find(|r| r.id == id).ok_or_else(|| "unknown search".into())
    };
    match args.as_slice() {
        ["list"] => emit(json!(saved::list(&paths)?))?,
        ["export", id] => io::stdout().lock().write_all(find(id)?.export().as_bytes())?,
        ["remove", id] => {
            saved::update(&paths, id, None)?;
            emit(json!({"removed":id}))?;
        },
        ["add", id, name, query, root] | ["add", "--places", id, name, query, root] => {
            let row = SavedSearch {
                id: id.to_string(),
                name: name.to_string(),
                query: query.to_string(),
                scope: format!("subtree:{root}"),
                icon: "folder-search".into(),
                show_in_places: args.len() == 6,
            };
            saved::update(&paths, id, Some(&row))?;
            emit(json!(row))?;
        },
        ["import", file] if Path::new(file).is_absolute() => {
            let row = saved::portable(Path::new(file))?;
            saved::update(&paths, &row.id, Some(&row))?;
            emit(json!(row))?;
        },
        ["open", id] => {
            let row = find(id)?;
            return Ok(Job::Search(row.location()?, row.query, false));
        },
        ["file", file] if Path::new(file).is_absolute() => {
            let row = saved::portable(Path::new(file))?;
            return Ok(Job::Search(row.location()?, row.query, false));
        },
        _ => return Err(crate::Usage("invalid saved search arguments").into()),
    }
    Ok(Job::Reported)
}
