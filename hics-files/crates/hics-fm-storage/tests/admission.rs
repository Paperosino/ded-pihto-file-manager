//! Exercise admission limits through the same public API as the Qt frontend.
use hics_fm_storage::Admission;

#[test]
fn admission_rejects_excess_requests_until_permits_are_released()
-> Result<(), hics_fm_storage::StorageError> {
    assert!(
        Admission::acquire("google-drive://viewer@example.invalid/").is_ok(),
        "valid Google Drive account failed admission"
    );
    assert!(
        Admission::acquire("google-drive://viewer:secret@example.invalid/").is_err(),
        "Google Drive admission accepted password-bearing userinfo"
    );
    let mut permits = Vec::new();
    for _ in 0..3 {
        permits.push(Admission::acquire("sftp://example.invalid/a/")?);
    }
    assert_eq!(
        Admission::acquire("sftp://example.invalid/a")
            .err()
            .map(hics_fm_storage::StorageError::code),
        Some("backendUnavailable")
    );
    for i in 3..64 {
        permits.push(Admission::acquire(&format!("smb://server/share/{i}"))?);
    }
    assert_eq!(
        Admission::acquire("other").err().map(hics_fm_storage::StorageError::code),
        Some("backendUnavailable")
    );
    permits.clear();
    assert!(
        Admission::acquire("other").is_ok(),
        "unrelated host was denied after the prior admissions"
    );
    for i in 0..64 {
        permits.push(Admission::acquire(&format!("smb://fresh/share/{i}"))?);
    }
    Ok(())
}
