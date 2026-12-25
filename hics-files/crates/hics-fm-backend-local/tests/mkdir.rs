//! Real filesystem contract for single-directory creation.
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{OpContext, VfsBackend, VfsError};
use std::{
    fs,
    os::unix::{
        ffi::OsStrExt,
        fs::{PermissionsExt, symlink},
    },
    time::Instant,
};

fn uri(path: &std::path::Path) -> Result<Uri, hics_fm_core::UriError> {
    Uri::from_absolute_bytes(path.as_os_str().as_bytes())
}
fn context() -> OpContext {
    OpContext::new(DirGeneration(1))
}

#[tokio::test]
async fn creates_exact_raw_name_and_never_overwrites_or_creates_parents()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let name = std::ffi::OsStr::from_bytes(b"new \xff folder");
    let child = directory.path().join(name);
    LocalBackend.mkdir(&uri(&child)?, 0o700, context()).await?;
    assert!(child.is_dir(), "mkdir must create the exact raw-byte name");
    assert_eq!(fs::metadata(&child)?.permissions().mode() & 0o777, 0o700);
    let result = LocalBackend.mkdir(&uri(&child)?, 0o700, context()).await;
    assert!(
        matches!(result, Err(VfsError::Io { ref source, .. }) if source.kind() == std::io::ErrorKind::AlreadyExists),
        "mkdir over an existing directory must fail AlreadyExists: {result:?}"
    );
    let file = directory.path().join("existing-file");
    fs::write(&file, b"retain me")?;
    assert!(
        LocalBackend.mkdir(&uri(&file)?, 0o700, context()).await.is_err(),
        "mkdir over an existing file must be refused"
    );
    assert_eq!(fs::read(&file)?, b"retain me");
    let link = directory.path().join("existing-link");
    symlink(&child, &link)?;
    assert!(
        LocalBackend.mkdir(&uri(&link)?, 0o700, context()).await.is_err(),
        "mkdir over an existing symlink must be refused, not follow it"
    );
    assert_eq!(fs::read_link(&link)?, child);
    let nested = directory.path().join("missing/child");
    assert!(
        matches!(
            LocalBackend.mkdir(&uri(&nested)?, 0o700, context()).await,
            Err(VfsError::NotFound { .. })
        ),
        "mkdir must not create missing parents and must report NotFound"
    );
    hics_fm_test_fs::assert_absent!(
        directory.path().join("missing"),
        "no parent directory may appear"
    );
    Ok(())
}

#[tokio::test]
async fn rejects_reserved_leaf_modes_and_cancelled_requests_without_mutation()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    for suffix in ["/", "/.", "/.."] {
        let path = format!("{}{suffix}", directory.path().display());
        let target = Uri::from_absolute_bytes(path.as_bytes())?;
        assert!(
            matches!(
                LocalBackend.mkdir(&target, 0o700, context()).await,
                Err(VfsError::InvalidInput(_))
            ),
            "a name ending in {suffix} must be InvalidInput, not a syscall"
        );
    }
    let child = directory.path().join("not-created");
    assert!(
        matches!(
            LocalBackend.mkdir(&uri(&child)?, 0o4777, context()).await,
            Err(VfsError::InvalidInput(_))
        ),
        "a sticky-bit mode 0o4777 must be refused before the syscall"
    );
    let cancelled = context();
    cancelled.cancellation.cancel();
    assert!(
        matches!(
            LocalBackend.mkdir(&uri(&child)?, 0o700, cancelled).await,
            Err(VfsError::Cancelled)
        ),
        "a pre-cancelled mkdir must not create anything"
    );
    let mut expired = context();
    expired.deadline = Some(Instant::now());
    assert!(
        matches!(LocalBackend.mkdir(&uri(&child)?, 0o700, expired).await, Err(VfsError::Timeout)),
        "an expired deadline must report Timeout before creating"
    );
    hics_fm_test_fs::assert_absent!(child, "no refused mkdir may create not-created");
    Ok(())
}

#[tokio::test]
async fn checked_creation_verifies_parent_and_returns_synced_child_observation()
-> Result<(), Box<dyn std::error::Error>> {
    use hics_fm_vfs::{Follow, StatSync};
    let root = tempfile::tempdir()?;
    let parent = root.path().join("parent");
    fs::create_dir(&parent)?;
    let expected = LocalBackend
        .stat(&uri(&parent)?, Follow::NoFollow, StatSync::Refresh, context())
        .await?
        .local_identity
        .ok_or("parent")?;
    let child = parent.join(std::ffi::OsStr::from_bytes(b"raw-\xff\n"));
    let observed = LocalBackend.mkdir_checked(&uri(&child)?, 0o700, expected, context()).await?;
    let actual = LocalBackend
        .stat(&uri(&child)?, Follow::NoFollow, StatSync::Refresh, context())
        .await?
        .local_identity
        .ok_or("child")?;
    assert!(observed.matches_observation(actual), "the returned observation must match the disk");
    assert_eq!(fs::metadata(&child)?.permissions().mode() & 0o777, 0o700);
    assert!(
        matches!(LocalBackend.mkdir_checked(&uri(&child)?, 0o700, expected, context()).await,
        Err(VfsError::Io { ref source, .. }) if source.kind()==std::io::ErrorKind::AlreadyExists),
        "checked creation over an existing name must fail AlreadyExists"
    );
    let absent = parent.join("absent");
    assert!(
        matches!(
            LocalBackend.mkdir_checked(&uri(&absent)?, 0o4777, expected, context()).await,
            Err(VfsError::InvalidInput(_))
        ),
        "checked creation must refuse a reserved mode before touching the disk"
    );
    let cancelled = context();
    cancelled.cancellation.cancel();
    assert!(
        matches!(
            LocalBackend.mkdir_checked(&uri(&absent)?, 0o700, expected, cancelled).await,
            Err(VfsError::Cancelled)
        ),
        "a pre-cancelled checked mkdir must not create anything"
    );
    fs::rename(&parent, root.path().join("old"))?;
    fs::create_dir(&parent)?;
    assert!(
        matches!(
            LocalBackend.mkdir_checked(&uri(&absent)?, 0o700, expected, context()).await,
            Err(VfsError::DestinationChanged { .. })
        ),
        "a replaced parent must fail DestinationChanged: {expected:?}"
    );
    hics_fm_test_fs::assert_absent!(absent);
    hics_fm_test_fs::assert_absent!(
        root.path().join("old/absent"),
        "nothing may be created in the replacement or the old parent"
    );
    let other = root.path().join("other");
    fs::create_dir(&other)?;
    fs::remove_dir(&parent)?;
    symlink(&other, &parent)?;
    assert!(
        matches!(
            LocalBackend.mkdir_checked(&uri(&absent)?, 0o700, expected, context()).await,
            Err(VfsError::DestinationChanged { .. })
        ),
        "a parent swapped for a symlink must fail DestinationChanged"
    );
    assert!(fs::read_dir(other)?.next().is_none(), "nothing may be created behind the symlink");
    Ok(())
}
#[tokio::test(start_paused = true)]
async fn checked_parent_remains_pinned_across_pause_and_path_replacement()
-> Result<(), Box<dyn std::error::Error>> {
    use hics_fm_vfs::{CopyPause, Follow, PauseStatus, StatSync};
    use std::sync::Arc;
    let root = tempfile::tempdir()?;
    let parent = root.path().join("parent");
    fs::create_dir(&parent)?;
    let expected = LocalBackend
        .stat(&uri(&parent)?, Follow::NoFollow, StatSync::Refresh, context())
        .await?
        .local_identity
        .ok_or("parent")?;
    let child = uri(&parent.join("child"))?;
    let pause = Arc::new(CopyPause::default());
    pause.request(true);
    let mut changes = pause.subscribe();
    let mut request = context();
    request.copy_pause = Some(pause.clone());
    let pending =
        tokio::spawn(
            async move { LocalBackend.mkdir_checked(&child, 0o700, expected, request).await },
        );
    while changes.borrow_and_update().status() != PauseStatus::Paused {
        tokio::time::timeout(std::time::Duration::from_secs(5), changes.changed()).await??;
    }
    fs::rename(&parent, root.path().join("original"))?;
    fs::create_dir(&parent)?;
    fs::write(parent.join("sentinel"), b"keep")?;
    pause.request(false);
    let observed = tokio::time::timeout(std::time::Duration::from_secs(5), pending).await???;
    hics_fm_test_fs::assert_absent!(
        parent.join("child"),
        "the replacement path must not receive the child"
    );
    assert_eq!(fs::read(parent.join("sentinel"))?, b"keep");
    let actual = LocalBackend
        .stat(
            &uri(&root.path().join("original/child"))?,
            Follow::NoFollow,
            StatSync::Refresh,
            context(),
        )
        .await?
        .local_identity
        .ok_or("child")?;
    assert!(
        observed.matches_observation(actual),
        "the child must be created in the pinned original parent, not the replacement"
    );
    Ok(())
}
