//! Merge a local activation into the shared desktop history without serializing other clients' fields.
use super::*;
use std::os::unix::fs::{DirBuilderExt, MetadataExt};

fn update(bytes: &[u8], uri: &Uri, now: &str) -> Result<Option<Vec<u8>>> {
    let mut reader = Reader::from_reader(bytes);
    reader.config_mut().expand_empty_elements = true;
    let mut writer = quick_xml::Writer::new(Vec::new());
    let mut depth = 0usize;
    let mut seen = false;
    let mut target = false;
    let mut found = false;
    loop {
        let event = reader.read_event()?;
        match event {
            Event::Start(mut tag) => {
                depth += 1;
                if depth > 64 || depth == 1 && (seen || tag.name().as_ref() != b"xbel") {
                    return Err("invalid XBEL".into());
                }
                seen = true;
                if depth == 2 && tag.name().as_ref() == b"bookmark" {
                    let href = tag.try_get_attribute("href")?.ok_or("missing href")?;
                    target = href.unescape_value()?.as_ref() == uri.as_str();
                    if target {
                        if found {
                            return Err("duplicate bookmark".into());
                        }
                        found = true;
                        let old = tag.clone();
                        tag.clear_attributes();
                        for attr in old.attributes() {
                            let attr = attr?;
                            if !matches!(attr.key.as_ref(), b"modified" | b"visited") {
                                tag.push_attribute(attr)
                            }
                        }
                        tag.push_attribute(("modified", now));
                        tag.push_attribute(("visited", now));
                    }
                }
                if target && tag.local_name().as_ref() == b"private" {
                    return Ok(None);
                }
                writer.write_event(Event::Start(tag))?;
            },
            Event::End(tag) => {
                if depth == 2 {
                    target = false
                }
                if depth == 1 && !found {
                    let href = quick_xml::escape::escape(uri.as_str());
                    let added = format!(
                        r#"<bookmark href="{href}" added="{now}" modified="{now}" visited="{now}"><info><metadata owner="http://freedesktop.org" xmlns:mime="http://www.freedesktop.org/standards/shared-mime-info" xmlns:bookmark="http://www.freedesktop.org/standards/desktop-bookmarks"><mime:mime-type type="application/octet-stream"/><bookmark:applications><bookmark:application name="HICS Files" exec="&apos;gio open %u&apos;" modified="{now}" count="1"/></bookmark:applications></metadata></info></bookmark>"#
                    );
                    writer.get_mut().extend_from_slice(added.as_bytes());
                }
                depth = depth.checked_sub(1).ok_or("invalid XML nesting")?;
                writer.write_event(Event::End(tag))?;
            },
            Event::Eof => break,
            Event::DocType(_) => return Err("unsupported XBEL declaration".into()),
            Event::Text(ref t) if depth == 0 && !t.iter().all(u8::is_ascii_whitespace) => {
                return Err("trailing XML data".into());
            },
            other => writer.write_event(other)?,
        }
        if writer.get_ref().len() > usize::try_from(BYTES)? {
            return Err("history budget exceeded".into());
        }
    }
    if depth != 0 || !seen {
        return Err("incomplete XBEL".into());
    }
    Ok(Some(writer.into_inner()))
}

fn merge(dir: &Path, uri: &Uri) -> Result<()> {
    use rustix::fs::{FlockOperation, flock};
    static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = SERIAL.lock().map_err(|_| "history lock")?;
    fs::DirBuilder::new().mode(0o700).recursive(true).create(dir)?;
    let path = dir.join("recently-used.xbel");
    let mut bytes = Vec::new();
    let stamp = |m: &fs::Metadata| (m.dev(), m.ino(), m.size(), m.ctime(), m.ctime_nsec());
    let mut held = None;
    let original = match fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(&path)
    {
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
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(&data)?;
    tmp.as_file().sync_all()?;
    if let Some(old) = original {
        if stamp(&path.symlink_metadata()?) != old {
            return Err("history changed".into());
        }
        tmp.persist(&path).map_err(|e| e.error)?;
    } else {
        tmp.persist_noclobber(&path).map_err(|e| e.error)?;
    }
    drop(held);
    Ok(())
}

/// Best-effort desktop history entry for a successfully dispatched local file, on a worker.
pub fn record_recent(uri: &Uri) -> Result<()> {
    use gio::prelude::*;
    if uri.is_archive() || !uri.as_str().starts_with("file:///") {
        return Ok(());
    }
    if let Some(schema) = gio::SettingsSchemaSource::default()
        .and_then(|s| s.lookup("org.gnome.desktop.privacy", true))
    {
        let key = "remember-recent-files";
        if schema.has_key(key) && !gio::Settings::new("org.gnome.desktop.privacy").boolean(key) {
            return Ok(());
        }
    }
    merge(&super::data_root()?, uri)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip() -> Result<()> {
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
