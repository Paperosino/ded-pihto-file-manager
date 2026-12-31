//! Bounded, read-only import. Never resolve a bookmark or contact its server here.
use super::{MAX_BYTES, canonical_uri, invalid, label};
use quick_xml::{Reader, events::Event};
use std::{io, path::Path};

#[derive(Default)]
pub(super) struct Import {
    pub rows: Vec<(String, String)>,
    pub skipped: usize,
    pub review: Vec<serde_json::Value>,
    pub sources: Vec<&'static str>,
}

impl Import {
    fn record(&mut self, source: &str, uri: &str, title: &str) -> io::Result<()> {
        let start = self.rows.len();
        self.push(uri, title)?;
        // Rejected records may contain credentials. Identify only their ordinal.
        self.review.push(match self.rows.get(start) {
            Some((uri, label)) => serde_json::json!({"source":source,"uri":uri,"label":label}),
            None => serde_json::json!({"source":source,"kind":"skip"}),
        });
        Ok(())
    }

    fn push(&mut self, uri: &str, title: &str) -> io::Result<()> {
        if self.rows.len() + self.skipped >= 4096 {
            return Err(invalid("too many imported bookmarks"));
        }
        let local = uri.starts_with("file://") || uri.starts_with('/');
        // Do not copy credentials, private queries or virtual KDE entries.
        if !local && (uri.contains(['@', '?', '#']) || !uri.contains("://")) {
            self.skipped += 1;
            return Ok(());
        }
        let Ok(uri) = canonical_uri(uri) else {
            self.skipped += 1;
            return Ok(());
        };
        let fallback = uri.trim_end_matches('/').rsplit('/').next().unwrap_or_default();
        let decoded = hics_fm_core::Uri::parse(&uri).ok().and_then(|path| {
            let raw = path.local_bytes().rsplit(|b| *b == b'/').next()?;
            hics_fm_core::EntryName::new(raw.to_vec()).ok()
        });
        let name = decoded.as_ref().map(hics_fm_core::EntryName::display_one_line);
        let fallback = if uri == "file:///" { "/" } else { name.as_deref().unwrap_or(fallback) };
        let Ok(text) = label(title).or_else(|_| label(fallback)) else {
            self.skipped += 1;
            return Ok(());
        };
        let text = text.to_owned();
        self.rows.push((uri, text));
        Ok(())
    }

    fn gtk_until(&mut self, data: &[u8], check: &dyn Fn() -> io::Result<()>) -> io::Result<()> {
        for line in std::str::from_utf8(data).map_err(|_| invalid("invalid GTK encoding"))?.lines()
        {
            check()?;
            if line.trim().is_empty() || line.starts_with('#') {
                continue;
            }
            let (href, title) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
            self.record("GTK", href, title)?;
        }
        Ok(())
    }

    #[cfg(test)]
    fn xbel(&mut self, data: &[u8]) -> io::Result<()> {
        self.xbel_until(data, &|| Ok(()))
    }

    fn xbel_until(&mut self, data: &[u8], check: &dyn Fn() -> io::Result<()>) -> io::Result<()> {
        let mut reader = Reader::from_reader(data);
        reader.config_mut().expand_empty_elements = true;
        let mut depth = 0usize;
        let mut root = false;
        let mut pending = None;
        let mut title = String::new();
        let mut in_title = false;
        let malformed = || invalid("invalid places XBEL");
        loop {
            check()?;
            match reader.read_event().map_err(|_| malformed())? {
                Event::Start(node) => {
                    depth += 1;
                    if depth > 64 {
                        return Err(malformed());
                    }
                    match (depth, node.name().as_ref()) {
                        (1, "xbel") if !root => root = true,
                        (1, _) => return Err(malformed()),
                        (2, "bookmark") => {
                            let href = node
                                .try_get_attribute("href")
                                .map_err(|_| malformed())?
                                .ok_or_else(malformed)?;
                            pending = Some(
                                href.normalized_value(quick_xml::XmlVersion::Implicit1_0)
                                    .map_err(|_| malformed())?
                                    .into_owned(),
                            );
                            title.clear();
                        },
                        (3, "title") if pending.is_some() => in_title = true,
                        _ => {},
                    }
                },
                Event::End(_) => {
                    if depth == 3 {
                        in_title = false;
                    }
                    if depth == 2
                        && let Some(uri) = pending.take()
                    {
                        self.record("KDE", &uri, &title)?;
                    }
                    depth = depth.checked_sub(1).ok_or_else(malformed)?;
                },
                Event::Text(text) if in_title => title.push_str(&text),
                Event::GeneralRef(reference) if in_title => {
                    let name = &*reference;
                    title.push_str(
                        &quick_xml::escape::unescape(&format!("&{name};"))
                            .map_err(|_| malformed())?,
                    )
                },
                Event::GeneralRef(_) if depth == 0 => {
                    return Err(malformed());
                },
                Event::CData(text) if in_title => title.push_str(&text),
                Event::Text(text)
                    if depth == 0 && !text.as_bytes().iter().all(u8::is_ascii_whitespace) =>
                {
                    return Err(malformed());
                },
                Event::DocType(text) if !root && &*text == "xbel" => {},
                Event::DocType(_) => return Err(malformed()),
                Event::Eof if root && depth == 0 => return Ok(()),
                Event::Eof => return Err(malformed()),
                _ => {},
            }
        }
    }
}

pub(super) fn read(config: &Path, check: &dyn Fn() -> io::Result<()>) -> io::Result<Import> {
    check()?;
    let mut import = Import::default();
    if let Some(data) =
        crate::view_store::read_bounded(&config.join("gtk-3.0/bookmarks"), MAX_BYTES)?
    {
        import.sources.push("GTK");
        import.gtk_until(&data, check)?;
    }
    check()?;
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .map(std::path::PathBuf::from)
                .filter(|p| p.is_absolute())
                .map(|p| p.join(".local/share"))
        })
        .ok_or_else(|| invalid("missing data directory"))?;
    if let Some(data) = crate::view_store::read_bounded(&base.join("user-places.xbel"), MAX_BYTES)?
    {
        import.sources.push("KDE");
        import.xbel_until(&data, check)?;
    }
    Ok(import)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancelled_gtk_import_stops_between_records() -> io::Result<()> {
        let data = b"file:///one One\nfile:///two Two\n";
        let mut partial = Import::default();
        let calls = std::cell::Cell::new(0);
        let result = partial.gtk_until(data, &|| {
            calls.set(calls.get() + 1);
            if calls.get() == 2 {
                return Err(io::ErrorKind::Interrupted.into());
            }
            Ok(())
        });
        assert!(
            matches!(result, Err(e) if e.kind() == io::ErrorKind::Interrupted),
            "GTK import continued past the first bookmark"
        );
        assert_eq!(partial.rows.len(), 1, "GTK cancellation did not stop at the second line");
        let mut retry = Import::default();
        retry.gtk_until(data, &|| Ok(()))?;
        assert_eq!(retry.rows.len(), 2, "fresh GTK import lost a record");
        Ok(())
    }

    #[test]
    fn cancelled_xbel_import_stops_between_records() -> io::Result<()> {
        let data = br#"<xbel><bookmark href="file:///one"/><bookmark href="file:///two"/></xbel>"#;
        let mut partial = Import::default();
        let calls = std::cell::Cell::new(0);
        let result = partial.xbel_until(data, &|| {
            calls.set(calls.get() + 1);
            if calls.get() == 4 {
                return Err(io::ErrorKind::Interrupted.into());
            }
            Ok(())
        });
        assert!(
            matches!(result, Err(e) if e.kind() == io::ErrorKind::Interrupted),
            "XBEL import continued past the first bookmark"
        );
        assert_eq!(partial.rows.len(), 1);
        let mut fresh = Import::default();
        fresh.xbel(data)?;
        assert_eq!(fresh.rows.len(), 2);
        Ok(())
    }

    #[test]
    fn plain_doctype_empty_bookmark_and_encoded_leaf() -> io::Result<()> {
        let mut import = Import::default();
        import.xbel(br#"<!DOCTYPE xbel><xbel><bookmark href="file:///Work%20files/"/></xbel>"#)?;
        assert_eq!(import.rows, [("file:///Work%20files".into(), "Work files".into())]);
        Ok(())
    }

    #[test]
    fn malformed_sources_do_not_become_partial_imports() {
        for data in [
            "<xbel><bookmark href='file:///ok'/><bookmark>",
            "<!DOCTYPE xbel SYSTEM 'file:///private'><xbel/>",
            "<xbel/><xbel/>",
            "<xbel><bookmark/></xbel>",
            "<xbel><bookmark href='file:///ok'><title>&unknown;</title></bookmark></xbel>",
        ] {
            assert!(
                Import::default().xbel(data.as_bytes()).is_err(),
                "accepted malformed XBEL {data}"
            );
        }
    }
}
