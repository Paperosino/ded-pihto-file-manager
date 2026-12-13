use super::*;

pub(super) fn sftp_space(unit: u64, blocks: u64, free: u64, available: u64) -> dav::Quota {
    if unit == 0 || available > free || free > blocks {
        return dav::Quota::default();
    }
    dav::Quota { available: unit.checked_mul(available), used: unit.checked_mul(blocks - free) }
}

#[test]
fn space_never_wraps_or_reports_impossible_counts() {
    assert!(sftp_space(0, 10, 5, 4).available.is_none());
    assert!(sftp_space(4096, 10, 11, 4).used.is_none());
    assert!(sftp_space(4096, 10, 4, 5).available.is_none());
    assert!(sftp_space(u64::MAX, 10, 5, 4).available.is_none());
    assert_eq!(sftp_space(1024, 10, 0, 0).available, Some(0));
}
