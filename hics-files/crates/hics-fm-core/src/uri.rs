use std::{fmt, sync::Arc};

/// Invalid or unsupported URI input.
#[derive(Debug, thiserror::Error, Eq, PartialEq)]
#[non_exhaustive]
pub enum UriError {
    /// The first local backend requires an absolute local path or file URI.
    #[error("expected an absolute path or a local file URI")]
    NotLocal,
    /// Invalid escaping, NUL, query, fragment, or non-local authority.
    #[error("invalid local file URI")]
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
pub struct Uri {
    encoded: Arc<str>,
    local: Arc<[u8]>,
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
        Ok(Self { encoded: encoded.into(), local: path.into() })
    }

    /// Parse a local file URI. Remote schemes are not falsely advertised as local.
    pub fn parse(input: &str) -> Result<Self, UriError> {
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
        &self.encoded
    }

    /// Exact local path bytes, not a display string.
    #[must_use]
    pub fn local_bytes(&self) -> &[u8] {
        &self.local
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
            assert!(Uri::parse(bad).is_err());
        }
        assert!(Uri::from_absolute_bytes(b"relative").is_err());
        Ok(())
    }
}
