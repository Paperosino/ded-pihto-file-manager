//! Explicitly scoped, one durable receipt per inode. Never log annotation text.
use crate::extract::{absolute, emit, journal};
use hics_fm_meta::{Error, rename::Plan};
use hics_fm_ops::{MetadataEdit, MetadataRefusal};
use serde_json::json;
use std::{
    ffi::OsString,
    io,
    path::Path,
    process::ExitCode,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

pub(super) fn run(factory: crate::RuntimeFactory, args: Vec<OsString>) -> ExitCode {
    match drive(factory, args) {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            crate::report_failure(json!({"event":"failed","reason":e.to_string()}));
            ExitCode::from(1)
        },
    }
}
fn drive(factory: crate::RuntimeFactory, args: Vec<OsString>) -> io::Result<u8> {
    let rt = factory(crate::RuntimeMode::Local)?;
    rt.block_on(async {
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let mut work = tokio::task::spawn_blocking(move || execute(&args, &flag));
        tokio::select! {
            result=&mut work=>result?,
            _=tokio::signal::ctrl_c()=>{cancel.store(true,Ordering::Release);work.await?}
        }
    })
}
fn execute(args: &[OsString], cancel: &AtomicBool) -> io::Result<u8> {
    let [root, _, old, new, mode] = args else { return usage() };
    let (Some(old), Some(new)) = (old.to_str(), new.to_str()) else { return usage() };
    if !(mode == "--apply" || mode == "--dry-run") || !Path::new(root).is_absolute() {
        return usage();
    }
    let active = || !cancel.load(Ordering::Acquire);
    let mut output_error = None;
    let plan = Plan::prepare(Path::new(root), old, new, |scanned, found| {
        if scanned % 256 == 0 {
            output_error = emit(json!({"event":"scan","scanned":scanned,"matched":found})).err();
        }
        active() && output_error.is_none()
    });
    if let Some(e) = output_error {
        return Err(e);
    }
    let plan = match plan {
        Ok(plan) => plan,
        Err(e) => return failure(e, 0, None),
    };
    let total = plan.paths().len();
    emit(
        json!({"event":"planned","total":total,"scanned":plan.scanned(),"excluded":plan.skipped()}),
    )?;
    if mode == "--dry-run" || total == 0 {
        for path in plan.paths() {
            if !active() {
                return cancelled(0);
            }
            let uri =
                absolute(path.as_os_str()).map_err(|_| io::Error::other("invalid local path"))?;
            emit(json!({"event":"candidate","uri":uri.to_string()}))?;
        }
        emit(json!({"event":"done","total":total,"committed":0,"dry_run":mode=="--dry-run"}))?;
        return Ok(0);
    }
    let dir = super::cache_dir().map_err(io::Error::other)?;
    let history = journal().map_err(|_| io::Error::other("missing state directory"))?;
    if let Err(e) = plan.validate(active) {
        return failure(e, 0, None);
    }
    let mut writer = None;
    for (index, path) in plan.paths().enumerate() {
        if !active() {
            return cancelled(index);
        }
        let uri = absolute(path.as_os_str()).map_err(|_| io::Error::other("invalid local path"))?;
        let mut edit = None;
        let result = plan.apply(index, &dir, |meta| {
            let intent = match writer.take() {
                Some(batch) => MetadataEdit::resume(batch, &uri, meta),
                None => MetadataEdit::begin(&history, &uri, meta),
            }
            .map_err(|e| Error::Io(io::Error::other(e)))?;
            edit = Some(intent);
            Ok(())
        });
        if let Err(error) = result {
            let op = edit.as_ref().map(|e| e.id().to_string());
            if let Some(intent) = edit {
                let reason = match &error {
                    Error::NfsMetadataDenied => MetadataRefusal::NfsMetadataDenied,
                    Error::Conflict => MetadataRefusal::Conflict,
                    Error::Invalid(_) => MetadataRefusal::Invalid,
                    Error::Io(e) => MetadataRefusal::from(e),
                    _ => return failure(error, index, op),
                };
                if let Err(e) = intent.refused(reason) {
                    return failure(Error::Io(io::Error::other(e)), index, op);
                }
            }
            return failure(error, index, op);
        }
        let edit = edit.ok_or_else(|| io::Error::other("missing metadata intent"))?;
        let op = edit.id().to_string();
        writer = Some(match edit.commit_next() {
            Ok(writer) => writer,
            Err(e) => {
                return failure(
                    Error::Written(Box::new(Error::Io(io::Error::other(e)))),
                    index,
                    Some(op),
                );
            },
        });
        emit(
            json!({"event":"progress","committed":index+1,"total":total,"uri":uri.to_string(),"op_id":op}),
        )?;
    }
    emit(json!({"event":"done","committed":total,"total":total,"dry_run":false}))?;
    Ok(0)
}
fn usage() -> io::Result<u8> {
    emit(
        json!({"event":"usage","reason":"expected absolute DIR tag-rename OLD NEW (--apply | --dry-run)"}),
    )?;
    Ok(2)
}
fn cancelled(count: usize) -> io::Result<u8> {
    emit(json!({"event":"cancelled","committed":count}))?;
    Ok(130)
}
fn failure(e: Error, count: usize, op: Option<String>) -> io::Result<u8> {
    if matches!(&e,Error::Io(err) if err.kind()==io::ErrorKind::Interrupted) {
        return cancelled(count);
    }
    let uncertain = matches!(e, Error::Written(_));
    emit(
        json!({"event":if uncertain{"uncertain"}else if count>0{"partial"}else{"failed"},"committed":count,"op_id":op,"reason":e.to_string()}),
    )?;
    Ok(if uncertain || count > 0 { 1 } else { 3 })
}
