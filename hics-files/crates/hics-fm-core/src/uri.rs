use std::{fmt, sync::Arc};

/// Invalid or unsupported URI input.
#[derive(Debug, thiserror::Error, Eq, PartialEq)]
#[non_exhaustive]
pub enum UriError {
    /// The first local backend requires an absolute local path or file URI.
    #[error("uri.absolute_required")]
    NotLocal,
    /// The argument must identify one child, never a path or a parent.
    #[error("uri.invalid_name")]
    InvalidName,
    /// Reject credentials before scheme dispatch, without echoing the input.
    #[error("uri.credentials")]
    CredentialsForbidden,
    /// Invalid escaping, NUL, query, fragment, or non-local authority.
    #[error("uri.invalid_local")]
    Invalid,
}

/// Canonical percent-encoded local URI. Path bytes are preserved losslessly.
///
/// Lexical dot-dot is deliberately not collapsed across possibly symbolic directories.
///
/// ```
/// use hics_fm_core::Uri;
/// let uri = Uri::from_absolute_bytes(b"/tmp/a b")?;
/// assert_eq!(uri.as_str(), "file:///tmp/a%20b");
/// assert_eq!(Uri::parse(uri.as_str())?.local_bytes(), b"/tmp/a b");
/// # Ok::<(), hics_fm_core::UriError>(())
/// ```
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct Uri(Arc<UriData>);

#[derive(Debug, Eq, Hash, PartialEq)]
struct UriData {
    encoded: Box<str>,
    local: Box<[u8]>,
}

impl Uri {
    /// Construct from an absolute Linux path without filesystem access.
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
        const HEX: &[u8; 16] = b"0123456789ABCDEF";
        for &byte in path {
            if byte.is_ascii_alphanumeric() || b"/-._~".contains(&byte) {
                encoded.push(char::from(byte));
            } else {
                encoded.push('%');
                encoded.push(char::from(HEX[usize::from(byte >> 4)]));
                encoded.push(char::from(HEX[usize::from(byte & 15)]));
            }
        }
        Ok(Self(Arc::new(UriData { encoded: encoded.into(), local: path.into() })))
    }

    /// Append exactly one raw POSIX child name, without interpreting percent escapes.
    pub fn join(&self, name: &[u8]) -> Result<Self, UriError> {
        crate::EntryName::validate(name).map_err(|_| UriError::InvalidName)?;
        let mut path = Vec::with_capacity(self.local_bytes().len() + name.len() + 1);
        path.extend_from_slice(self.local_bytes());
        if !path.ends_with(b"/") {
            path.push(b'/');
        }
        path.extend_from_slice(name);
        Self::from_absolute_bytes(&path)
    }

    /// Parse and normalize escapes, preserving dot segments and the exact local path.
    pub fn canonicalize(input: &str) -> Result<Self, UriError> {
        Self::parse(input)
    }

    /// Parse a local file URI. Remote schemes are not falsely advertised as local.
    pub fn parse(input: &str) -> Result<Self, UriError> {
        if let Some((scheme, rest)) = input.split_once("://") {
            let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
            if !scheme.contains('/') && authority.contains('@') {
                return Err(UriError::CredentialsForbidden);
            }
        }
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

    /// Canonical ASCII serialization.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0.encoded
    }

    /// Exact local path bytes, not a display string.
    #[must_use]
    pub fn local_bytes(&self) -> &[u8] {
        &self.0.local
    }
}

impl fmt::Display for Uri {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

fn hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
