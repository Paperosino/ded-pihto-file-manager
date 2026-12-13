use super::Result;

pub(super) fn validate_suffix(range: Option<&str>, start: u64, total: u64) -> Result<()> {
    if start >= total || range != Some(format!("bytes {start}-{}/{total}", total - 1).as_str()) {
        return Err("changed");
    }
    Ok(())
}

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
        assert_eq!(validate_suffix(range, 7, 17), Err("changed"));
    }
    assert_eq!(validate_suffix(None, 0, 0), Err("changed"));
}
