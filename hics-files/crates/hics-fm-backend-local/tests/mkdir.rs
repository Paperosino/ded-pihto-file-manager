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
    assert!(child.is_dir());
    assert_eq!(fs::metadata(&child)?.permissions().mode() & 0o777, 0o700);
    let result = LocalBackend.mkdir(&uri(&child)?, 0o700, context()).await;
    assert!(
        matches!(result, Err(VfsError::Io { source, .. }) if source.kind() == std::io::ErrorKind::AlreadyExists)
    );
    let file = directory.path().join("existing-file");
    fs::write(&file, b"retain me")?;
    assert!(LocalBackend.mkdir(&uri(&file)?, 0o700, context()).await.is_err());
    assert_eq!(fs::read(&file)?, b"retain me");
    let link = directory.path().join("existing-link");
    symlink(&child, &link)?;
    assert!(LocalBackend.mkdir(&uri(&link)?, 0o700, context()).await.is_err());
    assert_eq!(fs::read_link(&link)?, child);
    let nested = directory.path().join("missing/child");
    assert!(matches!(
        LocalBackend.mkdir(&uri(&nested)?, 0o700, context()).await,
        Err(VfsError::NotFound { .. })
    ));
    assert!(!directory.path().join("missing").exists());
    Ok(())
}

#[tokio::test]
async fn rejects_reserved_leaf_modes_and_cancelled_requests_without_mutation()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    for suffix in ["/", "/.", "/.."] {
        let path = format!("{}{suffix}", directory.path().display());
        let target = Uri::from_absolute_bytes(path.as_bytes())?;
        assert!(matches!(
            LocalBackend.mkdir(&target, 0o700, context()).await,
            Err(VfsError::InvalidInput(_))
        ));
    }
    let child = directory.path().join("not-created");
    assert!(matches!(
        LocalBackend.mkdir(&uri(&child)?, 0o4777, context()).await,
        Err(VfsError::InvalidInput(_))
    ));
    let cancelled = context();
    cancelled.cancellation.cancel();
    assert!(matches!(
        LocalBackend.mkdir(&uri(&child)?, 0o700, cancelled).await,
        Err(VfsError::Cancelled)
    ));
    let mut expired = context();
    expired.deadline = Some(Instant::now());
    assert!(matches!(
        LocalBackend.mkdir(&uri(&child)?, 0o700, expired).await,
        Err(VfsError::Timeout)
    ));
    assert!(!child.exists());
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
    assert!(observed.matches_observation(actual));
    assert_eq!(fs::metadata(&child)?.permissions().mode() & 0o777, 0o700);
    assert!(matches!(LocalBackend.mkdir_checked(&uri(&child)?, 0o700, expected, context()).await,
        Err(VfsError::Io { source, .. }) if source.kind()==std::io::ErrorKind::AlreadyExists));
    let absent = parent.join("absent");
    assert!(matches!(
        LocalBackend.mkdir_checked(&uri(&absent)?, 0o4777, expected, context()).await,
        Err(VfsError::InvalidInput(_))
    ));
    let cancelled = context();
    cancelled.cancellation.cancel();
    assert!(matches!(
        LocalBackend.mkdir_checked(&uri(&absent)?, 0o700, expected, cancelled).await,
        Err(VfsError::Cancelled)
    ));
    fs::rename(&parent, root.path().join("old"))?;
    fs::create_dir(&parent)?;
    assert!(matches!(
        LocalBackend.mkdir_checked(&uri(&absent)?, 0o700, expected, context()).await,
        Err(VfsError::DestinationChanged { .. })
    ));
    assert!(!absent.exists() && !root.path().join("old/absent").exists());
    let other = root.path().join("other");
    fs::create_dir(&other)?;
    fs::remove_dir(&parent)?;
    symlink(&other, &parent)?;
    assert!(matches!(
        LocalBackend.mkdir_checked(&uri(&absent)?, 0o700, expected, context()).await,
        Err(VfsError::DestinationChanged { .. })
    ));
    assert!(fs::read_dir(other)?.next().is_none());
    Ok(())
}
#[tokio::test]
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
    assert!(!parent.join("child").exists());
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
    assert!(observed.matches_observation(actual));
    Ok(())
}
