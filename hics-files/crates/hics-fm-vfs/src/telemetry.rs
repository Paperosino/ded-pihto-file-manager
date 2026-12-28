//! Bounded labels shared by the streaming backends. Durations are seconds.
use crate::{DirStream, DirectoryBatch, VfsError, WatchMechanism};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;
use std::{future::Future, pin::Pin};

/// Only protocol names can reach the recorder, never a path or authority.
#[derive(Clone, Copy)]
#[non_exhaustive]
pub enum ListingScheme {
    /// Local directory.
    File,
    /// Container directory.
    Archive,
}

#[derive(Debug)]
struct Span {
    start: Instant,
    id: u64,
    scheme: &'static str,
}

/// Stable operation names; input paths and remote authorities are never labels.
#[derive(Clone, Copy)]
#[non_exhaustive]
pub enum RequestOperation {
    /// Inspect a file or directory.
    Stat,
    /// Open an ordinary read handle.
    OpenRead,
    /// Open a stream together with its declared identity.
    OpenStreamSource,
    /// Observe available filesystem capacity.
    FilesystemSpace,
    /// Copy one file.
    CopyFile,
    /// Rename an observed file.
    Rename,
    /// Change permissions with a checked expectation.
    SetModeChecked,
    /// Change an ACL with a checked expectation.
    SetAclChecked,
    /// Change an ordinary mode.
    SetMode,
    /// Synchronize a directory.
    SyncDirectory,
    /// Check a tree destination before a recursive operation.
    CheckTreeDestination,
    /// Move an object to the trash.
    TrashChecked,
    /// Resolve a trash entry.
    ResolveTrashed,
    /// Restore a trash entry.
    RestoreTrashChecked,
    /// Purge a trash entry.
    PurgeTrashChecked,
    /// Remove an empty directory with a checked expectation.
    RmdirChecked,
    /// Unlink a file with a checked expectation.
    UnlinkChecked,
    /// Create a directory.
    Mkdir,
    /// Mirror a symbolic link.
    CopySymlink,
    /// Apply directory metadata.
    SetDirectoryMetadata,
    /// Create a hard link.
    HardLink,
    /// Create a directory with a checked parent.
    MkdirChecked,
    /// Create a file with a checked parent.
    CreateFileChecked,
    /// Observe sibling metadata together.
    StatSiblings,
}

type Request<T> = Pin<Box<dyn Future<Output = Result<T, VfsError>> + Send + Sync>>;

struct RequestTimer {
    span: Option<Span>,
    operation: RequestOperation,
}

#[derive(Debug, Default)]
pub(crate) struct Listing(Option<Span>);

/// Measure one nonempty metadata batch, including synchronous fallback and early errors.
#[must_use]
pub struct StatBatchTimer(Instant);

impl Span {
    fn start(scheme: ListingScheme) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self {
            start: Instant::now(),
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            scheme: match scheme {
                ListingScheme::File => "file",
                ListingScheme::Archive => "archive",
            },
        }
    }
}
impl RequestOperation {
    fn label(self) -> &'static str {
        match self {
            Self::Stat => "stat",
            Self::OpenRead => "open_read",
            Self::OpenStreamSource => "open_stream_source",
            Self::FilesystemSpace => "filesystem_space",
            Self::CopyFile => "copy_file",
            Self::Rename => "rename",
            Self::SetModeChecked => "set_mode_checked",
            Self::SetAclChecked => "set_acl_checked",
            Self::SetMode => "set_mode",
            Self::SyncDirectory => "sync_directory",
            Self::CheckTreeDestination => "check_tree_destination",
            Self::TrashChecked => "trash_checked",
            Self::ResolveTrashed => "resolve_trashed",
            Self::RestoreTrashChecked => "restore_trash_checked",
            Self::PurgeTrashChecked => "purge_trash_checked",
            Self::RmdirChecked => "rmdir_checked",
            Self::UnlinkChecked => "unlink_checked",
            Self::Mkdir => "mkdir",
            Self::CopySymlink => "copy_symlink",
            Self::SetDirectoryMetadata => "set_directory_metadata",
            Self::HardLink => "hard_link",
            Self::MkdirChecked => "mkdir_checked",
            Self::CreateFileChecked => "create_file_checked",
            Self::StatSiblings => "stat_siblings",
        }
    }
}

impl ListingScheme {
    /// Measure an asynchronous backend request exactly once. Dropping its
    /// future is not evidence that the underlying operation was cancelled.
    pub fn measure_request<T: 'static>(
        self,
        operation: RequestOperation,
        request: Request<T>,
    ) -> Request<T> {
        if !tracing::enabled!(target: "hics_fm_vfs", tracing::Level::DEBUG) {
            return request;
        }
        let mut timer = RequestTimer { span: Some(Span::start(self)), operation };
        crate::boxed_request(async move {
            let result = request.await;
            timer.finish(match &result {
                Ok(_) => "ok",
                Err(error) => outcome(error),
            });
            result
        })
    }

    /// # Errors: returns an error when the operation fails.
    /// Include synchronous admission in the measurement, then transfer ownership to the stream.
    pub fn measure(
        self,
        open: impl FnOnce() -> Result<DirStream, VfsError>,
    ) -> Result<DirStream, VfsError> {
        let mut timer = Listing(Some(Span::start(self)));
        match open() {
            Ok(mut stream) => {
                stream.listing = timer;
                Ok(stream)
            },
            Err(error) => {
                timer.finish(outcome(&error));
                Err(error)
            },
        }
    }
}
impl RequestTimer {
    fn finish(&mut self, result: &'static str) {
        if let Some(span) = self.span.take() {
            let duration = span.start.elapsed().as_secs_f64();
            tracing::debug!(target:"hics_fm_vfs", op_id=span.id, scheme=span.scheme, duration, result, operation=self.operation.label());
        }
    }
}
impl Drop for RequestTimer {
    fn drop(&mut self) {
        self.finish("unobserved");
    }
}
impl Listing {
    /// # Errors: returns an error when the operation fails.
    pub(crate) fn delivered(&mut self, value: Option<&Result<DirectoryBatch, VfsError>>) {
        if self.0.is_none() {
            return;
        }
        match value {
            Some(Ok(batch)) => {
                if let Ok(count) = u32::try_from(batch.entries.len()) {
                    metrics::histogram!("vfs_list_batch_size").record(count);
                }
                if batch.complete {
                    self.finish("ok");
                }
            },
            Some(Err(error)) => self.finish(outcome(error)),
            None => self.finish("incomplete"),
        }
    }

    fn finish(&mut self, result: &'static str) {
        if let Some(span) = self.0.take() {
            let duration = span.start.elapsed().as_secs_f64();
            metrics::histogram!("vfs_list_duration","scheme" => span.scheme).record(duration);
            tracing::debug!(target:"hics_fm_vfs", op_id=span.id, scheme=span.scheme, duration, result, operation="list");
        }
    }
}
impl Drop for Listing {
    fn drop(&mut self) {
        self.finish("cancelled");
    }
}
impl StatBatchTimer {
    /// Do not count batches for which no metadata was requested.
    pub fn start(entries: usize) -> Option<Self> {
        (entries != 0).then(|| Self(Instant::now()))
    }
}
impl Drop for StatBatchTimer {
    fn drop(&mut self) {
        metrics::histogram!("vfs_statx_batch_duration").record(self.0.elapsed().as_secs_f64());
    }
}

fn outcome(error: &VfsError) -> &'static str {
    match error {
        VfsError::Cancelled => "cancelled",
        VfsError::Timeout => "timeout",
        VfsError::Published { .. } => "published",
        _ => "error",
    }
}

pub(crate) fn event(mechanism: WatchMechanism) {
    let name = match mechanism {
        WatchMechanism::Inotify => "inotify",
        WatchMechanism::Polling => "polling",
    };
    metrics::histogram!("vfs_watcher_events","mechanism"=>name).record(1_u32);
}

pub(crate) fn cache(name: &'static str, hit: bool) {
    metrics::histogram!("vfs_cache_hit_ratio","cache"=>name).record(u32::from(hit));
}
