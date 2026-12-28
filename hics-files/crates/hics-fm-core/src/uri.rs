//! uri module for src.
use std::{borrow::Cow, fmt, path::PathBuf, sync::Arc};

/// Invalid or unsupported URI input.
#[derive(Debug, thiserror::Error, Eq, PartialEq)]
#[non_exhaustive]
pub enum UriError {
    /// The requested operation requires a local file URI or an absolute local path.
    #[error("uri.absolute_required")]
    NotLocal,
    /// The argument must identify one child, never a path or a parent.
    #[error("uri.invalid_name")]
    InvalidName,
    /// Reject credentials before scheme dispatch, without echoing the input.
    #[error("uri.credentials")]
    CredentialsForbidden,
    /// Invalid escaping, NUL, query, fragment, non-local authority, or malformed archive address.
    #[error("uri.invalid_local")]
    Invalid,
}

/// Scheme of a typed [`Uri`].
///
/// Remote schemes are deliberately not represented here: accepting them would make local
/// callers treat a network address as a local path. They remain `NotLocal` until a backend
/// and its routing are explicitly introduced.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum UriScheme {
    /// Local absolute `file://` path.
    File,
    /// Read-only `archive://` container member.
    Archive,
    /// Read-only saved-query virtual directory.
    Search,
}

impl UriScheme {
    /// Canonical lower-case scheme spelling used by `BackendRegistry`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Archive => "archive",
            Self::Search => "search",
        }
    }
}

/// Typed canonical URI: either a local file path or a read-only archive member.
///
/// Local invariants are unchanged: a `file://` URI always carries one exact absolute path
/// (NUL-free, with no lexical root underflow) in `local_bytes()`.
///
/// Archive URIs are a distinct scheme. `local_bytes()` returns an empty slice for them
/// because an entry inside a container is not a local path; callers that accept either
/// scheme must check [`Uri::scheme`] or [`Uri::try_local_bytes`] before filesystem access.
/// The archive backend remains the authority for member decoding and chain depth: this
/// parser validates the separator/percent structure, refuses an archive without a selector,
/// and never converts an archive member into a local path.
///
/// Archive URI spelling is preserved byte-for-byte after validation (unlike `file://`, whose
/// percent escapes are canonicalized). `Address::entry_uri` emits the canonical spelling; an
/// equivalent non-canonical spelling is a distinct `Uri` value with the same archive address.
///
/// ```
/// use hics_fm_core::{Uri, UriScheme};
/// let local = Uri::from_absolute_bytes(b"/tmp/a b")?;
/// assert_eq!(local.as_str(), "file:///tmp/a%20b");
/// assert_eq!(Uri::parse(local.as_str())?.local_bytes(), b"/tmp/a b");
/// let archive = Uri::parse("archive:///tmp/a.zip!/dir/file")?;
/// assert_eq!(archive.scheme(), UriScheme::Archive);
/// assert!(archive.try_local_bytes().is_none());
/// assert_eq!(archive.path_bytes().as_ref(), b"/tmp/a.zip!/dir/file");
/// # Ok::<(), hics_fm_core::UriError>(())
/// ```
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct Uri(Arc<UriData>);

#[derive(Debug, Eq, Hash, PartialEq)]
struct UriData {
    encoded: Box<str>,
    target: Target,
}

#[derive(Debug, Eq, Hash, PartialEq)]
enum Target {
    File(Box<[u8]>),
    Archive(Box<[u8]>),
    Search(Box<[u8]>),
}

impl Uri {
    /// # Errors: returns an error when the operation fails.
    /// Construct a local file URI from an absolute Linux path without filesystem access.
    pub fn from_absolute_bytes(path: &[u8]) -> Result<Self, UriError> {
        if !path.starts_with(b"/") {
            return Err(UriError::NotLocal);
        }
        if path.contains(&0) {
            return Err(UriError::Invalid);
        }
        // Validate depth without rewriting a/.. (a could be a symlink).
        if path.windows(3).any(|w| w == b"/..") {
            let mut depth = 0usize;
            for part in path.split(|b| *b == b'/') {
                match part {
                    b"" | b"." => {},
                    b".." => depth = depth.checked_sub(1).ok_or(UriError::Invalid)?,
                    _ => depth += 1,
                }
            }
        }
        let mut encoded = String::from("file://");
        encode_bytes(path, &mut encoded, false);
        Ok(Self(Arc::new(UriData { encoded: encoded.into(), target: Target::File(path.into()) })))
    }

    /// # Errors: returns an error when the operation fails.
    /// Construct a typed URI from its canonical components.
    ///
    /// This is fallible (unlike the illustrative signature in the VFS specification) because
    /// the absolute/no-NUL/no-root-underflow file invariant cannot be preserved by a
    /// constructor that accepts unconstrained bytes. `authority` is empty for `file`/`archive`;
    /// `localhost` is accepted and discarded for `file`. For `archive`, `path_bytes` is the
    /// decoded URI path (for example `/tmp/a.zip!/dir/file`); nested archive prefixes are not
    /// reconstructible from flattened bytes and are rejected by the structural parser.
    ///
    /// Keep raw local names distinct from archive members.
    ///
    /// ```
    /// use hics_fm_core::{Uri, UriError, UriScheme, remote_navigation_address};
    /// let root = Uri::from_absolute_bytes(b"/").unwrap();
    /// let local = root.join(b"a+").unwrap();
    /// assert_eq!(local, Uri::canonicalize("file:///%61%2b").unwrap());
    /// assert_eq!(local.scheme().as_str(), "file");
    /// assert_eq!(local.local_bytes(), b"/a+");
    /// assert_eq!(local.path_bytes().as_ref(), b"/a+");
    /// assert!(local.is_local());
    /// let member = Uri::from_parts(UriScheme::Archive, "", b"/a.zip!/x").unwrap();
    /// assert_eq!(member.as_str(), "archive:///a.zip!/x");
    /// assert_eq!(Uri::parse(member.as_str()).unwrap(), member);
    /// assert!(member.is_archive() && member.is_virtual() && !member.is_search());
    /// assert_eq!(member.try_local_bytes(), None);
    /// assert_eq!(member.to_local_path(), Err(UriError::NotLocal));
    /// assert_eq!(remote_navigation_address("ftp://user@host/a").as_deref(), Some("ftp://host/a"));
    /// ```
    pub fn from_parts(
        scheme: UriScheme,
        authority: &str,
        path_bytes: &[u8],
    ) -> Result<Self, UriError> {
        if path_bytes.contains(&0) {
            return Err(UriError::Invalid);
        }
        match scheme {
            UriScheme::File => {
                if !(authority.is_empty() || authority.eq_ignore_ascii_case("localhost")) {
                    return Err(UriError::Invalid);
                }
                Self::from_absolute_bytes(path_bytes)
            },
            UriScheme::Archive => {
                if !authority.is_empty() {
                    return Err(UriError::Invalid);
                }
                let mut encoded = String::from("archive://");
                encode_bytes(path_bytes, &mut encoded, true);
                Self::parse_archive(&encoded)
            },
            UriScheme::Search => {
                if !authority.is_empty() || !path_bytes.starts_with(b"/") {
                    return Err(UriError::Invalid);
                }
                let mut encoded = String::from("search://");
                encode_bytes(path_bytes, &mut encoded, true);
                Self::parse_search(&encoded)
            },
        }
    }

    /// # Errors: returns an error when the operation fails.
    /// Append exactly one raw POSIX child name, without interpreting percent escapes.
    ///
    /// Archive addresses are traversed through their own typed path representation; joining a
    /// local child name to an archive URI is refused rather than silently producing a local path.
    pub fn join(&self, name: &[u8]) -> Result<Self, UriError> {
        crate::EntryName::validate(name).map_err(|_| UriError::InvalidName)?;
        let Target::File(local) = &self.0.target else {
            return Err(UriError::NotLocal);
        };
        // A validated component cannot traverse above the parent. Its encoded
        // prefix is already canonical, including literal percent signs and !.
        let separator = !local.ends_with(b"/");
        let extra = usize::from(separator) + name.len();
        let mut path = Vec::with_capacity(local.len() + extra);
        let mut encoded = String::with_capacity(self.as_str().len() + extra);
        path.extend_from_slice(local);
        encoded.push_str(self.as_str());
        if separator {
            path.push(b'/');
            encoded.push('/');
        }
        path.extend_from_slice(name);
        encode_bytes(name, &mut encoded, false);
        Ok(Self(Arc::new(UriData { encoded: encoded.into(), target: Target::File(path.into()) })))
    }

    /// # Errors: returns an error when the operation fails.
    /// Parse and normalize a local file or archive URI.
    pub fn canonicalize(input: &str) -> Result<Self, UriError> {
        Self::parse(input)
    }

    /// # Errors: returns an error when the operation fails.
    /// Parse a local `file://` or read-only `archive://` URI.
    ///
    /// Unsupported schemes remain `NotLocal`; credentials in an authority are refused before
    /// scheme dispatch for non-archive inputs. Archive input requires the literal `archive://`
    /// scheme and a member selector.
    pub fn parse(input: &str) -> Result<Self, UriError> {
        if input.starts_with("archive://") {
            return Self::parse_archive(input);
        }
        if input.starts_with("search://") {
            return Self::parse_search(input);
        }
        reject_credentials(input)?;
        Self::parse_file(input)
    }

    fn parse_search(input: &str) -> Result<Self, UriError> {
        let tail = input.strip_prefix("search://").ok_or(UriError::NotLocal)?;
        if !tail.starts_with('/') || tail.contains(['?', '#']) || input.len() > 65536 {
            return Err(UriError::Invalid);
        }
        let path = decode_search_path(tail)?;
        if !path.starts_with(b"/") || path.windows(3).any(|w| w == b"/..") {
            return Err(UriError::Invalid);
        }
        Ok(Self(Arc::new(UriData { encoded: input.into(), target: Target::Search(path) })))
    }

    fn parse_file(input: &str) -> Result<Self, UriError> {
        let tail = input.strip_prefix("file://").ok_or(UriError::NotLocal)?;
        if !tail.starts_with('/') || tail.contains(['?', '#']) {
            return Err(UriError::Invalid);
        }
        let mut bytes = Vec::with_capacity(tail.len());
        let mut it = tail.bytes();
        while let Some(byte) = it.next() {
            if byte != b'%' {
                bytes.push(byte);
                continue;
            }
            let high = it.next().and_then(hex).ok_or(UriError::Invalid)?;
            let low = it.next().and_then(hex).ok_or(UriError::Invalid)?;
            let decoded = high * 16 + low;
            if decoded == b'/' {
                return Err(UriError::Invalid);
            }
            bytes.push(decoded);
        }
        Self::from_absolute_bytes(&bytes)
    }

    fn parse_archive(input: &str) -> Result<Self, UriError> {
        if input.len() > 65536 {
            return Err(UriError::Invalid);
        }
        let tail = input.strip_prefix("archive://").ok_or(UriError::NotLocal)?;
        if tail.contains(['?', '#']) || tail.bytes().any(|byte| byte == 0) {
            return Err(UriError::Invalid);
        }
        let mut rest = tail;
        let mut depth = 1usize;
        while let Some(prefix) = rest.strip_prefix("archive%3A%2F%2F") {
            depth = depth.checked_add(1).ok_or(UriError::Invalid)?;
            rest = prefix;
        }
        let parts: Vec<&str> = rest.split("!/").collect();
        if parts.len() != depth + 1 {
            return Err(UriError::Invalid);
        }
        if parts.iter().any(|part| part.contains('!')) {
            return Err(UriError::Invalid);
        }
        let disk = parts.first().copied().ok_or(UriError::Invalid)?;
        let decoded_disk = if depth > 1 { disk.replace("%2F", "/") } else { disk.to_owned() };
        Self::parse_file(&format!("file://{decoded_disk}"))?;
        for (index, part) in parts.iter().skip(1).enumerate() {
            let chain = index + 1 < depth;
            Self::validate_archive_component(part, !chain)?;
        }
        let path = decode_archive_path(tail)?;
        Ok(Self(Arc::new(UriData { encoded: input.into(), target: Target::Archive(path) })))
    }

    fn validate_archive_component(part: &str, allow_empty: bool) -> Result<(), UriError> {
        let parsed = Self::parse_file(&format!("file:///{part}"))?;
        let inner = parsed.local_bytes().strip_prefix(b"/").ok_or(UriError::Invalid)?;
        if inner.is_empty() {
            return if allow_empty { Ok(()) } else { Err(UriError::Invalid) };
        }
        // Keep this aligned with backend-archive's sanitize: the URI layer must not accept a
        // member spelling that the backend cannot safely resolve inside the container.
        let mut path = inner.to_vec();
        for byte in &mut path {
            if *byte == b'\\' {
                *byte = b'/';
            }
        }
        if path.last() == Some(&b'/') {
            path.pop();
        }
        if path.len() > 4096 || path.split(|byte| *byte == b'/').any(|part| part.len() > 255) {
            return Err(UriError::Invalid);
        }
        if path.is_empty()
            || path.contains(&0)
            || path.split(|byte| *byte == b'/').any(|part| {
                part.is_empty()
                    || part == b".."
                    || part == b"."
                    || (part.get(1) == Some(&b':')
                        && part.first().is_some_and(u8::is_ascii_alphabetic))
            })
        {
            return Err(UriError::Invalid);
        }
        Ok(())
    }

    /// Canonical ASCII serialization.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0.encoded
    }

    /// Scheme of this typed address.
    #[must_use]
    pub fn scheme(&self) -> UriScheme {
        match &self.0.target {
            Target::File(_) => UriScheme::File,
            Target::Archive(_) => UriScheme::Archive,
            Target::Search(_) => UriScheme::Search,
        }
    }

    /// True only for a local `file://` URI.
    #[must_use]
    pub fn is_local(&self) -> bool {
        matches!(self.0.target, Target::File(_))
    }

    /// True only for a read-only `archive://` URI.
    #[must_use]
    pub fn is_archive(&self) -> bool {
        matches!(self.0.target, Target::Archive(_))
    }

    /// True only for a saved-query virtual directory.
    #[must_use]
    pub fn is_search(&self) -> bool {
        matches!(self.0.target, Target::Search(_))
    }

    /// True for read-only archive or saved-query virtual folders.
    #[must_use]
    pub fn is_virtual(&self) -> bool {
        self.is_archive() || self.is_search()
    }

    /// Exact local path bytes for a local URI; empty for an archive member.
    ///
    /// Existing `file://` callers keep the same lossless semantics. New code that can receive
    /// both schemes must use [`Uri::try_local_bytes`] or route by [`Uri::scheme`].
    #[must_use]
    pub fn local_bytes(&self) -> &[u8] {
        match &self.0.target {
            Target::File(path) => path,
            Target::Archive(_) | Target::Search(_) => &[],
        }
    }

    /// Exact local path bytes, or `None` for a non-local archive address.
    #[must_use]
    pub fn try_local_bytes(&self) -> Option<&[u8]> {
        match &self.0.target {
            Target::File(path) => Some(path),
            Target::Archive(_) | Target::Search(_) => None,
        }
    }

    /// Percent-decoded path bytes of the URI after its scheme.
    ///
    /// For `file://` this is exactly [`Uri::local_bytes`]. For `archive://` it is the decoded
    /// URI path including the member separator; it is never a local filesystem path.
    #[must_use]
    pub fn path_bytes(&self) -> Cow<'_, [u8]> {
        match &self.0.target {
            Target::File(path) | Target::Archive(path) | Target::Search(path) => {
                Cow::Borrowed(path.as_ref())
            },
        }
    }

    /// # Errors: returns an error when the operation fails.
    /// Convert only a local `file://` URI to a filesystem path.
    ///
    /// Archive members have no local path and are refused instead of being projected onto a
    /// path derived from the container or entry name.
    pub fn to_local_path(&self) -> Result<PathBuf, UriError> {
        let Target::File(path) = &self.0.target else {
            return Err(UriError::NotLocal);
        };
        use std::os::unix::ffi::OsStringExt;
        Ok(PathBuf::from(std::ffi::OsString::from_vec(path.to_vec())))
    }
}

impl fmt::Display for Uri {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

fn reject_credentials(input: &str) -> Result<(), UriError> {
    if let Some((scheme, rest)) = input.split_once("://") {
        let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
        if !scheme.contains('/') && authority.contains('@') {
            return Err(UriError::CredentialsForbidden);
        }
    }
    Ok(())
}

fn encode_bytes(bytes: &[u8], encoded: &mut String, keep_bang: bool) {
    fn hex_digit(n: u8) -> char {
        char::from(if n < 10 { b'0' + n } else { b'A' + (n - 10) })
    }
    for &byte in bytes {
        if byte.is_ascii_alphanumeric() || b"/-._~".contains(&byte) || (keep_bang && byte == b'!') {
            encoded.push(char::from(byte));
        } else {
            encoded.push('%');
            encoded.push(hex_digit(byte >> 4));
            encoded.push(hex_digit(byte & 15));
        }
    }
}

fn decode_search_path(rest: &str) -> Result<Box<[u8]>, UriError> {
    let mut bytes = Vec::with_capacity(rest.len());
    let mut it = rest.bytes();
    while let Some(byte) = it.next() {
        if byte != b'%' {
            bytes.push(byte);
            continue;
        }
        let high = it.next().and_then(hex).ok_or(UriError::Invalid)?;
        let low = it.next().and_then(hex).ok_or(UriError::Invalid)?;
        let decoded = high * 16 + low;
        if decoded == 0 {
            return Err(UriError::Invalid);
        }
        bytes.push(decoded);
    }
    Ok(bytes.into())
}

fn decode_archive_path(rest: &str) -> Result<Box<[u8]>, UriError> {
    let mut bytes = Vec::with_capacity(rest.len());
    let mut it = rest.bytes();
    while let Some(byte) = it.next() {
        if byte != b'%' {
            bytes.push(byte);
            continue;
        }
        let high = it.next().and_then(hex).ok_or(UriError::Invalid)?;
        let low = it.next().and_then(hex).ok_or(UriError::Invalid)?;
        let decoded = high * 16 + low;
        if decoded == 0 {
            return Err(UriError::Invalid);
        }
        bytes.push(decoded);
    }
    Ok(bytes.into())
}

fn hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// Validate desktop IPC and return the address without the optional login.
/// The receiving storage backend independently validates paths and ports.
pub fn remote_navigation_address(text: &str) -> Option<std::borrow::Cow<'_, str>> {
    use std::borrow::Cow;
    if text.len() > 16384 {
        return None;
    }
    let (scheme, rest) = text.split_once("://")?;
    let authority = rest.split('/').next()?;
    if authority.is_empty()
        || !authority.is_ascii()
        || authority.contains('%')
        || text.contains(['?', '#', '\\'])
        || text.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return None;
    }
    let scheme = scheme.to_ascii_lowercase();
    let server = if let Some((user, host)) = authority.split_once('@') {
        if !matches!(scheme.as_str(), "sftp" | "ftp" | "ftps" | "smb" | "davs")
            || user.is_empty()
            || host.is_empty()
            || host.contains('@')
            || !user.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        {
            return None;
        }
        Cow::Owned(format!("{scheme}://{}", rest.strip_prefix(user)?.strip_prefix('@')?))
    } else {
        Cow::Borrowed(text)
    };
    matches!(
        scheme.as_str(),
        "sftp"
            | "ftp"
            | "ftps"
            | "smb"
            | "davs"
            | "dav"
            | "nfs"
            | "s3"
            | "mtp"
            | "gphoto2"
            | "afc"
            | "obex"
            | "google-drive"
            | "onedrive"
            | "owncloud"
            | "nextcloud"
    )
    .then_some(server)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn joined_component_matches_full_encoding_for_every_octet() -> Result<(), UriError> {
        for parent in [b"/".as_slice(), b"/a/../x/", b"//%20/!\xff", b"/dir//"] {
            let base = Uri::from_absolute_bytes(parent)?;
            for byte in 0..=255 {
                let name = [b'%', byte, b'!'];
                if matches!(byte, 0 | b'/') {
                    assert!(base.join(&name).is_err(), "accepted invalid component {byte}");
                    continue;
                }
                let mut path = parent.to_vec();
                if !path.ends_with(b"/") {
                    path.push(b'/');
                }
                path.extend(name);
                assert_eq!(base.join(&name)?, Uri::from_absolute_bytes(&path)?, "byte {byte}");
            }
            for bad in [b"".as_slice(), b".", b".."] {
                assert!(base.join(bad).is_err(), "accepted reserved child {bad:?}");
            }
        }
        Ok(())
    }

    #[test]
    fn percent_encoding_covers_every_octet() {
        for byte in 0..=u8::MAX {
            let mut actual = String::new();
            encode_bytes(&[byte], &mut actual, false);
            let expected = match byte {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => {
                    char::from(byte).to_string()
                },
                _ => format!("%{byte:02X}"),
            };
            assert_eq!(actual, expected, "URI byte {byte}");
        }
    }

    #[test]
    fn uri_roundtrips_every_legal_byte_without_aliasing_separators() -> Result<(), UriError> {
        for byte in 1..=255 {
            if byte == b'/' {
                continue;
            }
            let path = [b'/', byte];
            let uri = Uri::from_absolute_bytes(&path)?;
            assert_eq!(Uri::parse(uri.as_str())?.local_bytes(), path);
        }
        for bad in [
            "file:///a%",
            "file:///a%ZZ",
            "file:///a%00",
            "file:///a%2Fb",
            "file://server/a",
            "file:///a#b",
        ] {
            assert!(Uri::parse(bad).is_err(), "invalid URI accepted: {bad:?}");
        }
        assert!(
            Uri::from_absolute_bytes(b"relative").is_err(),
            "relative path accepted by absolute-byte URI constructor"
        );
        Ok(())
    }

    #[test]
    fn authority_and_path_have_distinct_escape_rules() -> Result<(), UriError> {
        for input in ["sftp://u:p@h/", "file://secret@localhost/a", "smb://u%3Ap@h/a"] {
            assert_eq!(
                Uri::parse(input),
                Err(UriError::CredentialsForbidden),
                "userinfo must be refused without retaining input"
            );
        }
        for (raw, escaped) in
            [("#", "%23"), ("?", "%3F"), ("%", "%25"), ("@", "%40"), ("%23", "%2523")]
        {
            let path = format!("/dir/{raw}");
            let uri = Uri::from_absolute_bytes(path.as_bytes())?;
            assert_eq!(uri.as_str(), format!("file:///dir/{escaped}"), "delimiter {raw}");
            assert_eq!(
                Uri::parse(uri.as_str())?.local_bytes(),
                path.as_bytes(),
                "decoded delimiter {raw}"
            );
        }
        Ok(())
    }

    #[test]
    fn canonical_roundtrip_for_ten_thousand_posix_paths() -> Result<(), UriError> {
        let mut seed = 0x5186_3441_u32;
        for i in 0..10_000 {
            let mut path = b"/a/../b/".to_vec();
            for _ in 0..=i % 255 {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let byte = seed.to_be_bytes()[0];
                path.push(if matches!(byte, 0 | b'/') { b'.' } else { byte });
            }
            let uri = Uri::from_absolute_bytes(&path)?;
            let first = Uri::canonicalize(uri.as_str())?;
            assert_eq!(first.local_bytes(), path, "path #{i} must be lossless");
            assert_eq!(
                Uri::canonicalize(first.as_str())?,
                first,
                "canonical path #{i} must be stable"
            );
        }
        assert_eq!(Uri::canonicalize("file:///%61%2b")?.as_str(), "file:///a%2B");
        Ok(())
    }

    #[test]
    fn archive_uris_are_typed_and_never_become_local_paths() -> Result<(), UriError> {
        let uri = Uri::parse("archive:///tmp/a%21%20%23%25.zip!/dir/file%20name")?;
        assert_eq!(uri.scheme(), UriScheme::Archive);
        assert!(uri.is_archive(), "archive URI must retain the archive scheme");
        assert!(!uri.is_local(), "archive URI must not be local");
        assert_eq!(uri.local_bytes(), b"");
        assert_eq!(uri.try_local_bytes(), None);
        assert_eq!(uri.to_local_path(), Err(UriError::NotLocal));
        assert_eq!(uri.as_str(), "archive:///tmp/a%21%20%23%25.zip!/dir/file%20name");
        assert_eq!(Uri::parse(uri.as_str())?, uri);
        assert_eq!(
            uri.path_bytes().as_ref(),
            b"/tmp/a! #%.zip!/dir/file name".as_slice(),
            "decoded archive URI path"
        );
        assert_eq!(uri.join(b"child"), Err(UriError::NotLocal));

        let local = Uri::parse("file:///tmp/a")?;
        assert_eq!(local.scheme(), UriScheme::File);
        assert!(local.is_local(), "file URI must remain local");
        assert_eq!(local.try_local_bytes(), Some(b"/tmp/a".as_slice()));
        assert_eq!(local.to_local_path()?.to_string_lossy(), "/tmp/a");

        let nested = "archive://archive%3A%2F%2F%2Fa.zip!/inner.zip!/file";
        assert_eq!(Uri::parse(nested)?.as_str(), nested);
        Ok(())
    }

    #[test]
    fn archive_uri_rejects_ambiguous_and_remote_forms() {
        for bad in [
            "archive:///a.zip",
            "archive:///a.zip!x",
            "archive:///a.zip!/x?y",
            "archive:///a.zip!/x#y",
            "archive:///a.zip!/%ZZ",
            "archive:///a.zip!/%2F",
            "archive:///a.zip!/../x",
            "archive:///a.zip!//x",
            "archive:///a.zip!/a/../x",
            "archive:///a.zip!/dir/../x",
            "archive:///a.zip!/a/./x",
            "archive:///a.zip!/C:/x",
            "archive://archive%3A%2F%2F%2Fa.zip",
        ] {
            assert!(Uri::parse(bad).is_err(), "invalid archive URI accepted: {bad:?}");
        }
        assert_eq!(
            Uri::parse("archive://user@host/a.zip!/x"),
            Err(UriError::Invalid),
            "archive authority-style input must not be parsed as a local path"
        );
        assert_eq!(
            Uri::parse("sftp://host/a"),
            Err(UriError::NotLocal),
            "remote schemes remain outside the typed local/archive contract"
        );
    }

    #[test]
    fn from_parts_preserves_the_local_file_invariant() -> Result<(), UriError> {
        let raw = b"/tmp/\xff\xfe.txt";
        let uri = Uri::from_parts(UriScheme::File, "", raw)?;
        assert_eq!(uri.path_bytes().as_ref(), raw);
        assert_eq!(uri.as_str(), "file:///tmp/%FF%FE.txt");
        assert_eq!(Uri::from_parts(UriScheme::File, "localhost", raw)?, uri);
        assert!(
            Uri::from_parts(UriScheme::File, "evil", raw).is_err(),
            "local file URI must reject a host"
        );
        assert!(
            Uri::from_parts(UriScheme::File, "", b"relative").is_err(),
            "relative file URI must be rejected"
        );
        assert!(
            Uri::from_parts(UriScheme::File, "", b"/a\0b").is_err(),
            "NUL in URI bytes must be rejected"
        );

        let archive = Uri::from_parts(UriScheme::Archive, "", b"/tmp/a.zip!/dir/file")?;
        assert_eq!(archive.as_str(), "archive:///tmp/a.zip!/dir/file");
        assert_eq!(archive.scheme(), UriScheme::Archive);
        assert!(
            Uri::from_parts(UriScheme::Archive, "host", b"/tmp/a.zip!/x").is_err(),
            "archive URI must reject a host"
        );
        assert!(
            Uri::from_parts(UriScheme::Archive, "", b"/tmp/a.zip").is_err(),
            "archive URI without a member separator must be rejected"
        );
        Ok(())
    }

    #[test]
    fn desktop_navigation_rejects_embedded_passwords() {
        assert_eq!(
            remote_navigation_address("ftp://anonymous@host/a@b").as_deref(),
            Some("ftp://host/a@b"),
            "strip login only"
        );
        for bad in [
            "ftp://x:y@h/",
            "ftp://x%3Ay@h/",
            "ftp://x@y@h/",
            "ftp://a b/",
            "ftp://h/\0",
            "ftp://h/?x",
            "other://host/",
            "nfs://x@h/",
        ] {
            assert!(
                remote_navigation_address(bad).is_none(),
                "unsafe navigation accepted: {bad:?}"
            );
        }
    }
}
