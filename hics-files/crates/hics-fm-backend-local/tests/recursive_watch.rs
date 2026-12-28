//! Exercise the public capability, real inotify queues and directory polling.
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{
    OpContext, PollState, RescanReason, VfsBackend, VfsError, WatchEvent, WatchMode,
    WatchSubscription,
};
use std::{
    fs,
    os::unix::{ffi::OsStrExt, fs::symlink},
    path::Path,
    time::Duration,
};
const CHANGED: WatchEvent = WatchEvent::Rescan { reason: RescanReason::Changed };

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;
async fn observe(path: &Path, mode: WatchMode) -> Result<Box<dyn WatchSubscription>> {
    let uri = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
    Ok(LocalBackend.observe(&uri, mode, OpContext::new(DirGeneration(1))).await?)
}
async fn next(w: &mut dyn WatchSubscription) -> Result<WatchEvent> {
    Ok(tokio::time::timeout(Duration::from_secs(6), w.next_event()).await??.ok_or("watch ended")?)
}

#[tokio::test(start_paused = true)]
async fn default_5000_directories_share_one_instance_and_poll_the_tail() -> Result {
    let root = tempfile::tempdir()?;
    // The only child of the root is known to be watched. Its 4998 children
    // exceed the mark budget regardless of filesystem iteration order.
    let top = root.path().join("branch");
    fs::create_dir(&top)?;
    for n in 0..4998 {
        fs::create_dir(top.join(n.to_string()))?;
    }
    let w = observe(root.path(), WatchMode::recursive(2)).await?;
    assert_eq!(w.tree_coverage(), Some((2000, 3000)));
    drop(w);
    let mut w = observe(root.path(), WatchMode::Recursive { depth: 2, max_dirs: 2 }).await?;
    assert_eq!(w.tree_coverage(), Some((2, 4998)));
    fs::write(top.join("4997/new"), b"child")?;
    assert_eq!(next(&mut *w).await?, CHANGED);
    assert_eq!(w.tree_coverage(), Some((2, 4998)));
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn new_moved_deleted_and_recreated_subtrees_respect_depth_and_links() -> Result {
    let root = tempfile::tempdir()?;
    let outside = tempfile::tempdir()?;
    let path = root.path();
    symlink(outside.path(), path.join("link"))?;
    let mut w = observe(path, WatchMode::recursive(1)).await?;
    assert_eq!(w.tree_coverage(), Some((1, 0)));
    let child = path.join(std::ffi::OsStr::from_bytes(b"raw-\xff"));
    fs::create_dir(&child)?;
    fs::create_dir(child.join("deep"))?;
    assert_eq!(next(&mut *w).await?, CHANGED);
    assert_eq!(w.tree_coverage(), Some((2, 0)));
    fs::write(outside.path().join("not-watched"), b"")?;
    fs::write(child.join("deep/ignored"), b"")?;
    assert!(
        tokio::time::timeout(Duration::from_millis(350), w.next_event()).await.is_err(),
        "removed or out-of-depth subtree woke the watcher within 350 ms"
    );
    fs::write(child.join("tracked"), b"")?;
    assert_eq!(next(&mut *w).await?, CHANGED);
    fs::rename(&child, outside.path().join("moved"))?;
    assert_eq!(next(&mut *w).await?, CHANGED);
    assert_eq!(w.tree_coverage(), Some((1, 0)));
    fs::rename(outside.path().join("moved"), &child)?;
    assert_eq!(next(&mut *w).await?, CHANGED);
    assert_eq!(w.tree_coverage(), Some((2, 0)));
    fs::remove_dir_all(&child)?;
    assert_eq!(next(&mut *w).await?, CHANGED);
    assert_eq!(w.tree_coverage(), Some((1, 0)));
    fs::create_dir(&child)?;
    assert_eq!(next(&mut *w).await?, CHANGED);
    assert_eq!(w.tree_coverage(), Some((2, 0)));
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn zero_budget_suspension_resume_and_cancellation() -> Result {
    let root = tempfile::tempdir()?;
    let uri = Uri::from_absolute_bytes(root.path().as_os_str().as_bytes())?;
    let cx = OpContext::new(DirGeneration(1));
    let mut w = LocalBackend
        .observe(&uri, WatchMode::Recursive { depth: 1, max_dirs: 0 }, cx.clone())
        .await?;
    assert_eq!(w.tree_coverage(), Some((0, 1)));
    w.set_poll_state(PollState::Suspended);
    let suspended = tokio::time::Instant::now();
    fs::create_dir(root.path().join("new"))?;
    assert!(
        tokio::time::timeout(Duration::from_millis(1100), w.next_event()).await.is_err(),
        "suspended watcher emitted an event within 1100 ms"
    );
    let elapsed = suspended.elapsed().as_millis();
    assert!((1100..=1101).contains(&elapsed), "suspension deadline fired at {elapsed} ms");
    w.touch();
    assert_eq!(next(&mut *w).await?, CHANGED);
    assert_eq!(w.tree_coverage(), Some((0, 2)));
    cx.cancellation.cancel();
    assert!(
        matches!(w.next_event().await, Err(VfsError::Cancelled)),
        "cancelled watcher did not report Cancelled on the next read"
    );
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn missing_root_returns_with_same_id_and_releases_old_subtree() -> Result {
    let parent = tempfile::tempdir()?;
    let root = parent.path().join("root");
    fs::create_dir_all(root.join("branch"))?;
    let mut w = observe(&root, WatchMode::recursive(2)).await?;
    let id = w.watch_id().ok_or("missing ID")?;
    fs::rename(&root, parent.path().join("away"))?;
    assert_eq!(next(&mut *w).await?, CHANGED);
    assert_eq!(w.tree_coverage(), Some((0, 0)));
    fs::create_dir_all(root.join("new/child"))?;
    assert_eq!(next(&mut *w).await?, CHANGED);
    assert_eq!(w.tree_coverage(), Some((3, 0)));
    assert_eq!(w.watch_id(), Some(id));
    fs::write(parent.path().join("away/branch/outside"), b"stale")?;
    assert!(
        tokio::time::timeout(Duration::from_millis(350), w.next_event()).await.is_err(),
        "old subtree woke the replacement root within 350 ms"
    );
    fs::write(root.join("new/child/inside"), b"live")?;
    assert_eq!(next(&mut *w).await?, CHANGED);
    Ok(())
}
