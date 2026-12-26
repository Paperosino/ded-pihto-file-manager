//! Privilege-bit ordering checks kept separate to stay below the REQ-ENG-008 file budget.
use super::*;
use hics_fm_core::DirGeneration;
use std::{os::unix::ffi::OsStrExt, path::Path};

type TestResult = Result<(), Box<dyn std::error::Error>>;
fn roomy() -> hics_fm_core::ModeDecision {
    hics_fm_core::choose_mode(0, Some(u128::MAX / 2), 1 << 40)
}
fn uri(path: &Path) -> Result<Uri, hics_fm_core::UriError> {
    Uri::from_absolute_bytes(path.as_os_str().as_bytes())
}
fn context() -> OpContext {
    OpContext::new(DirGeneration(1))
}
fn options() -> CopyFileOptions {
    let mut options = CopyFileOptions::private_data();
    options.reflink = false;
    options
}

fn supplementary_group(exclude: u32) -> Option<u32> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|line| line.starts_with("Groups:"))?;
    line.strip_prefix("Groups:")?
        .split_whitespace()
        .filter_map(|value| value.parse::<u32>().ok())
        .find(|gid| *gid != exclude)
}

#[test]
fn owner_sgid_sticky_and_privilege_bits_follow_the_required_stage_order() -> TestResult {
    let root = tempfile::tempdir()?;
    let src = root.path().join("sgid-source");
    let dst = root.path().join("sgid-target");
    std::fs::write(&src, b"owner and mode payload")?;
    let primary_gid = std::fs::metadata(&src)?.gid();
    let Some(group) = supplementary_group(primary_gid) else {
        hics_fm_core::test_support::skipped(
            "owner_sgid_sticky_and_privilege_bits_follow_the_required_stage_order",
            "the process has no supplementary group for a successful fchown fixture",
        );
        return Ok(());
    };
    // chown clears SUID/SGID, so set the source group before applying the
    // privileged and sticky bits that the copy is expected to reproduce.
    std::os::unix::fs::chown(&src, None, Some(group))?;
    std::fs::set_permissions(&src, Permissions::from_mode(0o7750))?;
    let mut policy = options();
    policy.preserve_mode = true;
    policy.preserve_owner = true;
    policy.preserve_times = true;
    let mut stages = Vec::new();
    let receipt = copy_inner(&uri(&src)?, &uri(&dst)?, policy, roomy(), &context(), |step| {
        stages.push(step)
    })?;
    assert_eq!(
        stages,
        [
            Checkpoint::SourcePinned,
            Checkpoint::SourceOpened,
            Checkpoint::StageOpened,
            Checkpoint::Chunk(CopyMethod::Buffered),
            Checkpoint::DataComplete,
            Checkpoint::OwnerResolved,
            Checkpoint::MetadataApplied,
            Checkpoint::ModeApplied,
            Checkpoint::PrivilegeBitsApplied,
            Checkpoint::TimesApplied,
            Checkpoint::BeforePublish,
            Checkpoint::SourceRevalidated,
            Checkpoint::Published,
        ],
        "metadata stage order for owner+SGID+sticky copy"
    );
    let meta = std::fs::metadata(&dst)?;
    assert_eq!(meta.uid(), std::fs::metadata(&src)?.uid(), "source uid after copy");
    assert_eq!(meta.gid(), group, "source gid after copy");
    assert_eq!(meta.mode() & 0o7777, 0o7750, "SUID, SGID and sticky bits after copy");
    assert!(receipt.warnings.is_empty(), "a permitted owner change is not a warning");
    Ok(())
}
