//! Pause-aware batch preflight.
use super::*;
// Construct the next request only after the pause boundary, and keep progress live
// while an already issued request completes. No future is dropped to fake a pause.
pub(super) async fn preflight_step<T, F: std::future::Future<Output = Result<T, VfsError>>>(
    context: &OpContext,
    request: impl FnOnce() -> F,
    report: &mut Report,
    last: &mut tokio::time::Instant,
    progress: &mut impl FnMut(&Report),
) -> Result<T, VfsError> {
    let work = async {
        context.copy_step().await?;
        request().await
    };
    tokio::pin!(work);
    let period = UPDATE_PERIOD;
    // A cached result wins the biased select without registering a runtime timer.
    // The first poll may itself consume the entire reporting period.
    let deadline = tokio::time::Instant::now() + period;
    let mut ticks = None;
    loop {
        tokio::select! {
            biased;
            result = &mut work => { report.pause = PauseStatus::Running; return result; },
            _ = async {
                ticks.get_or_insert_with(|| {
                    let mut timer = tokio::time::interval_at(deadline, period);
                    timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                    timer
                }).tick().await
            } => {
                report.pause = context.copy_pause.as_ref().map_or(PauseStatus::Running, |pause| pause.status());
                if last.elapsed() >= period { progress(report); *last = tokio::time::Instant::now(); }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::copy_job::tests::{SpaceProbe, capture_sources, engine, guarded_sources, uri};
    use std::{error::Error, time::Duration};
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
                    replacement_result = std::fs::rename(&target, &saved)
                        .and_then(|()| std::fs::create_dir(&target));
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
    async fn paused_batch_waits_before_begin_and_can_resume_or_cancel() -> Result<(), Box<dyn Error>>
    {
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
                Some(&pause),
                run_batch(
                    &engine,
                    &LocalBackend,
                    guarded_sources(vec![uri(&source)?]).await?,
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
                assert!(
                    records.is_empty(),
                    "cancellation before publication wrote journal entries"
                );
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
                progress_tick().await;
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
            let captured = guarded_sources(vec![uri(&a)?, uri(&b)?]).await?;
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
                Some(&pause),
                run_batch(
                    &engine,
                    &backend,
                    captured,
                    uri(&target)?,
                    context,
                    BatchOptions::default(),
                    &mut |report| {
                        if report.phase == 1 && backend.active.load(Ordering::SeqCst) && !requested
                        {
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
                "preflight pause requested={requested}, acknowledged={acknowledged}, phase={}, checked={}, failed={}, error={}",
                report.phase,
                report.checked_sources,
                report.failed,
                report.error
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
        let captured = guarded_sources(vec![uri(&a)?]).await?;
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
        context.copy_pause = Some(pause.clone());
        let cancellation = context.cancellation.clone();
        let engine = engine(temp.path()).await?;
        let mut acknowledged = false;
        let report = disk_guard(
            Duration::from_secs(3),
            Some(&pause),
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
    mod transfer {
        use super::*;

        pub(super) struct TransferGate {
            pub(super) data: Arc<tokio::sync::Notify>,
            pub(super) finalizing: Arc<tokio::sync::Notify>,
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
                    progress_tick().await;
                    tokio::select! { _ = data.notified() => {}, _ = context.cancellation.cancelled() => return Err(VfsError::Cancelled) }
                    progress.finalizing();
                    progress_tick().await;
                    tokio::select! { _ = finalizing.notified() => {}, _ = context.cancellation.cancelled() => return Err(VfsError::Cancelled) }
                    LocalBackend.copy_file(&from, &to, options, context).await
                })
            }
        }
    }
    use transfer::TransferGate;
    #[tokio::test(start_paused = true)]
    async fn active_transfer_reports_data_and_finalization_before_commit()
    -> Result<(), Box<dyn Error>> {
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
            None,
            run_batch(
                &engine,
                &LocalBackend,
                guarded_sources(vec![uri(&source)?]).await?,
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
        let backend =
            CancelSourceStat { source: uri(&source)?, cancel: context.cancellation.clone() };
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
                assert_eq!(
                    report.space_warning_kind, "unreadable",
                    "identify the measurement error"
                );
                assert_ne!(
                    report.copy_safety, "direct",
                    "no direct fallback without a measurement"
                );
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
    mod groups {
        //! Regression coverage for grouped preflight fallback.
        use super::*;

        /// Alternate whole-request failure, malformed reply and per-item failure.
        /// The fourth group uses the ordinary sibling implementation.
        #[derive(Default)]
        struct GroupProbe {
            reject_group: bool,
            sizes: std::sync::Mutex<Vec<usize>>,
            singles: std::sync::Mutex<Vec<Uri>>,
        }
        impl VfsBackend for GroupProbe {
            fn stat_siblings(
                &self,
                uris: &[Uri],
                sync: StatSync,
                limit: usize,
                context: OpContext,
            ) -> Option<hics_fm_vfs::StatGroup> {
                let mut sizes =
                    self.sizes.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                sizes.push(uris.len());
                let count = uris.len();
                if self.reject_group {
                    let uri = uris.first()?.clone();
                    return Some(Box::pin(async move { Err(VfsError::SourceChanged { uri }) }));
                }
                match sizes.len() {
                    1 => Some(Box::pin(async {
                        Err(VfsError::Unsupported { op: "stat_siblings", scheme: "test" })
                    })),
                    2 => Some(Box::pin(async { Ok(Vec::new()) })),
                    3 => Some(Box::pin(async move {
                        Ok((0..count)
                            .map(|_| Err(VfsError::Unsupported { op: "stat", scheme: "test" }))
                            .collect())
                    })),
                    _ => LocalBackend.stat_siblings(uris, sync, limit, context),
                }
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
                self.singles
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .push(uri.clone());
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
                LocalBackend.filesystem_space(uri, context)
            }
        }

        #[tokio::test]
        async fn fallback_keeps_order_conflicts_and_single_publication()
        -> Result<(), Box<dyn Error>> {
            let temp = tempfile::tempdir()?;
            let target = temp.path().join("target");
            std::fs::create_dir(&target)?;
            let mut inputs = Vec::new();
            for index in 0u8..128 {
                let path = temp.path().join(index.to_string());
                std::fs::write(&path, [index])?;
                inputs.push(uri(&path)?);
            }
            std::fs::write(target.join("96"), b"occupied")?;
            let captured = capture_sources(inputs.clone()).await;
            let engine = engine(temp.path()).await?;
            let probe = GroupProbe::default();
            let mut processed = 0;
            let report = run_batch(
                &engine,
                &probe,
                captured,
                uri(&target)?,
                OpContext::new(DirGeneration(1)),
                BatchOptions::default(),
                &mut |r| {
                    assert!(
                        r.processed >= processed,
                        "progress moved backwards from {processed} to {}",
                        r.processed
                    );
                    processed = r.processed;
                },
            )
            .await;
            assert_eq!(
                *probe.sizes.lock().map_err(|_| "sizes lock")?,
                [64, 32, 16, 16],
                "failed groups must halve the next request, respecting the minimum"
            );
            let single_sources: Vec<_> = probe
                .singles
                .lock()
                .map_err(|_| "singles lock")?
                .iter()
                .filter(|u| inputs.contains(u))
                .cloned()
                .collect();
            assert_eq!(
                single_sources.len(),
                112,
                "only affected siblings need individual preflight"
            );
            for (i, item) in single_sources.iter().enumerate() {
                assert_eq!(item, &inputs[i], "unexpected fallback source at index {i}");
            }
            assert_eq!(
                (report.processed, report.copied, report.failed),
                (128, 127, 1),
                "only the occupied destination should fail: {}",
                report.error
            );
            for (index, input) in inputs.iter().enumerate() {
                assert_eq!(
                    report.rows[index]["uri"],
                    input.as_str(),
                    "unexpected source at index {index}"
                );
                let bytes = std::fs::read(target.join(index.to_string()))?;
                if index == 96 {
                    assert_eq!(bytes, b"occupied", "failed item must not overwrite conflict");
                } else {
                    assert_eq!(
                        bytes,
                        [u8::try_from(index)?],
                        "incorrect destination bytes at index {index}"
                    );
                }
            }
            assert!(
                engine.recovery_report().await?.pending.is_empty(),
                "fallback left a pending journal operation"
            );
            Ok(())
        }

        #[tokio::test]
        async fn source_swap_is_never_retried_as_a_failed_accelerator() -> Result<(), Box<dyn Error>>
        {
            let temp = tempfile::tempdir()?;
            let target = temp.path().join("destination");
            std::fs::create_dir(&target)?;
            let mut inputs = Vec::new();
            for file in ["left", "right"] {
                let path = temp.path().join(file);
                std::fs::write(&path, file)?;
                inputs.push(uri(&path)?);
            }
            let engine = engine(temp.path()).await?;
            let probe = GroupProbe { reject_group: true, ..GroupProbe::default() };
            let report = run_batch(
                &engine,
                &probe,
                capture_sources(inputs.clone()).await,
                uri(&target)?,
                OpContext::new(DirGeneration(1)),
                BatchOptions::default(),
                &mut |_| {},
            )
            .await;
            assert_eq!(
                (report.phase, report.processed, report.copied),
                (5, 0, 0),
                "source change must stop publication: {}",
                report.error
            );
            assert_eq!(
                report.error,
                crate::model::message("copy_source_identity", &[]).to_string(),
                "source failure must be explained"
            );
            assert_eq!(
                std::fs::read_dir(&target)?.count(),
                0,
                "unexpected output after source substitution"
            );
            let singles = probe.singles.lock().map_err(|_| "singles lock")?;
            assert!(
                !singles.iter().any(|u| inputs.contains(u)),
                "unexpected retry of failed identity check: {singles:?}"
            );
            Ok(())
        }

        #[test]
        fn presentation_omits_accumulated_rows_and_undo_without_changing_counters() {
            let id = hics_fm_vfs::LocalIdentity {
                device_major: 8,
                device_minor: 2,
                inode: 9,
                mount_id: None,
                birth: None,
            };
            let report = Report {
                phase: 2,
                total: 5000,
                processed: 4999,
                copied: 4998,
                failed: 1,
                checked_sources: 5000,
                skipped: 1,
                bytes: 4096 * 4998,
                bytes_total: Some(4096 * 5000),
                current: "file:///last".to_owned(),
                rows: vec![json!({"detail":"late entry"}); 4999],
                created_targets: vec![("file:///copy".to_owned(), id); 4998],
                ..Report::default()
            };
            let view = report.presentation();
            assert_eq!(
                view.snapshot_value(false),
                report.snapshot_value(false),
                "live summary must preserve every displayed counter"
            );
            assert_eq!(
                view.batch_sample().logical_bytes,
                report.batch_sample().logical_bytes,
                "ETA must observe the same logical coverage"
            );
            assert!(
                view.rows.is_empty() && view.created_targets.is_empty(),
                "presentation cannot retain the accumulated payload"
            );
            assert_eq!(
                report.created_targets.len(),
                4998,
                "presentation cannot consume Undo evidence"
            );
        }

        #[tokio::test]
        async fn local_window_falls_back_on_conflict_and_undo_preserves_existing_file()
        -> Result<(), Box<dyn Error>> {
            let dir = tempfile::tempdir()?;
            let target = dir.path().join("target");
            std::fs::create_dir(&target)?;
            let mut inputs = Vec::new();
            for index in 0..70u8 {
                let path = dir.path().join(index.to_string());
                std::fs::write(&path, [index; 4096])?;
                inputs.push(uri(&path)?);
            }
            let existing = target.join("68");
            std::fs::write(&existing, b"occupied")?;
            let engine = engine(dir.path()).await?;
            let context = || OpContext::new(DirGeneration(1));
            let report = run_batch(
                &engine,
                &LocalBackend,
                capture_sources(inputs).await,
                uri(&target)?,
                context(),
                BatchOptions::default(),
                &mut |_| {},
            )
            .await;
            assert_eq!(
                (report.processed, report.copied, report.skipped),
                (70, 69, 1),
                "conflict must remain skipped"
            );
            assert_eq!(
                report.bytes,
                69 * 4096,
                "logical bytes must not include the existing target"
            );
            assert_eq!(
                report.created_targets.len(),
                69,
                "record exactly one identity per creation"
            );
            // Capability depends on actual mount type and fstatfs latency. The GUI
            // acceptance probe separately requires real grouped dispatch on its host.
            assert!(
                matches!((report.windows, report.window_items), (1, 64) | (0, 0)),
                "the conflicting tail cannot use grouped dispatch"
            );
            let records = report
                .created_targets
                .into_iter()
                .map(|(target, id)| hics_fm_ops::CopyBatchEntry { target, identity: id.into() })
                .collect();
            let op = engine.remember_copy_batch(records, context()).await?;
            let receipts = engine.undo_copy_batch(op, context()).await?;
            assert_eq!(receipts.len(), 69, "one Undo covers grouped and individual receipts");
            assert_eq!(std::fs::read_dir(&target)?.count(), 1, "no new target may survive");
            assert_eq!(
                std::fs::read(existing)?,
                b"occupied",
                "Undo must never remove the conflict"
            );
            for index in 0..70u8 {
                assert_eq!(
                    std::fs::read(dir.path().join(index.to_string()))?,
                    [index; 4096],
                    "original {index} changed"
                );
            }
            Ok(())
        }

        #[tokio::test]
        async fn window_stops_on_replaced_second_source_without_replaying_prefix()
        -> Result<(), Box<dyn Error>> {
            let dir = tempfile::tempdir()?;
            let dst = dir.path().join("dst");
            std::fs::create_dir(&dst)?;
            let mut ctx = OpContext::new(DirGeneration(1));
            let parent = uri(&dst)?;
            ctx.batch_directory =
                Some((parent.clone(), std::sync::Arc::new(std::fs::File::open(&dst)?)));
            let expected = LocalBackend
                .stat(&parent, Follow::NoFollow, StatSync::Refresh, ctx.child())
                .await?
                .local_identity;
            let mut requests = Vec::new();
            for name in ["a", "b", "c"] {
                let path = dir.path().join(name);
                std::fs::write(&path, name)?;
                let src = uri(&path)?;
                let mut options = CopyFileOptions::private_data();
                options.expected_target_parent = expected;
                options.expected_source = LocalBackend
                    .stat(&src, Follow::NoFollow, StatSync::Refresh, ctx.child())
                    .await?
                    .local_identity;
                requests.push((src, uri(&dst.join(name))?, options, 1));
            }
            std::fs::rename(dir.path().join("b"), dir.path().join("saved"))?;
            std::fs::write(dir.path().join("b"), "x")?;
            let result =
                engine(dir.path()).await?.copy_regular_window(requests, vec![], ctx).await?;
            assert!(matches!(result.as_slice(), [Ok(_), Err(_)]), "stop on first failed identity");
            assert_eq!(std::fs::read(dst.join("a"))?, b"a", "first receipt must survive");
            assert_eq!(
                std::fs::read_dir(dst)?.count(),
                1,
                "no replacement, suffix or staging file"
            );
            Ok(())
        }
    }
}
