//! Local projection of XDG recently-used.xbel. Enumeration never opens a target.
mod record;
use super::*;
use quick_xml::{
    Reader,
    events::{BytesStart, Event},
};
pub use record::history_enabled;
pub use record::record_recent;
use std::{
    collections::BTreeMap,
    io::{Read, Write},
};

const BYTES: u64 = 16 * 1024 * 1024;
type Candidate = (Uri, Option<i64>);

fn bookmark(start: &BytesStart<'_>) -> Result<Option<Candidate>> {
    let mut href = None;
    let mut modified = None;
    for attr in start.attributes() {
        let attr = attr?;
        match attr.key.as_ref() {
            b"href" => {
                href = Some(attr.normalized_value(quick_xml::XmlVersion::Implicit1_0)?.into_owned())
            },
            b"modified" => {
                let time = gio::glib::DateTime::from_iso8601(
                    &attr.normalized_value(quick_xml::XmlVersion::Implicit1_0)?,
                    None,
                )?;
                modified = Some(time.to_unix() * 1_000_000 + i64::from(time.microsecond()));
            },
            _ => (),
        }
    }
    let address = href.ok_or("bookmark without address")?;
    if !address.starts_with("file://") {
        return Ok(None);
    }
    let uri = Uri::parse(&address)?;
    if uri.local_bytes().len() > 4096 || uri.local_bytes().split(|b| *b == b'/').any(|s| s == b"..")
    {
        return Err("invalid recent target".into());
    }
    Ok(Some((uri, modified)))
}

fn parse(data: &[u8], cancel: &impl Fn() -> bool) -> Result<String> {
    let mut reader = Reader::from_reader(data);
    reader.config_mut().expand_empty_elements = true;
    let mut depth = 0usize;
    let mut seen_root = false;
    let mut candidate = None;
    let mut records = BTreeMap::new();
    let mut partial = false;
    let mut limited = false;
    let mut omitted = 0usize;
    loop {
        if cancel() {
            return Err("cancelled".into());
        }
        match reader.read_event() {
            Ok(Event::Start(tag)) => {
                depth += 1;
                if depth > 64 || (depth == 1 && (seen_root || tag.name().as_ref() != b"xbel")) {
                    partial = true;
                    break;
                }
                if depth == 1 {
                    seen_root = true;
                }
                if depth == 2 && tag.name().as_ref() == b"bookmark" {
                    match bookmark(&tag) {
                        Ok(Some(entry)) => candidate = Some(entry),
                        Ok(None) => omitted += 1,
                        Err(_) => partial = true,
                    }
                } else if depth > 2 && tag.local_name().as_ref() == b"private" {
                    candidate = None;
                }
            },
            Ok(Event::End(tag)) => {
                if depth == 2 && tag.name().as_ref() == b"bookmark" {
                    if let Some((uri, time)) = candidate.take() {
                        let path = PathBuf::from(std::ffi::OsStr::from_bytes(uri.local_bytes()));
                        if path.file_name().is_some() {
                            let old = records.entry(path).or_insert(None);
                            *old = (*old).max(time);
                            if records.len() > MAX_ROWS {
                                limited = true;
                                break;
                            }
                        }
                    }
                }
                depth = depth.saturating_sub(1);
            },
            Ok(Event::Eof) => {
                partial |= depth != 0 || (!seen_root && !data.is_empty());
                break;
            },
            Ok(Event::DocType(_)) | Err(_) => {
                partial = true;
                break;
            },
            _ => (),
        }
    }
    if partial {
        // Last-resort stderr diagnostic. Do not recurse if the sink is closed.
        writeln!(
            std::io::stderr().lock(),
            "hics-fm: incomplete XBEL, retaining complete bookmarks"
        )
        .ok();
    }
    let mut ordered: Vec<_> = records.into_iter().collect();
    ordered.sort_by_key(|r| std::cmp::Reverse(r.1));
    let mut rows = Vec::new();
    for (path, modified) in ordered.into_iter().take(MAX_ROWS) {
        if cancel() {
            return Err("cancelled".into());
        }
        let parent = path.parent().ok_or("missing parent")?;
        let uri = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
        rows.push(
            json!({"uri":uri.as_str(),"name":display(&path)?,"folder":parent.to_string_lossy(),
            "modified":modified.map(|us|us.div_euclid(1000))}),
        );
    }
    Ok(json!({"rows":rows,"corrupt":partial,"limited":limited,"omitted":omitted}).to_string())
}

/// # Errors: returns an error when the operation fails.
/// Read only the XBEL document, on the calling worker. Do not follow replacement symlinks.
pub fn recent(cancel: impl Fn() -> bool) -> Result<String> {
    if cancel() {
        return Err("cancelled".into());
    }
    let data = data_root()?;
    let file = match record::directory(&data, false).and_then(|dir| record::source(&dir)) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return parse(&[], &cancel),
        Err(e) => return Err(e.into()),
    };
    if !file.metadata()?.is_file() {
        return Err("invalid XBEL source".into());
    }
    let mut buf = Vec::new();
    file.take(BYTES + 1).read_to_end(&mut buf)?;
    let n = buf.len().min(usize::try_from(BYTES)?);
    buf.truncate(n);
    parse(&buf, &cancel)
}

/// # Errors: returns an error when the operation fails.
/// Capture a fresh identity for reveal only, never for a mutation.
pub fn recent_target(address: &str) -> Result<String> {
    let uri = Uri::parse(address)?;
    let path = Path::new(std::ffi::OsStr::from_bytes(uri.local_bytes()));
    let meta = hics_fm_backend_local::linux::recent_metadata(&uri)?;
    Ok(hit(path, &meta)?.to_string())
}

fn data_root() -> Result<PathBuf> {
    env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .map(|p| p.join(".local/share"))
        })
        .ok_or_else(|| "missing data directory".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recent_reveal_checks_pinned_target_but_reports_symlink_identity() -> Result<()> {
        use std::os::unix::fs::symlink;
        let temp = tempfile::tempdir()?;
        let target = temp.path().join("target");
        let alias = temp.path().join("alias");
        fs::write(&target, b"sample")?;
        symlink("target", &alias)?;
        let uri = Uri::from_absolute_bytes(alias.as_os_str().as_bytes())?;
        let value: Json = serde_json::from_str(&recent_target(uri.as_str())?)?;
        assert_eq!(value["identity"]["inode"], alias.symlink_metadata()?.ino().to_string());
        fs::remove_file(target)?;
        assert!(recent_target(uri.as_str()).is_err(), "dangling recent entry reported readable");
        fs::remove_file(&alias)?;
        symlink("/proc/self/fd/0", alias)?;
        assert!(recent_target(uri.as_str()).is_err(), "magic link made a recent entry readable");
        Ok(())
    }

    #[test]
    fn truncated_xbel_keeps_complete_entries_in_time_order() -> Result<()> {
        let result: Json = serde_json::from_str(&parse(
            br#"<xbel>
            <bookmark href="file:///tmp/%FF" modified="2020-05-04T00:00:00Z"/>
            <bookmark href="file:///tmp/a&amp;b" modified="2020-05-03T23:00:00-03:00"/>
            <bookmark href="file:///tmp/hidden"><info><private/></info></bookmark>
            <bookmark href="sftp://example.invalid/remote"/>
            <bookmark href="file:///tmp/unfinished"><info>"#,
            &|| false,
        )?)?;
        assert_eq!(result["corrupt"], true);
        assert_eq!(result["rows"].as_array().ok_or("rows")?.len(), 2);
        assert_eq!(result["rows"][0]["name"], "a&b");
        assert_eq!(result["rows"][1]["uri"], "file:///tmp/%FF");
        assert_eq!(result["omitted"], 1);
        Ok(())
    }
    #[test]
    fn five_thousand_unobserved_targets() -> Result<()> {
        let mut xml = String::from("<xbel>");
        for i in 0..5000 {
            xml.push_str(&format!(r#"<bookmark href="file:///hics-unobserved-targets/{i}"/>"#));
        }
        xml.push_str("</xbel>");
        let report: Json = serde_json::from_str(&parse(xml.as_bytes(), &|| false)?)?;
        assert_eq!(report["rows"].as_array().ok_or("rows")?.len(), 5000);
        assert_eq!(report["corrupt"], false);
        assert!(
            parse(xml.as_bytes(), &|| true).is_err(),
            "cancelled recent-file parsing returned success for {} input bytes",
            xml.len()
        );
        Ok(())
    }
}
