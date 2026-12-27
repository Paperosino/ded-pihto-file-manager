//! name module for src.
use std::borrow::Cow;

/// An invalid Linux directory-entry name.
#[derive(Debug, thiserror::Error, Eq, PartialEq)]
#[non_exhaustive]
pub enum NameError {
    /// Empty names, dot and dot-dot do not identify child entries.
    #[error("name.reserved")]
    Reserved,
    /// NUL and slash cannot occur in an entry name.
    #[error("name.separator")]
    Separator,
}

/// A losslessly stored Linux filename, including non-UTF-8 bytes.
///
/// ```
/// use hics_fm_core::EntryName;
/// let name = EntryName::new(b"photo.jpg".to_vec())?;
/// assert_eq!(name.as_bytes(), b"photo.jpg");
/// # Ok::<(), hics_fm_core::NameError>(())
/// ```
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct EntryName(Box<[u8]>);

impl EntryName {
    /// # Errors: returns an error when the operation fails.
    /// Validate and retain the exact bytes; never normalize Unicode or case.
    pub fn new(bytes: Vec<u8>) -> Result<Self, NameError> {
        Self::validate(&bytes)?;
        Ok(Self(bytes.into_boxed_slice()))
    }

    /// Check a borrowed POSIX component without allocating or normalizing it.
    ///
    /// # Errors
    /// Rejects empty names, dot entries, slash and NUL.
    pub fn validate(bytes: &[u8]) -> Result<(), NameError> {
        if bytes.is_empty() || bytes == b"." || bytes == b".." {
            return Err(NameError::Reserved);
        }
        if bytes.contains(&0) || bytes.contains(&b'/') {
            return Err(NameError::Separator);
        }
        Ok(())
    }

    /// The original bytes, which must be used for filesystem operations.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// A display-only conversion; never use its output to construct an operation path.
    #[must_use]
    pub fn display(&self) -> Cow<'_, str> {
        String::from_utf8_lossy(&self.0)
    }

    /// Whether the name starts with a dot.
    #[must_use]
    pub fn is_hidden(&self) -> bool {
        self.0.first() == Some(&b'.')
    }

    /// A collision candidate such as `report (2).pdf`, preserving raw extension bytes.
    /// A leading dot is part of the stem. An overlong stem is shortened to the
    /// supplied filesystem byte limit, at a character boundary for valid UTF-8.
    /// Returns None when the number, suffix, extension or first character cannot fit.
    #[must_use]
    pub fn numbered(&self, number: u32, max_bytes: usize) -> Option<Self> {
        if number < 2 {
            return None;
        }
        let bytes = self.as_bytes();
        let split = bytes
            .iter()
            .rposition(|b| *b == b'.')
            .filter(|index| *index > 0)
            .unwrap_or(bytes.len());
        let (stem, extension) = bytes.split_at(split);
        let suffix = format!(" ({number})");
        let budget = max_bytes.checked_sub(extension.len().checked_add(suffix.len())?)?;
        let mut end = stem.len().min(budget);
        if let Ok(text) = std::str::from_utf8(stem) {
            while !text.is_char_boundary(end) {
                end = end.checked_sub(1)?;
            }
        }
        if end == 0 {
            return None;
        }
        let mut candidate = Vec::with_capacity(end + suffix.len() + extension.len());
        candidate.extend_from_slice(stem.get(..end)?);
        candidate.extend_from_slice(suffix.as_bytes());
        candidate.extend_from_slice(extension);
        Self::new(candidate).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_utf8_is_retained_and_reserved_names_are_rejected() -> Result<(), NameError> {
        let bytes = vec![b'a', 0xff];
        let name = EntryName::new(bytes.clone())?;
        assert_eq!(name.as_bytes(), bytes);
        for invalid in [b"".as_slice(), b".", b"..", b"a/b", b"a\0b"] {
            assert!(
                EntryName::new(invalid.to_vec()).is_err(),
                "invalid byte name was accepted: {invalid:?}"
            );
        }
        Ok(())
    }

    #[test]
    fn numbered_names_keep_extensions_hidden_prefixes_and_raw_bytes() -> Result<(), NameError> {
        for (input, expected) in [
            (b"report.pdf".as_slice(), b"report (2).pdf".as_slice()),
            (b"archive.tar.gz", b"archive.tar (2).gz"),
            (b".hidden", b".hidden (2)"),
            (b".config.json", b".config (2).json"),
            (b"raw-\xff\n.txt", b"raw-\xff\n (2).txt"),
            (b"trailing.", b"trailing (2)."),
        ] {
            let name = EntryName::new(input.to_vec())?;
            assert_eq!(
                name.numbered(2, 255).map(|n| n.as_bytes().to_vec()),
                Some(expected.to_vec())
            );
            assert_eq!(name.as_bytes(), input);
        }
        Ok(())
    }

    #[test]
    fn numbered_names_obey_byte_limits_without_splitting_utf8() -> Result<(), NameError> {
        let name = EntryName::new("ёжик.txt".as_bytes().to_vec())?;
        assert_eq!(
            name.numbered(2, 11).map(|n| n.display().into_owned()),
            Some("ё (2).txt".into())
        );
        assert!(name.numbered(2, 9).is_none(), "an over-budget suffix fit into nine bytes");
        assert!(
            name.numbered(1, 255).is_none(),
            "collision number one unexpectedly produced a candidate"
        );
        assert!(name.numbered(2, 0).is_none(), "zero-byte budget accepted a candidate");
        let long = EntryName::new([vec![b'a'; 251], b".txt".to_vec()].concat())?;
        let candidate = long.numbered(u32::MAX, 255).ok_or(NameError::Reserved)?;
        assert_eq!(candidate.as_bytes().len(), 255);
        assert!(
            candidate.as_bytes().ends_with(b" (4294967295).txt"),
            "maximum suffix damaged extension: {candidate:?}"
        );
        assert!(
            EntryName::new(b"a.verylongextension".to_vec())?.numbered(2, 10).is_none(),
            "extension alone exceeded ten bytes but a candidate was produced"
        );
        Ok(())
    }
}
