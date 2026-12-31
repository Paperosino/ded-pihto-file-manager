//! Bounded coverage notes. Never publish a file name from an invalidated hit.
use super::*;
use std::sync::{Arc, Mutex};

#[derive(Clone, Default)]
pub(super) struct Coverage {
    // LOCK: the walker owns a clone of this sink; never hold across filesystem calls.
    paths: Arc<Mutex<Vec<(&'static str, std::path::PathBuf)>>>,
}

impl Coverage {
    pub(super) fn note(&self, reason: &'static str, folder: &Path) {
        let mut paths = self.paths.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if paths.len() < 32 && !paths.iter().any(|(r, p)| *r == reason && p == folder) {
            paths.push((reason, folder.to_owned()));
        }
    }

    pub(super) fn entries(&self) -> Vec<(&'static str, std::path::PathBuf)> {
        self.paths.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }

    pub(super) fn report(&self, scope: &Scope) -> Result<Json> {
        let entries = self.entries();
        let mut rows = Vec::new();
        for (reason, path) in entries {
            let Ok(relative) = path.strip_prefix(&scope.path) else { continue };
            let mut here = scope.path.clone();
            let mut parts = Vec::new();
            for component in relative.components() {
                let std::path::Component::Normal(name) = component else { break };
                let Ok(parent) = directory(&scope.file, here.strip_prefix(&scope.path)?) else {
                    break;
                };
                if hics_fm_backend_local::linux::check_readable(&parent, true).is_err() {
                    break;
                }
                here.push(name);
                if !scope.metadata(&here).is_ok_and(|m| m.is_dir()) {
                    break;
                }
                parts.push(display(&here)?);
            }
            let folder = if parts.is_empty() { ".".to_owned() } else { parts.join("/") };
            let row = json!({"reason":reason, "folder":folder});
            if !rows.contains(&row) {
                rows.push(row);
            }
        }
        Ok(Json::Array(rows))
    }
}

fn directory(root: &fs::File, relative: &Path) -> std::io::Result<fs::File> {
    use rustix::fs::{Mode, OFlags, ResolveFlags, openat2};
    if relative.as_os_str().is_empty() {
        return root.try_clone();
    }
    scope::resolve(|| {
        openat2(
            root,
            relative,
            OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
            ResolveFlags::BENEATH
                | ResolveFlags::NO_MAGICLINKS
                | ResolveFlags::NO_SYMLINKS
                | ResolveFlags::NO_XDEV,
        )
    })
    .map(fs::File::from)
    .map_err(Into::into)
}

#[test]
fn stale_entry_only_names_the_verified_directory() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let folder = tmp.path().join("public");
    fs::create_dir(&folder)?;
    let scope = Scope::exact(tmp.path())?;
    let coverage = Coverage::default();
    coverage.note("stale", &folder.join("missing"));
    assert_eq!(coverage.report(&scope)?, json!([{"reason":"stale","folder":"public"}]));
    Ok(())
}

#[test]
fn changed_size_disqualifies_a_warm_hit_without_reporting_its_name() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let cache = tempfile::tempdir()?;
    let folder = tmp.path().join("docs");
    fs::create_dir(&folder)?;
    let path = folder.join("private-needle");
    fs::write(&path, "old")?;
    let read = || -> Result<Json> {
        Ok(serde_json::from_str(&run(tmp.path(), "needle", Some(cache.path()), true, || false)?)?)
    };
    assert_eq!(read()?["rows"].as_array().map(Vec::len), Some(1));
    fs::write(&path, "new size")?;
    let result = read()?;
    assert_eq!(result["scanIncomplete"], true, "{result}");
    assert_eq!(result["coverage"], json!([{"reason":"stale","folder":"docs"}]));
    assert!(!result.to_string().contains("private-needle"), "stale name leaked");
    Ok(())
}
