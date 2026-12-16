//! Empty-file creation preserves raw names, existing objects and parent preconditions.
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{Follow, LocalIdentity, OpContext, StatSync, VfsBackend, VfsError};
use std::{
    fs,
    os::unix::{
        ffi::OsStrExt,
        fs::{PermissionsExt, symlink},
    },
    path::Path,
};
fn uri(path: &Path) -> Result<Uri, hics_fm_core::UriError> {
    Uri::from_absolute_bytes(path.as_os_str().as_bytes())
}
fn context() -> OpContext {
    OpContext::new(DirGeneration(1))
}
async fn identity(path: &Path) -> Result<LocalIdentity, Box<dyn std::error::Error>> {
    LocalBackend
        .stat(&uri(path)?, Follow::NoFollow, StatSync::Refresh, context())
        .await?
        .local_identity
        .ok_or_else(|| "identity".into())
}
#[tokio::test]
async fn exclusive_empty_file_raw_bytes_permissions_conflicts_and_preconditions()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let parent = root.path().join(std::ffi::OsStr::from_bytes(b"parent-\xff"));
    fs::create_dir(&parent)?;
    let expected = identity(&parent).await?;
    let target = parent.join(std::ffi::OsStr::from_bytes(b"new-\xfe\n"));
    let observed =
        LocalBackend.create_file_checked(&uri(&target)?, 0o666, expected, context()).await?;
    assert!(
        observed.matches_observation(identity(&target).await?),
        "created file no longer matches {observed:?}"
    );
    let meta = fs::metadata(&target)?;
    assert!(meta.is_file(), "created object is not a regular file: {target:?}");
    assert_eq!(meta.len(), 0);
    // Do not change the process-wide umask in parallel tests.
    assert_eq!(meta.permissions().mode() & 0o777 & !0o666, 0);
    fs::write(&target, b"preserve me")?;
    let directory = parent.join("directory");
    fs::create_dir(&directory)?;
    let link = parent.join("dangling");
    symlink("missing", &link)?;
    let fifo = parent.join("fifo");
    let fifo_name = std::ffi::CString::new(fifo.as_os_str().as_bytes())?;
    // SAFETY: valid NUL-terminated fixture path, no shared process state.
    rustix::fs::mkfifoat(
        rustix::fs::CWD,
        fifo_name.as_c_str(),
        rustix::fs::Mode::RUSR | rustix::fs::Mode::WUSR,
    )?;
    for existing in [&target, &directory, &link, &fifo] {
        let before = identity(existing).await?;
        assert!(
            LocalBackend
                .create_file_checked(&uri(existing)?, 0o666, expected, context())
                .await
                .is_err(),
            "occupied destination accepted: {existing:?}"
        );
        assert!(
            before.matches_observation(identity(existing).await?),
            "existing destination identity changed: {existing:?}"
        );
    }
    assert_eq!(fs::read(&target)?, b"preserve me");
    assert_eq!(fs::read_link(&link)?, Path::new("missing"));
    let absent = parent.join("absent");
    let mut wrong = expected;
    wrong.inode = wrong.inode.wrapping_add(1);
    assert!(
        matches!(
            LocalBackend.create_file_checked(&uri(&absent)?, 0o666, wrong, context()).await,
            Err(VfsError::DestinationChanged { .. })
        ),
        "stale creation parent accepted or misclassified"
    );
    let cancelled = context();
    cancelled.cancellation.cancel();
    assert!(
        matches!(
            LocalBackend.create_file_checked(&uri(&absent)?, 0o666, expected, cancelled).await,
            Err(VfsError::Cancelled)
        ),
        "cancelled file creation failed to return Cancelled"
    );
    assert!(
        matches!(
            LocalBackend.create_file_checked(&uri(&absent)?, 0o4666, expected, context()).await,
            Err(VfsError::InvalidInput(_))
        ),
        "setuid creation mode 04666 not rejected correctly"
    );
    hics_fm_test_fs::assert_absent!(absent);
    fs::rename(&parent, root.path().join("old"))?;
    fs::create_dir(&parent)?;
    assert!(
        matches!(
            LocalBackend.create_file_checked(&uri(&absent)?, 0o666, expected, context()).await,
            Err(VfsError::DestinationChanged { .. })
        ),
        "replacement parent failed to return DestinationChanged"
    );
    hics_fm_test_fs::assert_absent!(absent);
    hics_fm_test_fs::assert_absent!(root.path().join("old/absent"));
    Ok(())
}
