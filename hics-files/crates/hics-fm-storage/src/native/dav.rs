//! dav module for native.
use super::{Entry, MAX_ROWS, Result, Url, decode, strong_tag, valid_name};
#[derive(Default)]
pub(super) struct Quota {
    pub available: Option<u64>,
    pub used: Option<u64>,
}

use std::io::{self, BufReader, Cursor, Read};

// Only the blocking XML worker waits here. Dropping the async producer wakes it.
pub(super) struct Body {
    rx: tokio::sync::mpsc::Receiver<Vec<u8>>,
    block: Cursor<Vec<u8>>,
}
impl Body {
    pub(super) fn new(rx: tokio::sync::mpsc::Receiver<Vec<u8>>) -> Self {
        Self { rx, block: Cursor::default() }
    }
}
impl Read for Body {
    fn read(&mut self, dst: &mut [u8]) -> io::Result<usize> {
        if dst.is_empty() {
            return Ok(0);
        }
        loop {
            let n = self.block.read(dst)?;
            if n != 0 {
                return Ok(n);
            }
            let Some(block) = self.rx.blocking_recv() else { return Ok(0) };
            self.block = Cursor::new(block);
        }
    }
}

/// # Errors: returns an error when the operation fails.
pub(super) fn parse_stream(base: &Url, data: impl Read) -> Result<(Vec<Entry>, Quota)> {
    // Bound a single event too: an unterminated comment must not grow the buffer indefinitely.
    const EVENT_LIMIT: u64 = 256 * 1024;
    let mut buf = Vec::new();
    let data = BufReader::new(data).take(EVENT_LIMIT);
    let mut quota = Quota::default();
    let mut resource = Quota::default();
    let mut props = Quota::default();
    let mut ok = false;
    use quick_xml::{NsReader, events::Event, name::ResolveResult};
    let mut reader = NsReader::from_reader(data);
    reader.config_mut().expand_empty_elements = true;
    let mut entries = Vec::new();
    let mut path = Vec::new();
    let mut href = String::new();
    let mut scalar = String::new();
    let mut directory = false;
    let mut etag = None;
    let mut prop_etag = None;
    let mut prop_directory = false;
    let mut prop_file = false;
    let mut confirmed_file = false;
    let mut multi = false;
    let mut seen = std::collections::HashSet::new();
    loop {
        buf.clear();
        reader.get_mut().set_limit(EVENT_LIMIT);
        let (ns, evt) = reader
            .read_resolved_event_into(&mut buf)
            .map_err(|_| crate::StorageError::Connection)?;
        if matches!(ns, ResolveResult::Unknown(_)) {
            return Err(crate::StorageError::Connection);
        }
        let dav = matches!(ns,ResolveResult::Bound(namespace) if namespace.as_ref()==b"DAV:");
        match evt {
            Event::Start(e) => {
                if path.len() >= 64 {
                    return Err(crate::StorageError::Limit);
                }
                let tag = if dav {
                    match e.local_name().as_ref() {
                        b"multistatus" => "multi",
                        b"href" => "href",
                        b"getetag" => "etag",
                        b"quota-used-bytes" => "used",
                        b"quota-available-bytes" => "available",
                        b"status" => "status",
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
                if path.is_empty() && (multi || tag != "multi") {
                    return Err(crate::StorageError::Connection);
                }
                path.push(tag);
                match path.as_slice() {
                    ["multi"] => multi = true,
                    ["multi", "response"] => {
                        resource = Quota::default();
                        href.clear();
                        etag = None;
                        directory = false;
                        confirmed_file = false;
                    },
                    ["multi", "response", "propstat"] => {
                        props = Quota::default();
                        prop_etag = None;
                        prop_directory = false;
                        prop_file = false;
                        ok = false;
                    },
                    ["multi", "response", "propstat", "prop", "type"] => prop_file = true,
                    ["multi", "response", "propstat", "prop", "type", kind] => {
                        prop_file = false;
                        prop_directory |= *kind == "collection";
                    },
                    _ => {},
                }
            },
            Event::Text(_) | Event::GeneralRef(_) | Event::CData(_) => {
                // A reference is a separate event in quick-xml 0.41. Parse the
                // complete scalar at End, including split status codes and ETags.
                let target = match path.as_slice() {
                    ["multi", "response", "href"] => &mut href,
                    ["multi", "response", "propstat", "status"]
                    | ["multi", "response", "propstat", "prop", "etag" | "available" | "used"] => {
                        &mut scalar
                    },
                    _ => continue,
                };
                let value = match evt {
                    Event::Text(t) => {
                        t.decode().map_err(|_| crate::StorageError::Connection)?.into_owned()
                    },
                    Event::CData(t) => {
                        t.decode().map_err(|_| crate::StorageError::Connection)?.into_owned()
                    },
                    Event::GeneralRef(reference) => {
                        let name =
                            reference.decode().map_err(|_| crate::StorageError::Connection)?;
                        quick_xml::escape::unescape(&format!("&{name};"))
                            .map_err(|_| crate::StorageError::Connection)?
                            .into_owned()
                    },
                    _ => return Err(crate::StorageError::Connection),
                };
                if target.len().saturating_add(value.len()) > 16384 {
                    return Err(crate::StorageError::Limit);
                }
                target.push_str(&value);
            },
            Event::End(_) => {
                match path.as_slice() {
                    ["multi", "response", "propstat", "status"] => {
                        ok = scalar.split_whitespace().nth(1) == Some("200")
                    },
                    ["multi", "response", "propstat", "prop", "etag"] => {
                        prop_etag = strong_tag(&scalar)
                    },
                    ["multi", "response", "propstat", "prop", "available"] => {
                        props.available = scalar.trim().parse().ok()
                    },
                    ["multi", "response", "propstat", "prop", "used"] => {
                        props.used = scalar.trim().parse().ok()
                    },
                    _ => {},
                }
                scalar.clear();
                if path == ["multi", "response", "propstat"] && ok {
                    directory |= prop_directory;
                    confirmed_file |= prop_file;
                    etag = prop_etag.take().or(etag);
                    resource.available = props.available.or(resource.available);
                    resource.used = props.used.or(resource.used);
                }
                if path == ["multi", "response"] {
                    if !href.trim().is_empty() && base.join(href.trim()).as_ref() == Ok(base) {
                        quota = std::mem::take(&mut resource);
                    } else if let Some(mut entry) = dav_child(base, href.trim(), directory) {
                        entry.etag = etag.take();
                        entry.confirmed_file = confirmed_file;
                        if seen.insert(entry.label.clone()) {
                            entries.push(entry);
                        }
                        if entries.len() > MAX_ROWS {
                            return Err(crate::StorageError::Limit);
                        }
                    }
                }
                path.pop().ok_or(crate::StorageError::Connection)?;
            },
            Event::DocType(_) => return Err(crate::StorageError::Connection),
            Event::Eof => break,
            _ => {},
        }
        if reader.get_mut().limit() == 0 {
            return Err(crate::StorageError::Limit);
        }
    }
    if !multi || !path.is_empty() {
        return Err(crate::StorageError::Connection);
    }
    Ok((entries, quota))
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
    Some(Entry {
        label,
        url,
        directory,
        etag: None,
        listed_size: None,
        sftp_mtime: None,
        confirmed_file: false,
    })
}

#[cfg(test)]
mod tests {
    use super::super::endpoint;
    use super::*;
    fn parse_dav(base: &Url, data: &[u8]) -> Result<(Vec<Entry>, Quota)> {
        parse_stream(base, data)
    }
    #[test]
    fn captured_multistatus_from_three_servers() -> Result<()> {
        let cloud = endpoint("davs://example.invalid/remote.php/dav/files/fixture/docs/")?;
        let apache = endpoint("davs://example.invalid/docs/")?;
        for (base, body, expected_etag) in [
            (&apache, include_str!("../../fixtures/dav/apache.xml"), None),
            (
                &cloud,
                include_str!("../../fixtures/dav/owncloud.xml"),
                Some("a8ab0e94bdb6657684b0b91d23e3c237"),
            ),
            (
                &cloud,
                include_str!("../../fixtures/dav/nextcloud.xml"),
                Some("d66e25978c3573a064f7b8b5bb670393"),
            ),
        ] {
            let (rows, quota) = parse_dav(base, body.as_bytes())?;
            assert_eq!(rows.len(), 2);
            let folder = rows.iter().find(|e| e.directory).ok_or(crate::StorageError::Invalid)?;
            assert_eq!(folder.label, "Notes");
            assert_eq!(folder.url, base.join("Notes/").map_err(|_| crate::StorageError::Invalid)?);
            let file = rows.iter().find(|e| !e.directory).ok_or(crate::StorageError::Invalid)?;
            assert_eq!(file.label, "ёж & one.txt");
            assert_eq!(file.etag, expected_etag.map(|v| format!("\"{v}\"")));
            assert_eq!(quota.available, None);
            assert_eq!(quota.used, expected_etag.map(|_| 5));
        }
        Ok(())
    }

    #[test]
    fn malformed_namespace_fails_instead_of_hiding_entries() -> Result<()> {
        let base = endpoint("davs://example.invalid/docs/")?;
        for xml in [
            r#"<multistatus xmlns="DAV:"><x:response/></multistatus>"#,
            r#"<multistatus xmlns="DAV:"/><multistatus xmlns="DAV:"/>"#,
        ] {
            assert!(parse_dav(&base, xml.as_bytes()).is_err(), "invalid DAV multistatus accepted");
        }
        Ok(())
    }

    #[test]
    fn fragmented_and_truncated_streams() -> Result<()> {
        let base = endpoint("davs://example.invalid/docs/")?;
        let xml=r#"<multistatus xmlns="DAV:"><response><href>/docs/ёж&amp;x</href></response></multistatus>"#.as_bytes();
        let (tx, rx) = tokio::sync::mpsc::channel(xml.len());
        for byte in xml {
            tx.try_send(vec![*byte]).map_err(|_| crate::StorageError::Invalid)?;
        }
        drop(tx);
        let (rows, _) = parse_stream(&base, Body::new(rx))?;
        assert_eq!(rows[0].label, "ёж&x");
        assert!(
            parse_dav(&base, &xml[..xml.len() - 3]).is_err(),
            "DAV parser accepted truncated closing tag"
        );
        assert!(
            parse_stream(&base, b"<!--".as_slice().chain(io::repeat(b'x').take(1024 * 1024)))
                .is_err(),
            "streaming DAV parser accepted oversized comment"
        );
        Ok(())
    }
    #[test]
    fn large_stream() -> Result<()> {
        let base = endpoint("davs://example.invalid/docs/")?;
        let count = if std::env::var_os("HICS_DAV_STRESS").is_some() { 6400 } else { 4 };
        let (tx, rx) = tokio::sync::mpsc::channel(4);
        let producer = std::thread::spawn(move || -> Result<()> {
            let send =
                |block: Vec<u8>| tx.blocking_send(block).map_err(|_| crate::StorageError::Invalid);
            send(b"<multistatus xmlns='DAV:' xmlns:oc='urn:extension'>".to_vec())?;
            for i in 0..count {
                let mut block =
                    format!("<response><href>/docs/item-{i}</href><propstat><prop><oc:extra>")
                        .into_bytes();
                let end =
                    b"</oc:extra></prop><status>HTTP/1.1 200 OK</status></propstat></response>";
                block.resize(32768 - end.len(), b'x');
                block.extend_from_slice(end);
                send(block)?;
            }
            send(b"</multistatus>".to_vec())
        });
        let parsed = parse_stream(&base, Body::new(rx));
        producer.join().map_err(|_| crate::StorageError::Invalid)??;
        let (rows, _) = parsed?;
        assert_eq!(rows.len(), count);
        assert_eq!(rows[count - 1].label, format!("item-{}", count - 1));
        Ok(())
    }
    #[test]
    fn split_references_preserve_href_etag_status_and_quota() -> Result<()> {
        let base = endpoint("davs://example.invalid/docs/")?;
        let data = br#"<multistatus xmlns="DAV:">
            <response><href>/docs/</href><propstat><prop>
            <quota-used-bytes>1&#50;3</quota-used-bytes></prop>
            <status>HTTP/1.1 2&#48;0 OK</status></propstat></response>
            <response><href>/docs/a&amp;b</href><propstat><prop>
            <getetag>&quot;v&#49;&quot;</getetag></prop>
            <status>HTTP/1.1 200 OK</status></propstat></response>
            </multistatus>"#;
        let (rows, quota) = parse_dav(&base, data)?;
        assert_eq!(quota.used, Some(123));
        assert_eq!(rows.len(), 1);
        let row = rows.first().ok_or(crate::StorageError::Connection)?;
        assert_eq!(row.label, "a&b");
        assert_eq!(row.etag.as_deref(), Some(r#""v1""#));
        Ok(())
    }

    #[test]
    fn quota_is_scoped_to_successful_properties_of_the_open_folder() -> Result<()> {
        let base = endpoint("davs://example.invalid/docs/")?;
        let (_,quota)=parse_dav(&base,br#"<multistatus xmlns="DAV:">
        <response><href>/docs/</href>
        <propstat><prop><quota-available-bytes>0</quota-available-bytes><quota-used-bytes>-1</quota-used-bytes></prop><status>HTTP/1.1 200 OK</status></propstat>
        <propstat><prop><quota-used-bytes>12</quota-used-bytes></prop><status>HTTP/1.1 404 Not Found</status></propstat></response>
        <response><href>/docs/child</href><propstat><prop><quota-available-bytes>200</quota-available-bytes></prop><status>HTTP/1.1 200 OK</status></propstat></response>
        </multistatus>"#)?;
        assert_eq!(quota.available, Some(0));
        assert_eq!(quota.used, None);
        Ok(())
    }

    #[test]
    fn mixed_property_status_and_vendor_namespaces() -> Result<()> {
        let base = endpoint("davs://example.invalid/docs/")?;
        for vendor in [
            "http://owncloud.org/ns",  // audit: URI parser fixture, never dereferenced
            "http://nextcloud.org/ns", // audit: URI parser fixture, never dereferenced
            "urn:other",
        ] {
            let xml = format!(
                r#"<multistatus xmlns="DAV:" xmlns:v="{vendor}">
            <response><href>/docs/f</href>
            <propstat><prop><getetag>"v1"</getetag><v:collection/></prop><status>HTTP/1.1 200 OK</status></propstat>
            <propstat><prop><getetag>"bad"</getetag><resourcetype><collection/></resourcetype></prop><status>HTTP/1.1 404 Not Found</status></propstat>
            </response></multistatus>"#
            );
            let (rows, _) = parse_dav(&base, xml.as_bytes())?;
            assert_eq!(rows[0].etag.as_deref(), Some("\"v1\""));
            assert!(!rows[0].directory, "plain DAV object mistaken for collection");
            assert_eq!(rows[0].change_tag(), None);
        }
        Ok(())
    }
    #[test]
    fn dav_namespaces_and_bounded_navigation() -> Result<()> {
        let base = endpoint("davs://example.invalid/docs")?;
        assert_eq!(base.scheme(), "https");
        assert_eq!(base.path(), "/docs/");
        let (rows,_)=parse_dav(&base,br#"<d:multistatus xmlns:d="DAV:" xmlns:x="urn:other">
        <d:response><d:href>/docs/</d:href></d:response>
        <d:response><d:href>/docs/notes%20one</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>
        <d:response><d:href>/docs/A&amp;B</d:href><x:collection/></d:response>
        <d:response><d:href>//elsewhere.invalid/docs/other</d:href></d:response>
        <d:response><d:href>/docs/another/child</d:href></d:response>
        </d:multistatus>"#)?;
        assert_eq!(rows.len(), 2);
        assert!(rows[0].directory, "DAV collection lost directory marker");
        assert_eq!(rows[0].label, "notes one");
        assert_eq!(rows[1].label, "A&B");
        assert!(!rows[1].directory, "second DAV file treated as collection");
        for href in [
            "../other",
            "/docs/a%2fb",
            "/docs/%00",
            "//example.invalid:98/docs/other",
            "/docs/f?x=1",
        ] {
            assert!(dav_child(&base, href, false).is_none(), "unsafe DAV child accepted: {href:?}");
        }
        assert!(parse_dav(&base, b"<wrong/>").is_err(), "wrong DAV root accepted");
        assert!(endpoint("dav://example.invalid/").is_err(), "unsupported dav endpoint accepted");
        assert!(
            endpoint("sftp://user@example.invalid/").is_err(),
            "SFTP endpoint passed DAV validation"
        );
        Ok(())
    }
}
