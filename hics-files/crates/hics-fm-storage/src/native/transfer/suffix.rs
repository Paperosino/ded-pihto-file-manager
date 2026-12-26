//! suffix module for transfer.
use super::Result;

/// # Errors: returns an error when the operation fails.
pub(super) fn validate_suffix(range: Option<&str>, start: u64, total: u64) -> Result<()> {
    if start >= total || range != Some(format!("bytes {start}-{}/{total}", total - 1).as_str()) {
        return Err(crate::StorageError::Changed);
    }
    Ok(())
}

/// # Errors: returns an error when the operation fails.
/// Accept only an exact prefix of the requested extent, or the entire shorter file.
pub(crate) fn prefix(range: Option<&str>, limit: u64) -> Result<u64> {
    let (end, total) = range
        .and_then(|v| v.strip_prefix("bytes 0-"))
        .and_then(|s| s.split_once('/'))
        .ok_or(crate::StorageError::Changed)?;
    let size = total.parse::<u64>().map_err(|_| crate::StorageError::Changed)?;
    if size == 0 || limit == 0 || end.parse::<u64>().ok() != Some(size.min(limit) - 1) {
        return Err(crate::StorageError::Changed);
    }
    Ok(size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resume_requires_the_exact_missing_suffix() {
        assert_eq!(validate_suffix(Some("bytes 7-16/17"), 7, 17), Ok(()));
        for range in [
            None,
            Some("bytes 0-16/17"),
            Some("bytes 7-15/17"),
            Some("bytes 7-16/18"),
            Some("bytes 7-16/*"),
        ] {
            assert_eq!(validate_suffix(range, 7, 17), Err(crate::StorageError::Changed));
        }
        assert_eq!(validate_suffix(None, 0, 0), Err(crate::StorageError::Changed));
    }

    #[test]
    fn prefix_must_start_at_zero_and_match_the_extent() {
        assert_eq!(prefix(Some("bytes 0-0/17"), 1), Ok(17));
        assert_eq!(prefix(Some("bytes 0-16/17"), 65536), Ok(17));
        assert_eq!(prefix(Some("bytes 0-65535/70000"), 65536), Ok(70000));
        for invalid in [
            None,
            Some("bytes 1-1/17"),
            Some("bytes 0-1/17"),
            Some("bytes 0-0/0"),
            Some("bytes 0-0/*"),
        ] {
            assert_eq!(prefix(invalid, 1), Err(crate::StorageError::Changed));
        }
    }
}
