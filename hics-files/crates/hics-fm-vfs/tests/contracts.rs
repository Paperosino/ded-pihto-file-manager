//! Observable VFS contracts from chapter 22, sections 6.2–6.3.
#[path = "support/fake_vfs.rs"]
mod support;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::*;
use std::{num::NonZeroUsize, sync::Arc};
use support::FakeVfs;
type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;
fn cx() -> OpContext {
    OpContext::new(DirGeneration(7))
}
fn errno(result: Result<(), VfsError>, path: &Uri, expected: i32) {
    let observed = match &result {
        Err(VfsError::NoSpace { source, uri: at, needed: None, quota: false })
            if at == path && expected == libc::ENOSPC =>
        {
            source.raw_os_error()
        },
        Err(VfsError::ReadOnly { source, uri: at }) if at == path && expected == libc::EROFS => {
            source.raw_os_error()
        },
        Err(VfsError::Io { source, uri: Some(at) })
            if at == path && !matches!(expected, libc::ENOSPC | libc::EROFS) =>
        {
            source.raw_os_error()
        },
        _ => None,
    };
    assert_eq!(observed, Some(expected), "mutation at {path}, result={result:?}");
}
#[tokio::test]
async fn c17_c19_c42_quota_and_readonly_preserve_content() -> Test {
    let root = Uri::from_absolute_bytes(b"/")?;
    let a = root.join(b"a")?;
    let b = root.join(b"b")?;
    let mut fs = FakeVfs::new(42, || 7, 5);
    fs.put(&a, b"1234", true)?;
    errno(fs.put(&a, b"", true), &a, libc::EEXIST);
    errno(fs.put(&b, b"67", true), &b, libc::ENOSPC);
    errno(fs.put(&a, b"123456", false), &a, libc::ENOSPC);
    assert_eq!(fs.read_at(&a, 0, usize::MAX)?, b"1234", "failed replace at {a}");
    assert_eq!(fs.read_at(&a, usize::MAX, 1)?, b"", "past EOF at {a}");
    assert_eq!(fs.read_at(&a, 1, 0)?, b"", "zero length at {a}");
    assert_eq!(
        fs.filesystem_space(&root, cx()).await?.available_bytes,
        1,
        "failed write consumed quota"
    );
    fs.put(&a, b"123", false)?;
    fs.put(&b, b"67", true)?;
    fs.read_only = true;
    errno(fs.put(&a, b"", false), &a, libc::EROFS);
    let s = fs.filesystem_space(&root, cx()).await?;
    assert_eq!((s.available_bytes, s.read_only), (0, true), "read-only at full quota");
    assert_eq!(fs.read_at(&a, 0, 3)?, b"123", "read-only overwrite at {a}");
    assert_eq!(fs.events.len(), 3, "failed writes emitted events: {:?}", fs.events);
    Ok(())
}
#[tokio::test]
async fn c06_c09_partial_list_cancel_and_replay() -> Test {
    let root = Uri::from_absolute_bytes(b"/")?;
    let mut runs = Vec::new();
    for _ in 0..2 {
        let tick = Arc::new(std::sync::atomic::AtomicU64::new(10));
        let mut fs =
            FakeVfs::new(77, move || tick.fetch_add(1, std::sync::atomic::Ordering::Relaxed), 30);
        for name in [b"z".as_slice(), b".hidden", b"a", b"\xff"] {
            fs.put(&root.join(name)?, b"12345", true)?
        }
        fs.partial = NonZeroUsize::new(2);
        let a = root.join(b"a")?;
        let mut output = vec![];
        for offset in [0, 2, 4] {
            output.extend_from_slice(fs.read_at(&a, offset, 5)?)
        }
        assert_eq!(output, b"12345", "short reads must resume from offset for {a}");
        let mut opts = ListOptions::default();
        opts.include_hidden = false;
        let mut listing = fs.list(&root, opts, cx())?;
        let mut observed = vec![];
        while let Some(step) = listing.next().await {
            let batch = step?;
            assert_eq!(batch.generation, DirGeneration(7), "foreign epoch in {root}");
            observed.push((
                batch.entries.into_iter().map(|e| e.name.as_bytes().to_vec()).collect::<Vec<_>>(),
                batch.complete,
            ));
        }
        listing.close().await?;
        assert_eq!(
            observed,
            vec![(vec![b"a".to_vec(), b"z".to_vec()], false), (vec![vec![255]], true)],
            "visible listing of {root}"
        );
        let context = cx();
        let mut stream = fs.list(&root, ListOptions::default(), context.clone())?;
        stream.next().await.ok_or("no first batch")??;
        context.cancellation.cancel();
        let result = stream.next().await;
        assert!(
            matches!(result, Some(Err(VfsError::Cancelled))),
            "cancel after first batch of {root}, expected Cancelled, got {result:?}"
        );
        stream.close().await?;
        assert_eq!(fs.events[0], (10, 78, root.join(b"z")?), "injected clock and seed");
        runs.push((observed, fs.events));
    }
    assert_eq!(runs[0], runs[1], "replay seed 77");
    Ok(())
}
#[tokio::test]
async fn c12_c14_c16_stat_fallback_keeps_failed_slots() -> Test {
    let root = Uri::from_absolute_bytes(b"/")?;
    let a = root.join(b"a")?;
    let gone = root.join(b"gone")?;
    let mut fs = FakeVfs::new(0, || 0, 4);
    fs.put(&a, b"abc", true)?;
    let backend: Arc<dyn VfsBackend> = Arc::new(fs);
    let missing = backend.stat(&gone, Follow::NoFollow, StatSync::Cached, cx()).await;
    assert!(
        matches!(&missing,Err(VfsError::NotFound{uri}) if uri==&gone),
        "expected NotFound for {gone}, got {missing:?}"
    );
    let results = statx_batch(
        backend,
        vec![a.clone(), gone.clone(), a],
        Follow::NoFollow,
        StatSync::Cached,
        cx(),
        NonZeroUsize::new(2).ok_or("zero concurrency")?,
    )
    .await?;
    assert!(
        matches!(results.as_slice(),[Ok(left),Err(VfsError::NotFound{uri}),Ok(right)] if uri==&gone && left.size==Some(3)&&right.size==left.size),
        "expected [3, missing {gone}, 3], got {results:?}"
    );
    Ok(())
}

#[test]
fn diagnostic_code_preserves_location_and_native_io_cause() -> Test {
    use std::{error::Error, io};
    let uri = Uri::from_absolute_bytes(b"/file")?;
    let error = VfsError::from_io(io::Error::from_raw_os_error(libc::EIO), &uri);
    assert_eq!(error.code(), "vfs.io");
    assert_eq!(
        error
            .source()
            .and_then(|e| e.downcast_ref::<io::Error>())
            .and_then(io::Error::raw_os_error),
        Some(libc::EIO)
    );
    assert!(
        matches!(&error,VfsError::Io{uri: Some(at),..} if at==&uri),
        "expected IO at {uri:?}, got {error:?}"
    );
    assert_ne!(VfsError::Cancelled.code(), VfsError::Timeout.code());
    Ok(())
}

#[test]
fn cancel_maps_to_cancelled() -> Test {
    let path = Uri::from_absolute_bytes(b"/file")?;
    let native = |errno| VfsError::from_io(std::io::Error::from_raw_os_error(errno), &path);
    assert_eq!(native(libc::ECANCELED).code(), VfsError::Cancelled.code(), "ECANCELED at {path:?}");
    let interrupted = native(libc::EINTR);
    assert!(
        matches!(interrupted, VfsError::Io { .. }),
        "EINTR at {path:?} should remain IO, got {interrupted:?}"
    );
    let job = cx();
    job.cancellation.cancel();
    let outcome = job.check();
    assert!(matches!(outcome, Err(VfsError::Cancelled)), "cancelled job returned {outcome:?}");
    Ok(())
}

#[tokio::test]
async fn c43_unlink_checked_refuses_unsupported_and_cancelled_requests() -> Test {
    let path = Uri::from_absolute_bytes(b"/file")?;
    let fs = FakeVfs::new(42, || 7, 5);
    let id =
        LocalIdentity { device_major: 0, device_minor: 1, inode: 1, mount_id: None, birth: None };
    let failure = fs.unlink_checked(&path, id, cx()).await.err();
    assert!(
        matches!(failure, Some(VfsError::Unsupported { op: "unlink_checked", .. })),
        "FakeVfs seed 42 should refuse unlink_checked, got error {failure:?}"
    );
    let cancelled = cx();
    cancelled.cancellation.cancel();
    let outcome = fs.unlink_checked(&path, id, cancelled).await;
    assert!(
        matches!(outcome, Err(VfsError::Cancelled)),
        "cancelled unlink of {path:?} returned {outcome:?}"
    );
    Ok(())
}

#[tokio::test]
async fn c44_purge_is_not_simulated_by_unlink() -> Test {
    let fs = FakeVfs::new(42, || 7, 5);
    let id =
        LocalIdentity { device_major: 0, device_minor: 1, inode: 1, mount_id: None, birth: None };
    let entry = Box::new(TrashEntry {
        name: "item".into(),
        original: "/item".into(),
        deletion_date: String::new(),
        info_path: "/Trash/info/item.trashinfo".into(),
        object_path: "/Trash/files/item".into(),
        info_identity: (1, 2),
    });
    let failure = fs.purge_trash_checked(*entry, id, cx()).await.err();
    assert!(
        matches!(failure, Some(VfsError::Unsupported { op: "purge_trash_checked", .. })),
        "FakeVfs seed 42 should refuse purge_trash_checked, got error {failure:?}"
    );
    Ok(())
}

#[tokio::test]
async fn c45_trash_requires_explicit_backend_support() -> Test {
    let fs = FakeVfs::new(42, || 7, 5);
    let id =
        LocalIdentity { device_major: 0, device_minor: 1, inode: 1, mount_id: None, birth: None };
    let path = Uri::from_absolute_bytes(b"/item")?;
    let entry = TrashEntry {
        name: "item".into(),
        original: "/item".into(),
        deletion_date: String::new(),
        info_path: "/Trash/info/item.trashinfo".into(),
        object_path: "/Trash/files/item".into(),
        info_identity: (1, 2),
    };
    let failure = fs.trash_checked(&path, id, cx()).await.err();
    assert!(
        matches!(failure, Some(VfsError::Unsupported { op: "trash_checked", .. })),
        "FakeVfs seed 42 should refuse trash_checked, got error {failure:?}"
    );
    let failure = fs.resolve_trashed(&path, &path, id, cx()).await.err();
    assert!(
        matches!(failure, Some(VfsError::Unsupported { op: "resolve_trashed", .. })),
        "FakeVfs seed 42 should refuse resolve_trashed, got error {failure:?}"
    );
    let failure = fs.restore_trash_checked(entry, &path, id, cx()).await.err();
    assert!(
        matches!(failure, Some(VfsError::Unsupported { op: "restore_trash_checked", .. })),
        "FakeVfs seed 42 should refuse restore_trash_checked, got error {failure:?}"
    );
    Ok(())
}

#[tokio::test]
async fn c48_open_stream_source_requires_backend_support() -> Test {
    let fs = FakeVfs::new(42, || 7, 5);
    let root = Uri::from_absolute_bytes(b"/")?;
    let failure = fs.open_stream_source(&root, cx()).await.err();
    assert!(
        matches!(failure, Some(VfsError::Unsupported { op: "open_stream_source", .. })),
        "FakeVfs seed 42 should refuse open_stream_source, got error {failure:?}"
    );
    Ok(())
}

#[tokio::test]
async fn c46_open_read_requires_backend_support() -> Test {
    let fs = FakeVfs::new(42, || 7, 5);
    let root = Uri::from_absolute_bytes(b"/")?;
    let failure = fs.open_read(&root, cx()).await.err();
    assert!(
        matches!(failure, Some(VfsError::Unsupported { op: "open_read", .. })),
        "FakeVfs seed 42 should refuse open_read, got error {failure:?}"
    );
    Ok(())
}

#[tokio::test]
async fn c47_set_mode_checked_refuses_unsupported_and_cancelled_requests() -> Test {
    let path = Uri::from_absolute_bytes(b"/file")?;
    let fs = FakeVfs::new(42, || 7, 5);
    let id =
        LocalIdentity { device_major: 0, device_minor: 1, inode: 1, mount_id: None, birth: None };
    let failure = fs.set_mode_checked(&path, id, 0o600, 0o644, true, cx()).await.err();
    assert!(
        matches!(failure, Some(VfsError::Unsupported { op: "set_mode_checked", .. })),
        "FakeVfs seed 42 should refuse set_mode_checked, got error {failure:?}"
    );
    let cancelled = cx();
    cancelled.cancellation.cancel();
    let outcome = fs.set_mode_checked(&path, id, 0o600, 0o644, true, cancelled).await;
    assert!(
        matches!(outcome, Err(VfsError::Cancelled)),
        "cancelled chmod of {path:?} returned {outcome:?}"
    );
    Ok(())
}

#[tokio::test]
async fn c49_set_acl_checked_refuses_unsupported_and_cancelled_requests() -> Test {
    let path = Uri::from_absolute_bytes(b"/file")?;
    let fs = FakeVfs::new(42, || 7, 5);
    let id =
        LocalIdentity { device_major: 0, device_minor: 1, inode: 1, mount_id: None, birth: None };
    let entries = vec![
        AclEntry { tag: 0x01, id: None, permissions: 0o7 },
        AclEntry { tag: 0x04, id: None, permissions: 0o5 },
        AclEntry { tag: 0x20, id: None, permissions: 0o5 },
    ];
    let failure = fs
        .set_acl_checked(&path, id, AclKind::Access, entries.clone(), entries.clone(), cx())
        .await
        .err();
    assert!(
        matches!(failure, Some(VfsError::Unsupported { op: "set_acl_checked", .. })),
        "FakeVfs seed 42 should refuse set_acl_checked, got error {failure:?}"
    );
    let cancelled = cx();
    cancelled.cancellation.cancel();
    let outcome =
        fs.set_acl_checked(&path, id, AclKind::Access, entries.clone(), entries, cancelled).await;
    assert!(
        matches!(outcome, Err(VfsError::Cancelled)),
        "cancelled ACL change of {path:?} returned {outcome:?}"
    );
    Ok(())
}

#[test]
fn c48_backend_without_group_support_declines_before_scheduling() -> Test {
    let fs = FakeVfs::new(42, || 7, 5);
    let paths = [Uri::from_absolute_bytes(b"/a")?, Uri::from_absolute_bytes(b"/b")?];
    for sync in [StatSync::Cached, StatSync::Refresh] {
        assert!(
            fs.stat_siblings(&paths, sync, 2, cx()).is_none(),
            "ordinary backend must defer {sync:?} for {paths:?} to the bounded scheduler"
        );
    }
    Ok(())
}

#[tokio::test]
async fn c50_rmdir_checked_refuses_unsupported_and_cancelled_requests() -> Test {
    let path = Uri::from_absolute_bytes(b"/folder")?;
    let fs = FakeVfs::new(42, || 7, 5);
    let id =
        LocalIdentity { device_major: 0, device_minor: 1, inode: 1, mount_id: None, birth: None };
    let failure = fs.rmdir_checked(&path, id, cx()).await.err();
    assert!(
        matches!(failure, Some(VfsError::Unsupported { op: "rmdir_checked", .. })),
        "FakeVfs seed 42 should refuse rmdir_checked, got error {failure:?}"
    );
    let cancelled = cx();
    cancelled.cancellation.cancel();
    let outcome = fs.rmdir_checked(&path, id, cancelled).await;
    assert!(
        matches!(outcome, Err(VfsError::Cancelled)),
        "cancelled rmdir of {path:?} returned {outcome:?}"
    );
    Ok(())
}

#[tokio::test]
async fn c51_default_capabilities_do_not_promise_rename() -> Test {
    use hics_fm_vfs::{Capability, RenameFlags};
    let fs = FakeVfs::new(42, || 7, 5);
    assert!(
        !fs.capabilities().contains(&Capability::RenameNoReplace),
        "default implementation advertises rename"
    );
    let a = Uri::from_absolute_bytes(b"/absent")?;
    let b = Uri::from_absolute_bytes(b"/target")?;
    assert!(
        matches!(
            fs.rename(&a, &b, RenameFlags::NoReplace, cx()).await,
            Err(VfsError::Unsupported { .. })
        ),
        "unavailable rename accessed the filesystem"
    );
    Ok(())
}

#[path = "support/scheduler.rs"]
mod scheduler;

#[tokio::test(start_paused = true)]
async fn queued_edits_observe_dispatch_time_and_skip_cancelled_children() -> Test {
    use scheduler::{FakeSpawner, ManualClock};
    let clock = Arc::new(ManualClock::new());
    let source = clock.clone();
    let mut fs = FakeVfs::new(9, move || source.now(), 128);
    let path = Uri::from_absolute_bytes(b"/queued")?;
    fs.put(&path, b"before", true)?;
    let fs = Arc::new(tokio::sync::Mutex::new(fs));
    let parent = cx();
    let cancelled = parent.child();
    let mut tasks = FakeSpawner::default();
    for (job, bytes) in [(cancelled.clone(), b"cancelled".as_slice()), (parent.child(), b"after")] {
        let target = fs.clone();
        let uri = path.clone();
        tasks.enqueue(async move {
            if job.check().is_ok() {
                assert!(
                    target.lock().await.put(&uri, bytes, false).is_ok(),
                    "queued write failed for {uri}"
                );
            }
        });
    }
    cancelled.cancellation.cancel();
    clock.advance(3).await;
    assert!(tasks.run_next().await, "cancelled job was missing from the queue");
    assert_eq!(fs.lock().await.read_at(&path, 0, 100)?, b"before");
    clock.advance(4).await;
    assert!(tasks.run_next().await, "live sibling was removed by cancellation");
    assert!(!tasks.run_next().await, "unexpected third job");
    let state = fs.lock().await;
    assert_eq!(state.read_at(&path, 0, 100)?, b"after");
    assert_eq!(state.events.len(), 2);
    assert_eq!(state.events[1].0, 7);
    Ok(())
}

#[test]
fn errno_table_maps_storage_policy_and_io_rows_with_source() -> Test {
    use std::{error::Error, io};
    let uri = Uri::from_absolute_bytes(b"/file")?;
    let map = |errno| VfsError::from_io(io::Error::from_raw_os_error(errno), &uri);
    let write = |errno| VfsError::from_write(io::Error::from_raw_os_error(errno), &uri);
    for (errno, code) in [
        (libc::ENOENT, "vfs.not_found"),
        (libc::EACCES, "vfs.permission_denied"),
        (libc::EPERM, "vfs.permission_denied"),
        (libc::EROFS, "vfs.EROFS"),
        (libc::ENAMETOOLONG, "vfs.ENAMETOOLONG"),
        (libc::ECANCELED, "vfs.cancelled"),
        (libc::EINTR, "vfs.io"),
        (libc::ELOOP, "vfs.io"),
        (libc::ESTALE, "vfs.io"),
        (libc::ENODEV, "vfs.io"),
        (libc::ENOTCONN, "vfs.io"),
        (libc::ETIMEDOUT, "vfs.io"),
        (libc::EXDEV, "vfs.io"),
        (libc::ENOTEMPTY, "vfs.io"),
        (libc::EMFILE, "vfs.io"),
        (libc::ENFILE, "vfs.io"),
        (libc::ENOMEM, "vfs.io"),
        (libc::EOPNOTSUPP, "vfs.io"),
        (libc::EBUSY, "vfs.io"),
        (libc::EEXIST, "vfs.io"),
    ] {
        let error = map(errno);
        assert_eq!(error.code(), code, "errno {errno} mapped to {error:?}");
        let source_required = !matches!(
            error,
            VfsError::Cancelled | VfsError::NotFound { .. } | VfsError::PermissionDenied { .. }
        );
        if source_required {
            assert!(error.source().is_some(), "errno {errno} lost its native source: {error:?}");
        }
    }
    assert!(
        matches!(map(libc::ENOSPC), VfsError::Io { source, .. } if source.raw_os_error() == Some(libc::ENOSPC)),
        "watch ENOSPC must stay Io for real polling fallback"
    );
    assert!(
        matches!(write(libc::ENOSPC), VfsError::NoSpace { quota: false, needed: None, .. }),
        "write ENOSPC must map to typed NoSpace"
    );
    assert!(
        matches!(write(libc::EDQUOT), VfsError::NoSpace { quota: true, needed: None, .. }),
        "write EDQUOT must map to typed quota NoSpace"
    );
    Ok(())
}

#[test]
fn c52_default_copy_and_observe_declines_before_publication() -> Test {
    let mut fs = FakeVfs::new(42, || 7, 64);
    let source = Uri::from_absolute_bytes(b"/source")?;
    let target = Uri::from_absolute_bytes(b"/target")?;
    fs.put(&source, b"original", true)?;
    let context = cx();
    assert!(
        fs.copy_and_observe(&source, &target, CopyFileOptions::private_data(), &context).is_none(),
        "unsupported observed copy must decline before issuing work"
    );
    context.check()?;
    assert_eq!(fs.read_at(&source, 0, 64)?, b"original", "source changed on decline");
    assert!(
        matches!(fs.read_at(&target, 0, 64), Err(VfsError::NotFound { uri }) if uri == target),
        "declined operation created a destination"
    );
    Ok(())
}

#[test]
fn c53_default_stage_window_declines_without_namespace_changes() -> Test {
    let mut fs = FakeVfs::new(42, || 7, 64);
    let source = Uri::from_absolute_bytes(b"/input")?;
    fs.put(&source, b"original", true)?;
    let mut requests = Vec::new();
    for index in 0..32 {
        let target = Uri::from_absolute_bytes(format!("/out-{index}").as_bytes())?;
        requests.push((source.clone(), target, CopyFileOptions::private_data(), 8));
    }
    let context = cx();
    assert!(fs.stage_window(&requests, &context).is_none(), "no speculative capability by default");
    context.check()?;
    assert_eq!(fs.read_at(&source, 0, 64)?, b"original", "source on decline");
    for (_, target, _, _) in requests {
        assert!(
            matches!(fs.read_at(&target,0,64),Err(VfsError::NotFound{uri}) if uri==target),
            "declined window published a target"
        );
    }
    Ok(())
}
