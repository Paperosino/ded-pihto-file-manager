//! Journaled directory staging and no-replace publication for local ZIP extraction.
use hics_fm_backend_archive::{Address, Archive, ExtractionOptions, Legacy};
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_ops::{Limits, Mutation, OperationEngine};
use hics_fm_vfs::{Follow, LocalIdentity, OpContext, StatSync, VfsBackend, VfsError};
use serde_json::json;
use std::{
    env,
    ffi::{OsStr, OsString},
    fs::File,
    io::{self, IsTerminal, Write},
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
    path::{Path, PathBuf},
    process::ExitCode,
    sync::Arc,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
struct Request {
    source: Uri,
    parent: Uri,
    name: Vec<u8>,
    beside: bool,
    options: ExtractionOptions,
}
pub(super) fn absolute(path: &OsStr) -> Result<Uri> {
    let uri = if !path.as_bytes().starts_with(b"/") && path.as_bytes().contains(&b':') {
        hics_fm_vfs::transfer_uri(path.to_str().ok_or("invalid transfer URI")?)?
    } else {
        Uri::from_absolute_bytes(path.as_bytes())?
    };
    if uri.local_bytes().split(|b| *b == b'/').any(|p| p == b"." || p == b"..") {
        return Err("absolute path without dot segments required".into());
    }
    Ok(uri)
}
fn parse(args: Vec<OsString>) -> Result<Request> {
    let mut options = ExtractionOptions::default();
    let mut beside = false;
    let mut paths = Vec::new();
    for arg in args {
        match arg.to_str() {
            Some("--json") => {},
            Some("--beside") => beside = true,
            Some("--raw-names") => options.raw_names = true,
            Some("--confirm-ratio") => options.confirm_ratio = true,
            Some("--encoding=cp866") => options.encoding = Legacy::Dos,
            Some("--encoding=cp1251") => options.encoding = Legacy::Windows,
            Some(s) if s.starts_with("--archive.max_total_bytes=") => {
                options.max_total_bytes =
                    s.trim_start_matches("--archive.max_total_bytes=").parse()?
            },
            Some(s) if s.starts_with('-') => return Err("unknown extraction option".into()),
            _ => paths.push(absolute(&arg)?),
        }
    }
    if paths.len() != if beside { 1 } else { 2 } {
        return Err("extract requires absolute SRC and new DST or --beside".into());
    }
    let source = paths.remove(0);
    let destination = paths.pop().unwrap_or_else(|| source.clone());
    let path = Path::new(OsStr::from_bytes(destination.local_bytes()));
    let name = if beside { path.file_stem() } else { path.file_name() }
        .ok_or("missing output name")?
        .as_bytes()
        .to_vec();
    let parent = absolute(path.parent().ok_or("missing parent")?.as_os_str())?;
    Ok(Request { source, parent, name, beside, options })
}
pub(super) fn journal() -> Result<PathBuf> {
    let root = env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .map(|p| p.join(".local/state"))
        })
        .ok_or("absolute state directory required")?;
    Ok(root.join("hics-fm/undo.jsonl"))
}
pub(super) async fn identity(uri: &Uri, ctx: &OpContext) -> Result<LocalIdentity> {
    let stat = LocalBackend.stat(uri, Follow::NoFollow, StatSync::Refresh, ctx.child()).await?;
    if stat.kind != hics_fm_vfs::EntryKind::Directory {
        return Err("expected directory".into());
    }
    stat.local_identity.ok_or_else(|| "missing directory identity".into())
}
async fn choose(req: &Request, ctx: &OpContext) -> Result<Uri> {
    for number in 1..=10000 {
        let mut name = req.name.clone();
        if number > 1 {
            name.extend_from_slice(format!(" ({number})").as_bytes());
        }
        if name.len() > 255 {
            return Err("destination name too long".into());
        }
        let target = req.parent.join(&name)?;
        match LocalBackend.stat(&target, Follow::NoFollow, StatSync::Refresh, ctx.child()).await {
            Err(VfsError::NotFound { .. }) => return Ok(target),
            Err(error) => return Err(error.into()),
            Ok(_) if !req.beside => return Err("destination exists".into()),
            Ok(_) => {},
        }
    }
    Err("no available destination".into())
}
fn stage_name() -> Result<String> {
    let mut buf = [0; 16];
    if rustix::rand::getrandom(&mut buf[..], rustix::rand::GetRandomFlags::empty())? != buf.len() {
        return Err("random source unavailable".into());
    }
    Ok(format!(".hics-extract-{:032x}.partial", u128::from_le_bytes(buf)))
}
fn pin(uri: &Uri, id: LocalIdentity) -> Result<File> {
    use rustix::fs::{Mode, OFlags, major, minor, open};
    let file = File::from(open(
        OsStr::from_bytes(uri.local_bytes()),
        OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::RDONLY | OFlags::CLOEXEC,
        Mode::empty(),
    )?);
    let m = file.metadata()?;
    if (major(m.dev()), minor(m.dev()), m.ino()) != (id.device_major, id.device_minor, id.inode) {
        return Err("staging directory changed".into());
    }
    Ok(file)
}
pub(super) fn emit(value: serde_json::Value) -> io::Result<()> {
    writeln!(io::stdout().lock(), "{value}")
}

async fn extract(req: Request, ctx: OpContext, remaining: &mut Option<String>) -> Result<()> {
    let src = format!("archive://{}!/", &req.source.as_str()["file://".len()..]);
    let child = ctx.child();
    let plan = tokio::task::spawn_blocking(move || -> Result<_> {
        let mut options = req.options;
        let prompt =
            !options.confirm_ratio && io::stdin().is_terminal() && io::stderr().is_terminal();
        options.confirm_ratio |= prompt;
        let archive = Archive::open(Address::parse(&src, 2)?)?;
        if archive.truncated() {
            writeln!(
                io::stderr().lock(),
                "Damaged archive: recovered entries only, integrity is not guaranteed"
            )?;
        }
        let plan = archive.plan(options, &child)?;
        if prompt && plan.high_ratio() {
            use rustix::event::{PollFd, PollFlags, Timespec, poll};
            let input = io::stdin();
            write!(
                io::stderr(),
                "Compression ratio reaches 100:1. Extract {} bytes? [y/N] ",
                plan.bytes()
            )?;
            io::stderr().flush()?;
            let mut answer = [0; 16];
            loop {
                child.check()?;
                if poll(
                    &mut [PollFd::new(&input, PollFlags::IN)],
                    Some(&Timespec { tv_sec: 0, tv_nsec: 100_000_000 }),
                )? != 0
                {
                    let n = rustix::io::read(&input, &mut answer[..])?;
                    if !answer[..n].eq_ignore_ascii_case(b"y\n") {
                        return Err("extraction declined".into());
                    }
                    break;
                }
            }
        }
        child.check()?;
        Ok(plan)
    })
    .await??;
    let expected_parent = identity(&req.parent, &ctx).await?;
    let target = choose(&req, &ctx).await?;
    let stage = req.parent.join(stage_name()?.as_bytes())?;
    let engine =
        OperationEngine::open(journal()?, Arc::new(LocalBackend), Limits::default()).await?;
    emit(
        json!({"event":"plan","output":target.as_str(),"items":plan.count(),"bytes":plan.bytes(),"high_ratio":plan.high_ratio()}),
    )?;
    let receipt = engine
        .execute(
            Mutation::MkdirChecked { target: stage.clone(), mode: 0o700, expected_parent },
            ctx.child(),
        )
        .await?;
    *remaining = Some(stage.to_string());
    let id = receipt.created_directory.ok_or("unconfirmed staging directory")?;
    let op = receipt.op.to_string();
    emit(json!({"event":"begin","op":op,"staging":stage.as_str()}))?;
    let staged = stage.clone();
    let child = ctx.child();
    let root = tokio::task::spawn_blocking(move || -> Result<File> {
        let root = pin(&staged, id)?;
        plan.write(&root, &child, |step| {
            let mut path = staged.local_bytes().to_vec();
            path.push(b'/');
            path.extend_from_slice(step.path());
            let name = Uri::from_absolute_bytes(&path).map_err(io::Error::other)?.to_string();
            emit(json!({
                "event": "created", "op": op, "uri": name,
                "directory": step.directory(), "renamed": step.renamed()
            }))
        })?;
        Ok(root)
    })
    .await??;
    ctx.check()?;
    if !expected_parent.matches_observation(identity(&req.parent, &ctx).await?)
        || !id.matches_observation(identity(&stage, &ctx).await?)
    {
        return Err("publication path changed".into());
    }
    let published = engine
        .execute(
            Mutation::Rename { source: stage, target: target.clone(), expected_source: Some(id) },
            ctx,
        )
        .await?;
    drop(root);
    *remaining = None;
    emit(json!({"event":"complete","output":target.as_str(),"op":published.op.to_string()}))?;
    Ok(())
}
pub(super) fn run(args: Vec<OsString>) -> ExitCode {
    let request = match parse(args) {
        Ok(v) => v,
        Err(e) => {
            let _ = emit(json!({"event":"usage","reason":e.to_string()}));
            return ExitCode::from(2);
        },
    };
    let mut remaining = None;
    let result = (|| -> Result<()> {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
        runtime.block_on(async {
            let ctx = OpContext::new(DirGeneration(1));
            let cancel = ctx.cancellation.clone();
            let work = extract(request, ctx, &mut remaining);
            tokio::pin!(work);
            tokio::select! {
            result=&mut work=>result,
            _=tokio::signal::ctrl_c()=>{cancel.cancel();work.await}
            }
        })
    })();
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            let code = if remaining.is_some() { 1 } else { 3 };
            let _ = emit(json!({"event":"failed","reason":e.to_string(),"staging":remaining}));
            ExitCode::from(code)
        },
    }
}
