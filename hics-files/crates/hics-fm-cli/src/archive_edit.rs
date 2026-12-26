//! archive edit module for src.
use crate::{DirGeneration, OpContext, Usage};
use hics_fm_backend_archive::edit::{self, Edit};
use std::{error::Error, ffi::OsString, os::unix::ffi::OsStrExt, path::PathBuf};

pub(super) const HELP: &str =
    "hics-fm-cli archive mount ABSOLUTE_ARCHIVE [--archive.fuse_allow_other=true|false] (foreground, read-only)
hics-fm-cli archive create ARCHIVE.zip|ARCHIVE.tar SOURCE...
hics-fm-cli archive add ARCHIVE.zip|ARCHIVE.tar SOURCE
hics-fm-cli archive rename ARCHIVE.zip MEMBER NEWNAME
hics-fm-cli archive delete ARCHIVE.zip MEMBER
hics-fm-cli archive replace ARCHIVE.zip MEMBER SOURCE
Use absolute paths to regular files or empty directories. Output is private (0600).";

pub(super) fn run(
    factory: crate::RuntimeFactory,
    args: Vec<OsString>,
) -> Result<(), Box<dyn Error>> {
    if args.first().is_some_and(|s| s == "mount") {
        return crate::archive_mount::run(args.into_iter().skip(1).collect());
    }
    if args == ["--help"] {
        println!("{HELP}");
        return Ok(());
    }
    let [cmd, target, rest @ ..] = args.as_slice() else { return Err(Usage(HELP).into()) };
    let cmd = cmd.to_str().ok_or(Usage(HELP))?;
    if rest.iter().any(|a| a.as_encoded_bytes().starts_with(b"--"))
        || !matches!(
            (cmd, rest.len()),
            ("create", 1..) | ("delete" | "add", 1) | ("replace" | "rename", 2)
        )
    {
        return Err(Usage(HELP).into());
    }
    let uri = crate::extract::absolute(target).map_err(|e| -> Box<dyn Error> { e })?;
    let target = PathBuf::from(std::ffi::OsStr::from_bytes(uri.local_bytes()));
    let cmd = cmd.to_owned();
    let rest = rest.to_owned();
    factory(crate::RuntimeMode::Local)?.block_on(async {
        let ctx = OpContext::new(DirGeneration(1));
        let cancel = ctx.cancellation.clone();
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
        let mut interrupt =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::interrupt())?;
        let mut work =
            tokio::task::spawn_blocking(move || -> Result<(), Box<dyn Error + Send + Sync>> {
                let member =
                    |i: usize| rest.get(i).and_then(|v| v.to_str()).ok_or("expected UTF-8 member");
                let sources: Vec<_> = rest.iter().map(PathBuf::from).collect();
                let op = match (cmd.as_str(), sources.as_slice()) {
                    ("create", paths) => Edit::Create(paths),
                    ("add", [p]) => Edit::Add(p),
                    ("rename", _) => Edit::Rename(member(0)?, member(1)?),
                    ("delete", _) => Edit::Delete(member(0)?),
                    ("replace", [_, p]) => Edit::Replace(member(0)?, p),
                    _ => return Err("invalid archive edit".into()),
                };
                edit::apply(&target, op, &ctx).map_err(Into::into)
            });
        let result = tokio::select! {
            r=&mut work=>r,
            _=interrupt.recv()=>{cancel.cancel();work.await},
            _=term.recv()=>{cancel.cancel();work.await}
        }?;
        result.map_err(|e| -> Box<dyn Error> { e })
    })
}
