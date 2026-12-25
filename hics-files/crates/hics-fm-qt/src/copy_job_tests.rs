//! Copy job tests. See also copy_link_tests.rs and copy_decision_tests.rs.
use super::*;
use std::{
    error::Error,
    os::unix::{ffi::OsStrExt, fs::PermissionsExt},
    path::Path,
    time::Duration,
};
struct SpaceProbe(
    Option<hics_fm_vfs::FilesystemSpace>,
    Option<std::io::ErrorKind>,
    Option<std::sync::atomic::AtomicUsize>,
);
impl VfsBackend for SpaceProbe {
    fn filesystem_space(
        &self,
        _: &Uri,
        _: OpContext,
    ) -> Pin<
        Box<
            dyn std::future::Future<Output = Result<hics_fm_vfs::FilesystemSpace, VfsError>>
                + Send
                + Sync,
        >,
    > {
        if self
            .2
            .as_ref()
            .is_some_and(|calls| calls.fetch_add(1, std::sync::atomic::Ordering::Relaxed) > 0)
        {
            return Box::pin(async {
                Err(VfsError::Unsupported { op: "filesystem_space", scheme: "test" })
            });
        }
        let result = match self.1 {
            Some(kind) => Err(VfsError::Io { source: std::io::Error::from(kind), uri: None }),
            None => self.0.ok_or(VfsError::Unsupported { op: "filesystem_space", scheme: "test" }),
        };
        Box::pin(async move { result })
    }
    fn stat(
        &self,
        uri: &Uri,
        follow: Follow,
        sync: StatSync,
        context: OpContext,
    ) -> Pin<
        Box<
            dyn std::future::Future<Output = Result<hics_fm_vfs::StatxLike, VfsError>>
                + Send
                + Sync,
        >,
    > {
        LocalBackend.stat(uri, follow, sync, context)
    }
    fn list(
        &self,
        uri: &Uri,
        options: hics_fm_vfs::ListOptions,
        context: OpContext,
    ) -> Result<hics_fm_vfs::DirStream, VfsError> {
        LocalBackend.list(uri, options, context)
    }
}
#[tokio::test]
async fn destination_replacement_stops_remaining_batch() -> Result<(), Box<dyn Error>> {
    let temp = tempfile::tempdir()?;
    let target = temp.path().join("target");
    let saved = temp.path().join("saved");
    std::fs::create_dir(&target)?;
    let mut uris = Vec::new();
    for name in ["one", "two", "three"] {
        let source = temp.path().join(name);
        std::fs::write(&source, name)?;
        uris.push(uri(&source)?);
    }
    let captured = capture_sources(uris).await;
    let engine = engine(temp.path()).await?;
    let mut replaced = false;
    let mut replacement_result = Ok(());
    let report = run_batch(
        &engine,
        &LocalBackend,
        captured,
        uri(&target)?,
        OpContext::new(DirGeneration(1)),
        BatchOptions::default(),
        &mut |report| {
            if report.phase == 2 && !replaced {
                replacement_result =
                    std::fs::rename(&target, &saved).and_then(|()| std::fs::create_dir(&target));
                replaced = true;
            }
        },
    )
    .await;
    replacement_result?;
    assert!(replaced, "destination replacement fixture never ran");
    assert_eq!((report.phase, report.processed, report.failed, report.copied), (5, 1, 1, 0));
    assert_eq!(
        report.error,
        crate::model::message("copy_target_changed", &[]).to_string(),
        "replacement at {target:?} must stop the batch"
    );
    assert!(
        engine.recovery_report().await?.pending.is_empty(),
        "target replacement left an unfinished journal record"
    );
    let records = std::fs::read_to_string(temp.path().join("state/undo.jsonl"))?;
    let records: Vec<Value> =
        records.lines().map(serde_json::from_str).collect::<Result<_, _>>()?;
    assert_eq!(records.len(), 2);
    assert_eq!(records[0]["k"], "op.begin");
    assert_eq!(records[1]["k"], "op.abort");
    assert_eq!(std::fs::read_dir(&target)?.count(), 0);
    assert_eq!(std::fs::read_dir(&saved)?.count(), 0);
    for name in ["one", "two", "three"] {
        assert_eq!(std::fs::read(temp.path().join(name))?, name.as_bytes());
    }
    Ok(())
}
#[tokio::test(start_paused = true)]
async fn paused_batch_waits_before_begin_and_can_resume_or_cancel() -> Result<(), Box<dyn Error>> {
    for cancel in [false, true] {
        let temp = tempfile::tempdir()?;
        let source = temp.path().join("source");
        let target = temp.path().join("target");
        std::fs::write(&source, b"data")?;
        std::fs::create_dir(&target)?;
        let engine = engine(temp.path()).await?;
        let mut context = OpContext::new(DirGeneration(1));
        let pause = Arc::new(CopyPause::default());
        context.copy_pause = Some(pause.clone());
        let cancellation = context.cancellation.clone();
        let mut requested = false;
        let mut acknowledged = false;
        let report = disk_guard(
            Duration::from_secs(3),
            run_batch(
                &engine,
                &LocalBackend,
                capture_sources(vec![uri(&source)?]).await,
                uri(&target)?,
                context,
                BatchOptions::default(),
                &mut |report| {
                    if report.phase == 2 && !requested {
                        requested = true;
                        pause.request(true);
                    }
                    if report.pause == PauseStatus::Paused {
                        acknowledged = true;
                        hics_fm_test_fs::assert_absent!(
                            target.join("source"),
                            "paused job already published a file under {target:?}"
                        );
                        assert!(
                            report.estimate.speed_bps.is_none(),
                            "paused job must clear throughput"
                        );
                        if cancel {
                            cancellation.cancel();
                        } else {
                            pause.request(false);
                        }
                    }
                },
            ),
        )
        .await?;
        assert!(
            requested && acknowledged,
            "pause handshake incomplete, requested={requested}, acknowledged={acknowledged}"
        );
        assert_eq!(report.pause, PauseStatus::Running);
        assert_eq!(std::fs::read(&source)?, b"data");
        let records = std::fs::read_to_string(temp.path().join("state/undo.jsonl"))?;
        if cancel {
            assert_eq!(report.phase, 4);
            assert!(records.is_empty(), "cancellation before publication wrote journal entries");
            hics_fm_test_fs::assert_absent!(
                target.join("source"),
                "cancelled job published under {target:?}"
            );
        } else {
            assert_eq!((report.phase, report.copied), (3, 1));
            assert_eq!(records.lines().count(), 3);
            assert_eq!(std::fs::read(target.join("source"))?, b"data");
        }
        assert!(
            engine.recovery_report().await?.pending.is_empty(),
            "cancelled or resumed job left pending recovery"
        );
    }
    Ok(())
}
#[test]
fn complete_archive_keeps_all_raw_uris_and_details_beyond_preview_limit()
-> Result<(), Box<dyn Error>> {
    let mut report = Report { phase: 4, total: 501, failed: 500, ..Report::default() };
    let detail = "Подробная причина\n".repeat(100);
    let mut requested = Vec::new();
    for i in 0..500 {
        let mut path = format!("/source/{i}-").into_bytes();
        path.extend_from_slice(b"\xff\n");
        let source = Uri::from_absolute_bytes(&path)?;
        requested.push(Value::String(source.to_string()));
        report.item(&source, "error", detail.clone());
    }
    requested.push(Value::String("file:///source/not-processed".into()));
    let preview = report.snapshot_value(true);
    assert_eq!(preview["rows"].as_array().ok_or("preview")?.len(), 200);
    assert_eq!(preview["rows"][0]["detail"].as_str().ok_or("detail")?.chars().count(), 512);
    assert_eq!(preview["truncated"], true);
    let archive = archive_report(report, requested, "/target".into());
    assert_eq!(archive["results"].as_array().ok_or("results")?.len(), 500);
    assert_eq!(archive["results"][499]["detail"], detail);
    assert_eq!(archive["results"][499]["uri"], "file:///source/499-%FF%0A");
    assert_eq!(archive["resultsComplete"], true);
    assert_eq!(archive["summary"]["unprocessed"], 1);
    assert_eq!(archive["summary"]["previewTruncated"], true);
    assert!(
        archive["summary"].get("rows").is_none(),
        "summary must not duplicate the archived rows"
    );
    Ok(())
}
struct PreflightGate {
    blocked: Uri,
    // LOCK: Test callbacks record one ordered history for the final assertion.
    calls: Arc<std::sync::Mutex<Vec<Uri>>>,
    active: Arc<AtomicBool>,
    release: Arc<tokio::sync::Notify>,
    space_calls: Arc<std::sync::atomic::AtomicUsize>,
}
impl VfsBackend for PreflightGate {
    fn list(
        &self,
        uri: &Uri,
        options: hics_fm_vfs::ListOptions,
        context: OpContext,
    ) -> Result<hics_fm_vfs::DirStream, VfsError> {
        LocalBackend.list(uri, options, context)
    }
    fn stat(
        &self,
        uri: &Uri,
        follow: Follow,
        sync: StatSync,
        context: OpContext,
    ) -> Pin<
        Box<
            dyn std::future::Future<Output = Result<hics_fm_vfs::StatxLike, VfsError>>
                + Send
                + Sync,
        >,
    > {
        self.calls.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(uri.clone());
        if uri != &self.blocked {
            return LocalBackend.stat(uri, follow, sync, context);
        }
        self.active.store(true, Ordering::SeqCst);
        let active = self.active.clone();
        let release = self.release.clone();
        let uri = uri.clone();
        Box::pin(async move {
            // Deliberately do not consume a pause inside an already issued stat request.
            release.notified().await;
            let result = LocalBackend.stat(&uri, follow, sync, context).await;
            active.store(false, Ordering::SeqCst);
            result
        })
    }
    fn filesystem_space(
        &self,
        uri: &Uri,
        context: OpContext,
    ) -> Pin<
        Box<
            dyn std::future::Future<Output = Result<hics_fm_vfs::FilesystemSpace, VfsError>>
                + Send
                + Sync,
        >,
    > {
        self.space_calls.fetch_add(1, Ordering::SeqCst);
        LocalBackend.filesystem_space(uri, context)
    }
}
#[tokio::test(start_paused = true)]
async fn preflight_pause_finishes_inflight_stat_but_does_not_construct_next_request()
-> Result<(), Box<dyn Error>> {
    for cancel in [false, true] {
        let temp = tempfile::tempdir()?;
        let a = temp.path().join("a");
        let b = temp.path().join("b");
        let target = temp.path().join("target");
        std::fs::write(&a, b"a")?;
        std::fs::write(&b, b"b")?;
        std::fs::create_dir(&target)?;
        let captured = capture_sources(vec![uri(&a)?, uri(&b)?]).await;
        let backend = PreflightGate {
            blocked: uri(&a)?,
            calls: Arc::default(),
            active: Arc::default(),
            release: Arc::default(),
            space_calls: Arc::default(),
        };
        let pause = Arc::new(CopyPause::default());
        let mut context = OpContext::new(DirGeneration(1));
        context.copy_pause = Some(pause.clone());
        let cancellation = context.cancellation.clone();
        let engine = engine(temp.path()).await?;
        let mut requested = false;
        let mut acknowledged = false;
        let report = disk_guard(
            Duration::from_secs(3),
            run_batch(
                &engine,
                &backend,
                captured,
                uri(&target)?,
                context,
                BatchOptions::default(),
                &mut |report| {
                    if report.phase == 1 && backend.active.load(Ordering::SeqCst) && !requested {
                        requested = true;
                        pause.request(true);
                        assert_eq!(pause.status(), PauseStatus::Requested);
                        assert_eq!(report.checked_sources, 0);
                        backend.release.notify_one();
                    }
                    if report.phase == 1 && report.pause == PauseStatus::Paused {
                        acknowledged = true;
                        assert_eq!(report.checked_sources, 1);
                        assert!(
                            !backend.active.load(Ordering::SeqCst),
                            "backend still running after pause acknowledgement"
                        );
                        assert_eq!(
                            backend
                                .calls
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner)
                                .len(),
                            2
                        ); // target and a; b has not even been constructed.
                        assert_eq!(backend.space_calls.load(Ordering::SeqCst), 0);
                        if cancel {
                            cancellation.cancel();
                        } else {
                            pause.request(false);
                        }
                    }
                },
            ),
        )
        .await?;
        assert!(
            requested && acknowledged,
            "preflight pause requested={requested}, acknowledged={acknowledged}"
        );
        assert_eq!(report.pause, PauseStatus::Running);
        let journal = std::fs::read_to_string(temp.path().join("state/undo.jsonl"))?;
        if cancel {
            assert_eq!((report.phase, report.checked_sources, report.copied), (4, 1, 0));
            assert!(journal.is_empty(), "cancelled preflight wrote journal data");
            assert_eq!(std::fs::read_dir(&target)?.count(), 0);
        } else {
            assert_eq!((report.phase, report.checked_sources, report.copied), (3, 2, 2));
            // REQ-OPS-952: the up-front figure is a forecast, so the batch re-measures as it
            // runs. One call at the start plus one per element is the expected shape; the
            // exact count is asserted as "more than the single preflight" so the test keeps
            // its meaning if the interval changes.
            assert!(
                backend.space_calls.load(Ordering::SeqCst) > 1,
                "the batch must re-measure space as it runs, not only at the start"
            );
            assert_eq!(std::fs::read(target.join("a"))?, b"a");
            assert_eq!(std::fs::read(target.join("b"))?, b"b");
            assert_eq!(journal.lines().count(), 6);
        }
        assert_eq!(std::fs::read(&a)?, b"a");
        assert_eq!(std::fs::read(&b)?, b"b");
    }
    Ok(())
}
#[tokio::test(start_paused = true)]
async fn preflight_pause_before_target_can_cancel_without_issuing_any_request()
-> Result<(), Box<dyn Error>> {
    let temp = tempfile::tempdir()?;
    let a = temp.path().join("a");
    let target = temp.path().join("target");
    std::fs::write(&a, b"a")?;
    std::fs::create_dir(&target)?;
    let captured = capture_sources(vec![uri(&a)?]).await;
    let backend = PreflightGate {
        blocked: uri(&a)?,
        calls: Arc::default(),
        active: Arc::default(),
        release: Arc::default(),
        space_calls: Arc::default(),
    };
    let pause = Arc::new(CopyPause::default());
    pause.request(true);
    let mut context = OpContext::new(DirGeneration(1));
    context.copy_pause = Some(pause);
    let cancellation = context.cancellation.clone();
    let engine = engine(temp.path()).await?;
    let mut acknowledged = false;
    let report = disk_guard(
        Duration::from_secs(3),
        run_batch(
            &engine,
            &backend,
            captured,
            uri(&target)?,
            context,
            BatchOptions::default(),
            &mut |report| {
                if report.pause == PauseStatus::Paused {
                    acknowledged = true;
                    assert!(
                        backend
                            .calls
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner)
                            .is_empty(),
                        "backend received work while the job was paused"
                    );
                    cancellation.cancel();
                }
            },
        ),
    )
    .await?;
    assert!(acknowledged, "paused preflight did not acknowledge the request");
    assert_eq!((report.phase, report.checked_sources, report.processed), (4, 0, 0));
    assert!(
        std::fs::read_to_string(temp.path().join("state/undo.jsonl"))?.is_empty(),
        "paused cancellation opened the journal for a mutation"
    );
    Ok(())
}
struct TransferGate {
    data: Arc<tokio::sync::Notify>,
    finalizing: Arc<tokio::sync::Notify>,
}
impl VfsBackend for TransferGate {
    fn list(
        &self,
        uri: &Uri,
        options: hics_fm_vfs::ListOptions,
        context: OpContext,
    ) -> Result<hics_fm_vfs::DirStream, VfsError> {
        LocalBackend.list(uri, options, context)
    }
    fn stat(
        &self,
        uri: &Uri,
        follow: Follow,
        sync: StatSync,
        context: OpContext,
    ) -> Pin<
        Box<
            dyn std::future::Future<Output = Result<hics_fm_vfs::StatxLike, VfsError>>
                + Send
                + Sync,
        >,
    > {
        LocalBackend.stat(uri, follow, sync, context)
    }
    fn copy_file(
        &self,
        from: &Uri,
        to: &Uri,
        options: CopyFileOptions,
        context: OpContext,
    ) -> Pin<
        Box<
            dyn std::future::Future<Output = Result<hics_fm_vfs::CopyReceipt, VfsError>>
                + Send
                + Sync,
        >,
    > {
        let from = from.clone();
        let to = to.clone();
        let data = self.data.clone();
        let finalizing = self.finalizing.clone();
        Box::pin(async move {
            let progress = context
                .copy_progress
                .as_ref()
                .ok_or_else(|| VfsError::InvalidInput("missing copy observer".into()))?;
            progress.begin(5);
            progress.advance_to(2);
            tokio::select! { _ = data.notified() => {}, _ = context.cancellation.cancelled() => return Err(VfsError::Cancelled) }
            progress.finalizing();
            tokio::select! { _ = finalizing.notified() => {}, _ = context.cancellation.cancelled() => return Err(VfsError::Cancelled) }
            LocalBackend.copy_file(&from, &to, options, context).await
        })
    }
}
#[tokio::test(start_paused = true)]
async fn active_transfer_reports_data_and_finalization_before_commit() -> Result<(), Box<dyn Error>>
{
    let temp = tempfile::tempdir()?;
    let source = temp.path().join("source");
    let target = temp.path().join("target");
    std::fs::write(&source, b"large")?;
    std::fs::create_dir(&target)?;
    let gate = Arc::new(TransferGate {
        data: Arc::new(tokio::sync::Notify::new()),
        finalizing: Arc::new(tokio::sync::Notify::new()),
    });
    let engine = OperationEngine::open(
        temp.path().join("state/undo.jsonl"),
        gate.clone(),
        hics_fm_ops::Limits::default(),
    )
    .await?;
    let mut gated_stages = Vec::new();
    let report = disk_guard(
        Duration::from_secs(3),
        run_batch(
            &engine,
            &LocalBackend,
            capture_sources(vec![uri(&source)?]).await,
            uri(&target)?,
            OpContext::new(DirGeneration(1)),
            BatchOptions::default(),
            &mut |report| {
                let sample = report.transfer;
                if sample.total_bytes.is_none() {
                    return;
                }
                assert_eq!(report.copied, 0);
                // Only the first two handshakes hold publication. Once released,
                // the real backend starts another attempt and may already have
                // linked the file while the engine is syncing its journal.
                let release = match (gated_stages.len(), sample.stage) {
                    (0, CopyStage::Data) => {
                        assert_eq!(sample.logical_bytes, 2);
                        &gate.data
                    },
                    (1, CopyStage::Finalizing) => &gate.finalizing,
                    _ => return,
                };
                assert_eq!(sample.attempt, 1);
                hics_fm_test_fs::assert_absent!(
                    target.join("source"),
                    "unexpected file or lookup error at {target:?}/source"
                );
                gated_stages.push(sample.stage);
                release.notify_one();
            },
        ),
    )
    .await?;
    assert_eq!((report.phase, report.copied, report.failed), (3, 1, 0));
    assert_eq!(gated_stages, [CopyStage::Data, CopyStage::Finalizing]);
    assert_eq!(std::fs::read(target.join("source"))?, b"large");
    let encoded: Value = serde_json::from_str(&report.encode(true))?;
    assert_eq!(encoded["currentBytes"], "5");
    assert_eq!(encoded["currentTotalBytes"], "5");
    assert!(
        engine.recovery_report().await?.pending.is_empty(),
        "copy left pending journal entries"
    );
    Ok(())
}
struct CancelSourceStat {
    source: Uri,
    cancel: CancellationToken,
}
impl VfsBackend for CancelSourceStat {
    fn list(
        &self,
        uri: &Uri,
        options: hics_fm_vfs::ListOptions,
        context: OpContext,
    ) -> Result<hics_fm_vfs::DirStream, VfsError> {
        LocalBackend.list(uri, options, context)
    }
    fn stat(
        &self,
        uri: &Uri,
        follow: Follow,
        sync: StatSync,
        context: OpContext,
    ) -> Pin<
        Box<
            dyn std::future::Future<Output = Result<hics_fm_vfs::StatxLike, VfsError>>
                + Send
                + Sync,
        >,
    > {
        if uri == &self.source {
            self.cancel.cancel();
            Box::pin(async { Err(VfsError::Cancelled) })
        } else {
            LocalBackend.stat(uri, follow, sync, context)
        }
    }
}
#[tokio::test]
async fn cancellation_during_last_preflight_is_not_relabelled_as_invalid_selection()
-> Result<(), Box<dyn Error>> {
    let temp = tempfile::tempdir()?;
    let source = temp.path().join("source");
    let target = temp.path().join("target");
    std::fs::create_dir(&target)?;
    std::fs::write(&source, b"contents")?;
    let captured = capture_sources(vec![uri(&source)?]).await;
    let engine = engine(temp.path()).await?;
    let context = OpContext::new(DirGeneration(1));
    let backend = CancelSourceStat { source: uri(&source)?, cancel: context.cancellation.clone() };
    let report = run_batch(
        &engine,
        &backend,
        captured,
        uri(&target)?,
        context,
        BatchOptions::default(),
        &mut |_| {},
    )
    .await;
    assert_eq!((report.phase, report.processed, report.failed, report.copied), (4, 0, 0, 0));
    assert!(report.rows.is_empty(), "rejected preflight unexpectedly produced result rows");
    assert_eq!(std::fs::read_dir(&target)?.count(), 0);
    assert!(
        std::fs::read(temp.path().join("state/undo.jsonl"))?.is_empty(),
        "rejected plan must leave the journal empty"
    );
    Ok(())
}
#[test]
fn allocation_estimate_preserves_large_integer_precision_and_unknown_sizes() {
    assert_eq!(estimate_bytes([Some(0), Some(1), Some(4097)].into_iter(), 4096), Some(12_288));
    assert_eq!(
        estimate_bytes([Some(u64::MAX), Some(u64::MAX)].into_iter(), 4096),
        Some(2_u128 << 64)
    );
    assert_eq!(estimate_bytes([None].into_iter(), 4096), None);
    assert_eq!(estimate_bytes([Some(1)].into_iter(), 0), None);
}
#[tokio::test]
async fn space_confirmation_precedes_mutations_and_read_only_cannot_be_overridden()
-> Result<(), Box<dyn Error>> {
    use hics_fm_vfs::FilesystemSpace;
    let temp = tempfile::tempdir()?;
    let target = temp.path().join("target");
    std::fs::create_dir(&target)?;
    let source = temp.path().join("source");
    std::fs::write(&source, b"contents")?;
    let engine = engine(temp.path()).await?;
    let low = FilesystemSpace {
        available_bytes: 0,
        total_bytes: 4096,
        allocation_unit: 4096,
        read_only: false,
        max_name_bytes: Some(255),
    };
    let stale = SpaceProbe(Some(low), None, Some(std::sync::atomic::AtomicUsize::new(0)));
    let stopped = run_batch(
        &engine,
        &stale,
        capture_sources(vec![uri(&source)?]).await,
        uri(&target)?,
        OpContext::new(DirGeneration(1)),
        BatchOptions { allow_low_space: true, ..BatchOptions::default() },
        &mut |_| {},
    )
    .await;
    assert_eq!(
        (stopped.phase, stopped.processed),
        (5, 0),
        "failed recheck must block publication despite consent"
    );
    assert_eq!(stopped.space_warning_kind, "unreadable", "distinguish unknown capacity");
    assert_eq!(std::fs::read_dir(&target)?.count(), 0, "no file before a successful recheck");
    for (space, allow, phase) in [
        (Some(low), false, 6),
        (Some(FilesystemSpace { available_bytes: 4096, ..low }), false, 6),
        // REQ-OPS-953. Consent to low space cannot authorize an unknown volume.
        (None, false, 5),
        (None, true, 5),
        (Some(FilesystemSpace { read_only: true, ..low }), true, 5),
    ] {
        let report = run_batch(
            &engine,
            &SpaceProbe(space, None, None),
            capture_sources(vec![uri(&source)?]).await,
            uri(&target)?,
            OpContext::new(DirGeneration(1)),
            BatchOptions { allow_low_space: allow, ..BatchOptions::default() },
            &mut |_| {},
        )
        .await;
        assert_eq!((report.phase, report.processed, report.copied), (phase, 0, 0));
        assert_eq!(std::fs::read_dir(&target)?.count(), 0);
        assert_eq!(std::fs::metadata(temp.path().join("state/undo.jsonl"))?.len(), 0);
        if space.is_none() {
            assert_eq!(report.space_warning_kind, "unreadable", "identify the measurement error");
            assert_ne!(report.copy_safety, "direct", "no direct fallback without a measurement");
            assert!(!report.error.is_empty(), "preserve the capacity failure");
        }
        if let Some(space) = space.filter(|space| !space.read_only) {
            assert_eq!(
                (report.required_bytes, report.available_bytes),
                (
                    Some(4096 + hics_fm_core::headroom(space.total_bytes)),
                    Some(space.available_bytes)
                )
            );
            let encoded: Value = serde_json::from_str(&report.encode(true))?;
            assert_eq!(encoded["availableBytes"], space.available_bytes.to_string());
            // The dialog builds its text from these numbers, so they are what the test can
            // check: the shortfall is reported as a kind, and the mode is named.
            assert_eq!(report.space_warning_kind, "short");
            assert_eq!(report.copy_safety, "direct");
        }
    }
    {
        let report = run_batch(
            &engine,
            &SpaceProbe(None, Some(std::io::ErrorKind::NotADirectory), None),
            capture_sources(vec![uri(&source)?]).await,
            uri(&target)?,
            OpContext::new(DirGeneration(2)),
            BatchOptions { allow_low_space: true, ..BatchOptions::default() },
            &mut |_| {},
        )
        .await;
        assert_eq!((report.phase, report.processed), (5, 0));
        assert_eq!(std::fs::metadata(temp.path().join("state/undo.jsonl"))?.len(), 0);
        assert_eq!(std::fs::read_dir(&target)?.count(), 0);
    }
    let report = run_batch(
        &engine,
        &SpaceProbe(Some(low), None, None),
        capture_sources(vec![uri(&source)?]).await,
        uri(&target)?,
        OpContext::new(DirGeneration(2)),
        BatchOptions { allow_low_space: true, ..BatchOptions::default() },
        &mut |_| {},
    )
    .await;
    assert_eq!((report.phase, report.copied), (3, 1));
    assert_eq!(std::fs::read(target.join("source"))?, b"contents");
    assert_eq!(std::fs::read(&source)?, b"contents");
    Ok(())
}
fn uri(path: &Path) -> Result<Uri, Box<dyn Error>> {
    Ok(Uri::from_absolute_bytes(path.as_os_str().as_bytes())?)
}
async fn engine(path: &Path) -> Result<OperationEngine, Box<dyn Error>> {
    Ok(OperationEngine::open(
        path.join("state/undo.jsonl"),
        Arc::new(LocalBackend),
        hics_fm_ops::Limits::default(),
    )
    .await?)
}
#[tokio::test]
async fn keep_both_preserves_raw_names_and_occupied_symlink_and_directory()
-> Result<(), Box<dyn Error>> {
    let temp = tempfile::tempdir()?;
    let target = temp.path().join("target");
    std::fs::create_dir(&target)?;
    let raw = EntryName::new(b"raw-\xff\n.txt".to_vec())?;
    let source = temp.path().join(std::ffi::OsStr::from_bytes(raw.as_bytes()));
    std::fs::write(&source, b"source data")?;
    let original = target.join(std::ffi::OsStr::from_bytes(raw.as_bytes()));
    std::fs::write(&original, b"original target")?;
    let outside = temp.path().join("outside");
    std::fs::write(&outside, b"outside data")?;
    let second =
        target.join(std::ffi::OsStr::from_bytes(raw.numbered(2, 255).ok_or("second")?.as_bytes()));
    std::os::unix::fs::symlink(&outside, &second)?;
    let third =
        target.join(std::ffi::OsStr::from_bytes(raw.numbered(3, 255).ok_or("third")?.as_bytes()));
    std::fs::create_dir(&third)?;
    let engine = engine(temp.path()).await?;
    let report = run_batch(
        &engine,
        &LocalBackend,
        capture_sources(vec![uri(&source)?]).await,
        uri(&target)?,
        OpContext::new(DirGeneration(1)),
        BatchOptions { keep_both: true, ..BatchOptions::default() },
        &mut |_| {},
    )
    .await;
    assert_eq!((report.phase, report.copied, report.failed), (3, 1, 0));
    assert!(
        report.rows[0]["detail"].as_str().ok_or("detail")?.contains(" (4).txt"),
        "expected fourth candidate in copy detail, got {}",
        report.rows[0]["detail"]
    );
    let fourth =
        target.join(std::ffi::OsStr::from_bytes(raw.numbered(4, 255).ok_or("fourth")?.as_bytes()));
    assert_eq!(std::fs::read(&fourth)?, b"source data");
    assert_eq!(std::fs::read(&original)?, b"original target");
    assert_eq!(std::fs::read(&outside)?, b"outside data");
    assert_eq!(std::fs::read_link(&second)?, outside);
    assert!(third.is_dir(), "expected occupied directory at {third:?}");
    assert_eq!(std::fs::read(&source)?, b"source data");
    let records = std::fs::read_to_string(temp.path().join("state/undo.jsonl"))?;
    let records: Vec<Value> =
        records.lines().map(serde_json::from_str).collect::<Result<_, _>>()?;
    assert_eq!(records.len(), 3); // stat probes of occupied names create no fake operations.
    assert_eq!(records[0]["target"], uri(&fourth)?.as_str());
    assert_eq!(report.rows[0]["targetUri"], uri(&fourth)?.as_str());
    assert_eq!(report.rows[0]["operationId"], records[0]["op"]);
    Ok(())
}
struct RacingTarget {
    target: Uri,
    once: Arc<AtomicBool>,
}
impl VfsBackend for RacingTarget {
    fn stat(
        &self,
        uri: &Uri,
        follow: Follow,
        sync: StatSync,
        context: OpContext,
    ) -> Pin<
        Box<
            dyn std::future::Future<Output = Result<hics_fm_vfs::StatxLike, VfsError>>
                + Send
                + Sync,
        >,
    > {
        let uri = uri.clone();
        let target = self.target.clone();
        let once = self.once.clone();
        Box::pin(async move {
            let result = LocalBackend.stat(&uri, follow, sync, context).await;
            if uri == target
                && matches!(&result, Err(VfsError::NotFound { .. }))
                && once.swap(false, Ordering::AcqRel)
            {
                // Deterministically occupy the probed name before the real engine publishes.
                std::fs::write(std::ffi::OsStr::from_bytes(target.local_bytes()), b"racing writer")
                    .map_err(|error| VfsError::from_io(error, &target))?;
            }
            result
        })
    }
    fn list(
        &self,
        uri: &Uri,
        options: hics_fm_vfs::ListOptions,
        context: OpContext,
    ) -> Result<hics_fm_vfs::DirStream, VfsError> {
        LocalBackend.list(uri, options, context)
    }
}
#[tokio::test]
async fn occupied_after_probe_is_not_overwritten_and_retry_is_journaled()
-> Result<(), Box<dyn Error>> {
    let temp = tempfile::tempdir()?;
    let source = temp.path().join("source.txt");
    std::fs::write(&source, b"our data")?;
    let target = temp.path().join("target.txt");
    let engine = engine(temp.path()).await?;
    let backend = RacingTarget { target: uri(&target)?, once: Arc::new(AtomicBool::new(true)) };
    let mut options = CopyFileOptions::private_data();
    options.strict_durability = true;
    options.expected_source = LocalBackend
        .stat(&uri(&source)?, Follow::NoFollow, StatSync::Refresh, OpContext::new(DirGeneration(1)))
        .await?
        .local_identity;
    let result = copy_with_policy(
        &engine,
        &backend,
        uri(&source)?,
        uri(&target)?,
        options,
        ConflictNaming { keep_both: true, max_name_bytes: 255 },
        OpContext::new(DirGeneration(2)),
    )
    .await?;
    assert_eq!(result.target, uri(&temp.path().join("target (2).txt"))?);
    assert_eq!(std::fs::read(&target)?, b"racing writer");
    assert_eq!(std::fs::read(temp.path().join("target (2).txt"))?, b"our data");
    assert_eq!(std::fs::read(&source)?, b"our data");
    let records = std::fs::read_to_string(temp.path().join("state/undo.jsonl"))?;
    let records: Vec<Value> =
        records.lines().map(serde_json::from_str).collect::<Result<_, _>>()?;
    assert_eq!(records.iter().filter(|r| r["k"] == "op.abort").count(), 1);
    assert_eq!(records.iter().filter(|r| r["k"] == "op.commit").count(), 1);
    assert!(
        engine.drain(Duration::from_secs(2)).await,
        "operation engine failed to drain within two seconds"
    );
    drop(engine);
    assert!(
        hics_fm_ops::inspect_recovery_file(
            &temp.path().join("state/undo.jsonl"),
            hics_fm_ops::Limits::default()
        )?
        .pending
        .is_empty(),
        "journal still has pending entries after worker drain"
    );
    Ok(())
}
#[tokio::test]
async fn copy_batch_preserves_data_and_reports_conflict_and_unsupported_entries()
-> Result<(), Box<dyn Error>> {
    let temp = tempfile::tempdir()?;
    let source = temp.path().join("source");
    let target = temp.path().join("target");
    std::fs::create_dir(&source)?;
    std::fs::create_dir(&target)?;
    std::fs::write(source.join("a"), b"contents")?;
    std::fs::set_permissions(source.join("a"), std::fs::Permissions::from_mode(0o640))?;
    std::fs::write(source.join("conflict"), b"new")?;
    std::fs::write(target.join("conflict"), b"original")?;
    std::fs::create_dir(source.join("directory"))?;
    let raw = source.join(std::ffi::OsStr::from_bytes(b"raw-\xff\n"));
    std::fs::write(&raw, b"raw bytes")?;
    let sources = vec![
        uri(&source.join("a"))?,
        uri(&source.join("conflict"))?,
        uri(&source.join("directory"))?,
        uri(&raw)?,
    ];
    let engine = engine(temp.path()).await?;
    let report = run_batch(
        &engine,
        &LocalBackend,
        capture_sources(sources).await,
        uri(&target)?,
        OpContext::new(DirGeneration(1)),
        BatchOptions::default(),
        &mut |_| {},
    )
    .await;
    assert_eq!((report.phase, report.processed, report.copied, report.failed), (3, 4, 3, 1));
    assert_eq!(std::fs::read(target.join("a"))?, b"contents");
    assert_eq!(std::fs::read(target.join("conflict"))?, b"original");
    assert_eq!(std::fs::read(target.join(raw.file_name().ok_or("raw name")?))?, b"raw bytes");
    assert_eq!(std::fs::metadata(target.join("a"))?.permissions().mode() & 0o777, 0o640);
    assert!(target.join("directory").is_dir(), "directory missing from {target:?}");
    assert_eq!(std::fs::read(source.join("conflict"))?, b"new");
    assert!(
        engine.drain(Duration::from_secs(2)).await,
        "directory job failed to drain within two seconds"
    );
    drop(engine);
    let journal = std::fs::read_to_string(temp.path().join("state/undo.jsonl"))?;
    let events: Vec<Value> = journal.lines().map(serde_json::from_str).collect::<Result<_, _>>()?;
    assert_eq!(events.iter().filter(|e| e["k"] == "op.commit").count(), 4);
    assert!(
        hics_fm_ops::inspect_recovery_file(
            &temp.path().join("state/undo.jsonl"),
            hics_fm_ops::Limits::default()
        )?
        .pending
        .is_empty(),
        "pending directory journal entries after drain"
    );
    Ok(())
}
#[tokio::test]
async fn hardlink_groups_and_cancellation_do_not_publish_unintended_copies()
-> Result<(), Box<dyn Error>> {
    let temp = tempfile::tempdir()?;
    let target = temp.path().join("target");
    std::fs::create_dir(&target)?;
    let a = temp.path().join("a");
    let b = temp.path().join("b");
    std::fs::write(&a, b"hardlink")?;
    std::fs::hard_link(&a, &b)?;
    let engine = engine(temp.path()).await?;
    let report = run_batch(
        &engine,
        &LocalBackend,
        capture_sources(vec![uri(&a)?, uri(&b)?]).await,
        uri(&target)?,
        OpContext::new(DirGeneration(1)),
        BatchOptions::default(),
        &mut |_| {},
    )
    .await;
    assert_eq!((report.copied, report.failed), (2, 0), "{:?}", report.rows);
    use std::os::unix::fs::MetadataExt;
    let first = target.join("a").metadata()?;
    assert_eq!(first.ino(), target.join("b").metadata()?.ino());
    assert_ne!(first.ino(), a.metadata()?.ino());
    assert_eq!(first.nlink(), 2);
    assert_eq!(report.bytes, 8);
    assert_eq!(report.snapshot_value(true)["bytesTotal"], "8");
    let target = temp.path().join("cancel");
    std::fs::create_dir(&target)?;
    let context = OpContext::new(DirGeneration(2));
    let cancel = context.cancellation.clone();
    let report = run_batch(
        &engine,
        &LocalBackend,
        capture_sources(vec![uri(&a)?]).await,
        uri(&target)?,
        context,
        BatchOptions::default(),
        &mut |report| {
            if report.phase == 2 {
                cancel.cancel();
            }
        },
    )
    .await;
    assert_eq!((report.phase, report.copied), (4, 0));
    hics_fm_test_fs::assert_absent!(target.join("a"), "preflight published a file at {target:?}/a");
    Ok(())
}
async fn capture_sources(uris: Vec<Uri>) -> Vec<Source> {
    let mut sources = Vec::new();
    for uri in uris {
        let expected = LocalBackend
            .stat(&uri, Follow::NoFollow, StatSync::Refresh, OpContext::new(DirGeneration(1)))
            .await
            .ok()
            .and_then(|metadata| metadata.local_identity);
        sources.push(Source { uri, expected });
    }
    sources
}
#[test]
fn request_bounds_and_raw_uris_are_validated_before_mutation() -> Result<(), Box<dyn Error>> {
    let (sources, target) = parse_request(
        "[{\"uri\":\"file:///raw-%FF%0A\",\"identity\":null},{\"uri\":\"file:///raw-%FF%0A\",\"identity\":null}]",
        "/destination",
    )?;
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0].uri.local_bytes(), b"/raw-\xff\n");
    assert_eq!(target.local_bytes(), b"/destination");
    for (list, target) in [
        ("[]", "/dest"),
        ("{}", "/dest"),
        ("[{\"uri\":\"file:///../a\",\"identity\":null}]", "/dest"),
        ("[{\"uri\":\"file:///a\",\"identity\":null}]", "relative"),
        ("[{\"uri\":\"file:///a\",\"identity\":null}]", "/a/../dest"),
    ] {
        assert!(
            parse_request(list, target).is_err(),
            "invalid request accepted for list={list:?}, target={target:?}"
        );
    }
    assert!(
        parse_request(&"x".repeat(4 * 1024 * 1024 + 1), "/dest").is_err(),
        "accepted request one byte above the 4 MiB limit"
    );
    Ok(())
}
#[tokio::test]
async fn captured_sources_reject_replacement_and_missing_identity_even_with_space_override()
-> Result<(), Box<dyn Error>> {
    let temp = tempfile::tempdir()?;
    let source = temp.path().join("source");
    let saved = temp.path().join("saved");
    let target = temp.path().join("target");
    std::fs::create_dir(&target)?;
    std::fs::write(&source, b"original")?;
    let captured = capture_sources(vec![uri(&source)?]).await;
    std::fs::rename(&source, &saved)?;
    std::fs::write(&source, b"replacement")?;
    let engine = engine(temp.path()).await?;
    for allow in [false, true] {
        let report = run_batch(
            &engine,
            &SpaceProbe(None, None, None),
            captured.clone(),
            uri(&target)?,
            OpContext::new(DirGeneration(1)),
            BatchOptions { allow_low_space: allow, ..BatchOptions::default() },
            &mut |_| {},
        )
        .await;
        assert_eq!((report.phase, report.processed, report.copied, report.failed), (3, 1, 0, 1));
        assert_eq!(
            report.rows[0]["detail"],
            crate::model::message("copy_source_identity", &[]).to_string(),
            "replacement source {source:?}, space override {allow}"
        );
        assert!(report.space_warning_kind.is_empty(), "a failed copy is not a space warning");
        assert_eq!(report.copy_safety, "safe");
    }
    let unknown = vec![Source { uri: uri(&source)?, expected: None }];
    let report = run_batch(
        &engine,
        &LocalBackend,
        unknown,
        uri(&target)?,
        OpContext::new(DirGeneration(2)),
        BatchOptions::default(),
        &mut |_| {},
    )
    .await;
    assert_eq!((report.copied, report.failed), (0, 1));
    assert_eq!(std::fs::read_dir(&target)?.count(), 0);
    assert_eq!(std::fs::read(&source)?, b"replacement");
    assert_eq!(std::fs::read(&saved)?, b"original");
    assert!(
        std::fs::read(temp.path().join("state/undo.jsonl"))?.is_empty(),
        "rejected source identity wrote journal data"
    );
    let good = temp.path().join("valid");
    std::fs::write(&good, b"valid contents")?;
    let mut mixed = captured;
    mixed.extend(capture_sources(vec![uri(&good)?]).await);
    let report = run_batch(
        &engine,
        &LocalBackend,
        mixed,
        uri(&target)?,
        OpContext::new(DirGeneration(3)),
        BatchOptions::default(),
        &mut |_| {},
    )
    .await;
    assert_eq!((report.processed, report.copied, report.failed), (2, 1, 1));
    assert_eq!(std::fs::read(target.join("valid"))?, b"valid contents");
    hics_fm_test_fs::assert_absent!(
        target.join("source"),
        "stale selection published into {target:?}"
    );
    let journal = std::fs::read_to_string(temp.path().join("state/undo.jsonl"))?;
    let records =
        journal.lines().map(serde_json::from_str::<Value>).collect::<Result<Vec<_>, _>>()?;
    assert_eq!(records.len(), 3);
    assert_eq!(records[0]["source"], uri(&good)?.to_string());
    assert_eq!(records[2]["k"], "op.commit");
    assert!(
        engine.recovery_report().await?.pending.is_empty(),
        "rejected source left pending recovery"
    );
    Ok(())
}
#[tokio::test]
async fn recursive_batch_links_keep_both_and_saved_report() -> Result<(), Box<dyn Error>> {
    use std::os::unix::fs::{MetadataExt, symlink};
    let temp = tempfile::tempdir()?;
    let folder = temp.path().join("tree");
    let target = temp.path().join("target");
    std::fs::create_dir_all(folder.join("sub"))?;
    std::fs::create_dir(&target)?;
    std::fs::create_dir(target.join("tree"))?;
    std::fs::write(folder.join("a"), b"tree data")?;
    std::fs::hard_link(folder.join("a"), folder.join("sub/b"))?;
    symlink("../missing", folder.join("sub/link"))?;
    let link = temp.path().join("literal-link");
    symlink("absent", &link)?;
    symlink("existing-victim", target.join("literal-link"))?;
    let sources = capture_sources(vec![uri(&folder)?, uri(&link)?]).await;
    let requested = sources.iter().map(|s| json!(s.uri.as_str())).collect();
    let engine = engine(temp.path()).await?;
    let report = run_batch(
        &engine,
        &LocalBackend,
        sources,
        uri(&target)?,
        OpContext::new(DirGeneration(1)),
        BatchOptions { keep_both: true, ..BatchOptions::default() },
        &mut |_| {},
    )
    .await;
    assert_eq!((report.phase, report.copied, report.failed), (3, 2, 0), "{}", report.encode(true));
    assert_eq!(report.snapshot_value(true)["bytesTotal"], "9");
    assert!(
        report.rows[0]["completedSteps"].as_array().is_some_and(|s| s.len() == 7),
        "expected seven completed steps, got {}",
        report.rows[0]["completedSteps"]
    );
    let copied = target.join("tree (2)");
    assert_eq!(std::fs::read(copied.join("a"))?, b"tree data");
    assert_eq!(
        std::fs::metadata(copied.join("a"))?.ino(),
        std::fs::metadata(copied.join("sub/b"))?.ino()
    );
    assert_eq!(std::fs::read_link(copied.join("sub/link"))?, Path::new("../missing"));
    assert_eq!(std::fs::read_link(target.join("literal-link (2)"))?, Path::new("absent"));
    assert_eq!(std::fs::read_link(target.join("literal-link"))?, Path::new("existing-victim"));
    let archive = archive_report(report, requested, uri(&target)?.to_string());
    let saved = temp.path().join("reports");
    crate::report_store::save(&archive, &saved)?;
    let loaded = crate::report_store::load(&saved)?.ok_or("report missing")?;
    assert_eq!(loaded.report, archive);
    Ok(())
}
#[tokio::test]
async fn recursive_partial_failure_is_explicit_and_refreshes_destination()
-> Result<(), Box<dyn Error>> {
    let temp = tempfile::tempdir()?;
    let source = temp.path().join("tree");
    let target = temp.path().join("target");
    std::fs::create_dir(&source)?;
    std::fs::create_dir(&target)?;
    std::fs::write(source.join("file"), b"selected")?;
    let engine = engine(temp.path()).await?;
    let mut changed = false;
    let mut fixture_result: std::io::Result<()> = Ok(());
    let report = run_batch(
        &engine,
        &LocalBackend,
        capture_sources(vec![uri(&source)?]).await,
        uri(&target)?,
        OpContext::new(DirGeneration(1)),
        BatchOptions::default(),
        &mut |r| {
            if r.phase == 2 && !changed {
                changed = true;
                // Keep the old inode alive so reuse cannot accidentally satisfy the observation.
                fixture_result = std::fs::rename(source.join("file"), temp.path().join("retained"))
                    .and_then(|()| std::fs::write(source.join("file"), b"replacement"));
            }
        },
    )
    .await;
    fixture_result?;
    assert_eq!((report.phase, report.copied, report.failed), (3, 0, 1));
    assert!(report.changed, "partially published tree must mark destination changed");
    assert!(target.join("tree").is_dir(), "expected published tree at {target:?}");
    hics_fm_test_fs::assert_absent!(
        target.join("tree/file"),
        "partial tree unexpectedly contains file at {target:?}"
    );
    assert_eq!(report.rows[0]["completedSteps"].as_array().ok_or("steps missing")?.len(), 1);
    assert!(
        report.rows[0]["detail"]
            .as_str()
            .ok_or("detail")?
            .ends_with(&crate::model::message("job_partial", &["1", ""]).to_string()),
        "partial tree warning missing from {}",
        report.rows[0]["detail"]
    );
    Ok(())
}

#[tokio::test]
async fn paste_guard_rejects_replacement_before_copy_preflight() -> Result<(), Box<dyn Error>> {
    let temp = tempfile::tempdir()?;
    let target = temp.path().join("target");
    let saved = temp.path().join("saved");
    let source = temp.path().join("source");
    std::fs::create_dir(&target)?;
    std::fs::write(&source, b"unchanged")?;
    let target_uri = uri(&target)?;
    let expected = LocalBackend
        .stat(&target_uri, Follow::NoFollow, StatSync::Refresh, OpContext::new(DirGeneration(1)))
        .await?
        .local_identity
        .ok_or("missing identity")?;
    std::fs::rename(&target, &saved)?;
    std::fs::create_dir(&target)?;
    let engine = engine(temp.path()).await?;
    let mut context = OpContext::new(DirGeneration(1));
    context.destination_guard = Some((target_uri.clone(), expected));
    let report = run_batch(
        &engine,
        &LocalBackend,
        capture_sources(vec![uri(&source)?]).await,
        target_uri,
        context,
        BatchOptions::default(),
        &mut |_| {},
    )
    .await;
    assert_eq!(report.phase, 5);
    assert_eq!(report.copied, 0);
    assert_eq!(std::fs::read_dir(&target)?.count(), 0);
    assert_eq!(std::fs::read_dir(&saved)?.count(), 0);
    assert_eq!(std::fs::read(&source)?, b"unchanged");
    Ok(())
}

#[tokio::test]
async fn paste_missing_first_source_records_error_and_copies_next() -> Result<(), Box<dyn Error>> {
    let temp = tempfile::tempdir()?;
    let missing = temp.path().join("missing");
    let existing = temp.path().join("existing");
    let target = temp.path().join("target");
    std::fs::write(&existing, b"available source")?;
    std::fs::create_dir(&target)?;
    let sources = capture_sources(vec![uri(&missing)?, uri(&existing)?]).await;
    assert!(sources[0].expected.is_none(), "missing input unexpectedly acquired an identity");
    assert!(sources[1].expected.is_some(), "second input lost its valid identity");
    let engine = engine(temp.path()).await?;
    let report = run_batch(
        &engine,
        &LocalBackend,
        sources,
        uri(&target)?,
        OpContext::new(DirGeneration(1)),
        BatchOptions::default(),
        &mut |_| {},
    )
    .await;
    assert_eq!((report.total, report.processed, report.failed, report.copied), (2, 2, 1, 1));
    assert_eq!(report.rows.len(), 2);
    assert_eq!(report.rows[0]["uri"], uri(&missing)?.as_str());
    assert_eq!(report.rows[0]["status"], "error");
    assert!(
        !report.rows[0]["detail"].as_str().ok_or("missing error detail")?.is_empty(),
        "missing source has no actionable error"
    );
    assert_eq!(report.rows[1]["uri"], uri(&existing)?.as_str());
    assert_eq!(report.rows[1]["status"], "ok");
    assert_eq!(std::fs::read(target.join("existing"))?, b"available source");
    assert_eq!(std::fs::read(&existing)?, b"available source");
    hics_fm_test_fs::assert_absent!(missing, "copy created missing source {missing:?}");
    hics_fm_test_fs::assert_absent!(
        target.join("missing"),
        "missing source produced a destination in {target:?}"
    );
    Ok(())
}

#[tokio::test]
async fn paste_cancelled_before_mutation_preserves_sources_and_destination()
-> Result<(), Box<dyn Error>> {
    let temp = tempfile::tempdir()?;
    let first = temp.path().join("first");
    let second = temp.path().join("second");
    let target = temp.path().join("target");
    std::fs::write(&first, b"first source")?;
    std::fs::write(&second, b"second source")?;
    std::fs::create_dir(&target)?;
    let sources = capture_sources(vec![uri(&first)?, uri(&second)?]).await;
    let engine = engine(temp.path()).await?;
    let context = OpContext::new(DirGeneration(1));
    let cancellation = context.cancellation.clone();
    let mut cancelled = false;
    let report = run_batch(
        &engine,
        &LocalBackend,
        sources,
        uri(&target)?,
        context,
        BatchOptions::default(),
        &mut |report| {
            if report.phase == 2 {
                cancellation.cancel();
                cancelled = true;
            }
        },
    )
    .await;
    assert!(cancelled, "fixture must reach the mutation boundary after preflight");
    assert_eq!((report.phase, report.processed, report.copied), (4, 0, 0));
    assert_eq!(std::fs::read_dir(&target)?.count(), 0);
    assert_eq!(std::fs::read(&first)?, b"first source");
    assert_eq!(std::fs::read(&second)?, b"second source");
    assert!(
        engine.recovery_report().await?.pending.is_empty(),
        "failed preflight left pending recovery"
    );
    let records = std::fs::read_to_string(temp.path().join("state/undo.jsonl"))?;
    assert!(!records.contains("op.begin"), "rejected preflight journal contains op.begin");
    Ok(())
}

#[test]
fn error_export_includes_late_rows_and_refuses_partial_clipboard_data() {
    let mut results = vec![json!({"status":"ok","detail":"not an error"}); 201];
    results.push(json!({"status":"error","uri":"file:///raw-%FF","detail":"denied"}));
    let mut report = json!({"summary":{"error":"Stopped"},"results":results});
    assert_eq!(report_errors(&report), "Stopped\nfile:///raw-%FF: denied");
    report["results"][201]["detail"] = Value::String("Ж".repeat(2 * 1024 * 1024));
    assert!(report_errors(&report).is_empty(), "oversized error detail must be rejected");
}

#[tokio::test]
async fn ten_sources_one_unreadable_preserves_all_report_outcomes() -> Result<(), Box<dyn Error>> {
    let temp = tempfile::tempdir()?;
    let target = temp.path().join("destination");
    std::fs::create_dir(&target)?;
    let mut inputs = Vec::new();
    for index in 0..10u8 {
        let path = temp.path().join(index.to_string());
        std::fs::write(&path, [index])?;
        inputs.push(uri(&path)?);
    }
    let sources = capture_sources(inputs.clone()).await;
    let denied = temp.path().join("4");
    std::fs::set_permissions(&denied, std::fs::Permissions::from_mode(0o000))?;
    // Privileged runners bypass mode bits. Still require a real mid-batch failure.
    match std::fs::File::open(&denied) {
        Ok(_) => std::fs::remove_file(&denied)?,
        Err(e) => assert_eq!(e.kind(), std::io::ErrorKind::PermissionDenied),
    }
    let engine = engine(temp.path()).await?;
    let report = run_batch(
        &engine,
        &LocalBackend,
        sources,
        uri(&target)?,
        OpContext::new(DirGeneration(1)),
        BatchOptions::default(),
        &mut |_| {},
    )
    .await;
    assert_eq!((report.total, report.processed, report.copied, report.failed), (10, 10, 9, 1));
    let requested = inputs.iter().map(|source| Value::String(source.to_string())).collect();
    let saved = archive_report(report, requested, target.display().to_string());
    let rows = saved["results"].as_array().ok_or("results")?;
    assert_eq!(rows.len(), 10);
    for (index, row) in (0..10u8).zip(rows) {
        let path = target.join(index.to_string());
        assert_eq!(row["uri"], inputs[usize::from(index)].as_str());
        if index == 4 {
            assert_eq!(row["status"], "error");
            assert!(
                !row["detail"].as_str().ok_or("error reason")?.trim().is_empty(),
                "failure for {path:?} has no explanation"
            );
            hics_fm_test_fs::assert_absent!(
                path,
                "rejected transfer unexpectedly published {path:?}"
            );
        } else {
            assert_eq!(row["status"], "ok");
            assert_eq!(std::fs::read(path)?, [index]);
        }
    }
    Ok(())
}

#[path = "copy_group_tests.rs"]
mod groups;

#[test]
fn sparse_progress_uses_whole_range_for_the_bar_and_only_data_for_speed() {
    const GB: u64 = 1_000_000_000;
    let progress = CopyProgress::default();
    let mut report = Report::default();
    let mut rates = TransferEstimate::default();
    let t = std::time::Instant::now();
    progress.begin(100 * GB);
    rates.observe(progress.snapshot(), t);
    progress.advance_extent(50 * GB, GB);
    report.transfer = progress.snapshot();
    let midpoint = report.snapshot_value(false);
    assert_eq!(midpoint["currentBytes"], "50000000000");
    assert_eq!(midpoint["currentTotalBytes"], "100000000000");
    let estimate = rates.observe(report.transfer, t + Duration::from_secs(2));
    assert_eq!(estimate.speed_bps, Some(500_000_000.0));
    assert_eq!(estimate.eta_seconds, Some(2.0));
    progress.advance_extent(100 * GB, 0);
    report.transfer = progress.snapshot();
    let end = report.snapshot_value(false);
    assert_eq!(end["currentBytes"], end["currentTotalBytes"]);
    assert_eq!(report.transfer.data_bytes, Some(GB));
    assert!(
        !rates.observe(report.transfer, t + Duration::from_secs(6)).stalled,
        "hole coverage must not be a stall"
    );
    progress.finalizing();
    report.transfer = progress.snapshot();
    assert_eq!(report.snapshot_value(false)["currentStage"], "finalizing");
    assert_eq!(report.copied, 0, "preparation must not count as publication");
}

#[test]
fn aggregate_eta_counts_partial_sparse_files_without_claiming_commit() {
    let mut estimate = TransferEstimate::default();
    let mut r = Report { phase: 2, total: 10, ..Report::default() };
    let t = Instant::now();
    let start = r.progress_snapshot(&mut estimate, t);
    assert!(start["batchEtaSeconds"].is_null(), "ETA during warmup {start}");
    r.processed = 2;
    r.transfer = CopyProgressSnapshot {
        attempt: 2,
        logical_bytes: 50,
        total_bytes: Some(100),
        data_bytes: Some(1),
        stage: CopyStage::Data,
    };
    let next = r.progress_snapshot(&mut estimate, t + Duration::from_secs(2));
    assert_eq!(next["batchEtaSeconds"], 6.0);
    assert_eq!(next["processed"], 2);
    assert_eq!(next["currentBytes"], "50");
    r.pause = PauseStatus::Paused;
    let paused = r.progress_snapshot(&mut estimate, t + Duration::from_secs(3));
    assert!(paused["batchEtaSeconds"].is_null(), "paused ETA {paused}");
    r.pause = PauseStatus::Running;
    let resumed = r.progress_snapshot(&mut estimate, t + Duration::from_secs(4));
    assert!(resumed["batchEtaSeconds"].is_null(), "ETA reused after pause {resumed}");
    r.phase = 4;
    let cancelled = r.progress_snapshot(&mut estimate, t + Duration::from_secs(5));
    assert!(cancelled["batchEtaSeconds"].is_null(), "cancelled ETA {cancelled}");
}

#[path = "copy_link_tests.rs"]
mod links;

#[path = "copy_decision_tests.rs"]
mod decisions;
