//! Metadata adapts byte paths and CLI status codes only.
use hics_fm_meta::{Error, own};
use serde_json::json;
use std::{env, ffi::OsString, path::PathBuf, process::ExitCode};
mod batch;
fn cache_dir() -> Result<PathBuf, Error> {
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
    Ok(base.join("hics-fm"))
}
pub(super) fn run(factory: crate::RuntimeFactory, mut args: Vec<OsString>) -> ExitCode {
    if args.last().is_some_and(|s| s == "--json") {
        args.pop();
    }
    if args.get(1).is_some_and(|s| s == "tag-rename") {
        return batch::run(factory, args);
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
        let dir = cache_dir()?;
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
                report
                    .as_object_mut()
                    .ok_or_else(|| {
                        Error::Written(Box::new(Error::Invalid("invalid metadata report")))
                    })?
                    .insert("op_id".into(), json!(operation));
                Ok(report)
            },
            Err(e) => {
                use hics_fm_ops::MetadataRefusal;
                let cause = match &e {
                    Error::NfsMetadataDenied => MetadataRefusal::NfsMetadataDenied,
                    Error::Conflict => MetadataRefusal::Conflict,
                    Error::Invalid(_) => MetadataRefusal::Invalid,
                    Error::Io(error) => MetadataRefusal::from(error),
                    Error::Written(_) => return Err(e),
                    _ => {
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
            if report.get("portable").and_then(serde_json::Value::as_bool) == Some(false) {
                crate::diagnostic(format_args!(
                    "Metadata stored only in local index will not travel with the file."
                ));
            }
            if let Some(warnings) =
                report.get("warnings").filter(|v| v.as_array().is_some_and(|a| !a.is_empty()))
            {
                crate::diagnostic(format_args!(
                    "Invalid external metadata, ratings clamped: {}",
                    warnings
                ));
            }
            if let Err(error) = super::extract::emit(report) {
                crate::stdout_failed(&error);
                return ExitCode::from(1);
            }
            ExitCode::SUCCESS
        },
        Err(e) => {
            if matches!(e, Error::Written(_)) {
                status = 1;
            }
            crate::report_failure(
                json!({"event":"failed","reason":e.to_string(),"op_id":operation}),
            );
            ExitCode::from(status)
        },
    }
}
