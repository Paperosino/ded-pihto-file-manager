//! Metadata adapts byte paths and CLI status codes only.
use hics_fm_meta::{Error, own};
use serde_json::json;
use std::{env, ffi::OsString, io::Write, path::PathBuf, process::ExitCode};
pub(super) fn run(mut args: Vec<OsString>) -> ExitCode {
    if args.last().is_some_and(|s| s == "--json") {
        args.pop();
    }
    let mut status = 2;
    let mut operation = None;
    let result = (|| {
        let path = args
            .first()
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .ok_or(Error::Invalid("absolute path required"))?;
        let change = match args.as_slice() {
            [_, mode] if mode == "names" => {
                status = 3;
                return own::names(&path);
            },
            [_] => None,
            [_, action, value] => Some((
                action.to_str().ok_or(Error::Invalid("invalid action"))?,
                value.to_str().ok_or(Error::Invalid("expected UTF-8"))?,
            )),
            _ => return Err(Error::Invalid("expected PATH [names | FIELD VALUE]")),
        };
        status = 3;
        let base = env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| {
                env::var_os("HOME")
                    .map(PathBuf::from)
                    .filter(|p| p.is_absolute())
                    .map(|p| p.join(".cache"))
            })
            .ok_or(Error::Invalid("missing cache directory"))?;
        let dir = base.join("hics-fm");
        let Some(change) = change else { return own::metadata(&dir, &path) };
        let journal =
            super::extract::journal().map_err(|_| Error::Invalid("missing state directory"))?;
        let uri = super::extract::absolute(path.as_os_str())
            .map_err(|_| Error::Invalid("invalid metadata path"))?;
        let mut intent = None;
        let result = own::edit(&dir, &path, change, |observed| {
            let edit = hics_fm_ops::MetadataEdit::begin(&journal, &uri, observed)
                .map_err(|e| Error::Io(std::io::Error::other(e)))?;
            operation = Some(edit.id().to_string());
            intent = Some(edit);
            Ok(())
        });
        let Some(edit) = intent else { return result };
        match result {
            Ok(mut report) => {
                edit.commit()
                    .map_err(|e| Error::Written(Box::new(Error::Io(std::io::Error::other(e)))))?;
                report["op_id"] = json!(operation);
                Ok(report)
            },
            Err(e) => {
                use hics_fm_ops::MetadataRefusal;
                let cause = match &e {
                    Error::Conflict => MetadataRefusal::Conflict,
                    Error::Invalid(_) => MetadataRefusal::Invalid,
                    Error::Io(error) => MetadataRefusal::from(error),
                    Error::Written(_) => return Err(e),
                    Error::Database(_) => {
                        status = 1;
                        return Err(e);
                    },
                };
                edit.refused(cause).map_err(|failure| Error::Io(std::io::Error::other(failure)))?;
                Err(e)
            },
        }
    })();
    match result {
        Ok(report) => {
            if report["portable"] == false {
                let _ = writeln!(
                    std::io::stderr(),
                    "Metadata stored only in local index will not travel with the file."
                );
            }
            if report["warnings"].as_array().is_some_and(|a| !a.is_empty()) {
                let _ = writeln!(
                    std::io::stderr(),
                    "Invalid external metadata, ratings clamped: {}",
                    report["warnings"]
                );
            }
            if super::extract::emit(report).is_err() {
                return ExitCode::from(1);
            }
            ExitCode::SUCCESS
        },
        Err(e) => {
            if matches!(e, Error::Written(_)) {
                status = 1;
            }
            let _ = super::extract::emit(
                json!({"event":"failed","reason":e.to_string(),"op_id":operation}),
            );
            ExitCode::from(status)
        },
    }
}
