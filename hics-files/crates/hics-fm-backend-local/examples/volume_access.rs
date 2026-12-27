//! Test read-only error classification and live loss notifications in a private namespace.
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, EntryId, EntryName, Uri};
use hics_fm_vfs::{
    DirEntry, EntryKind, Follow, OpContext, StatSync, VfsBackend, VfsError, mounts, view_cache,
};
use std::{os::unix::ffi::OsStrExt, path::PathBuf, time::Duration};
fn context() -> OpContext {
    OpContext::new(DirGeneration(1))
}
#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = PathBuf::from(std::env::args_os().nth(1).ok_or("missing fixture")?);
    let uri = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
    let target = Uri::from_absolute_bytes(path.join("new").as_os_str().as_bytes())?;
    let space = LocalBackend.filesystem_space(&uri, context()).await?;
    assert!(space.read_only, "did not report MS_RDONLY");
    let result = LocalBackend.mkdir(&target, 0o700, context()).await;
    assert!(
        matches!(result,Err(VfsError::ReadOnly{uri,source}) if uri==target && source.raw_os_error()==Some(libc::EROFS)),
        "missing EROFS"
    );
    println!("PASS mount read-only");
    let mut first = mounts::VolumeWatch::subscribe(&uri).await.ok_or("no mount")?;
    let mut second = mounts::VolumeWatch::subscribe(&target).await.ok_or("no descendant")?;
    let mut host =
        mounts::VolumeWatch::subscribe(&Uri::parse("file:///")?).await.ok_or("no root")?;
    let (send, ready) = tokio::sync::oneshot::channel();
    let monitor = tokio::spawn(hics_fm_backend_local::monitor_namespace(Some(send)));
    tokio::time::timeout(Duration::from_secs(5), ready).await??;
    // Exercise the real procfs reader (no install_mount_reader). Even on new
    // kernels these mountinfo records contain reusable row IDs only.
    let plan = mounts::MountPlan::load().await;
    let legacy = plan.at(&path).ok_or("missing bind record")?;
    assert_eq!(legacy.point, path, "fixture did not resolve to the bind");
    assert_eq!(legacy.key.unique, None, "test requires a legacy mount table");
    let file = Uri::from_absolute_bytes(path.join("marker").as_os_str().as_bytes())?;
    let stat = LocalBackend.stat(&file, Follow::NoFollow, StatSync::Cached, context()).await?;
    let mut row = DirEntry::new(EntryId(1), EntryName::new(b"marker".to_vec())?, EntryKind::File);
    row.apply_observation(&stat);
    // Simulate only the missing optional statx field. The namespace change,
    // underlying file, device, inode and both filesystem_space reads are real.
    row.local_identity.as_mut().ok_or("marker identity missing")?.mount_id = None;
    let ticket = view_cache::generation();
    let publish = || view_cache::publish(ticket, &uri, "name", std::slice::from_ref(&row));
    let preview = || view_cache::preview(&uri, "name", false, false);
    publish();
    assert!(preview().is_some(), "directory cache was not warm before umount");
    view_cache::display_space(&uri, async { Ok(space) }).await?;
    let warm =
        view_cache::display_space(&uri, async { Err(VfsError::NotFound { uri: uri.clone() }) })
            .await?;
    assert!(warm.read_only, "lost read-only bit before umount");
    mounts::mark(legacy.key.mount, Some(mounts::MountIssue::Stale));
    assert_eq!(
        mounts::issue(legacy.key.mount),
        Some(mounts::MountIssue::Stale),
        "missing initial mount issue"
    );
    // The listener reloads the table on initial registration and after kernel notification.
    let status = std::process::Command::new("umount").arg(&path).status()?;
    if !status.success() {
        return Err("umount failed".into());
    }
    tokio::time::timeout(Duration::from_secs(5), async {
        tokio::join!(first.detached(), second.detached());
    })
    .await?;
    assert!(
        tokio::time::timeout(Duration::from_millis(100), host.detached()).await.is_err(),
        "unrelated tab marked disconnected"
    );
    // Check before any fresh path lookup could incidentally reload the table.
    assert!(mounts::issue(legacy.key.mount).is_none(), "mount issue leaked after detach");
    assert_ne!(ticket, view_cache::generation(), "listener did not invalidate on umount");
    assert!(preview().is_none(), "old directory leaked into uncovered path");
    publish();
    assert!(preview().is_none(), "delayed pre-umount listing repopulated cache");
    let fresh =
        view_cache::display_space(&uri, LocalBackend.filesystem_space(&uri, context())).await?;
    assert!(!fresh.read_only, "stale MS_RDONLY after exposing writable directory");
    assert!(!path.join("marker").try_exists()?, "old marker still mounted");
    println!("PASS legacy mount cache invalidation and stale publication rejection");
    assert!(!monitor.is_finished(), "kernel monitor stopped");
    monitor.abort();
    println!("PASS detached tabs");
    Ok(())
}
