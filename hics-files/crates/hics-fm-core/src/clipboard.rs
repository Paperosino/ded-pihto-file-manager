//! Bounded file-clipboard codecs. No clipboard ownership, I/O, or filesystem authorization.
use crate::Uri;
use std::collections::HashSet;
/// Combined encoded payload ceiling; transport readers must also bound input before allocation.
pub const FILE_CLIPBOARD_BYTES: usize = 4 * 1024 * 1024;
/// Maximum eager-offer entries before deduplication; larger transfers need delayed rendering.
pub const FILE_CLIPBOARD_ITEMS: usize = 10_000;
/// Transfer intent. Cut is not permission to delete a source.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum ClipboardEffect {
    /// Copy without removing the source.
    Copy,
    /// Move intent; source removal requires a separate verified operation.
    Cut,
}
/// Canonical local file selection in first-occurrence order.
///
/// Round-trip a cut offer in memory. A URI-list copy drop has its own effect.
///
/// ```
/// use hics_fm_core::{ClipboardEffect, EncodedFileClipboard, FileClipboard, FileClipboardError,
///     FileClipboardOffer, FILE_CLIPBOARD_BYTES, FILE_CLIPBOARD_ITEMS, Uri,
///     is_document_portal_uri, parse_copy_drop, parse_file_clipboard};
/// let src = Uri::parse("file:///src/a").unwrap();
/// assert!(!is_document_portal_uri(&src));
/// let files = FileClipboard::from_uris(vec![src], ClipboardEffect::Cut).unwrap();
/// let data: EncodedFileClipboard = files.encode().unwrap();
/// assert!(data.uri_list.len() <= FILE_CLIPBOARD_BYTES);
/// assert!(files.uris.len() <= FILE_CLIPBOARD_ITEMS);
/// let offer = FileClipboardOffer {
///     uri_list: Some(&data.uri_list), gnome: Some(&data.gnome),
///     kde_cut: Some(&data.kde_cut), text: Some(data.text.as_bytes()),
/// };
/// let decoded = parse_file_clipboard(offer).unwrap();
/// assert_eq!(decoded.uris, files.uris);
/// assert_eq!(decoded.effect, ClipboardEffect::Cut);
/// let dst = Uri::parse("file:///dst").unwrap();
/// assert_eq!(parse_copy_drop(&data.uri_list, &dst).unwrap().effect, ClipboardEffect::Copy);
/// assert!(matches!(FileClipboard::from_uris(vec![], ClipboardEffect::Copy),
///     Err(FileClipboardError::Empty)));
/// ```
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FileClipboard {
    /// Exact canonical local URIs.
    pub uris: Vec<Uri>,
    /// Copy/cut intent shared by all offered metadata.
    pub effect: ClipboardEffect,
}
/// Borrowed MIME values captured from one transport generation.
#[derive(Default)]
pub struct FileClipboardOffer<'a> {
    /// Primary text/uri-list, preferred over other path representations.
    pub uri_list: Option<&'a [u8]>,
    /// GNOME copy/cut header plus LF-separated URIs.
    pub gnome: Option<&'a [u8]>,
    /// KDE cut marker, ASCII zero or one.
    pub kde_cut: Option<&'a [u8]>,
    /// Plain text absolute local paths, used only without structured file MIME.
    pub text: Option<&'a [u8]>,
}
/// Owned formats for native clipboard publication in the specified order.
pub struct EncodedFileClipboard {
    /// ASCII canonical URIs, CRLF-separated, with a final CRLF.
    pub uri_list: Vec<u8>,
    /// GNOME header and LF-separated URIs, without trailing empty line.
    pub gnome: Vec<u8>,
    /// KDE intent marker.
    pub kde_cut: Vec<u8>,
    /// Paths for text recipients; ambiguous/non-Unicode paths use encoded file URIs.
    pub text: String,
}
/// Invalid clipboard input; errors never contain clipboard content.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum FileClipboardError {
    /// No usable paths were supplied.
    #[error("clipboard.empty")]
    Empty,
    /// The configured byte/item budget was exceeded.
    #[error("clipboard.limit")]
    Limit,
    /// Invalid line structure, encoding, or intent marker.
    #[error("clipboard.invalid")]
    Invalid,
    /// A URI is unsupported or contains unsafe lexical components.
    #[error("clipboard.invalid_uri")]
    Path,
    /// Offered file lists or copy/cut markers disagree.
    #[error("clipboard.conflict")]
    Conflict,
}
impl FileClipboard {
    /// # Errors: returns an error when the operation fails.
    /// Validate/canonicalize an owned selection without reading any path.
    pub fn from_uris(uris: Vec<Uri>, effect: ClipboardEffect) -> Result<Self, FileClipboardError> {
        if uris.len() > FILE_CLIPBOARD_ITEMS {
            return Err(FileClipboardError::Limit);
        }
        let mut seen = HashSet::new();
        let mut result = Vec::new();
        let mut size = 0_usize;
        for uri in uris {
            validate(&uri)?;
            size = size.checked_add(uri.as_str().len() + 2).ok_or(FileClipboardError::Limit)?;
            if size > FILE_CLIPBOARD_BYTES {
                return Err(FileClipboardError::Limit);
            }
            if seen.insert(uri.clone()) {
                result.push(uri);
            }
        }
        if result.is_empty() {
            return Err(FileClipboardError::Empty);
        }
        Ok(Self { uris: result, effect })
    }
    /// # Errors: returns an error when the operation fails.
    /// Build interoperable formats; all allocations are bounded before publication.
    pub fn encode(&self) -> Result<EncodedFileClipboard, FileClipboardError> {
        if self.uris.len() > FILE_CLIPBOARD_ITEMS {
            return Err(FileClipboardError::Limit);
        }
        let checked = Self::from_uris(self.uris.clone(), self.effect)?;
        let mut uri_list = Vec::new();
        let mut gnome = match self.effect {
            ClipboardEffect::Copy => b"copy".to_vec(),
            ClipboardEffect::Cut => b"cut".to_vec(),
        };
        let mut text = String::new();
        let mut budget = gnome.len() + 1;
        for uri in &checked.uris {
            let display = std::str::from_utf8(uri.local_bytes())
                .ok()
                .filter(|text| !text.chars().any(char::is_control))
                .unwrap_or(uri.as_str());
            let needed = uri
                .as_str()
                .len()
                .checked_mul(2)
                .and_then(|n| n.checked_add(display.len() + 4))
                .ok_or(FileClipboardError::Limit)?;
            budget = budget.checked_add(needed).ok_or(FileClipboardError::Limit)?;
            if budget > FILE_CLIPBOARD_BYTES {
                return Err(FileClipboardError::Limit);
            }
            uri_list.extend_from_slice(uri.as_str().as_bytes());
            uri_list.extend_from_slice(b"\r\n");
            gnome.push(b'\n');
            gnome.extend_from_slice(uri.as_str().as_bytes());
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(display);
        }
        Ok(EncodedFileClipboard {
            uri_list,
            gnome,
            kde_cut: if self.effect == ClipboardEffect::Cut {
                b"1".to_vec()
            } else {
                b"0".to_vec()
            },
            text,
        })
    }
}
/// # Errors: returns an error when the operation fails.
/// Parse a complete transport snapshot. A malformed preferred format is never downgraded
/// to plain text; disagreeing intents/lists fail before any file operation.
pub fn parse_file_clipboard(
    offer: FileClipboardOffer<'_>,
) -> Result<FileClipboard, FileClipboardError> {
    let mut total = 0_usize;
    for data in [offer.uri_list, offer.gnome, offer.kde_cut, offer.text].into_iter().flatten() {
        total = total.checked_add(data.len()).ok_or(FileClipboardError::Limit)?;
        if total > FILE_CLIPBOARD_BYTES {
            return Err(FileClipboardError::Limit);
        }
    }
    let gnome = offer
        .gnome
        .map(|data| {
            let text = std::str::from_utf8(data).map_err(|_| FileClipboardError::Invalid)?;
            let (command, rest) = text.split_once('\n').ok_or(FileClipboardError::Invalid)?;
            let effect = match command.strip_suffix('\r').unwrap_or(command) {
                "copy" => ClipboardEffect::Copy,
                "cut" => ClipboardEffect::Cut,
                _ => return Err(FileClipboardError::Invalid),
            };
            Ok((parse_lines(rest.as_bytes(), false)?, effect))
        })
        .transpose()?;
    let kde = offer
        .kde_cut
        .map(|data| {
            let data =
                data.strip_suffix(b"\r\n").or_else(|| data.strip_suffix(b"\n")).unwrap_or(data);
            match data {
                b"0" => Ok(ClipboardEffect::Copy),
                b"1" => Ok(ClipboardEffect::Cut),
                _ => Err(FileClipboardError::Invalid),
            }
        })
        .transpose()?;
    if gnome.as_ref().zip(kde).is_some_and(|((_, gnome), kde)| *gnome != kde) {
        return Err(FileClipboardError::Conflict);
    }
    let uris = if let Some(data) = offer.uri_list {
        parse_lines(data, true)?
    } else if let Some((uris, _)) = &gnome {
        uris.clone()
    } else {
        if kde.is_some() {
            return Err(FileClipboardError::Invalid);
        }
        let data = offer.text.ok_or(FileClipboardError::Empty)?;
        parse_text(data)?
    };
    if let Some((other, _)) = &gnome {
        if uris.iter().collect::<HashSet<_>>() != other.iter().collect::<HashSet<_>>() {
            return Err(FileClipboardError::Conflict);
        }
    }
    FileClipboard::from_uris(
        uris,
        gnome.map(|(_, effect)| effect).or(kde).unwrap_or(ClipboardEffect::Copy),
    )
}
/// Recognize a standard Documents mount. This never grants access by itself.
#[must_use]
pub fn is_document_portal_uri(uri: &Uri) -> bool {
    // A standard Documents mount is a capability boundary. A pathname
    // alone does not establish a grant, even when supplied as plain text.
    let mut parts =
        uri.local_bytes().split(|b| *b == b'/').filter(|part| !part.is_empty() && *part != b".");
    parts.next() == Some(b"run".as_slice())
        && parts.next() == Some(b"user".as_slice())
        && parts.next().is_some_and(|uid| uid.iter().all(u8::is_ascii_digit))
        && parts.next() == Some(b"doc".as_slice())
}
fn validate(uri: &Uri) -> Result<(), FileClipboardError> {
    if is_document_portal_uri(uri) {
        return Err(FileClipboardError::Path);
    }
    if uri.local_bytes().split(|byte| *byte == b'/').any(|part| part == b"..") {
        return Err(FileClipboardError::Path);
    }
    Ok(())
}
fn parse_uri(text: &str) -> Result<Uri, FileClipboardError> {
    if text.chars().any(char::is_control) {
        return Err(FileClipboardError::Invalid);
    }
    if !text.as_bytes().get(..7).is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"file://")) {
        return Err(FileClipboardError::Path);
    }
    let tail = text.get(7..).ok_or(FileClipboardError::Path)?;
    let normalized;
    let text = if tail.starts_with('/') {
        normalized = format!("file://{tail}");
        normalized.as_str()
    } else if let Some((authority, path)) = tail.split_once('/') {
        if !authority.eq_ignore_ascii_case("localhost") {
            return Err(FileClipboardError::Path);
        }
        normalized = format!("file:///{path}");
        normalized.as_str()
    } else {
        return Err(FileClipboardError::Path);
    };
    let uri = Uri::parse(text).map_err(|_| FileClipboardError::Path)?;
    validate(&uri)?;
    Ok(uri)
}
fn parse_lines(data: &[u8], comments: bool) -> Result<Vec<Uri>, FileClipboardError> {
    let text = std::str::from_utf8(data).map_err(|_| FileClipboardError::Invalid)?;
    let mut uris = Vec::new();
    for line in text.lines() {
        if comments && (line.is_empty() || line.starts_with('#')) {
            continue;
        }
        if line.is_empty() {
            return Err(FileClipboardError::Invalid);
        }
        if uris.len() >= FILE_CLIPBOARD_ITEMS {
            return Err(FileClipboardError::Limit);
        }
        uris.push(parse_uri(line)?);
    }
    if uris.is_empty() {
        return Err(FileClipboardError::Empty);
    }
    Ok(uris)
}
fn parse_text(data: &[u8]) -> Result<Vec<Uri>, FileClipboardError> {
    let text = std::str::from_utf8(data).map_err(|_| FileClipboardError::Invalid)?;
    let mut uris = Vec::new();
    for line in text.lines() {
        if line.is_empty() {
            continue;
        }
        if uris.len() >= FILE_CLIPBOARD_ITEMS {
            return Err(FileClipboardError::Limit);
        }
        let uri = if line
            .as_bytes()
            .get(..7)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"file://"))
        {
            parse_uri(line)?
        } else if line.starts_with('/') && !line.chars().any(char::is_control) {
            let uri =
                Uri::from_absolute_bytes(line.as_bytes()).map_err(|_| FileClipboardError::Path)?;
            validate(&uri)?;
            uri
        } else {
            return Err(FileClipboardError::Path);
        };
        uris.push(uri);
    }
    if uris.is_empty() {
        return Err(FileClipboardError::Empty);
    }
    Ok(uris)
}

/// # Errors: returns an error when the operation fails.
/// Validate an entire URI-list before accepting a copy drop. Component comparisons
/// intentionally do not resolve symlinks. The copy backend also guards real ancestry.
pub fn parse_copy_drop(data: &[u8], target: &Uri) -> Result<FileClipboard, FileClipboardError> {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt, path::Path};
    validate(target)?;
    let target = Path::new(OsStr::from_bytes(target.local_bytes()));
    let files =
        parse_file_clipboard(FileClipboardOffer { uri_list: Some(data), ..Default::default() })?;
    for uri in &files.uris {
        let path = Path::new(OsStr::from_bytes(uri.local_bytes()));
        if path.file_name().is_none() || target.starts_with(path) || path.parent() == Some(target) {
            return Err(FileClipboardError::Conflict);
        }
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;
    type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
    #[test]
    fn plain_paths_are_not_shell_quoted_or_percent_encoded() -> Result<()> {
        let paths = ["/я # %", "/a b", "/'quoted' \\path", "/literal%20space"];
        let uris = paths
            .iter()
            .map(|p| Uri::from_absolute_bytes(p.as_bytes()))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        for effect in [ClipboardEffect::Copy, ClipboardEffect::Cut] {
            let encoded = FileClipboard::from_uris(uris.clone(), effect)?.encode()?;
            assert_eq!(encoded.text, paths.join("\n"));
            let parsed = parse_file_clipboard(FileClipboardOffer {
                text: Some(encoded.text.as_bytes()),
                ..Default::default()
            })?;
            assert_eq!(parsed.uris, uris);
            assert_eq!(parsed.effect, ClipboardEffect::Copy);
        }
        Ok(())
    }

    #[test]
    fn desktop_offers_match_literal_uri_bytes() -> Result<()> {
        let uri = Uri::from_absolute_bytes("/я # %\n".as_bytes())?;
        let expected = "file:///%D1%8F%20%23%20%25%0A";
        for (effect, verb, flag) in
            [(ClipboardEffect::Copy, "copy", b"0"), (ClipboardEffect::Cut, "cut", b"1")]
        {
            let offer = FileClipboard::from_uris(vec![uri.clone()], effect)?.encode()?;
            assert_eq!(offer.uri_list, format!("{expected}\r\n").as_bytes());
            assert_eq!(offer.gnome, format!("{verb}\n{expected}").as_bytes());
            assert_eq!(offer.kde_cut, flag.as_slice());
        }
        Ok(())
    }

    #[test]
    fn raw_bytes_controls_and_all_formats_roundtrip_without_text_aliases() -> Result<()> {
        for byte in 1..=255 {
            if byte == b'/' {
                continue;
            }
            let uri = Uri::from_absolute_bytes(&[b'/', b'a', byte, b'z'])?;
            for effect in [ClipboardEffect::Copy, ClipboardEffect::Cut] {
                let source = FileClipboard::from_uris(vec![uri.clone()], effect)?;
                let encoded = source.encode()?;
                assert!(encoded.uri_list.ends_with(b"\r\n"), "URI list missing terminal CRLF");
                assert!(
                    !encoded.gnome.ends_with(b"\n"),
                    "GNOME clipboard payload contains an extra newline"
                );
                let parsed = parse_file_clipboard(FileClipboardOffer {
                    uri_list: Some(&encoded.uri_list),
                    gnome: Some(&encoded.gnome),
                    kde_cut: Some(&encoded.kde_cut),
                    text: Some(encoded.text.as_bytes()),
                })?;
                assert_eq!(parsed, source);
                assert_eq!(
                    parse_file_clipboard(FileClipboardOffer {
                        text: Some(encoded.text.as_bytes()),
                        ..Default::default()
                    })?
                    .uris,
                    vec![uri.clone()]
                );
            }
        }
        Ok(())
    }
    #[test]
    fn priorities_dedup_comments_localhost_and_effects_are_coherent() -> Result<()> {
        let payload = parse_file_clipboard(FileClipboardOffer {
            uri_list: Some(b"# comment\r\nFILE://LOCALHOST/a%20b\r\nfile:///b\nfile:///a%20b\n"),
            gnome: Some(b"cut\nfile:///b\nfile:///a%20b"),
            kde_cut: Some(b"1"),
            text: Some(b"/ignored"),
        })?;
        assert_eq!(
            parse_file_clipboard(FileClipboardOffer {
                uri_list: Some(b"file:///a"),
                ..Default::default()
            })?
            .effect,
            ClipboardEffect::Copy
        );
        assert_eq!(
            parse_file_clipboard(FileClipboardOffer {
                uri_list: Some(b"file:///a"),
                kde_cut: Some(b"1"),
                ..Default::default()
            })?
            .effect,
            ClipboardEffect::Cut
        );
        assert_eq!(
            parse_file_clipboard(FileClipboardOffer {
                text: Some(b"FILE://LOCALHOST/a"),
                ..Default::default()
            })?
            .uris[0]
                .as_str(),
            "file:///a"
        );
        assert_eq!(payload.effect, ClipboardEffect::Cut);
        assert_eq!(
            payload.uris.iter().map(Uri::as_str).collect::<Vec<_>>(),
            ["file:///a%20b", "file:///b"]
        );
        assert_eq!(
            parse_file_clipboard(FileClipboardOffer {
                gnome: Some(b"copy\nfile:///a\n"),
                ..Default::default()
            })?
            .effect,
            ClipboardEffect::Copy
        );
        Ok(())
    }
    #[test]
    fn hostile_paths_and_ambiguous_offers_are_refused_without_fallback() {
        for bad in [
            b"file:///a%00".as_slice(),
            b"file:///a/../b",
            b"file:///a/%2E%2e/b",
            b"file://evil/a",
            b"file:///a%2fb",
            b"javascript:alert(1)",
            b"file:relative",
            b"file:///a#fragment",
            b"file:///a\rb",
            b"file:///\xff",
        ] {
            assert!(
                parse_file_clipboard(FileClipboardOffer {
                    uri_list: Some(bad),
                    text: Some(b"/fallback"),
                    ..Default::default()
                })
                .is_err(),
                "invalid URI payload accepted despite authoritative format: {bad:?}"
            );
        }
        assert_eq!(
            parse_file_clipboard(FileClipboardOffer {
                uri_list: Some(b"file:///a"),
                gnome: Some(b"copy\nfile:///b"),
                ..Default::default()
            }),
            Err(FileClipboardError::Conflict)
        );
        assert_eq!(
            parse_file_clipboard(FileClipboardOffer {
                uri_list: Some(b"file:///a"),
                gnome: Some(b"copy\nfile:///a"),
                kde_cut: Some(b"1"),
                ..Default::default()
            }),
            Err(FileClipboardError::Conflict)
        );
        for marker in [b"2".as_slice(), b"0\0", b" copy", b"\xff"] {
            assert!(
                parse_file_clipboard(FileClipboardOffer {
                    uri_list: Some(b"file:///a"),
                    kde_cut: Some(marker),
                    ..Default::default()
                })
                .is_err(),
                "invalid KDE cut marker accepted: {marker:?}"
            );
        }
        assert!(
            parse_file_clipboard(FileClipboardOffer {
                kde_cut: Some(b"1"),
                text: Some(b"/a"),
                ..Default::default()
            })
            .is_err(),
            "KDE marker without URI list was accepted as file data"
        );
    }
    #[test]
    fn byte_item_limits_and_empty_payloads_do_not_produce_partial_selection() -> Result<()> {
        let bytes = vec![b'a'; FILE_CLIPBOARD_BYTES + 1];
        assert_eq!(
            parse_file_clipboard(FileClipboardOffer {
                uri_list: Some(&bytes),
                ..Default::default()
            }),
            Err(FileClipboardError::Limit)
        );
        let many = b"file:///a\n".repeat(FILE_CLIPBOARD_ITEMS + 1);
        assert_eq!(
            parse_file_clipboard(FileClipboardOffer {
                uri_list: Some(&many),
                ..Default::default()
            }),
            Err(FileClipboardError::Limit)
        );
        assert_eq!(
            parse_file_clipboard(FileClipboardOffer {
                uri_list: Some(b"# comment\n\n"),
                ..Default::default()
            }),
            Err(FileClipboardError::Empty)
        );
        let path = vec![b'x'; FILE_CLIPBOARD_BYTES / 2];
        let mut absolute = vec![b'/'];
        absolute.extend_from_slice(&path);
        let payload = FileClipboard::from_uris(
            vec![Uri::from_absolute_bytes(&absolute)?],
            ClipboardEffect::Copy,
        )?;
        assert!(
            matches!(payload.encode(), Err(FileClipboardError::Limit)),
            "oversized clipboard payload was not refused with Limit"
        );
        Ok(())
    }
    mod drop {
        use super::super::*;
        #[test]
        fn portal_paths_cannot_fall_back_to_file_transfers()
        -> Result<(), Box<dyn std::error::Error>> {
            let dst = Uri::from_absolute_bytes(b"/dest")?;
            for entry in
                ["file:///run/user/1000/doc/abc/x", "file://localhost/run//user/42/./%64oc/abc/x"]
            {
                assert!(
                    parse_copy_drop(entry.as_bytes(), &dst).is_err(),
                    "accepted portal path {entry}"
                );
            }
            let plain = FileClipboardOffer {
                text: Some(b"/run/user/1000/doc/key/a"),
                ..Default::default()
            };
            assert!(
                parse_file_clipboard(plain).is_err(),
                "plain text must not bypass portal policy"
            );
            assert!(
                parse_copy_drop(b"file:///run/user/1000/documents/a", &dst).is_ok(),
                "ordinary documents folder blocked"
            );
            Ok(())
        }
        #[test]
        fn copy_drop_validates_every_uri_before_admission() -> Result<(), Box<dyn std::error::Error>>
        {
            let dst = Uri::from_absolute_bytes(b"/dst/sub")?;
            for entry in [
                "unsupported:///a",
                "sftp://host/x",
                "file://remote/a",
                "file:///a%00b",
                "file:///%2E%2E/out",
                "file:///dst",
                "file:///dst/sub",
                "file:///dst/sub/a",
                "file:///dst//./sub",
                "file:///",
            ] {
                let input = format!("file:///ok\r\n{entry}\r\n");
                let result = parse_copy_drop(input.as_bytes(), &dst);
                assert!(
                    result.is_err(),
                    "expected full refusal of {input:?} into {dst}, got {result:?}"
                );
            }
            let data =
                b"# office\r\nfile://localhost/dst2\r\nfile:///raw%FF%0A\r\nfile:///dst2\r\n";
            let result = parse_copy_drop(data, &dst)?;
            assert_eq!(result.effect, ClipboardEffect::Copy, "copy-only offer {data:?}");
            assert_eq!(result.uris.len(), 2, "ordered deduplication for {data:?}");
            assert_eq!(result.uris[1].local_bytes(), b"/raw\xff\n", "raw bytes for {data:?}");
            Ok(())
        }
    }
}
