//! Count engine admission queries separately from real per-file checks.
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_ops::{Journal, Limits, OperationEngine, State};
use hics_fm_vfs::{
    CopyFileOptions, CopyReceipt, DirStream, FilesystemSpace, Follow, ListOptions, OpContext,
    StatGroup, StatSync, StatxLike, VfsBackend, VfsError,
};
use std::{
    fs,
    future::Future,
    path::Path,
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
type Request<T> = Pin<Box<dyn Future<Output = Result<T, VfsError>> + Send + Sync>>;
type TestResult = Result<(), Box<dyn std::error::Error>>;
#[derive(Clone, Copy, PartialEq, Eq)]
enum Case {
    Publish,
    LostDriver,
    ObservationTimeout,
    Replaced,
    SwappedAfterProbe,
    TruncatedProbe,
    Strict,
    LowSpace,
    ReadOnly,
    CancelSpace,
    CancelStat,
    TimeoutStat,
}
struct Meter {
    case: Case,
    queries: AtomicUsize,
    singles: AtomicUsize,
    groups: AtomicUsize,
    available: u128,
    read_only: bool,
    cancel: Option<OpContext>,
}
impl VfsBackend for Meter {
    fn stat(&self, u: &Uri, f: Follow, s: StatSync, c: OpContext) -> Request<StatxLike> {
        self.singles.fetch_add(1, Ordering::Relaxed);
        LocalBackend.stat(u, f, s, c)
    }
    fn list(&self, u: &Uri, o: ListOptions, c: OpContext) -> Result<DirStream, VfsError> {
        LocalBackend.list(u, o, c)
    }
    fn stat_siblings(&self, u: &[Uri], s: StatSync, n: usize, c: OpContext) -> Option<StatGroup> {
        assert!(self.case != Case::LostDriver, "injected window driver failure");
        if self.case == Case::TimeoutStat {
            return Some(Box::pin(std::future::pending()));
        }
        if self.case == Case::CancelStat {
            let token = self.cancel.as_ref()?.cancellation.clone();
            return Some(Box::pin(async move {
                token.cancel();
                std::future::pending().await
            }));
        }
        let probe = LocalBackend.stat_siblings(u, s, n, c)?;
        if self.groups.fetch_add(1, Ordering::Relaxed) == 0 {
            return Some(probe);
        }
        let case = self.case;
        let source = u.get(1)?.to_local_path().ok()?;
        Some(Box::pin(async move {
            let mut rows = probe.await?;
            if case == Case::SwappedAfterProbe {
                fs::rename(&source, source.with_file_name("held"))
                    .and_then(|()| fs::write(&source, "different"))
                    .map_err(|e| VfsError::InvalidInput(e.to_string()))?;
            } else if case == Case::TruncatedProbe {
                rows.truncate(1);
            }
            Ok(rows)
        }))
    }
    fn stage_window(
        &self,
        files: &[(Uri, Uri, CopyFileOptions, u64)],
        context: &OpContext,
    ) -> Option<std::collections::VecDeque<hics_fm_vfs::ObservedCopyRequest>> {
        if self.case != Case::ObservationTimeout {
            return None;
        }
        let mut tickets = std::collections::VecDeque::<hics_fm_vfs::ObservedCopyRequest>::new();
        for (index, (src, dst, options, _)) in files.iter().enumerate() {
            let copy = LocalBackend.copy_file(src, dst, *options, context.child());
            tickets.push_back(Box::pin(async move {
                let receipt = copy.await?;
                // Inject only the read outcome. Both publications must be real.
                let observation = (index == 1).then_some(Err(VfsError::Timeout));
                Ok(hics_fm_vfs::ObservedCopy { receipt, observation })
            }));
        }
        Some(tickets)
    }
    fn copy_file(
        &self,
        a: &Uri,
        b: &Uri,
        o: CopyFileOptions,
        c: OpContext,
    ) -> Request<CopyReceipt> {
        LocalBackend.copy_file(a, b, o, c)
    }
    fn filesystem_space(&self, _: &Uri, c: OpContext) -> Request<FilesystemSpace> {
        self.queries.fetch_add(1, Ordering::Relaxed);
        let available_bytes = self.available;
        let read_only = self.read_only;
        let cancel = self.cancel.as_ref().map(|root| root.cancellation.clone());
        Box::pin(async move {
            c.check()?;
            if let Some(token) = cancel {
                token.cancel();
                std::future::pending::<()>().await;
            }
            Ok(FilesystemSpace {
                available_bytes,
                total_bytes: 1 << 30,
                allocation_unit: 4096,
                read_only,
                max_name_bytes: Some(255),
            })
        })
    }
}
fn uri(p: &Path) -> Result<Uri, hics_fm_core::UriError> {
    Uri::from_absolute_bytes(p.as_os_str().as_encoded_bytes())
}
async fn scenario(case: Case) -> TestResult {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let dst = root.join("out");
    fs::create_dir(&dst)?;
    let log = root.join("journal");
    let mut ctx = OpContext::new(DirGeneration(1));
    let meter = Arc::new(Meter {
        queries: AtomicUsize::new(0),
        singles: AtomicUsize::new(0),
        groups: AtomicUsize::new(0),
        case,
        available: (64 << 20) + 3 * 4096 - u128::from(case == Case::LowSpace),
        read_only: case == Case::ReadOnly,
        cancel: matches!(case, Case::CancelStat | Case::CancelSpace).then(|| ctx.clone()),
    });
    let engine = OperationEngine::open(log.clone(), meter.clone(), Limits::default()).await?;
    ctx.batch_directory = Some((uri(&dst)?, Arc::new(fs::File::open(&dst)?)));
    let parent = LocalBackend
        .stat(&uri(&dst)?, Follow::NoFollow, StatSync::Refresh, ctx.child())
        .await?
        .local_identity;
    let mut requests = vec![];
    for name in ["a", "b", "c"] {
        let src = root.join(name);
        fs::write(&src, name)?;
        let from = uri(&src)?;
        let mut options = CopyFileOptions::private_data();
        options.expected_source = LocalBackend
            .stat(&from, Follow::NoFollow, StatSync::Refresh, ctx.child())
            .await?
            .local_identity;
        options.expected_target_parent = parent;
        options.strict_durability = case == Case::Strict;
        requests.push((from, uri(&dst.join(name))?, options, 1));
    }
    if case == Case::Replaced {
        fs::rename(root.join("b"), root.join("held"))?;
        fs::write(root.join("b"), "different")?;
    }
    if case == Case::TimeoutStat {
        ctx.deadline = Some(std::time::Instant::now() + Duration::from_millis(100));
    }
    if case == Case::LostDriver {
        use hics_fm_ops::OperationError;
        let first = engine.copy_regular_window(requests.clone(), vec![], ctx.child()).await;
        assert!(
            matches!(first, Err(OperationError::WorkerFailure { .. })),
            "driver loss must be reported"
        );
        let retry = engine.copy_regular_window(requests, vec![], ctx).await;
        assert!(
            matches!(retry, Err(OperationError::RecoveryRequired)),
            "driver loss requires recovery"
        );
        return Ok(());
    }
    let result = tokio::time::timeout(
        Duration::from_secs(3),
        engine.copy_regular_window(requests, vec![], ctx),
    )
    .await?;
    assert_eq!(
        meter.queries.load(Ordering::Relaxed),
        usize::from(!matches!(case, Case::CancelStat | Case::TimeoutStat))
    );
    assert!(engine.drain(Duration::from_secs(2)).await, "journal must drain");
    drop(engine);
    let journal = Journal::open_existing(&log, Limits::default())?;
    if case == Case::ObservationTimeout {
        let receipts = result?;
        assert!(
            matches!(
                receipts.as_slice(),
                [Ok(_), Err(hics_fm_ops::OperationError::Uncertain { .. })]
            ),
            "lost uncertain prefix {receipts:?}"
        );
        let mut states = journal.events().iter().take(3).map(|event| journal.state(event.op));
        assert_eq!(states.next(), Some(Some(State::Committed)), "verified prefix");
        assert_eq!(states.next(), Some(Some(State::Pending)), "published file needs recovery");
        assert_eq!(states.next(), Some(Some(State::Aborted)), "unused intent");
        assert_eq!(fs::read(dst.join("a"))?, b"a", "first file");
        assert_eq!(fs::read(dst.join("b"))?, b"b", "published file");
        assert_eq!(fs::read_dir(dst)?.count(), 2, "suffix must not publish");
        return Ok(());
    }
    if matches!(case, Case::Replaced | Case::SwappedAfterProbe) {
        if case == Case::SwappedAfterProbe {
            assert_eq!(meter.groups.load(Ordering::Relaxed), 2);
            assert_eq!(
                meter.singles.load(Ordering::Relaxed),
                1,
                "only the first target was observed"
            );
        }
        let receipts = result?;
        assert!(
            matches!(receipts.as_slice(), [Ok(_), Err(_)]),
            "expected short prefix {receipts:?}"
        );
        let mut states = journal.events().iter().take(3).map(|event| journal.state(event.op));
        assert_eq!(states.next(), Some(Some(State::Committed)), "lost successful prefix");
        for _ in 0..2 {
            assert_eq!(states.next(), Some(Some(State::Aborted)), "unused intent still pending");
        }
        assert_eq!(fs::read_to_string(dst.join("a"))?, "a", "missing prefix");
        assert_eq!(fs::read_dir(&dst)?.count(), 1, "suffix published");
        assert_eq!(fs::read_to_string(root.join("b"))?, "different", "replacement changed");
    } else if matches!(case, Case::Publish | Case::Strict | Case::TruncatedProbe) {
        assert_eq!(meter.groups.load(Ordering::Relaxed), if case == Case::Strict { 1 } else { 2 });
        assert_eq!(
            meter.singles.load(Ordering::Relaxed),
            if case == Case::Publish { 3 } else { 6 },
            "verify every destination, re-read each source on a declined or strict window"
        );
        let receipts = result?;
        let ids = journal
            .events()
            .iter()
            .take(3)
            .map(|e| e.op)
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(ids.len(), if case == Case::Strict { 1 } else { 3 }, "wrong Begin grouping");
        assert_eq!(receipts.len(), 3);
        for (name, row) in ["a", "b", "c"].into_iter().zip(receipts) {
            assert_eq!(journal.state(row?.op), Some(State::Committed));
            assert_eq!(fs::read_to_string(dst.join(name))?, name);
        }
    } else {
        if case == Case::TimeoutStat {
            assert!(
                matches!(result, Err(hics_fm_ops::OperationError::Backend(VfsError::Timeout))),
                "unexpected timeout {result:?}"
            );
        } else if matches!(case, Case::ReadOnly | Case::LowSpace) {
            assert!(result?.is_empty(), "decline before first Begin");
        } else {
            assert!(
                matches!(result, Err(hics_fm_ops::OperationError::Backend(VfsError::Cancelled))),
                "unexpected cancellation {result:?}"
            );
        }
        assert_eq!(fs::read_dir(dst)?.count(), 0);
        assert!(journal.events().is_empty(), "unexpected mutation");
    }
    Ok(())
}
#[tokio::test]
async fn one_capacity_query_preserves_three_durable_receipts() -> TestResult {
    scenario(Case::Publish).await
}
#[tokio::test]
async fn window_rounds_each_file_before_admission() -> TestResult {
    scenario(Case::LowSpace).await
}
#[tokio::test]
async fn readonly_window_declines_before_begin() -> TestResult {
    scenario(Case::ReadOnly).await
}
#[tokio::test]
async fn cancellation_during_capacity_query_prevents_begin() -> TestResult {
    scenario(Case::CancelSpace).await
}

#[tokio::test]
async fn cancelled_sibling_probe_never_requests_capacity() -> TestResult {
    scenario(Case::CancelStat).await
}
#[tokio::test]
async fn stalled_sibling_probe_obeys_deadline() -> TestResult {
    scenario(Case::TimeoutStat).await
}

#[tokio::test]
async fn stale_source_aborts_unattempted_suffix_without_replay() -> TestResult {
    scenario(Case::Replaced).await
}

#[tokio::test]
async fn strict_copy_still_fences_each_publication() -> TestResult {
    scenario(Case::Strict).await
}

#[tokio::test]
async fn source_group_rechecks_pinned_file_after_probe_and_declines_short_rows() -> TestResult {
    scenario(Case::Publish).await?;
    scenario(Case::SwappedAfterProbe).await?;
    scenario(Case::TruncatedProbe).await
}

#[test]
fn normal_window_leaves_the_only_blocking_slot_for_backend_io() -> TestResult {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(1)
        .build()?;
    let result = runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(15), scenario(Case::Publish)).await
    });
    runtime.shutdown_background();
    result??;
    Ok(())
}

#[tokio::test]
async fn lost_window_driver_blocks_replay_until_recovery() -> TestResult {
    scenario(Case::LostDriver).await
}

#[tokio::test]
async fn staged_observation_timeout_preserves_prefix_and_stops_before_suffix() -> TestResult {
    scenario(Case::ObservationTimeout).await
}
