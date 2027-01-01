//! Headless host API. The caller owns the runtime, dispatch table and journal.
//! Cancel handles before draining the operation engine and shutting down the host.
//! Dropping a handle never blocks a UI thread or rolls back a committed write.
#![forbid(unsafe_code)]
#![deny(missing_docs, unreachable_pub)]
#![deny(
    clippy::let_underscore_must_use,
    clippy::missing_errors_doc,
    clippy::missing_panics_doc,
    clippy::wrong_self_convention
)]
#[cfg(feature = "unstable")]
mod actions;
/// Experimental contracts. Types and signatures may change between minor versions.
#[cfg(feature = "unstable")]
pub mod unstable {
    /// Declarative actions are not part of the stable Rust API.
    pub mod actions {
        pub use crate::actions::{
            ActionFilter, ActionHost, ActionSelection, Catalog, MenuEntry, PreparedAction,
        };
    }
}

use hics_fm_core::{DirGeneration, Uri};
use hics_fm_ops::{Mutation, OperationEngine, OperationError, Receipt};
use hics_fm_search::SearchError;
use hics_fm_vfs::{
    BackendRegistry, DirStream, DirectoryBatch, Follow, ListOptions, OpContext, StatSync,
    StatxLike, VfsError, WatchEvent, WatchMode, WatchSubscription,
};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
use tokio::{runtime::Runtime, sync::Semaphore};
use tokio_util::{sync::CancellationToken, task::AbortOnDropHandle};

/// An isolated host binding. No runtime, journal or XDG directory is opened implicitly.
/// Handles borrow their manager, so its dependencies outlive the session.
///
/// ```
#[doc = include_str!("example_host.md")]
/// let manager = FileManager::new(&rt, &backends, &engine);
/// assert!(manager.search(&root, "").is_err());
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub struct FileManager<'host> {
    runtime: &'host Runtime,
    registry: &'host BackendRegistry,
    engine: &'host OperationEngine,
    generation: AtomicU64,
    jobs: Arc<Semaphore>,
    searches: Arc<Semaphore>,
}

/// Exclusive directory receiver. Drop signals cancellation and closes the stream.
///
/// ```
#[doc = include_str!("example_host.md")]
/// # let fm = FileManager::new(&rt, &backends, &engine);
/// let mut listing: DirSession<'_> = fm.open_dir(&root, Default::default())?;
/// assert!(rt.block_on(listing.next()).transpose()?.is_some());
/// rt.block_on(listing.close())?;
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[must_use]
pub struct DirSession<'a> {
    stream: DirStream,
    _guard: tokio_util::sync::DropGuard,
    cancel: CancellationToken,
    _host: &'a FileManager<'a>,
}

/// Single subscription. No detached polling loop is created.
///
/// ```
#[doc = include_str!("example_host.md")]
/// # let fm = FileManager::new(&rt, &backends, &engine);
/// use hics_fm_vfs::WatchMode;
/// let mut watch: WatchHandle<'_> = rt.block_on(fm.watch(&root, WatchMode::Shallow))?;
/// watch.cancel();
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[must_use]
pub struct WatchHandle<'a> {
    source: Option<Box<dyn WatchSubscription>>,
    cancel: CancellationToken,
    _host: &'a FileManager<'a>,
}

/// A journalled job. The engine retains responsibility for any admitted mutation.
///
/// ```
#[doc = include_str!("example_host.md")]
/// # let fm = FileManager::new(&rt, &backends, &engine);
/// use hics_fm_ops::Mutation;
/// let path = tmp.path().join("reports");
/// let target = Uri::from_absolute_bytes(path.as_os_str().as_encoded_bytes())?;
/// let job: JobHandle<'_> = fm.operate(Mutation::Mkdir { target, mode: 0o700 })?;
/// rt.block_on(job.finish())?;
/// assert!(path.is_dir());
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[must_use]
pub struct JobHandle<'a> {
    task: AbortOnDropHandle<Result<Receipt, OperationError>>,
    cancel: CancellationToken,
    _host: &'a FileManager<'a>,
}

/// A bounded blocking search. Late results are discarded after cancellation.
///
/// ```
#[doc = include_str!("example_host.md")]
/// # let fm = FileManager::new(&rt, &backends, &engine);
/// let query: SearchSession<'_> = fm.search(&root, "needle")?;
/// query.cancel();
/// assert!(matches!(rt.block_on(query.finish()), Err(hics_fm_search::SearchError::Cancelled)));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[must_use]
pub struct SearchSession<'a> {
    task: AbortOnDropHandle<Result<String, SearchError>>,
    cancel: CancellationToken,
    _host: &'a FileManager<'a>,
}

impl<'host> FileManager<'host> {
    /// Use the host's immutable registry and already initialized operation engine.
    #[must_use]
    pub fn new(
        runtime: &'host Runtime,
        registry: &'host BackendRegistry,
        engine: &'host OperationEngine,
    ) -> Self {
        Self {
            runtime,
            registry,
            engine,
            generation: AtomicU64::new(1),
            jobs: Arc::new(Semaphore::new(64)),
            searches: Arc::new(Semaphore::new(2)),
        }
    }

    fn context(&self) -> OpContext {
        OpContext::new(DirGeneration(self.generation.fetch_add(1, Ordering::Relaxed)))
    }

    /// Start a bounded listing on the selected backend.
    ///
    /// # Errors
    /// Returns the backend resolution or listing error.
    pub fn open_dir(&self, uri: &Uri, options: ListOptions) -> Result<DirSession<'_>, VfsError> {
        let backend = self.registry.resolve_uri(uri, None)?;
        let context = self.context();
        let cancel = context.cancellation.clone();
        let guard = cancel.clone().drop_guard();
        let _entered = self.runtime.enter();
        let stream = backend.list(uri, options, context)?;
        Ok(DirSession { stream, cancel, _guard: guard, _host: self })
    }

    /// Observe metadata without following the final symlink.
    ///
    /// # Errors
    /// Reports resolution, worker or metadata failures.
    pub async fn stat(&self, uri: &Uri) -> Result<StatxLike, VfsError> {
        let backend = self.registry.resolve_uri(uri, None)?;
        let uri = uri.clone();
        let context = self.context();
        let _cancel = context.cancellation.clone().drop_guard();
        AbortOnDropHandle::new(self.runtime.spawn(async move {
            backend.stat(&uri, Follow::NoFollow, StatSync::Refresh, context).await
        }))
        .await
        .map_err(|e| VfsError::worker_failure("api.task", e))?
    }

    /// Register before listing. Cancelling registration also drops its eventual subscription.
    ///
    /// # Errors
    /// Reports registration or worker failures.
    pub async fn watch(&self, uri: &Uri, mode: WatchMode) -> Result<WatchHandle<'_>, VfsError> {
        let backend = self.registry.resolve_uri(uri, None)?;
        let uri = uri.clone();
        let context = self.context();
        let guard = context.cancellation.clone().drop_guard();
        let source = AbortOnDropHandle::new(
            self.runtime.spawn(async move { backend.observe(&uri, mode, context).await }),
        )
        .await
        .map_err(|e| VfsError::worker_failure("api.task", e))??;
        Ok(WatchHandle { cancel: guard.disarm(), source: Some(source), _host: self })
    }

    /// Submit a journalled operation. Admission and conflicts are decided by the engine.
    ///
    /// # Errors
    /// Returns Busy if all admission slots are held.
    pub fn operate(&self, operation: Mutation) -> Result<JobHandle<'_>, OperationError> {
        // Bound tasks even before the runtime first polls engine admission.
        let slot = self.jobs.clone().try_acquire_owned().map_err(|_| OperationError::Busy)?;
        let context = self.context();
        let cancel = context.cancellation.clone();
        let engine = self.engine.clone();
        let task = self.runtime.spawn(async move {
            let _slot = slot;
            engine.execute(operation, context).await
        });
        Ok(JobHandle { task: AbortOnDropHandle::new(task), cancel, _host: self })
    }

    /// One local name search without persistent state. At most two active workers per manager.
    ///
    /// # Errors
    /// Rejects empty or oversized queries and exhausted search capacity.
    pub fn search(&self, root: &Uri, query: &str) -> Result<SearchSession<'_>, SearchError> {
        if query.is_empty() || query.len() > 4096 {
            return Err(SearchError::Invalid("invalid query"));
        }
        let permit = self
            .searches
            .clone()
            .try_acquire_owned()
            .map_err(|_| SearchError::Invalid("search capacity exhausted"))?;
        let root = root.clone();
        let query = query.to_owned();
        let cancel = CancellationToken::new();
        let worker = cancel.clone();
        let task = self.runtime.spawn_blocking(move || {
            let _permit = permit;
            hics_fm_search::walk_names(&root, &query, || worker.is_cancelled())
        });
        Ok(SearchSession { task: AbortOnDropHandle::new(task), cancel, _host: self })
    }
}

impl DirSession<'_> {
    /// # Errors: returns an error when the operation fails.
    /// Receive a batch or terminal failure.
    pub async fn next(&mut self) -> Option<Result<DirectoryBatch, VfsError>> {
        self.stream.next().await
    }
    /// Stop this listing without affecting siblings.
    pub fn cancel(&self) {
        self.cancel.cancel();
    }
    /// Stop and wait for producer completion.
    ///
    /// # Errors
    /// Reports producer shutdown failures.
    pub async fn close(self) -> Result<(), VfsError> {
        self.cancel();
        self.stream.close().await
    }
}

impl WatchHandle<'_> {
    /// # Errors: returns an error when the operation fails.
    /// Receive one event on the host runtime.
    pub async fn next_event(&mut self) -> Option<Result<WatchEvent, VfsError>> {
        self.source.as_mut()?.next_event().await.transpose()
    }
    /// Revoke and release the subscription immediately. Idempotent.
    pub fn cancel(&mut self) {
        self.cancel.cancel();
        drop(self.source.take());
    }
}
impl Drop for WatchHandle<'_> {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl JobHandle<'_> {
    /// Request cancellation. Use finish to distinguish refusal from a completed commit.
    pub fn cancel(&self) {
        self.cancel.cancel();
    }
    /// Consume the handle and collect the actual journal outcome.
    ///
    /// # Errors
    /// Reports cancellation, engine or worker failures.
    pub async fn finish(mut self) -> Result<Receipt, OperationError> {
        (&mut self.task).await.map_err(|e| OperationError::worker_failure("api.task", e))?
    }
}
impl Drop for JobHandle<'_> {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl SearchSession<'_> {
    /// Signal the traversal to stop at the next cancellation boundary.
    pub fn cancel(&self) {
        self.cancel.cancel();
    }
    /// Collect the existing search report in its canonical JSON format.
    ///
    /// # Errors
    /// Reports cancellation or search worker errors.
    pub async fn finish(mut self) -> Result<String, SearchError> {
        let result = (&mut self.task).await.map_err(std::io::Error::other)?;
        if self.cancel.is_cancelled() { Err(SearchError::Cancelled) } else { result }
    }
}
impl Drop for SearchSession<'_> {
    fn drop(&mut self) {
        self.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hics_fm_backend_local::LocalBackend;
    use hics_fm_ops::Limits;
    use std::time::Duration;

    #[test]
    fn dropping_live_handles_cancels_only_their_own_scope() -> Result<(), Box<dyn std::error::Error>>
    {
        let tmp = tempfile::tempdir()?;
        let root = Uri::from_absolute_bytes(tmp.path().as_os_str().as_encoded_bytes())?;
        let host = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .start_paused(true)
            .build()?;
        let backend = Arc::new(LocalBackend);
        let mut registry = BackendRegistry::default();
        registry.register("file", "local", 1, backend.clone())?;
        let engine = host.block_on(OperationEngine::open(
            tmp.path().join("journal"),
            backend,
            Limits::default(),
        ))?;
        let fm = FileManager::new(&host, &registry, &engine);
        let watch = host.block_on(fm.watch(&root, WatchMode::Shallow))?;
        let listing = fm.open_dir(&root, ListOptions::default())?;
        let search = fm.search(&root, "journal")?;
        let watching = watch.cancel.clone();
        let reading = listing.cancel.clone();
        let scanning = search.cancel.clone();
        drop(watch);
        assert!(watching.is_cancelled(), "watch token was not cancelled");
        assert!(!reading.is_cancelled(), "watch cancellation leaked into listing");
        drop(listing);
        assert!(reading.is_cancelled(), "listing token was not cancelled");
        assert!(!scanning.is_cancelled(), "listing cancellation leaked into search");
        drop(search);
        assert!(scanning.is_cancelled(), "search token was not cancelled");
        // Wait on actual permit release; a running blocking call may finish later than drop.
        let _both = host.block_on(async {
            tokio::time::timeout(Duration::from_secs(5), fm.searches.acquire_many(2)).await
        })??;
        Ok(())
    }
}
