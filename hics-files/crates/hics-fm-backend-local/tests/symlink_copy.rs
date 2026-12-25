//! Real literal symlink copy, referent preservation and boundary refusal.
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{
    CopyFileOptions, CopyPause, Follow, OpContext, PauseStatus, StatSync, StatxLike,
    SymlinkCopyOptions, VfsBackend, VfsError,
};
use std::{
    os::unix::{
        ffi::OsStrExt,
        fs::{MetadataExt, PermissionsExt, symlink},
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
async fn stat(path: &Path) -> Result<StatxLike, VfsError> {
    LocalBackend
        .stat(
            &uri(path).map_err(|e| VfsError::InvalidInput(e.to_string()))?,
            Follow::NoFollow,
            StatSync::Refresh,
            context(),
        )
        .await
}
fn policy() -> CopyFileOptions {
    let mut flags = CopyFileOptions::private_data();
    flags.preserve_times = true;
    flags.preserve_xattrs = true;
    flags.strict_durability = true;
    flags.preserve_mode = true;
    flags.preserve_acl = true;
    flags
}
#[tokio::test]
async fn preserves_literal_raw_broken_absolute_and_cyclic_link_text_times_without_touching_referent()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let victim = root.path().join("victim");
    std::fs::write(&victim, b"untouched")?;
    std::fs::set_permissions(&victim, std::fs::Permissions::from_mode(0o600))?;
    let before = std::fs::metadata(&victim)?;
    let absolute = victim.as_os_str().as_bytes().to_vec();
    for (index, text) in
        [b"../missing-\xff\n".to_vec(), absolute, b"self-2".to_vec()].into_iter().enumerate()
    {
        let source = root.path().join(format!("self-{index}"));
        let target = root
            .path()
            .join(std::ffi::OsStr::from_bytes(format!("copied-{index}-").as_bytes()))
            .with_extension(std::ffi::OsStr::from_bytes(b"raw-\xff\n"));
        symlink(std::ffi::OsStr::from_bytes(&text), &source)?;
        let times = rustix::fs::Timestamps {
            last_access: rustix::fs::Timespec { tv_sec: 1000, tv_nsec: 123456789 },
            last_modification: rustix::fs::Timespec { tv_sec: 2000, tv_nsec: 987654321 },
        };
        rustix::fs::utimensat(
            rustix::fs::CWD,
            &source,
            &times,
            rustix::fs::AtFlags::SYMLINK_NOFOLLOW,
        )?;
        let captured = stat(&source).await?;
        let parent = stat(root.path()).await?.local_identity.ok_or("parent")?;
        let options = SymlinkCopyOptions::from_source(&captured, parent, policy())?;
        let receipt =
            LocalBackend.copy_symlink(&uri(&source)?, &uri(&target)?, options, context()).await?;
        let actual = stat(&target).await?;
        assert_eq!(actual.kind, hics_fm_vfs::EntryKind::Symlink);
        assert_eq!(actual.atime, captured.atime);
        assert_eq!(actual.mtime, captured.mtime);
        assert_eq!(receipt.link_bytes, text.len() as u64);
        assert_eq!(actual.local_identity, Some(receipt.identity));
        assert_ne!(actual.local_identity, captured.local_identity);
        assert_eq!(std::fs::read_link(&target)?.as_os_str().as_bytes(), text);
        assert!(
            matches!(LocalBackend.copy_symlink(&uri(&source)?,&uri(&target)?,options,context()).await,Err(VfsError::Io{source,..}) if source.kind()==std::io::ErrorKind::AlreadyExists),
            "existing link victim not protected"
        );
    }
    let after = std::fs::metadata(&victim)?;
    assert_eq!(after.mode(), before.mode());
    assert_eq!(after.mtime(), before.mtime());
    assert_eq!(after.mtime_nsec(), before.mtime_nsec());
    assert_eq!(after.atime(), before.atime());
    assert_eq!(after.atime_nsec(), before.atime_nsec());
    assert_eq!(after.ctime(), before.ctime());
    assert_eq!(after.ctime_nsec(), before.ctime_nsec());
    assert_eq!(std::fs::read(victim)?, b"untouched");
    Ok(())
}
#[tokio::test]
async fn source_parent_replacement_existing_victim_and_malformed_policy_never_publish_or_modify()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let source = root.path().join("source");
    let parent = root.path().join("parent");
    std::fs::create_dir(&parent)?;
    symlink("missing", &source)?;
    let target = parent.join("target");
    let expected_parent = stat(&parent).await?.local_identity.ok_or("parent")?;
    let options =
        SymlinkCopyOptions::from_source(&stat(&source).await?, expected_parent, policy())?;
    let mut invalid = options;
    invalid.mtime = Some(hics_fm_vfs::Timestamp { sec: 0, nsec: 1_000_000_000 });
    assert!(
        matches!(
            LocalBackend.copy_symlink(&uri(&source)?, &uri(&target)?, invalid, context()).await,
            Err(VfsError::InvalidInput(_))
        ),
        "mtime with one billion nanoseconds was not rejected as InvalidInput"
    );
    let cancelled = context();
    cancelled.cancellation.cancel();
    assert!(
        matches!(
            LocalBackend.copy_symlink(&uri(&source)?, &uri(&target)?, options, cancelled).await,
            Err(VfsError::Cancelled)
        ),
        "cancelled link copy failed to return Cancelled"
    );
    std::fs::rename(&source, root.path().join("old"))?;
    symlink("replacement", &source)?;
    assert!(
        matches!(
            LocalBackend.copy_symlink(&uri(&source)?, &uri(&target)?, options, context()).await,
            Err(VfsError::SourceChanged { .. })
        ),
        "replaced symlink failed to return SourceChanged"
    );
    let options =
        SymlinkCopyOptions::from_source(&stat(&source).await?, expected_parent, policy())?;
    std::fs::rename(&parent, root.path().join("old-parent"))?;
    std::fs::create_dir(&parent)?;
    assert!(
        matches!(
            LocalBackend.copy_symlink(&uri(&source)?, &uri(&target)?, options, context()).await,
            Err(VfsError::DestinationChanged { .. })
        ),
        "parent replacement returned wrong outcome"
    );
    hics_fm_test_fs::assert_absent!(target, "new parent received link");
    hics_fm_test_fs::assert_absent!(
        root.path().join("old-parent/target"),
        "old parent received link"
    );
    let expected_parent = stat(&parent).await?.local_identity.ok_or("parent")?;
    let options =
        SymlinkCopyOptions::from_source(&stat(&source).await?, expected_parent, policy())?;
    std::fs::write(&target, b"keep")?;
    assert!(
        LocalBackend
            .copy_symlink(&uri(&source)?, &uri(&target)?, options, context())
            .await
            .is_err(),
        "unsafe link copy succeeded at {target:?}"
    );
    assert_eq!(std::fs::read(&target)?, b"keep");
    Ok(())
}
#[tokio::test(start_paused = true)]
async fn paused_link_creation_resumes_or_cancels_without_following_any_target()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let source = root.path().join("source");
    symlink("outside/missing", &source)?;
    let parent = stat(root.path()).await?.local_identity.ok_or("parent")?;
    for cancel in [false, true] {
        let options = SymlinkCopyOptions::from_source(&stat(&source).await?, parent, policy())?;
        let target = root.path().join(if cancel { "cancelled" } else { "resumed" });
        let pause = Arc::new(CopyPause::default());
        pause.request(true);
        let mut changes = pause.subscribe();
        let mut request = context();
        request.copy_pause = Some(pause.clone());
        let from = uri(&source)?;
        let to = uri(&target)?;
        let scope = request.clone();
        let work =
            tokio::spawn(
                async move { LocalBackend.copy_symlink(&from, &to, options, scope).await },
            );
        while changes.borrow_and_update().status() != PauseStatus::Paused {
            tokio::time::timeout(std::time::Duration::from_secs(5), changes.changed()).await??;
        }
        hics_fm_test_fs::assert_absent!(target, "paused link copy published before resume");
        if cancel {
            request.cancellation.cancel();
            assert!(
                matches!(
                    tokio::time::timeout(std::time::Duration::from_secs(5), work).await??,
                    Err(VfsError::Cancelled)
                ),
                "paused symlink copy did not cancel cleanly"
            );
            hics_fm_test_fs::assert_absent!(target, "cancelled symlink copy left a destination");
        } else {
            pause.request(false);
            tokio::time::timeout(std::time::Duration::from_secs(5), work).await???;
            assert_eq!(std::fs::read_link(target)?, Path::new("outside/missing"));
        }
    }
    Ok(())
}
