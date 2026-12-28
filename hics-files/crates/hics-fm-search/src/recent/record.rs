//! Merge a local activation into the shared desktop history without serializing other clients' fields.
use super::*;
pub(super) use hics_fm_vfs::resolution::state_directory as directory;
use std::{io, os::unix::fs::MetadataExt};
use xml::update;
const HISTORY: &str = "recently-used.xbel";

mod xml;

pub(super) fn source(parent: &fs::File) -> io::Result<fs::File> {
    hics_fm_backend_local::linux::open_report(parent, c"recently-used.xbel")
}

fn merge(dir: &Path, uri: &Uri) -> Result<()> {
    static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = SERIAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let parent = directory(dir, true)?;
    merge_at(&parent, uri)
}

fn merge_at(parent: &fs::File, uri: &Uri) -> Result<()> {
    use rustix::fs::{FlockOperation, flock};
    let mut bytes = Vec::new();
    let stamp = |m: &fs::Metadata| (m.dev(), m.ino(), m.size(), m.ctime(), m.ctime_nsec());
    let mut held = None;
    let original = match source(parent) {
        Ok(file) => {
            let m = file.metadata()?;
            if !m.is_file()
                || m.nlink() != 1
                || m.uid() != rustix::process::geteuid().as_raw()
                || m.len() > BYTES
            {
                return Err("invalid history source".into());
            }
            flock(&file, FlockOperation::NonBlockingLockExclusive)?;
            (&file).take(BYTES + 1).read_to_end(&mut bytes)?;
            if bytes.len() > usize::try_from(BYTES)? {
                return Err("history budget exceeded".into());
            }
            held = Some(file);
            Some(stamp(&m))
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            bytes.extend_from_slice(
                br#"<?xml version="1.0" encoding="UTF-8"?><xbel version="1.0"></xbel>"#,
            );
            None
        },
        Err(e) => return Err(e.into()),
    };
    let now = gio::glib::DateTime::now_utc()
        .map_err(|_| "clock")?
        .format_iso8601()
        .map_err(|_| "clock")?;
    let Some(data) = update(&bytes, uri, &now)? else { return Ok(()) };
    crate::publication::publish(parent, HISTORY, &data, || {
        if let Some(old) = original {
            if stamp(&source(parent)?.metadata()?) != old {
                return Err("history changed".into());
            }
            Ok(rustix::fs::RenameFlags::empty())
        } else {
            Ok(rustix::fs::RenameFlags::NOREPLACE)
        }
    })?;
    parent.sync_all()?;
    drop(held);
    Ok(())
}

/// # Errors: returns an error when the operation fails.
/// Best-effort desktop history entry for a successfully dispatched local file, on a worker.
pub fn record_recent(uri: &Uri) -> Result<()> {
    if !history_enabled(uri) {
        return Ok(());
    }
    merge(&super::data_root()?, uri)
}

/// Single privacy decision shared by desktop history and local statistics.
pub fn history_enabled(uri: &Uri) -> bool {
    use gio::prelude::*;
    if uri.is_archive() || !uri.as_str().starts_with("file:///") {
        return false;
    }
    if let Some(schema) = gio::SettingsSchemaSource::default()
        .and_then(|s| s.lookup("org.gnome.desktop.privacy", true))
    {
        let key = "remember-recent-files";
        if schema.has_key(key) && !gio::Settings::new("org.gnome.desktop.privacy").boolean(key) {
            return false;
        }
    }
    true
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_merge_survives_directory_swap_without_touching_replacement() -> Result<()> {
        let d = tempfile::tempdir()?;
        let root = d.path().join("data");
        let saved = d.path().join("previous");
        let dir = directory(&root, true)?;
        let uri = Uri::parse("file:///folder/original")?;
        merge_at(&dir, &uri)?;
        fs::rename(&root, &saved)?;
        fs::create_dir(&root)?;
        fs::write(root.join(HISTORY), b"outside")?;
        merge_at(&dir, &Uri::parse("file:///folder/next")?)?;
        assert_eq!(fs::read(root.join(HISTORY))?, b"outside");
        let text = fs::read_to_string(saved.join(HISTORY))?;
        assert!(text.contains("original") && text.contains("next"), "lost earlier history");
        assert_eq!(fs::read_dir(saved)?.count(), 1);
        std::os::unix::fs::symlink(&root, d.path().join("alias"))?;
        assert!(
            merge(&d.path().join("alias/child"), &uri).is_err(),
            "followed redirected history parent"
        );
        assert_eq!(fs::read_dir(root)?.count(), 1);
        Ok(())
    }

    #[test]
    fn merge_keeps_history_private_and_refuses_a_replaced_file() -> Result<()> {
        let d = tempfile::tempdir()?;
        let path = d.path().join("recently-used.xbel");
        let a = Uri::parse("file:///folder/a%20b.txt")?;
        merge(d.path(), &a)?;
        merge(d.path(), &Uri::parse("file:///folder/c.txt")?)?;
        merge(d.path(), &a)?;
        let data = fs::read(&path)?;
        let parsed: serde_json::Value = serde_json::from_str(&parse(&data, &|| false)?)?;
        assert_eq!(parsed["rows"].as_array().map(Vec::len), Some(2));
        assert_eq!(fs::metadata(&path)?.mode() & 0o777, 0o600);
        for bad in [
            br#"<xbel><bookmark href="file:///folder/a%20b.txt"><private/></bookmark></xbel>"#
                .as_slice(),
            b"<xbel><bookmark>",
        ] {
            fs::write(&path, bad)?;
            let _result = merge(d.path(), &a);
            assert_eq!(fs::read(&path)?, bad);
        }
        fs::remove_file(&path)?;
        std::os::unix::fs::symlink("other", &path)?;
        assert!(merge(d.path(), &a).is_err(), "followed replacement");
        Ok(())
    }
}
