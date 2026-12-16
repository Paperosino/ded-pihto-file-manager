//! Metadata adapts byte paths and CLI status codes only.
use hics_fm_meta::{Error, own};
use serde_json::json;
use std::{env, ffi::OsString, io::Write, path::PathBuf, process::ExitCode};
pub(super) fn run(mut args: Vec<OsString>) -> ExitCode {
    if args.last().is_some_and(|s| s == "--json") {
        args.pop();
    }
    let mut status = 2;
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
        own::metadata(&base.join("hics-fm"), &path, change)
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
            let _ = super::extract::emit(json!({"event":"failed","reason":e.to_string()}));
            ExitCode::from(status)
        },
    }
}
