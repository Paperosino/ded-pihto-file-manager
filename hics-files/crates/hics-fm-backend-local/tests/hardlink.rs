//! Real checked regular-file hard-link creation and refusal boundaries.
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{
    CopyPause, Follow, LocalIdentity, OpContext, PauseStatus, StatSync, VfsBackend, VfsError,
};
use std::{
    os::unix::{
        ffi::OsStrExt,
        fs::{MetadataExt, symlink},
    },
    path::Path,
    sync::Arc,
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
async fn raw_link_shares_inode_and_refuses_every_existing_target_without_following_source_links()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let source = root.path().join("source");
    std::fs::write(&source, b"payload")?;
    let target = root.path().join(std::ffi::OsStr::from_bytes(b"linked-\xff\n"));
    let expected = identity(&source).await?;
    let parent = identity(root.path()).await?;
    let observed =
        LocalBackend.hard_link(&uri(&source)?, &uri(&target)?, expected, parent, context()).await?;
    assert!(
        expected.matches_observation(observed),
        "hard link identity {observed:?} differs from {expected:?}"
    );
    assert_eq!(std::fs::metadata(&source)?.ino(), std::fs::metadata(&target)?.ino());
    assert_eq!(std::fs::metadata(&source)?.nlink(), 2);
    let existing = root.path().join("existing");
    std::fs::write(&existing, b"keep")?;
    let link = root.path().join("existing-link");
    symlink("missing", &link)?;
    let directory = root.path().join("directory");
    std::fs::create_dir(&directory)?;
    for target in [&target, &existing, &link, &directory] {
        assert!(
            matches!(LocalBackend.hard_link(&uri(&source)?,&uri(target)?,expected,parent,context()).await,
            Err(VfsError::Io {source,..}) if source.kind()==std::io::ErrorKind::AlreadyExists),
            "occupied hard link target misclassified: {target:?}"
        );
    }
    assert_eq!(std::fs::read(&existing)?, b"keep");
    assert_eq!(std::fs::read_link(&link)?, Path::new("missing"));
    let source_link = root.path().join("source-link");
    symlink("source", &source_link)?;
    assert!(
        matches!(
            LocalBackend
                .hard_link(
                    &uri(&source_link)?,
                    &uri(&root.path().join("no-link"))?,
                    expected,
                    parent,
                    context()
                )
                .await,
            Err(VfsError::Unsupported { .. })
        ),
        "symlink source accepted as hardlink input"
    );
    hics_fm_test_fs::assert_absent!(root.path().join("no-link"));
    Ok(())
}
#[tokio::test]
async fn changed_source_parent_and_cancelled_request_never_publish()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let source = root.path().join("source");
    let parent = root.path().join("parent");
    std::fs::create_dir(&parent)?;
    std::fs::write(&source, b"original")?;
    let expected = identity(&source).await?;
    let expected_parent = identity(&parent).await?;
    let target = parent.join("target");
    let cancelled = context();
    cancelled.cancellation.cancel();
    assert!(
        matches!(
            LocalBackend
                .hard_link(&uri(&source)?, &uri(&target)?, expected, expected_parent, cancelled)
                .await,
            Err(VfsError::Cancelled)
        ),
        "cancelled hard link failed to return Cancelled"
    );
    std::fs::rename(&source, root.path().join("retained"))?;
    std::fs::write(&source, b"replacement")?;
    assert!(
        matches!(
            LocalBackend
                .hard_link(&uri(&source)?, &uri(&target)?, expected, expected_parent, context())
                .await,
            Err(VfsError::SourceChanged { .. })
        ),
        "hard link failed to report SourceChanged"
    );
    let expected = identity(&source).await?;
    std::fs::rename(&parent, root.path().join("old-parent"))?;
    std::fs::create_dir(&parent)?;
    assert!(
        matches!(
            LocalBackend
                .hard_link(&uri(&source)?, &uri(&target)?, expected, expected_parent, context())
                .await,
            Err(VfsError::DestinationChanged { .. })
        ),
        "hard link failed to report DestinationChanged"
    );
    hics_fm_test_fs::assert_absent!(target);
    hics_fm_test_fs::assert_absent!(root.path().join("old-parent/target"));
    assert_eq!(std::fs::read(source)?, b"replacement");
    Ok(())
}
#[tokio::test(start_paused = true)]
async fn pause_requires_resume_and_cancellation_wakes_before_publication()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let source = root.path().join("source");
    std::fs::write(&source, b"payload")?;
    let expected = identity(&source).await?;
    let parent = identity(root.path()).await?;
    for cancel in [false, true] {
        let pause = Arc::new(CopyPause::default());
        pause.request(true);
        let mut changes = pause.subscribe();
        let mut request = context();
        request.copy_pause = Some(pause.clone());
        let from = uri(&source)?;
        let to = root.path().join(if cancel { "cancelled" } else { "resumed" });
        let target = uri(&to)?;
        let worker_request = request.clone();
        let worker = tokio::spawn(async move {
            LocalBackend.hard_link(&from, &target, expected, parent, worker_request).await
        });
        while changes.borrow_and_update().status() != PauseStatus::Paused {
            tokio::time::timeout(std::time::Duration::from_secs(5), changes.changed()).await??;
        }
        hics_fm_test_fs::assert_absent!(to);
        if cancel {
            request.cancellation.cancel();
            assert!(
                matches!(
                    tokio::time::timeout(std::time::Duration::from_secs(5), worker).await??,
                    Err(VfsError::Cancelled)
                ),
                "paused hard link worker returned wrong outcome after wakeup"
            );
        } else {
            pause.request(false);
            tokio::time::timeout(std::time::Duration::from_secs(5), worker).await???;
            assert!(
                std::fs::symlink_metadata(&to)?.is_file(),
                "resumed hard link not a regular file: {to:?}"
            );
        }
    }
    Ok(())
}
