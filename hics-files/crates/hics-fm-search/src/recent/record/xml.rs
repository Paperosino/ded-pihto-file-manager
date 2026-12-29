//! Bounded XBEL transformation preserving foreign metadata.
use super::*;

/// # Errors: returns an error when the operation fails.
pub(super) fn update(bytes: &[u8], uri: &Uri, now: &str) -> Result<Option<Vec<u8>>> {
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
                if depth > 64 || depth == 1 && (seen || tag.name().as_ref() != "xbel") {
                    return Err("invalid XBEL".into());
                }
                seen = true;
                if depth == 2 && tag.name().as_ref() == "bookmark" {
                    let href = tag.try_get_attribute("href")?.ok_or("missing href")?;
                    target = href.normalized_value(quick_xml::XmlVersion::Implicit1_0)?.as_ref()
                        == uri.as_str();
                    if target {
                        if found {
                            return Err("duplicate bookmark".into());
                        }
                        found = true;
                        let old = tag.clone();
                        tag.clear_attributes();
                        for attr in old.attributes() {
                            let attr = attr?;
                            if !matches!(attr.key.as_ref(), "modified" | "visited") {
                                tag.push_attribute(attr)
                            }
                        }
                        tag.push_attribute(("modified", now));
                        tag.push_attribute(("visited", now));
                    }
                }
                if target && tag.local_name().as_ref() == "private" {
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
            Event::Text(ref t)
                if depth == 0 && !t.as_bytes().iter().all(u8::is_ascii_whitespace) =>
            {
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
