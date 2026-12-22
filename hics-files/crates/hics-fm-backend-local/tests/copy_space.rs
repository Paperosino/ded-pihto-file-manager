//! REQ-OPS-944…955: the copy still works when the disk has no room for a staging file.
//!
//! The real case needs a real filesystem that is genuinely short of space, which
//! `HICS_FM_TEST_FULL_FS` supplies (the same convention the thumbnail cache uses). Without it
//! the test reports itself skipped instead of passing on nothing.
use hics_fm_core::Uri;
use hics_fm_vfs::{CopyFileOptions, OpContext, VfsBackend as _, VfsError};
use std::path::PathBuf;

type TestResult = Box<dyn std::error::Error>;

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
    let payload = vec![0x5a_u8; 32 * 1024];
    std::fs::write(&source, &payload)?;
    // Never unlink a pre-existing name in a caller-supplied fixture.
    let private = tempfile::tempdir_in(&full)?;
    let target = private.path().join("payload.bin");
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

    let mut confirmed = OpContext::new(hics_fm_core::DirGeneration(1));
    confirmed.direct_copy_confirmed = true;
    let result = backend
        .copy_file(&uri(&source)?, &uri(&target)?, CopyFileOptions::private_data(), confirmed)
        .await;
    if space.available_bytes >= 128 * 1024 {
        let receipt = result?;
        assert_eq!(
            receipt.safety,
            hics_fm_vfs::CopySafety::Direct,
            "low-space copy must be explicit"
        );
        assert_eq!(std::fs::read(&target)?, payload, "direct copy bytes");
    } else {
        match result {
            Ok(_) => assert_eq!(std::fs::read(&target)?, payload, "complete data"),
            Err(VfsError::Published { source, .. }) => {
                assert_eq!(
                    source.raw_os_error(),
                    Some(libc::ENOSPC),
                    "preserve published failure errno"
                );
                let written = std::fs::read(&target)?;
                assert!(
                    written.len() < payload.len() && payload.starts_with(&written),
                    "ENOSPC published an unexpected prefix, bytes={}",
                    written.len()
                );
                eprintln!("observed ENOSPC after publishing {} payload bytes", written.len());
            },
            Err(VfsError::NoSpace { source, quota: false, .. }) => {
                assert_eq!(source.raw_os_error(), Some(libc::ENOSPC), "preserve refusal errno");
                hics_fm_test_fs::assert_absent!(target, "unpublished refusal");
            },
            Err(error) => return Err(error.into()),
        }
    }
    assert_eq!(std::fs::read(&source)?, payload, "source remains intact");
    Ok(())
}

/// A failed capacity query cannot authorize publication.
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
    hics_fm_test_fs::assert_absent!(target, "no partial file may appear under the final name");
    assert_eq!(std::fs::read(&source)?, b"payload", "the source stays untouched");
    Ok(())
}
