//! Ordered metadata scheduling with optional backend batching.
use crate::{Follow, OpContext, StatSync, StatxLike, VfsBackend, VfsError};
use hics_fm_core::Uri;
use std::{num::NonZeroUsize, sync::Arc};
use tokio::task::JoinSet;

/// # Errors: returns an error when the operation fails.
/// Read at most 1024 metadata snapshots with bounded in-flight backend requests.
/// Results retain input order despite out-of-order completion. Any failure cancels the
/// batch's child scope and drops unfinished futures; running kernel syscalls may finish later.
/// Dropping this future also cancels its child requests without cancelling the caller's scope.
/// Requires a Tokio runtime. Sibling requests may share a pinned directory.
pub async fn stat_batch(
    backend: Arc<dyn VfsBackend>,
    uris: Vec<Uri>,
    follow: Follow,
    sync: StatSync,
    context: OpContext,
    concurrency: NonZeroUsize,
) -> Result<Vec<StatxLike>, VfsError> {
    schedule(backend, uris, follow, sync, context, concurrency, std::convert::identity).await
}

/// # Errors: returns an error when the operation fails.
/// Ordered per-URI results. Only scheduling failures and cancellation of the
/// whole request abort siblings. Keep the strict API for all-or-nothing callers.
pub async fn statx_batch(
    backend: Arc<dyn VfsBackend>,
    uris: Vec<Uri>,
    follow: Follow,
    sync: StatSync,
    context: OpContext,
    concurrency: NonZeroUsize,
) -> Result<Vec<Result<StatxLike, VfsError>>, VfsError> {
    schedule(backend, uris, follow, sync, context, concurrency, Ok).await
}

async fn schedule<T: Send + 'static>(
    backend: Arc<dyn VfsBackend>,
    uris: Vec<Uri>,
    follow: Follow,
    sync: StatSync,
    context: OpContext,
    concurrency: NonZeroUsize,
    classify: fn(Result<StatxLike, VfsError>) -> Result<T, VfsError>,
) -> Result<Vec<T>, VfsError> {
    context.check()?;
    if uris.len() > 1024 || concurrency.get() > 64 {
        return Err(VfsError::InvalidInput("batch.limit".into()));
    }
    tokio::runtime::Handle::try_current()
        .map_err(|_| VfsError::InvalidInput("batch.no_runtime".into()))?;
    let context = context.child();
    let _cancel_on_drop = context.cancellation.clone().drop_guard();
    let count = uris.len();
    if follow == Follow::NoFollow && concurrency.get() > 1 {
        if let Some(request) =
            backend.stat_siblings(&uris, sync, concurrency.get(), context.child())
        {
            match request.await {
                Ok(rows) if rows.len() == count => {
                    context.check()?;
                    return rows.into_iter().map(classify).collect();
                },
                Err(e @ (VfsError::Cancelled | VfsError::Timeout)) => return Err(e),
                _ => context.check()?,
            }
        }
    }
    let mut pending = uris.into_iter().enumerate();
    let mut jobs = JoinSet::new();
    let mut results: Vec<Option<T>> = (0..count).map(|_| None).collect();
    loop {
        context.check()?;
        while jobs.len() < concurrency.get() {
            let Some((index, uri)) = pending.next() else {
                break;
            };
            let backend = Arc::clone(&backend);
            let request = context.child();
            jobs.spawn(async move {
                request.check()?;
                let metadata = backend.stat(&uri, follow, sync, request.clone()).await;
                request.check()?;
                Ok::<_, VfsError>((index, classify(metadata)?))
            });
        }
        if jobs.is_empty() {
            break;
        }
        let finished = tokio::select! {
            biased;
            _ = context.cancellation.cancelled() => return Err(VfsError::Cancelled),
            _ = deadline(context.deadline) => return Err(VfsError::Timeout),
            finished = jobs.join_next() => finished,
        };
        context.check()?;
        let (index, metadata) = finished
            .ok_or_else(|| VfsError::Worker("batch.incomplete".into()))?
            .map_err(|error| VfsError::worker_failure("batch.stat.join", error))??;
        let slot =
            results.get_mut(index).ok_or_else(|| VfsError::Worker("batch.invalid_index".into()))?;
        if slot.replace(metadata).is_some() {
            return Err(VfsError::Worker("batch.duplicate_result".into()));
        }
    }
    context.check()?;
    results
        .into_iter()
        .map(|value| value.ok_or_else(|| VfsError::Worker("batch.missing_result".into())))
        .collect()
}
async fn deadline(at: Option<std::time::Instant>) {
    match at {
        Some(at) => tokio::time::sleep_until(tokio::time::Instant::from_std(at)).await,
        None => std::future::pending::<()>().await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DirStream, EntryKind, ListOptions};
    use hics_fm_core::DirGeneration;
    use std::{
        future::Future,
        pin::Pin,
        sync::atomic::{AtomicUsize, Ordering},
        time::{Duration, Instant},
    };
    use tokio::sync::{Notify, mpsc};
    enum Event {
        Started(usize),
        Dropped,
    }
    struct Fake {
        gates: Vec<Arc<Notify>>,
        events: mpsc::UnboundedSender<Event>,
        active: Arc<AtomicUsize>,
        maximum: AtomicUsize,
        failure: Option<usize>,
    }
    struct Active {
        count: Arc<AtomicUsize>,
        events: mpsc::UnboundedSender<Event>,
    }
    impl Drop for Active {
        fn drop(&mut self) {
            self.count.fetch_sub(1, Ordering::SeqCst);
            let _ = self.events.send(Event::Dropped);
        }
    }
    impl VfsBackend for Fake {
        fn stat(
            &self,
            uri: &Uri,
            follow: Follow,
            sync: StatSync,
            _context: OpContext,
        ) -> Pin<Box<dyn Future<Output = Result<StatxLike, VfsError>> + Send + Sync>> {
            assert_eq!(follow, Follow::NoFollow);
            assert_eq!(sync, StatSync::Cached);
            let Some(index) = uri
                .as_str()
                .rsplit('/')
                .next()
                .and_then(|value| value.parse::<usize>().ok())
                .filter(|index| *index < self.gates.len())
            else {
                return Box::pin(async { Err(VfsError::InvalidInput("invalid fake URI".into())) });
            };
            let active = self.active.fetch_add(1, Ordering::SeqCst) + 1;
            self.maximum.fetch_max(active, Ordering::SeqCst);
            let guard = Active { count: Arc::clone(&self.active), events: self.events.clone() };
            let _ = self.events.send(Event::Started(index));
            let ready = self.gates[index].clone();
            let fail = self.failure == Some(index);
            Box::pin(async move {
                let _guard = guard;
                ready.notified().await;
                if fail {
                    return Err(VfsError::Unsupported { op: "injected stat", scheme: "fake" });
                }
                Ok(StatxLike {
                    mask: 0,
                    kind: EntryKind::File,
                    mode: None,
                    nlink: None,
                    uid: None,
                    gid: None,
                    ino: None,
                    size: Some(index as u64),
                    blocks: None,
                    blksize: 0,
                    atime: None,
                    mtime: None,
                    ctime: None,
                    btime: None,
                    dev: (0, 0),
                    rdev: (0, 0),
                    mnt_id: None,
                    attributes: 0,
                    attributes_mask: 0,
                    local_identity: None,
                })
            })
        }
        fn list(
            &self,
            _uri: &Uri,
            _options: ListOptions,
            _context: OpContext,
        ) -> Result<DirStream, VfsError> {
            unreachable!()
        }
    }
    type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;
    fn fixture(
        failure: Option<usize>,
    ) -> TestResult<(Arc<Fake>, mpsc::UnboundedReceiver<Event>, Vec<Uri>)> {
        let (tx, rx) = mpsc::unbounded_channel();
        Ok((
            Arc::new(Fake {
                gates: (0..3).map(|_| Arc::new(Notify::new())).collect(),
                events: tx,
                active: Arc::new(AtomicUsize::new(0)),
                maximum: AtomicUsize::new(0),
                failure,
            }),
            rx,
            (0..3)
                .map(|index| Uri::parse(&format!("file:///{}", index)))
                .collect::<Result<_, _>>()?,
        ))
    }
    #[tokio::test]
    async fn backend_without_watcher_refuses_registration() -> TestResult {
        let (backend, _, targets) = fixture(None)?;
        let backend: &dyn VfsBackend = backend.as_ref();
        assert!(backend.watcher().is_none(), "default backend must not advertise watcher");
        let result = backend
            .observe(
                &targets[0],
                crate::WatchMode::Shallow,
                OpContext::new(hics_fm_core::DirGeneration(1)),
            )
            .await;
        assert!(
            matches!(result, Err(VfsError::Unsupported { op: "watch", .. })),
            "registration without watcher should return Unsupported"
        );
        Ok(())
    }

    async fn started(events: &mut mpsc::UnboundedReceiver<Event>) -> TestResult<usize> {
        loop {
            if let Event::Started(index) = events.recv().await.ok_or("fake event channel closed")? {
                return Ok(index);
            }
        }
    }
    async fn drained(fake: &Fake, events: &mut mpsc::UnboundedReceiver<Event>) -> TestResult {
        while fake.active.load(Ordering::SeqCst) > 0 {
            events.recv().await.ok_or("fake event channel closed")?;
        }
        Ok(())
    }
    #[tokio::test]
    async fn bounded_admission_is_completion_driven_and_results_keep_input_order() -> TestResult {
        let (fake, mut events, uris) = fixture(None)?;
        let context = OpContext::new(DirGeneration(1));
        let parent = context.cancellation.clone();
        let batch = tokio::spawn(stat_batch(
            fake.clone(),
            uris,
            Follow::NoFollow,
            StatSync::Cached,
            context,
            NonZeroUsize::new(2).ok_or("nonzero concurrency")?,
        ));
        let mut first = vec![started(&mut events).await?, started(&mut events).await?];
        first.sort();
        assert_eq!(first, vec![0, 1]);
        fake.gates[1].notify_one();
        assert_eq!(started(&mut events).await?, 2);
        fake.gates[2].notify_one();
        fake.gates[0].notify_one();
        let result = batch.await??;
        assert_eq!(
            result.iter().map(|value| value.size).collect::<Vec<_>>(),
            vec![Some(0), Some(1), Some(2)]
        );
        assert_eq!(fake.maximum.load(Ordering::SeqCst), 2);
        assert!(!parent.is_cancelled(), "successful batch must not cancel the parent");
        Ok(())
    }
    #[tokio::test]
    async fn failure_and_owner_drop_release_siblings_without_starting_tail() -> TestResult {
        for drop_owner in [false, true] {
            let (fake, mut events, uris) = fixture(Some(0))?;
            let context = OpContext::new(DirGeneration(1));
            let parent = context.cancellation.clone();
            let batch = tokio::spawn(stat_batch(
                fake.clone(),
                uris,
                Follow::NoFollow,
                StatSync::Cached,
                context,
                NonZeroUsize::new(2).ok_or("nonzero concurrency")?,
            ));
            started(&mut events).await?;
            started(&mut events).await?;
            if drop_owner {
                batch.abort();
                assert!(
                    matches!(batch.await, Err(error) if error.is_cancelled()),
                    "aborted batch owner must yield a cancelled join"
                );
            } else {
                fake.gates[0].notify_one();
                assert!(
                    matches!(batch.await?, Err(VfsError::Unsupported { .. })),
                    "released failing request must preserve Unsupported"
                );
            }
            drained(&fake, &mut events).await?;
            assert!(
                !parent.is_cancelled(),
                "sibling cleanup must not cancel the parent, drop_owner={drop_owner}"
            );
            while let Ok(event) = events.try_recv() {
                assert!(
                    !matches!(event, Event::Started(2)),
                    "tail item 2 must not start after failure, drop_owner={drop_owner}"
                );
            }
        }
        Ok(())
    }
    #[tokio::test(start_paused = true)]
    async fn parent_cancel_and_deadline_bound_an_uncooperative_backend() -> TestResult {
        for timeout in [false, true] {
            let (fake, mut events, uris) = fixture(None)?;
            let mut context = OpContext::new(DirGeneration(1));
            let parent = context.cancellation.clone();
            if timeout {
                context.deadline = Some(Instant::now() + Duration::from_secs(1));
            }
            let batch = tokio::spawn(stat_batch(
                fake.clone(),
                uris,
                Follow::NoFollow,
                StatSync::Cached,
                context,
                NonZeroUsize::new(2).ok_or("nonzero concurrency")?,
            ));
            started(&mut events).await?;
            started(&mut events).await?;
            if !timeout {
                parent.cancel();
            }
            let result = batch.await?;
            assert!(
                if timeout {
                    matches!(result, Err(VfsError::Timeout))
                } else {
                    matches!(result, Err(VfsError::Cancelled))
                },
                "uncooperative request timeout={timeout}, actual {result:?}"
            );
            drained(&fake, &mut events).await?;
        }
        Ok(())
    }
    #[tokio::test]
    async fn invalid_limits_and_expired_context_never_admit_backend_work() -> TestResult {
        let (fake, mut events, uris) = fixture(None)?;
        for oversized in [false, true] {
            let input = if oversized { vec![uris[0].clone(); 1025] } else { uris.clone() };
            let concurrency =
                NonZeroUsize::new(if oversized { 2 } else { 65 }).ok_or("nonzero concurrency")?;
            assert!(
                matches!(
                    stat_batch(
                        fake.clone(),
                        input,
                        Follow::NoFollow,
                        StatSync::Cached,
                        OpContext::new(DirGeneration(1)),
                        concurrency
                    )
                    .await,
                    Err(VfsError::InvalidInput(_))
                ),
                "reject invalid batch before starting, oversized={oversized}"
            );
        }
        for cancelled in [false, true] {
            let mut context = OpContext::new(DirGeneration(1));
            context.deadline = Some(Instant::now());
            if cancelled {
                context.cancellation.cancel();
            }
            let result = stat_batch(
                fake.clone(),
                uris.clone(),
                Follow::NoFollow,
                StatSync::Cached,
                context,
                NonZeroUsize::new(2).ok_or("nonzero concurrency")?,
            )
            .await;
            assert!(
                if cancelled {
                    matches!(result, Err(VfsError::Cancelled))
                } else {
                    matches!(result, Err(VfsError::Timeout))
                },
                "expired batch cancelled={cancelled}, actual {result:?}"
            );
        }
        assert!(events.try_recv().is_err(), "invalid input must produce no backend notifications");
        assert_eq!(fake.maximum.load(Ordering::SeqCst), 0);
        Ok(())
    }
}
