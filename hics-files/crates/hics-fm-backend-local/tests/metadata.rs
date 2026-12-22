//! Real metadata queries and deterministic cancellation while the blocking pool is occupied.
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{EntryKind, Follow, OpContext, StatSync, VfsBackend, VfsError};
use std::{
    ffi::OsString,
    fs,
    os::unix::{
        ffi::{OsStrExt, OsStringExt},
        fs::symlink,
    },
    time::Instant,
};

#[tokio::test]
async fn metadata_preserves_names_and_link_policy() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let raw = OsString::from_vec(vec![b'f', 0xff]);
    fs::write(dir.path().join(&raw), b"payload")?;
    symlink(&raw, dir.path().join("link"))?;
    symlink("missing", dir.path().join("broken"))?;
    let uri = |name: &std::ffi::OsStr| {
        Uri::from_absolute_bytes(dir.path().join(name).as_os_str().as_bytes())
    };
    let cx = || OpContext::new(DirGeneration(1));
    let file = LocalBackend.stat(&uri(&raw)?, Follow::NoFollow, StatSync::Refresh, cx()).await?;
    assert_eq!(file.kind, EntryKind::File);
    assert_eq!(file.size, Some(7));
    assert!(file.mode.is_some(), "regular fixture needs mode, got {file:?}");
    assert!(file.mtime.is_some(), "regular fixture needs mtime, got {file:?}");
    assert!(file.local_identity.is_some(), "regular fixture needs identity, got {file:?}");
    let link_uri = uri(std::ffi::OsStr::new("link"))?;
    let link = LocalBackend.stat(&link_uri, Follow::NoFollow, StatSync::Cached, cx()).await?;
    assert_eq!(link.kind, EntryKind::Symlink);
    assert_ne!(link.local_identity, file.local_identity);
    let target = LocalBackend.stat(&link_uri, Follow::Follow, StatSync::Cached, cx()).await?;
    assert_eq!(target.local_identity, file.local_identity);
    let batch = hics_fm_vfs::stat_batch(
        std::sync::Arc::new(LocalBackend),
        vec![link_uri.clone(), uri(&raw)?],
        Follow::NoFollow,
        StatSync::Cached,
        cx(),
        std::num::NonZeroUsize::new(2).ok_or("nonzero concurrency")?,
    )
    .await?;
    assert_eq!(batch.len(), 2);
    assert_eq!(batch[0].kind, EntryKind::Symlink);
    assert_eq!(batch[0].local_identity, link.local_identity);
    assert_eq!(batch[1].local_identity, file.local_identity);
    assert_eq!(batch[1].size, Some(7));

    let broken_uri = uri(std::ffi::OsStr::new("broken"))?;
    assert_eq!(
        LocalBackend.stat(&broken_uri, Follow::NoFollow, StatSync::Cached, cx()).await?.kind,
        EntryKind::Symlink
    );
    assert!(
        matches!(
            LocalBackend.stat(&broken_uri, Follow::Follow, StatSync::Cached, cx()).await,
            Err(VfsError::NotFound { .. })
        ),
        "following broken link {broken_uri} should return NotFound"
    );
    let root = LocalBackend
        .stat(&Uri::from_absolute_bytes(b"/")?, Follow::NoFollow, StatSync::Cached, cx())
        .await?;
    assert_eq!(root.kind, EntryKind::Directory);
    let trailing = Uri::from_absolute_bytes(format!("{}/", dir.path().display()).as_bytes())?;
    assert_eq!(
        LocalBackend.stat(&trailing, Follow::NoFollow, StatSync::Cached, cx()).await?.kind,
        EntryKind::Directory
    );
    Ok(())
}

#[tokio::test]
async fn metadata_rejects_cancelled_and_expired_contexts() -> Result<(), Box<dyn std::error::Error>>
{
    let uri = Uri::from_absolute_bytes(b"/")?;
    let cancelled = OpContext::new(DirGeneration(1));
    cancelled.cancellation.cancel();
    assert!(
        matches!(
            LocalBackend.stat(&uri, Follow::NoFollow, StatSync::Cached, cancelled).await,
            Err(VfsError::Cancelled)
        ),
        "cancelled root stat must return Cancelled"
    );
    let mut expired = OpContext::new(DirGeneration(2));
    expired.deadline = Some(Instant::now());
    assert!(
        matches!(
            LocalBackend.stat(&uri, Follow::NoFollow, StatSync::Cached, expired).await,
            Err(VfsError::Timeout)
        ),
        "expired root stat must return Timeout"
    );
    Ok(())
}

#[test]
fn cancellation_and_drop_while_worker_is_queued() -> Result<(), Box<dyn std::error::Error>> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(1)
        .build()?;
    runtime.block_on(async {
        let (release, wait) = std::sync::mpsc::channel::<()>();
        let (started, ready) = tokio::sync::oneshot::channel();
        let blocker = tokio::task::spawn_blocking(move || {
            let _ = started.send(());
            let _ = wait.recv();
        });
        ready.await?;
        let uri = Uri::from_absolute_bytes(b"/")?;
        let parent = OpContext::new(DirGeneration(3));
        let mut query = LocalBackend.stat(&uri, Follow::NoFollow, StatSync::Cached, parent.clone());
        std::future::poll_fn(|context| {
            assert!(
                query.as_mut().poll(context).is_pending(),
                "queued query should remain pending before cancellation"
            );
            std::task::Poll::Ready(())
        })
        .await;
        parent.cancellation.cancel();
        assert!(
            matches!(query.await, Err(VfsError::Cancelled)),
            "cancel queued query without running it"
        );

        let independent = OpContext::new(DirGeneration(4));
        let mut dropped =
            LocalBackend.stat(&uri, Follow::NoFollow, StatSync::Cached, independent.clone());
        std::future::poll_fn(|context| {
            assert!(
                dropped.as_mut().poll(context).is_pending(),
                "owner-drop case must first reach pending state"
            );
            std::task::Poll::Ready(())
        })
        .await;
        drop(dropped);
        assert!(
            !independent.cancellation.is_cancelled(),
            "dropping query must not cancel an independent token"
        );
        drop(release);
        blocker.await?;
        Ok::<(), Box<dyn std::error::Error>>(())
    })?;
    Ok(())
}

/// REQ-META-038: a statx field is trusted only when `stx_mask` says it was returned.
///
/// A field that is merely zero must not be mistaken for a real `btime` of the epoch.
#[tokio::test]
async fn an_absent_btime_is_absent_not_zero() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("probe");
    fs::write(&path, b"x")?;
    let uri = Uri::from_absolute_bytes(dir.path().as_os_str().as_bytes())?;
    let context = OpContext::new(DirGeneration(1));
    let meta = LocalBackend
        .stat(&uri_child(&uri, "probe")?, Follow::NoFollow, StatSync::Refresh, context)
        .await;
    let meta = match meta {
        Ok(meta) => meta,
        // A filesystem that cannot answer at all is not a failure of the policy.
        Err(error) => {
            hics_fm_core::test_support::skipped(
                "an_absent_btime_is_absent_not_zero",
                &format!("statx did not answer on this filesystem ({error})"),
            );
            return Ok(());
        },
    };
    // Never produce a zero-valued field: a `Some(0)` would render as 1970 in the
    // properties dialog. Either the filesystem reports a real time, or the field is None.
    assert!(
        meta.btime.is_none_or(|time| time.sec > 0),
        "a btime of the epoch is a missing field reported as zero: {meta:?}"
    );
    // Check the returned mask rather than assuming a particular filesystem policy.
    if meta.mask & libc::STATX_BTIME == 0 {
        assert!(meta.btime.is_none(), "an unreported btime must be None, not zero: {meta:?}");
    } else {
        hics_fm_core::test_support::skipped(
            "an_absent_btime_is_absent_not_zero: absent-field branch",
            "disk fixture reports birth time; absent-field branch was not exercised",
        );
        assert!(
            meta.btime.is_some_and(|time| time.sec > 0),
            "a reported btime is a real instant: {meta:?}"
        );
    }
    // A field that is present in the mask and zero-valued is impossible: the kernel either
    // fills it or does not set the bit, which is why masking is the right test.
    assert!(meta.mtime.is_some(), "the modification time is always reported");
    Ok(())
}

/// Build a child URI the way the backend does.
fn uri_child(parent: &Uri, name: &str) -> Result<Uri, Box<dyn std::error::Error>> {
    let mut bytes = parent.local_bytes().to_vec();
    if !bytes.ends_with(b"/") {
        bytes.push(b'/');
    }
    bytes.extend_from_slice(name.as_bytes());
    Ok(Uri::from_absolute_bytes(&bytes)?)
}

/// REQ-META-028: the counted total is exact, unlike the link-count heuristic, and the
/// heuristic is indeed a lower bound for the same directory.
#[tokio::test]
async fn counting_entries_is_exact_and_the_heuristic_is_a_bound()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    // Three files and two subdirectories: nine entries would be wrong, five is right.
    for name in ["a.txt", "b.txt", "c.txt"] {
        fs::write(dir.path().join(name), b"x")?;
    }
    fs::create_dir(dir.path().join("one"))?;
    fs::create_dir(dir.path().join("two"))?;
    let uri = Uri::from_absolute_bytes(dir.path().as_os_str().as_bytes())?;
    let context = OpContext::new(DirGeneration(1));
    let counted = LocalBackend.count_entries(&uri, context.clone()).await?;
    assert_eq!(counted, 5, "the count covers files and subdirectories alike");

    // Read the real link count independently: btrfs reports 1 for directories,
    // so the nlink - 2 heuristic is unavailable there, even after a full stat.
    use std::os::unix::fs::MetadataExt;
    let actual_nlink = u32::try_from(fs::metadata(dir.path())?.nlink())?;
    let meta = LocalBackend.stat(&uri, Follow::NoFollow, StatSync::Cached, context).await?;
    assert_ne!(meta.mask & libc::STATX_NLINK, 0, "a directory stat must report nlink");
    assert_eq!(meta.nlink, Some(actual_nlink), "preserve the filesystem's real link count");
    let bound = hics_fm_core::EntryCount::from_nlink(actual_nlink);
    if actual_nlink >= 2 {
        let bound = bound.ok_or("a usable link count must produce a lower bound")?;
        assert!(bound.lower() <= counted, "the heuristic never overstates the total");
        assert_eq!(bound.lower(), 2, "only subdirectories add a link");
        assert!(bound.is_lower_bound(), "so it must be shown with a plus");
    } else {
        assert_eq!(bound, None, "an unusable link count must not fabricate an estimate");
    }
    assert_eq!(
        hics_fm_core::EntryCount::best(Some(counted), meta.nlink),
        Some(hics_fm_core::EntryCount::Exact(5)),
        "the exact count wins regardless of filesystem link-count semantics"
    );
    Ok(())
}

/// REQ-META-029/030: a directory tree's occupied size counts a hard-linked inode once and
/// descends into subdirectories.
#[tokio::test]
async fn a_tree_size_counts_each_inode_once() -> Result<(), Box<dyn std::error::Error>> {
    use std::os::unix::fs::MetadataExt;
    let root = tempfile::tempdir()?;
    let tree = root.path().join("tree");
    fs::create_dir(&tree)?;
    fs::create_dir(tree.join("nested"))?;
    let payload = vec![9u8; 64 * 1024];
    fs::write(tree.join("a.bin"), &payload)?;
    fs::hard_link(tree.join("a.bin"), tree.join("nested/b.bin"))?;
    fs::write(tree.join("nested/c.bin"), &payload)?;

    let uri = Uri::from_absolute_bytes(tree.as_os_str().as_bytes())?;
    let context = OpContext::new(DirGeneration(1));
    let tally = LocalBackend.directory_size(&uri, context).await?;

    // Three files, four entries (two directories and two distinct inodes of payload):
    // a naive sum would report three payloads, the deduplicated one reports two.
    let one_payload = std::fs::metadata(tree.join("a.bin"))?.blocks() * 512;
    let second_payload = std::fs::metadata(tree.join("nested/c.bin"))?.blocks() * 512;
    // Only the descendant directory counts; the starting folder is not its own entry.
    let directories = std::fs::metadata(tree.join("nested"))?.blocks() * 512;
    assert_eq!(tally.duplicates(), 1, "the hard link is seen but not recounted");
    assert_eq!(
        tally.allocated(),
        one_payload + second_payload + directories,
        "occupied bytes count each inode once"
    );
    // The logical sum follows the same rule and includes each *descendant* directory's own
    // size. The root the walk started from is not one of its own entries, so its size is
    // not part of the total — which is what "the size of this folder's contents" means.
    let directories_logical = std::fs::metadata(tree.join("nested"))?.size();
    assert_eq!(
        tally.logical(),
        2 * payload.len() as u64 + directories_logical,
        "the hard link's second name adds no logical bytes"
    );
    Ok(())
}

#[tokio::test]
async fn shared_backend_crosses_threads_with_independent_contexts()
-> Result<(), Box<dyn std::error::Error>> {
    use std::sync::Arc;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("shared");
    fs::write(&path, b"payload")?;
    let target = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
    let backend: Arc<dyn VfsBackend> = Arc::new(LocalBackend);
    let request = |generation, cancel| {
        let backend = Arc::clone(&backend);
        let target = target.clone();
        let runtime = tokio::runtime::Handle::current();
        tokio::task::spawn_blocking(move || {
            let context = OpContext::new(DirGeneration(generation));
            if cancel {
                context.cancellation.cancel();
            }
            runtime.block_on(backend.stat(&target, Follow::NoFollow, StatSync::Refresh, context))
        })
    };
    let cancelled = request(1, true);
    let live = request(2, false);
    let failed = cancelled.await.map_err(|_| "cancelled worker panicked")?;
    let file = live.await.map_err(|_| "live worker panicked")??;
    assert!(
        matches!(failed, Err(VfsError::Cancelled)),
        "cancelled metadata request should report Cancelled"
    );
    assert_eq!(file.size, Some(7));
    assert_eq!(Arc::strong_count(&backend), 1);
    assert_eq!(fs::read(path)?, b"payload");
    Ok(())
}

#[tokio::test]
async fn size_walk_cancels_and_never_counts_a_link_target() -> Result<(), Box<dyn std::error::Error>>
{
    use std::os::unix::fs::MetadataExt;
    let root = tempfile::tempdir()?;
    let folder = root.path().join("folder");
    fs::create_dir(&folder)?;
    fs::write(root.path().join("outside"), vec![1; 65536])?;
    symlink("../outside", folder.join("link"))?;
    symlink(".", folder.join("loop"))?;
    symlink("folder", root.path().join("alias"))?;
    let uri = Uri::from_absolute_bytes(folder.as_os_str().as_bytes())?;
    let alias = Uri::from_absolute_bytes(root.path().join("alias").as_os_str().as_bytes())?;
    let context = OpContext::new(DirGeneration(1));
    let cancelled = context.child();
    cancelled.cancellation.cancel();
    assert!(
        matches!(LocalBackend.directory_size(&uri, cancelled).await, Err(VfsError::Cancelled)),
        "pre-cancelled size walk for {uri} must not yield a total"
    );
    let context = OpContext::new(DirGeneration(2));
    assert!(
        LocalBackend.directory_size(&alias, context.child()).await.is_err(),
        "size walk must reject a symlink as root: {alias}"
    );
    let tally = LocalBackend.directory_size(&uri, context).await?;
    assert_eq!(tally.entries(), 2);
    let links = fs::symlink_metadata(folder.join("link"))?.blocks()
        + fs::symlink_metadata(folder.join("loop"))?.blocks();
    assert_eq!(tally.allocated(), links * 512);
    Ok(())
}
