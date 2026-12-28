use super::*;
#[test]
fn expected_fields_may_strengthen_but_known_observations_may_not_weaken_or_change() {
    let full = LocalIdentity {
        device_major: 1,
        device_minor: 2,
        inode: 3,
        mount_id: Some(4),
        birth: Some((5, 6)),
    };
    let weak = LocalIdentity { birth: None, mount_id: None, ..full };
    assert!(
        weak.matches_observation(full),
        "weak identity {weak:?} should accept stronger observation {full:?}"
    );
    assert!(full.matches_observation(full), "identity must match its own observation: {full:?}");
    assert!(
        !full.matches_observation(weak),
        "weaker observation {weak:?} satisfied stronger precondition {full:?}"
    );
    for changed in [
        LocalIdentity { inode: 9, ..full },
        LocalIdentity { device_minor: 9, ..full },
        LocalIdentity { device_major: 9, ..full },
        LocalIdentity { mount_id: Some(9), ..full },
        LocalIdentity { birth: Some((9, 0)), ..full },
    ] {
        assert!(
            !full.matches_observation(changed),
            "changed observation {changed:?} satisfied {full:?}"
        );
    }
}

use std::time::Duration;

#[test]
fn override_wins_over_label_and_join_preserves_bytes() -> Result<(), Box<dyn std::error::Error>> {
    let parent = Uri::parse("file:///root")?;
    let mut row = DirEntry::new(EntryId(1), EntryName::new(b"raw-\xff".to_vec())?, EntryKind::File);
    assert_eq!(row.resolve_uri(&parent)?.local_bytes(), b"/root/raw-\xff");
    let target = Uri::parse("file:///elsewhere")?;
    let search = "search://01J8Z3QK0V/0";
    assert!(
        row.resolve_location(search).is_err(),
        "virtual parent fabricated a path without a target"
    );
    assert_eq!(row.resolve_location(parent.as_str())?, row.resolve_uri(&parent)?);
    row.uri_override = Some(target.clone());
    assert_eq!(row.resolve_location(search)?, target);
    assert_eq!(row.resolve_uri(&parent)?, target);
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn mount_watchdog_bounds_stalled_tail_and_join() -> Result<(), VfsError> {
    let parent = OpContext::new(DirGeneration(1));
    let cx = parent.child();
    let token = cx.cancellation.clone();
    let (sender, receiver) = mpsc::channel(1);
    let worker = tokio::spawn(async move {
        let batch = DirectoryBatch::new(DirGeneration(1), vec![], false);
        if sender.send(Ok(batch)).await.is_ok() {
            std::future::pending::<()>().await;
        }
    });
    let remote = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let mut stream = DirStream::new(receiver, cx, worker).with_mount_watchdog(remote);
    assert!(
        matches!(stream.next().await, Some(Ok(_))),
        "the mount stream must deliver its first entry before the stall"
    );
    tokio::time::advance(mounts::FIRST_BATCH * 2).await;
    let start = tokio::time::Instant::now();
    // Dropping next() in a caller select must not reset the idle budget.
    assert!(
        tokio::time::timeout(mounts::FIRST_BATCH / 2, stream.next()).await.is_err(),
        "the shorter caller deadline must expire before the mount watchdog fires"
    );
    assert!(
        matches!(stream.next().await, Some(Err(VfsError::Timeout))),
        "resuming a stalled stream must report the watchdog timeout"
    );
    assert_eq!(start.elapsed(), mounts::FIRST_BATCH);
    assert!(token.is_cancelled(), "the watchdog must cancel the stalled mount operation");
    assert!(stream.next().await.is_none(), "the mount stream must end after reporting the timeout");
    assert!(
        matches!(stream.close().await, Err(VfsError::Timeout)),
        "closing the stalled stream must time out while joining the worker"
    );
    parent.check()
}

#[tokio::test(start_paused = true)]
async fn mount_watchdog_disarms_for_pinned_local_directory() -> Result<(), VfsError> {
    let cx = OpContext::new(DirGeneration(1));
    let (sender, receiver) = mpsc::channel(1);
    let remote = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let flag = remote.clone();
    let worker = tokio::spawn(async move {
        flag.store(false, std::sync::atomic::Ordering::Release);
        let batch = DirectoryBatch::new(DirGeneration(1), vec![], false);
        if sender.send(Ok(batch)).await.is_ok() {
            tokio::time::sleep(mounts::FIRST_BATCH * 2).await;
        }
    });
    let mut stream = DirStream::new(receiver, cx, worker).with_mount_watchdog(remote);
    assert!(
        matches!(stream.next().await, Some(Ok(_))),
        "a pinned local directory must still yield its entry after the mount deadline"
    );
    assert!(
        stream.next().await.is_none(),
        "the local stream must end normally after its only entry"
    );
    stream.close().await
}

#[tokio::test(start_paused = true)]
async fn stalled_first_batch_cancels_worker_and_closes_channel() -> Result<(), VfsError> {
    let parent = OpContext::new(DirGeneration(1));
    let mut cx = parent.child();
    cx.first_byte = Duration::from_millis(10);
    let token = cx.cancellation.clone();
    let (sender, receiver) = mpsc::channel(1);
    let worker = tokio::spawn(async move {
        token.cancelled().await;
        sender.closed().await;
    });
    let mut stream = DirStream::new(receiver, cx, worker);
    tokio::time::timeout(Duration::from_secs(2), async {
        assert!(
            matches!(stream.next().await, Some(Err(VfsError::Timeout))),
            "slow producer did not time out"
        );
        assert!(stream.next().await.is_none(), "timed-out stream delivered additional rows");
        stream.close().await
    })
    .await
    .map_err(|e| VfsError::Worker(e.to_string()))??;
    parent.check()
}

#[tokio::test(start_paused = true)]
async fn first_budget_disarms_after_batch_and_cancel_has_priority() -> Result<(), VfsError> {
    let mut cx = OpContext::new(DirGeneration(1));
    cx.first_byte = Duration::from_secs(5);
    let (sender, receiver) = mpsc::channel(1);
    let worker = tokio::spawn(async move {
        let _result = sender.send(Ok(DirectoryBatch::new(DirGeneration(1), vec![], false))).await;
    });
    let mut stream = DirStream::new(receiver, cx, worker);
    assert!(matches!(stream.next().await, Some(Ok(_))), "first batch missing");
    assert_eq!(stream.first_until, None);
    stream.close().await?;
    let mut cancelled = OpContext::new(DirGeneration(2));
    cancelled.first_byte = Duration::ZERO;
    cancelled.cancellation.cancel();
    let (_sender, receiver) = mpsc::channel(1);
    let mut stream = DirStream::new(receiver, cancelled, tokio::spawn(async {}));
    assert!(
        matches!(stream.next().await, Some(Err(VfsError::Cancelled))),
        "timeout masked cancellation"
    );
    stream.close().await
}
