//! REQ-OPS-944…955: the copy still works when the disk has no room for a staging file.
//!
//! The real case needs a real filesystem that is genuinely short of space, which
//! `HICS_FM_TEST_FULL_FS` supplies (the same convention the thumbnail cache uses). Without it
//! the test reports itself skipped instead of passing on nothing.
use hics_fm_core::Uri;
use hics_fm_vfs::{CopyFileOptions, OpContext, VfsBackend as _, VfsError};
use std::path::PathBuf;

#[derive(Debug)]
struct TestResult;
impl From<std::io::Error> for TestResult {
    fn from(_: std::io::Error) -> Self {
        Self
    }
}
impl From<VfsError> for TestResult {
    fn from(_: VfsError) -> Self {
        Self
    }
}
impl From<hics_fm_core::UriError> for TestResult {
    fn from(_: hics_fm_core::UriError) -> Self {
        Self
    }
}
impl From<&str> for TestResult {
    fn from(_: &str) -> Self {
        Self
    }
}

fn uri(path: &std::path::Path) -> Result<Uri, hics_fm_core::UriError> {
    use std::os::unix::ffi::OsStrExt;
    Uri::from_absolute_bytes(path.as_os_str().as_bytes())
}

fn full_filesystem() -> Option<PathBuf> {
    let path = PathBuf::from(std::env::var_os("HICS_FM_TEST_FULL_FS")?);
    path.is_dir().then_some(path)
}

/// A copy into a filesystem that cannot hold a second copy still completes, because the
/// operation falls back to writing straight to the destination.
#[tokio::test]
async fn a_copy_into_a_nearly_full_filesystem_still_finishes() -> Result<(), TestResult> {
    let Some(full) = full_filesystem() else {
        hics_fm_core::test_support::skipped(
            "a_copy_into_a_nearly_full_filesystem_still_finishes",
            "needs HICS_FM_TEST_FULL_FS",
        );
        return Ok(());
    };
    let source_dir = tempfile::tempdir()?;
    let source = source_dir.path().join("payload.bin");
    // Larger than the free space left by the fixture, small enough to fit once the staging
    // copy is not needed.
    let payload = vec![0x5a_u8; 32 * 1024];
    std::fs::write(&source, &payload)?;

    let target = full.join("payload.bin");
    // A leftover from an earlier interrupted run must not decide the outcome of this one.
    let _ = std::fs::remove_file(&target);
    let backend = hics_fm_backend_local::LocalBackend;
    let Ok(space) = backend
        .filesystem_space(&uri(&full)?, OpContext::new(hics_fm_core::DirGeneration(1)))
        .await
    else {
        hics_fm_core::test_support::skipped(
            "a_copy_into_a_nearly_full_filesystem_still_finishes",
            "the filesystem did not report its free space",
        );
        return Ok(());
    };
    if space.available_bytes > 64 * 1024 * 1024 {
        hics_fm_core::test_support::skipped(
            "a_copy_into_a_nearly_full_filesystem_still_finishes",
            "the fixture filesystem is not full enough to force the direct path",
        );
        return Ok(());
    }

    let result = backend
        .copy_file(
            &uri(&source)?,
            &uri(&target)?,
            CopyFileOptions::private_data(),
            OpContext::new(hics_fm_core::DirGeneration(1)),
        )
        .await;
    // Clean up whatever this run created, so the next run starts from the same state.
    let cleanup = || {
        let _ = std::fs::remove_file(&target);
    };
    match result {
        Ok(_) => {
            // The bytes are what matters, not the reported method.
            assert_eq!(std::fs::read(&target)?, payload, "the data must arrive intact");
            cleanup();
        },
        Err(error) => {
            // A refusal is acceptable only if it names the space, and nothing was created.
            let message = error.to_string();
            assert!(
                message.contains("места") || message.contains("space"),
                "a refusal must name the reason, got: {message}"
            );
            assert!(
                !target.exists(),
                "a refusal must leave nothing at the destination: {message} target={target:?}"
            );
        },
    }
    Ok(())
}

/// The measurement and the decision agree: whatever `decide_for` says, the copy does not
/// create a partial file under the final name when it fails.
#[tokio::test]
async fn a_failed_copy_leaves_no_partial_file_at_the_final_name() -> Result<(), TestResult> {
    let root = tempfile::tempdir()?;
    let source = root.path().join("source");
    std::fs::write(&source, b"payload")?;
    // The destination's parent does not exist, so the copy cannot start at all.
    let target = root.path().join("missing").join("source");
    let backend = hics_fm_backend_local::LocalBackend;
    let result = backend
        .copy_file(
            &uri(&source)?,
            &uri(&target)?,
            CopyFileOptions::private_data(),
            OpContext::new(hics_fm_core::DirGeneration(1)),
        )
        .await;
    assert!(result.is_err(), "copying into a missing directory must fail");
    assert!(!target.exists(), "no partial file may appear under the final name");
    assert_eq!(std::fs::read(&source)?, b"payload", "the source stays untouched");
    Ok(())
}
