use super::*;
pub(super) fn parse_dav(base: &Url, data: &[u8]) -> Result<Vec<Entry>> {
    use quick_xml::{NsReader, events::Event, name::ResolveResult};
    let mut reader = NsReader::from_reader(data);
    reader.config_mut().expand_empty_elements = true;
    let mut entries = Vec::new();
    let mut path = Vec::new();
    let mut href = String::new();
    let mut directory = false;
    let mut etag = None;
    let mut multi = false;
    let mut seen = std::collections::HashSet::new();
    loop {
        let (ns, evt) = reader.read_resolved_event().map_err(|_| "connection")?;
        let dav = matches!(ns,ResolveResult::Bound(namespace) if namespace.as_ref()==b"DAV:");
        match evt {
            Event::Start(e) => {
                if path.len() >= 64 {
                    return Err("limit");
                }
                let tag = if dav {
                    match e.local_name().as_ref() {
                        b"multistatus" => "multi",
                        b"href" => "href",
                        b"getetag" => "etag",
                        b"response" => "response",
                        b"collection" => "collection",
                        b"propstat" => "propstat",
                        b"prop" => "prop",
                        b"resourcetype" => "type",
                        _ => "other",
                    }
                } else {
                    "other"
                };
                path.push(tag);
                match path.as_slice() {
                    ["multi"] => multi = true,
                    ["multi", "response"] => {
                        href.clear();
                        etag = None;
                        directory = false;
                    },
                    ["multi", "response", "propstat", "prop", "type", "collection"] => {
                        directory = true
                    },
                    _ => {},
                }
            },
            Event::Text(t) if path == ["multi", "response", "href"] => {
                href.push_str(&t.unescape().map_err(|_| "connection")?);
            },
            Event::Text(t) if path == ["multi", "response", "propstat", "prop", "etag"] => {
                etag = strong_tag(&t.unescape().map_err(|_| "connection")?);
            },
            Event::End(_) => {
                if path == ["multi", "response"] {
                    if let Some(mut entry) = dav_child(base, href.trim(), directory) {
                        entry.etag = etag.take();
                        if seen.insert(entry.label.clone()) {
                            entries.push(entry);
                        }
                        if entries.len() > MAX_ROWS {
                            return Err("limit");
                        }
                    }
                }
                path.pop().ok_or("connection")?;
            },
            Event::DocType(_) => return Err("connection"),
            Event::Eof => break,
            _ => {},
        }
    }
    if !multi || !path.is_empty() {
        return Err("connection");
    }
    Ok(entries)
}

fn dav_child(base: &Url, href: &str, directory: bool) -> Option<Entry> {
    let mut url = base.join(href).ok()?;
    if url.origin() != base.origin()
        || url.password().is_some()
        || !url.username().is_empty()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return None;
    }
    let rest = url.path().strip_prefix(base.path())?;
    let label = decode(rest.strip_suffix('/').unwrap_or(rest)).ok()?;
    if !valid_name(&label) {
        return None;
    }
    if directory && !url.path().ends_with('/') {
        url.path_segments_mut().ok()?.push("");
    }
    Some(Entry { label, url, directory, etag: None })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dav_namespaces_and_bounded_navigation() -> Result<()> {
        let base = endpoint("davs://example.invalid/docs")?;
        assert_eq!(base.scheme(), "https");
        assert_eq!(base.path(), "/docs/");
        let rows=parse_dav(&base,br#"<d:multistatus xmlns:d="DAV:" xmlns:x="urn:other">
        <d:response><d:href>/docs/</d:href></d:response>
        <d:response><d:href>/docs/notes%20one</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop></d:propstat></d:response>
        <d:response><d:href>/docs/A&amp;B</d:href><x:collection/></d:response>
        <d:response><d:href>//elsewhere.invalid/docs/other</d:href></d:response>
        <d:response><d:href>/docs/another/child</d:href></d:response>
        </d:multistatus>"#)?;
        assert_eq!(rows.len(), 2);
        assert!(rows[0].directory);
        assert_eq!(rows[0].label, "notes one");
        assert_eq!(rows[1].label, "A&B");
        assert!(!rows[1].directory);
        for href in [
            "../other",
            "/docs/a%2fb",
            "/docs/%00",
            "//example.invalid:98/docs/other",
            "/docs/f?x=1",
        ] {
            assert!(dav_child(&base, href, false).is_none());
        }
        assert!(parse_dav(&base, b"<wrong/>").is_err());
        assert!(endpoint("dav://example.invalid/").is_err());
        assert!(endpoint("sftp://user@example.invalid/").is_err());
        Ok(())
    }
}
