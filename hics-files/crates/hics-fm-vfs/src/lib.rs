//! Runtime-neutral listing values and a bounded, cancellable async directory stream.
#![forbid(unsafe_code)]

pub mod child_guard;
pub mod publication;
pub mod resolution;
pub mod spawner;
/// Original cause of a failed worker handoff. Dereferencing preserves the
/// concrete error at the first link of the diagnostic source chain.
#[derive(Debug)]
pub struct WorkerCause(Box<dyn std::error::Error + Send + Sync>);

impl WorkerCause {
    /// Retain the original error without formatting or dropping its source.
    pub fn new(error: impl std::error::Error + Send + Sync + 'static) -> Self {
        Self(Box::new(error))
    }
}
impl std::ops::Deref for WorkerCause {
    type Target = dyn std::error::Error + Send + Sync;
    fn deref(&self) -> &Self::Target {
        self.0.as_ref()
    }
}
impl std::fmt::Display for WorkerCause {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(&**self, out)
    }
}
/// # Errors: returns an error when the operation fails.
/// Pin a single-consumer request without requiring its captures to be shared.
///
/// The returned handle can be referenced from multiple threads. Only an
/// exclusive pinned borrow can poll the inner future. Dropping this handle
/// drops the future immediately, without spawning a worker or taking a lock.
pub fn boxed_request<'a, T: 'a>(
    future: impl Future<Output = Result<T, VfsError>> + Send + 'a,
) -> Pin<Box<dyn Future<Output = Result<T, VfsError>> + Send + Sync + 'a>> {
    Box::pin(sync_wrapper::SyncFuture::new(future))
}

/// Ordered results for a no-follow observation of sibling entries.
pub type StatGroup =
    Pin<Box<dyn Future<Output = Result<Vec<Result<StatxLike, VfsError>>, VfsError>> + Send + Sync>>;
/// Kernel-unique mount identity for file observations, distinct from mountinfo row IDs.
pub const UNIQUE_MOUNT_MASK: u32 = linux_raw_sys::general::STATX_MNT_ID_UNIQUE;
mod diagnostics;
pub use diagnostics::UiError;
mod handle;
pub use handle::{FileHandle, ReadRequest, ReadSource};
pub mod blocking;
pub mod capability;
/// Opening an opaque reader using a backend-owned worker.
pub type OpenRequest = Pin<Box<dyn Future<Output = Result<FileHandle, VfsError>> + Send + Sync>>;
mod registry;
pub use registry::{BackendRegistry, transfer_uri};
pub mod mounts;
mod poll;
pub mod telemetry;
pub mod view_cache;
pub use poll::{PollPolicy, PollState};
mod watch;
pub use watch::{
    RegisteredWatch, RescanReason, WatchEvent, WatchMechanism, WatchMode, WatchRegistration,
    WatchSubscription, Watcher,
};

mod platform;
pub use platform::check_linux_release;
mod pause;
pub use pause::{CopyPause, PauseObservation, PauseStatus};
mod copy;
pub use copy::{
    ArchiveSourceIdentity, CopyFileOptions, CopyMethod, CopyProgress, CopyProgressSnapshot,
    CopyReceipt, CopySafety, CopyStage, CopyWarnings, SourceIdentity, StreamCrcPolicy,
    StreamCursor, StreamDestination, StreamEvidence, StreamRead, StreamSource, StreamSourceRequest,
    VerifiedSourceIdentity,
};
mod batch;
pub use batch::{stat_batch, statx_batch};
mod symlink_copy;
pub use symlink_copy::{SymlinkCopyOptions, SymlinkCopyReceipt};
mod directory_metadata;
pub use directory_metadata::{DirectoryMetadataOptions, DirectoryMetadataReceipt};
mod metadata;
pub use metadata::{
    AclEntry, AclKind, AclSnapshot, Follow, PermissionChange, StatSync, StatxLike, Timestamp,
};

/// A filesystem observation, not a reservation or a quota guarantee.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FilesystemSpace {
    /// Space available to an unprivileged caller, in bytes.
    pub available_bytes: u128,
    /// Total reported filesystem capacity, in bytes.
    pub total_bytes: u128,
    /// Allocation fragment size used for the returned block counts.
    pub allocation_unit: u64,
    /// The filesystem reports a read-only mount.
    pub read_only: bool,
    /// Reported maximum directory-entry length in bytes, if known.
    pub max_name_bytes: Option<u64>,
}

use std::{future::Future, io, pin::Pin, time::Instant};

use hics_fm_core::{DirGeneration, EntryId, EntryName, Uri};
use tokio::{sync::mpsc, task::JoinHandle};
use tokio_util::sync::CancellationToken;

/// Machine-readable backend errors. UI translation belongs at the presentation boundary.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum VfsError {
    /// Kernel release below the supported floor, escaped for startup diagnostics.
    #[error("{0}")]
    UnsupportedRelease(String),
    /// A backing service or its connection disappeared.
    #[error("vfs.backend_unavailable scheme={scheme} reason={reason}")]
    BackendUnavailable {
        /// Backend identifier, never the user-supplied address.
        scheme: String,
        /// Stable diagnostic category, without connection details.
        reason: &'static str,
    },
    /// Remote failure without server-controlled text, addresses or credentials.
    #[error("vfs.protocol scheme={scheme} reason={reason}")]
    Protocol {
        /// Namespace of the status code.
        scheme: &'static str,
        /// Numeric protocol status, preserved even for unknown codes.
        reason: u32,
    },
    /// The requested object no longer exists.
    #[error("vfs.not_found uri={uri}")]
    NotFound {
        /// Requested location.
        uri: Uri,
    },
    /// The filesystem explicitly reported the immutable flag during a mutation check.
    #[error("vfs.immutable uri={uri}")]
    Immutable {
        /// Requested location.
        uri: Uri,
    },
    /// The kernel reports an append-only inode.
    #[error("vfs.append_only uri={uri}")]
    AppendOnly {
        /// Protected location.
        uri: Uri,
    },
    /// Filesystem access was denied.
    #[error("vfs.permission_denied uri={uri}")]
    PermissionDenied {
        /// Requested location.
        uri: Uri,
    },
    /// A metadata write on an open NFS copy target failed before publication.
    /// This does not identify a particular export option.
    #[error("vfs.nfs_metadata_denied uri={uri} {source}")]
    NfsMetadataDenied {
        /// Requested destination.
        uri: Uri,
        /// Original EPERM or EACCES from the write.
        source: io::Error,
    },
    /// This backend does not implement an operation.
    #[error("vfs.unsupported scheme={scheme} op={op}")]
    Unsupported {
        /// Operation name.
        op: &'static str,
        /// Backend scheme.
        scheme: &'static str,
    },
    /// Storage exhaustion before publication. Watch limits are not disk capacity.
    #[error("vfs.no_space quota={quota} needed={needed:?} {source}")]
    NoSpace {
        /// Destination whose storage refused the write.
        uri: Uri,
        /// True for a quota refusal, even if the device has free blocks.
        quota: bool,
        /// Estimated required bytes at preflight, unknown after a native refusal.
        needed: Option<u128>,
        /// Native cause or the explicit preflight refusal.
        source: io::Error,
    },
    /// The mount refused a mutation because it is read-only, not because of inode flags.
    #[error("vfs.erofs uri={uri} {source}")]
    ReadOnly {
        /// Related location.
        uri: Uri,
        /// Original filesystem refusal.
        source: io::Error,
    },
    /// Native name/path length refusal. A proven last-component limit is optional.
    #[error("vfs.enametoolong uri={uri} max={max:?} {source}")]
    NameTooLong {
        /// Related location.
        uri: Uri,
        /// Maximum component length in bytes, obtained from a pinned directory.
        /// None when the limit is indeterminate or the full path was rejected.
        max: Option<u64>,
        /// Native cause or an explicit length preflight refusal.
        source: io::Error,
    },
    /// Native filesystem failure, preserving its original errno.
    #[error("vfs.io {source}")]
    Io {
        /// Native cause.
        source: io::Error,
        /// Related URI, if known.
        uri: Option<Uri>,
    },
    /// A namespace or metadata change happened, but completion/durability is uncertain.
    /// Includes partially applied multi-step metadata, not only newly published entries.
    /// Never translate this into a claim that no filesystem mutation happened.
    #[error("vfs.published uri={uri} source={source}")]
    Published {
        /// Published location.
        uri: Uri,
        /// Original post-mutation error; may be a sync, observation or partial-metadata failure.
        source: io::Error,
    },
    /// A checked source identity/content condition failed before final namespace publication.
    #[error("vfs.source_changed uri={uri}")]
    SourceChanged {
        /// Opened source location.
        uri: Uri,
    },
    /// Destination directory precondition failed before any publication.
    #[error("vfs.destination_changed uri={uri}")]
    DestinationChanged {
        /// Requested destination location.
        uri: Uri,
    },
    /// Recursive destination resolves inside a captured source directory tree.
    #[error("vfs.destination_inside_source uri={uri}")]
    DestinationInsideSource {
        /// Destination parent whose ancestry matched a source directory.
        uri: Uri,
    },
    /// Cancellation was requested; no successful completion is implied.
    #[error("vfs.cancelled")]
    Cancelled,
    /// The absolute monotonic deadline elapsed.
    #[error("vfs.timeout")]
    Timeout,
    /// A background worker failed before returning its operation result.
    #[error("vfs.worker {0}")]
    Worker(String),
    /// A worker stopped without delivering its result, preserving the external cause.
    #[error("vfs.worker op={op} {source}")]
    WorkerFailure {
        /// Stable operation or handoff stage, never a user-controlled string.
        op: &'static str,
        /// Original asynchronous runtime or channel failure.
        #[source]
        source: WorkerCause,
    },
    /// A worker returned malformed native records or invalid input.
    #[error("vfs.invalid_input {0}")]
    InvalidInput(String),
}

impl VfsError {
    /// Stable error code. Parameters and native causes remain in the typed variant.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::BackendUnavailable { .. } => "vfs.backend_unavailable",
            Self::Protocol { .. } => "vfs.protocol",
            Self::NotFound { .. } => "vfs.not_found",
            Self::Immutable { .. } => "vfs.immutable",
            Self::AppendOnly { .. } => "vfs.append_only",
            Self::PermissionDenied { .. } | Self::NfsMetadataDenied { .. } => {
                "vfs.permission_denied"
            },
            Self::Unsupported { .. } => "vfs.unsupported",
            Self::NoSpace { quota: true, .. } => "vfs.quota",
            Self::NoSpace { quota: false, .. } => "vfs.no_space",
            Self::Io { .. } => "vfs.io",
            Self::ReadOnly { .. } => "vfs.EROFS",
            Self::NameTooLong { .. } => "vfs.ENAMETOOLONG",
            Self::Published { .. } => "vfs.published",
            Self::SourceChanged { .. } => "vfs.source_changed",
            Self::DestinationChanged { .. } => "vfs.destination_changed",
            Self::DestinationInsideSource { .. } => "vfs.destination_inside_source",
            Self::Cancelled => "vfs.cancelled",
            Self::Timeout => "vfs.timeout",
            Self::Worker(..) | Self::WorkerFailure { .. } => "vfs.worker",
            Self::UnsupportedRelease(..) => "vfs.unsupported_release",
            Self::InvalidInput(..) => "vfs.invalid_input",
        }
    }

    /// Preserve a runtime failure and the static handoff stage in the error chain.
    pub fn worker_failure(
        op: &'static str,
        source: impl std::error::Error + Send + Sync + 'static,
    ) -> Self {
        Self::WorkerFailure { op, source: WorkerCause::new(source) }
    }

    /// Map native errors without discarding errno or location.
    pub fn from_io(source: io::Error, uri: &Uri) -> Self {
        // An interrupted syscall can be retried. Only explicit native cancellation
        // has the same meaning as cancellation via OpContext.
        if source.raw_os_error() == Some(rustix::io::Errno::CANCELED.raw_os_error()) {
            return Self::Cancelled;
        }
        if source.raw_os_error() == Some(libc::EROFS) {
            return Self::ReadOnly { uri: uri.clone(), source };
        }
        if source.raw_os_error() == Some(libc::ENAMETOOLONG) {
            return Self::NameTooLong { uri: uri.clone(), max: None, source };
        }
        match source.kind() {
            io::ErrorKind::NotFound => Self::NotFound { uri: uri.clone() },
            io::ErrorKind::PermissionDenied => Self::PermissionDenied { uri: uri.clone() },
            _ => Self::Io { source, uri: Some(uri.clone()) },
        }
    }
}

/// Entry type obtained without opening its content.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum EntryKind {
    /// Directory.
    Directory,
    /// Regular file.
    File,
    /// Symbolic link, not automatically followed.
    Symlink,
    /// Device, pipe, socket, or another special entry.
    Special,
    /// Type not known yet.
    Unknown,
}

/// Observed local object identity, separate from a view's EntryId.
///
/// Device/inode may be reused after unlink. Birth time strengthens reconciliation when
/// supported, but this observation is not an authorization token or an open file handle.
/// Hard links share this identity; directory-entry identity must also include the raw name.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct LocalIdentity {
    /// Kernel device major number.
    pub device_major: u32,
    /// Kernel device minor number.
    pub device_minor: u32,
    /// Inode reported with STATX_INO, not a generated UI identity.
    pub inode: u64,
    /// Kernel-unique mount ID when supplied. Not the numeric row ID of /proc/self/mountinfo.
    pub mount_id: Option<u64>,
    /// Birth timestamp (Unix seconds, nanoseconds), absent if STATX_BTIME is unsupported.
    pub birth: Option<(i64, u32)>,
}

impl LocalIdentity {
    /// Compare a captured expectation against a fresh observation. Unknown expected
    /// birth/mount fields may strengthen; known fields may not disappear or differ.
    /// This is a precondition check, not an atomic namespace authorization primitive.
    #[must_use]
    pub fn matches_observation(self, actual: Self) -> bool {
        self.device_major == actual.device_major
            && self.device_minor == actual.device_minor
            && self.inode == actual.inode
            && self.birth.is_none_or(|value| actual.birth == Some(value))
            && self.mount_id.is_none_or(|value| actual.mount_id == Some(value))
    }
}

/// Display spellings for a ZIP listing. Never use as an address.
#[derive(Clone, Debug)]
pub struct ArchiveNames {
    /// Outer URI, length and last modification timestamp.
    pub key: std::sync::Arc<str>,
    /// Original inferred label.
    pub automatic: String,
    /// Explicit Unicode metadata takes precedence over manual decoding.
    pub legacy: bool,
    /// Active display override, computed off the GUI thread.
    pub manual: Option<String>,
    /// Initial inference needs user confirmation.
    pub uncertain: bool,
    /// Index of the selected spelling.
    pub selected: usize,
}
/// In-memory entry information. Display strings never replace raw name bytes.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct DirEntry {
    /// Explicit backend address for virtual rows. Never infer it from a display label.
    pub uri_override: Option<Uri>,
    /// Identity within the attached directory generation.
    pub id: EntryId,
    /// Exact Linux name bytes.
    pub name: EntryName,
    /// File type, without following symlinks.
    pub kind: EntryKind,
    /// BROKEN_LINK: the target is missing or cyclic. Permission errors are inconclusive.
    pub broken_link: bool,
    /// Reconstructed archive member without a central directory.
    pub archive_truncated: bool,
    /// Alternate display labels for archive members.
    pub archive_names: Option<Box<ArchiveNames>>,
    /// Logical byte size, absent when not queried or unavailable.
    pub size: Option<u64>,
    /// Numeric owner only. Name service queries are deferred until requested.
    pub uid: Option<u32>,
    /// Numeric owning group, when supplied by this backend.
    pub gid: Option<u32>,
    /// Number of hard links to this entry, when the backend reports it.
    ///
    /// A count above one means another name for the same file exists somewhere, which a
    /// user deleting or moving this one needs to know (REQ-META-013).
    pub nlink: Option<u32>,
    /// Bytes actually allocated, when the backend reports them.
    ///
    /// Distinct from `size` for a sparse file: a hole is logical but not allocated
    /// (REQ-META-004).
    pub allocated: Option<u64>,
    /// Modification time, preserving nanoseconds when available.
    pub modified: Option<Timestamp>,
    /// Local identity when requested and reported by the backend.
    pub local_identity: Option<LocalIdentity>,
    /// Optional per-listing metadata for a requested grouping. Never an identity.
    pub group_key: Option<std::sync::Arc<str>>,
}

impl DirEntry {
    /// Apply no-follow metadata identically to eager and visible-window rows.
    pub fn apply_observation(&mut self, meta: &StatxLike) {
        if meta.kind != EntryKind::Unknown {
            self.kind = meta.kind;
        }
        self.size = meta.size;
        self.uid = meta.uid;
        self.gid = meta.gid;
        self.nlink = meta.nlink;
        // REQ-META-004: the allocated size is what a sparse file actually
        // occupies; the logical size alone overstates it by the size of
        // every hole.
        self.allocated = meta.blocks.and_then(|blocks| blocks.checked_mul(512));
        self.modified = meta.mtime;
        self.local_identity = meta.local_identity;
    }

    /// # Errors: returns an error when the operation fails.
    /// Prefer the backend target, deriving an ordinary child only when absent.
    pub fn resolve_uri(&self, parent: &Uri) -> Result<Uri, hics_fm_core::UriError> {
        self.resolve_with(|| parent.join(self.name.as_bytes()))
    }

    /// # Errors: returns an error when the operation fails.
    /// Virtual containers (e.g. search results) have no joinable directory.
    /// Their location is only needed if the producer omitted an explicit target.
    pub fn resolve_location(&self, location: &str) -> Result<Uri, hics_fm_core::UriError> {
        self.resolve_with(|| Uri::parse(location)?.join(self.name.as_bytes()))
    }

    fn resolve_with(
        &self,
        derive: impl FnOnce() -> Result<Uri, hics_fm_core::UriError>,
    ) -> Result<Uri, hics_fm_core::UriError> {
        self.uri_override.clone().map_or_else(derive, Ok)
    }

    /// Construct an entry with lazily unknown metadata.
    #[must_use]
    pub fn new(id: EntryId, name: EntryName, kind: EntryKind) -> Self {
        Self {
            id,
            name,
            kind,
            broken_link: false,
            uri_override: None,
            archive_truncated: false,
            archive_names: None,
            size: None,
            uid: None,
            gid: None,
            nlink: None,
            allocated: None,
            modified: None,
            local_identity: None,
            group_key: None,
        }
    }
}

/// A batch is associated with its request epoch; old epochs must not update new views.
#[derive(Debug)]
#[non_exhaustive]
pub struct DirectoryBatch {
    /// Request epoch.
    pub generation: DirGeneration,
    /// Owned batch entries.
    pub entries: Vec<DirEntry>,
    /// True only after the backend reached directory EOF successfully.
    pub complete: bool,
}

impl DirectoryBatch {
    /// Construct a batch; completion must reflect the actual backend EOF.
    #[must_use]
    pub fn new(generation: DirGeneration, entries: Vec<DirEntry>, complete: bool) -> Self {
        Self { generation, entries, complete }
    }
}

/// Directory listing policy. Batch size is validated rather than silently clamped.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct ListOptions {
    /// Require the opened directory itself to match this captured observation.
    /// Backends must verify the pinned object before emitting entries, or return Unsupported.
    /// The leaf must not be followed as a symlink. None preserves normal navigation behavior.
    pub expected_directory: Option<LocalIdentity>,
    /// Linux directory read buffer in KiB, independent of the UI row batch.
    /// The local backend accepts 32 through 256 inclusive.
    pub dirent_buffer_kib: usize,
    /// Entries per batch, 256 through 4096.
    pub batch_max: usize,
    /// Include dot-prefixed entries.
    pub include_hidden: bool,
    /// Query metadata for all entries; otherwise only DT_UNKNOWN needs a stat.
    pub stat_all: bool,
    /// Opt-in signal for a provisional local UI listing. Use a fresh false
    /// flag per request. A true result requires a complete background refresh.
    pub defer_large_view: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    /// Request birth time and unique mount identity on observed entries for
    /// persistent selection across refreshes. Does not force a stat by itself.
    pub persistent_identity: bool,
    /// Presentation only. Keep a name without metadata if the per-entry lookup is denied.
    /// Strict by default for operations and maintenance scans.
    pub allow_missing_metadata: bool,
    /// Attribute synchronization policy when metadata is requested.
    pub stat_sync: StatSync,
}

impl Default for ListOptions {
    fn default() -> Self {
        Self {
            expected_directory: None,
            dirent_buffer_kib: 64,
            batch_max: 1024,
            include_hidden: true,
            stat_all: false,
            defer_large_view: None,
            persistent_identity: false,
            allow_missing_metadata: false,
            stat_sync: StatSync::Cached,
        }
    }
}

/// Cancellation and an absolute deadline, shared across every phase of a request.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct OpContext {
    /// Listing budget until the first batch. Independent of the total deadline.
    pub first_byte: std::time::Duration,
    /// Child cancellation scope belonging to this request.
    pub cancellation: CancellationToken,
    /// Monotonic deadline, if applicable.
    pub deadline: Option<Instant>,
    /// Directory epoch.
    pub generation: DirGeneration,
    /// One job explicitly confirmed the low-space warning. Never inferred
    /// from a capacity measurement, persisted, or inherited by a new job.
    pub direct_copy_confirmed: bool,
    /// Optional latest-value observation for a single copy attempt.
    pub copy_progress: Option<std::sync::Arc<CopyProgress>>,
    /// Immutable destination-directory observation for guarded GUI transfers.
    /// Rename backends must compare the pinned target parent before mutation.
    pub destination_guard: Option<(Uri, LocalIdentity)>,
    /// If present, verify the pinned source directory before a checked rename.
    pub rename_source_guard: Option<(Uri, LocalIdentity)>,
    /// Read-only, request-scoped portal grants. Missing entries must fail closed.
    pub portal_sources: Option<std::sync::Arc<std::collections::HashMap<Uri, std::fs::File>>>,
    /// Shared open directory for a bounded local copy group. Consumers must check
    /// both the descriptor and the current path against the expected identity.
    pub batch_directory: Option<(Uri, std::sync::Arc<std::fs::File>)>,
    /// Creation undo only. Require the original parent and an empty child.
    pub creation_parent: Option<LocalIdentity>,
    /// Cooperative pause shared by one copy job and its child scopes.
    pub copy_pause: Option<std::sync::Arc<CopyPause>>,
}

impl OpContext {
    /// Construct a request context without a time limit.
    #[must_use]
    pub fn new(generation: DirGeneration) -> Self {
        Self {
            cancellation: CancellationToken::new(),
            first_byte: std::time::Duration::from_millis(1200),
            deadline: None,
            generation,
            direct_copy_confirmed: false,
            copy_progress: None,
            destination_guard: None,
            rename_source_guard: None,
            portal_sources: None,
            batch_directory: None,
            creation_parent: None,
            copy_pause: None,
        }
    }

    /// Create an independently cancellable child request scope.
    #[must_use]
    pub fn child(&self) -> Self {
        Self {
            cancellation: self.cancellation.child_token(),
            first_byte: self.first_byte,
            deadline: self.deadline,
            generation: self.generation,
            direct_copy_confirmed: self.direct_copy_confirmed,
            copy_progress: self.copy_progress.clone(),
            destination_guard: self.destination_guard.clone(),
            rename_source_guard: self.rename_source_guard.clone(),
            portal_sources: self.portal_sources.clone(),
            batch_directory: self.batch_directory.clone(),
            creation_parent: self.creation_parent,
            copy_pause: self.copy_pause.clone(),
        }
    }

    /// # Errors: returns an error when the operation fails.
    /// Pause a copy at a safe async boundary, while preserving cancellation/deadlines.
    pub async fn copy_step(&self) -> Result<(), VfsError> {
        self.check()?;
        if let Some(pause) = &self.copy_pause {
            pause.wait(self).await?;
        }
        self.check()
    }
    /// # Errors: returns an error when the operation fails.
    /// Check a copy boundary from a backend blocking worker only.
    pub fn blocking_copy_step(&self) -> Result<(), VfsError> {
        self.check()?;
        if let Some(pause) = &self.copy_pause {
            pause.blocking_step(self)?;
        }
        self.check()
    }

    /// # Errors: returns an error when the operation fails.
    /// Check cancellation before deadlines to preserve an explicit user cancellation.
    pub fn check(&self) -> Result<(), VfsError> {
        if self.cancellation.is_cancelled() {
            return Err(VfsError::Cancelled);
        }
        if self.deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            return Err(VfsError::Timeout);
        }
        Ok(())
    }
}

/// Bounded directory stream. Dropping its owner cancels the blocking producer.
#[derive(Debug)]
pub struct DirStream {
    listing: telemetry::Listing,
    first_until: Option<Instant>,
    idle_until: Option<Instant>,
    remote: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    receiver: mpsc::Receiver<Result<DirectoryBatch, VfsError>>,
    context: OpContext,
    terminal: bool,
    worker: Option<JoinHandle<()>>,
    admission: Option<std::sync::Arc<tokio::sync::SemaphorePermit<'static>>>,
}

impl DirStream {
    /// Assemble an owned producer/consumer pair.
    /// # Errors: returns an error when the operation fails.
    #[must_use]
    pub fn new(
        receiver: mpsc::Receiver<Result<DirectoryBatch, VfsError>>,
        context: OpContext,
        worker: JoinHandle<()>,
    ) -> Self {
        Self {
            listing: telemetry::Listing::default(),
            first_until: tokio::time::Instant::now().into_std().checked_add(context.first_byte),
            remote: None,
            idle_until: None,
            receiver,
            context,
            terminal: false,
            worker: Some(worker),
            admission: None,
        }
    }

    /// Bound waits on a potentially blocking mount. The producer clears this
    /// flag before the first send only when the pinned directory is local.
    #[must_use]
    pub fn with_mount_watchdog(
        mut self,
        remote: std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) -> Self {
        self.remote = Some(remote);
        self
    }

    fn mount_deadline(&self) -> Option<Instant> {
        self.remote.as_ref().and_then(|remote| {
            remote
                .load(std::sync::atomic::Ordering::Acquire)
                .then(|| (tokio::time::Instant::now() + mounts::FIRST_BATCH).into_std())
        })
    }

    /// Keep the listing slot until both the producer and its handle are gone.
    #[must_use]
    pub fn with_admission(
        mut self,
        slot: std::sync::Arc<tokio::sync::SemaphorePermit<'static>>,
    ) -> Self {
        self.admission = Some(slot);
        self
    }

    /// # Errors: returns an error when the operation fails.
    /// Receive the next batch or error without blocking the calling event loop.
    pub async fn next(&mut self) -> Option<Result<DirectoryBatch, VfsError>> {
        if self.terminal {
            return None;
        }
        // Charge only time waiting for the producer, never consumer processing.
        if self.first_until.is_none() && self.idle_until.is_none() {
            self.idle_until = self.mount_deadline();
        }
        let until = self.first_until.or(self.idle_until);
        let deadline = async {
            match self.context.deadline.into_iter().chain(until).min() {
                Some(at) => tokio::time::sleep_until(tokio::time::Instant::from_std(at)).await,
                None => std::future::pending::<()>().await,
            }
        };
        let value = tokio::select! {
            biased;
            _ = self.context.cancellation.cancelled() => Some(Err(VfsError::Cancelled)),
            _ = deadline => Some(Err(VfsError::Timeout)),
            value = async {
                if let Some(batch) = self.receiver.recv().await {
                    return Some(batch);
                }
                // A disconnected sender can also mean a panicked producer.
                // Keep ownership across cancellation of next() until the join is ready.
                if let Some(worker) = self.worker.as_mut() {
                    let result = worker.await;
                    self.worker.take();
                    if let Err(error) = result {
                        return Some(Err(VfsError::worker_failure("directory.next", error)));
                    }
                }
                None
            } => value,
        };
        self.listing.delivered(value.as_ref());
        self.first_until = None;
        self.idle_until = None;
        if matches!(value, Some(Err(_))) {
            self.context.cancellation.cancel();
            self.admission.take();
        }
        if value.is_none() || matches!(value, Some(Err(_))) {
            self.terminal = true;
            self.receiver.close();
        }
        value
    }

    /// # Errors: returns an error when the operation fails.
    /// Cancel and join. A mount timeout leaves any blocked syscall holding
    /// its own admission permit until it actually returns.
    pub async fn close(mut self) -> Result<(), VfsError> {
        self.context.cancellation.cancel();
        self.receiver.close();
        let until = self.mount_deadline();
        if let Some(worker) = self.worker.as_mut() {
            let result = match until {
                Some(at) => tokio::time::timeout_at(at.into(), worker)
                    .await
                    .map_err(|_| VfsError::Timeout)?,
                None => worker.await,
            };
            result.map_err(|e| VfsError::worker_failure("directory.close", e))?;
        }
        Ok(())
    }
}

impl Drop for DirStream {
    fn drop(&mut self) {
        self.context.cancellation.cancel();
        self.receiver.close();
        // Abort pending async producers. An active blocking syscall instead
        // observes the token and closed receiver at its next safe boundary.
        if let Some(worker) = self.worker.take() {
            worker.abort();
        }
    }
}

/// Atomic rename policy. Additional policies require explicit implementation and tests.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum RenameFlags {
    /// Never overwrite any existing destination entry, including a dangling symlink.
    NoReplace,
    /// No-clobber rename with a captured source precondition. The backend must reject
    /// unsupported checks; stat-before-rename is not an atomic inode predicate.
    NoReplaceChecked {
        /// Expected source object without following a leaf symlink.
        expected_source: LocalIdentity,
    },
}

/// Backend operations, independent of permissions on a particular mount.
/// Absence means the backend does not advertise this operation through VFS.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Capability {
    /// Inspect an entry.
    Stat,
    /// Enumerate a directory.
    List,
    /// Open content for reading.
    Read,
    /// Open a verified archive stream.
    Stream,
    /// Observe changes.
    Watch,
    /// Edit permissions.
    Mode,
    /// Edit access control lists.
    Acl,
    /// Synchronize directory entries.
    DirectorySync,
    /// Check ancestry.
    TreeCheck,
    /// Inspect space.
    Space,
    /// Copy regular files.
    Copy,
    /// Rename without replacing an entry.
    RenameNoReplace,
    /// Move to trash and operate on receipts.
    Trash,
    /// Remove empty directories.
    RemoveEmpty,
    /// Remove non-directory entries.
    Unlink,
    /// Create directories.
    Mkdir,
    /// Copy symbolic links.
    SymlinkCopy,
    /// Apply directory metadata.
    DirectoryMetadata,
    /// Create hard links.
    HardLink,
    /// Create regular files.
    Create,
    /// Copy extended attributes when supported by the filesystem.
    CopyXattrs,
    /// Preserve sparse extents when supported by the filesystem.
    SparseCopy,
    /// Replace an existing object atomically.
    AtomicReplace,
}

/// Initial VFS contract for the listing vertical slice. Further operations extend this trait.
///
/// A backend receives a URI, never an ambient filesystem path.
///
/// ```compile_fail,E0308
/// use hics_fm_vfs::{VfsBackend, OpContext, ListOptions};
/// fn wrong(backend: &impl VfsBackend, options: ListOptions, cx: OpContext) {
///     let _ = backend.list(std::path::Path::new("/"), options, cx);
/// }
/// ```
/// Boxed futures keep dynamic dispatch object-safe and preserve cancellation
/// across backends without committing callers to a concrete executor.
pub trait VfsBackend: Send + Sync + 'static {
    /// Static upper bound, not a permission check. Listing and stat are required.
    fn capabilities(&self) -> &'static [Capability] {
        &[Capability::Stat, Capability::List]
    }

    /// Change permissions only for the inspected object and previous mode.
    fn set_mode_checked(
        &self,
        _uri: &Uri,
        _expected: LocalIdentity,
        _previous: u32,
        _mode: u32,
        _keep_special: bool,
        context: OpContext,
    ) -> PermissionRequest {
        Box::pin(async move {
            context.check()?;
            Err(VfsError::Unsupported { op: "set_mode_checked", scheme: "unknown" })
        })
    }
    /// Open an existing regular file without following a final symlink.
    fn open_read(&self, _uri: &Uri, cx: OpContext) -> OpenRequest {
        Box::pin(async move {
            cx.check()?;
            Err(VfsError::Unsupported { op: "open_read", scheme: "unknown" })
        })
    }
    /// Open a read-only non-local source together with typed declared identity evidence.
    ///
    /// The returned `StreamSource` carries a non-clone forward-only `StreamCursor` and a shared
    /// `StreamEvidence` handle that stays empty until `finish` succeeds after verifying the
    /// declared member and revalidating the pinned container. Reaching the declared byte count
    /// in `read_next` must not publish evidence. Backends without such evidence return
    /// `Unsupported` (or `StreamSourceRequest` refusal) rather than inventing a local identity.
    /// The default never delegates to a local path.
    fn open_stream_source(&self, _uri: &Uri, cx: OpContext) -> crate::StreamSourceRequest {
        Box::pin(async move {
            cx.check()?;
            Err(VfsError::Unsupported { op: "open_stream_source", scheme: "unknown" })
        })
    }
    /// Optional WATCH capability. Returning the interface itself keeps the
    /// advertised capability and the registration implementation in sync.
    fn watcher(&self) -> Option<&dyn Watcher> {
        None
    }

    /// Register a directory observer, or explicitly refuse unsupported backends.
    fn observe(&self, target: &Uri, mode: WatchMode, context: OpContext) -> WatchRegistration {
        match self.watcher() {
            Some(watcher) => watcher.watch(target, mode, context),
            None => Box::pin(async move {
                context.check()?;
                Err(VfsError::Unsupported { op: "watch", scheme: "unknown" })
            }),
        }
    }

    /// Flush one captured directory's namespace changes to stable storage.
    /// The backend must pin/revalidate the directory identity and refuse unsupported
    /// durability instead of reporting success. This does not mutate child names.
    fn sync_directory(
        &self,
        _directory: &Uri,
        _expected: LocalIdentity,
        context: OpContext,
    ) -> Pin<Box<dyn Future<Output = Result<(), VfsError>> + Send + Sync>> {
        Box::pin(async move {
            context.check()?;
            Err(VfsError::Unsupported { op: "sync_directory", scheme: "unknown" })
        })
    }

    /// Read-only ancestry observation for recursive-copy destination preparation.
    /// Reject any ancestor matching a captured source directory, including aliases.
    /// Success is not a lease: rename/mount changes require execution-time revalidation.
    fn check_tree_destination(
        &self,
        _directory: &Uri,
        _expected: LocalIdentity,
        _source_directories: Vec<LocalIdentity>,
        context: OpContext,
    ) -> Pin<Box<dyn Future<Output = Result<(), VfsError>> + Send + Sync>> {
        Box::pin(async move {
            context.check()?;
            Err(VfsError::Unsupported { op: "check_tree_destination", scheme: "unknown" })
        })
    }

    /// Query the filesystem of a direct directory without following its leaf symlink.
    /// Unknown/unsupported statistics are errors, never fabricated free space.
    fn filesystem_space(
        &self,
        _directory: &Uri,
        context: OpContext,
    ) -> Pin<Box<dyn Future<Output = Result<FilesystemSpace, VfsError>> + Send + Sync>> {
        Box::pin(async move {
            context.check()?;
            Err(VfsError::Unsupported { op: "filesystem_space", scheme: "unknown" })
        })
    }

    /// Copy one regular file with atomic no-clobber publication. No recursive traversal.
    /// Requested identity preconditions must be checked before publication or rejected
    /// as unsupported; a backend must never silently ignore them.
    /// An error before publication leaves no final entry; Published explicitly reports
    /// a committed namespace change whose durability is uncertain. Drop cancels work
    /// before publication, but cannot undo an already published result.
    fn copy_file(
        &self,
        _from: &Uri,
        _to: &Uri,
        _options: CopyFileOptions,
        context: OpContext,
    ) -> Pin<Box<dyn Future<Output = Result<CopyReceipt, VfsError>> + Send + Sync>> {
        Box::pin(async move {
            context.check()?;
            Err(VfsError::Unsupported { op: "copy_file", scheme: "unknown" })
        })
    }

    /// Rename an entry atomically without following its leaf symlink.
    /// An unsupported atomic policy must fail, never degrade to check-then-rename.
    /// In-flight commit has the same cancellation boundary as mkdir.
    fn rename(
        &self,
        _from: &Uri,
        _to: &Uri,
        _flags: RenameFlags,
        context: OpContext,
    ) -> Pin<Box<dyn Future<Output = Result<(), VfsError>> + Send + Sync>> {
        Box::pin(async move {
            context.check()?;
            Err(VfsError::Unsupported { op: "rename", scheme: "unknown" })
        })
    }

    /// Move an observed object into trash. Return the actual collision-free payload URI.
    fn trash_checked(
        &self,
        _source: &Uri,
        _expected: LocalIdentity,
        context: OpContext,
    ) -> Pin<Box<dyn Future<Output = Result<TrashReceipt, VfsError>> + Send + Sync>> {
        Box::pin(async move {
            context.check()?;
            Err(VfsError::Unsupported { op: "trash_checked", scheme: "unknown" })
        })
    }

    /// Resolve a trash item only through discovered trash locations, never an arbitrary path.
    fn resolve_trashed(
        &self,
        _payload: &Uri,
        _original: &Uri,
        _info: LocalIdentity,
        context: OpContext,
    ) -> Pin<Box<dyn Future<Output = Result<TrashEntry, VfsError>> + Send + Sync>> {
        Box::pin(async move {
            context.check()?;
            Err(VfsError::Unsupported { op: "resolve_trashed", scheme: "unknown" })
        })
    }

    /// Restore a captured trash pair without replacing the destination.
    fn restore_trash_checked(
        &self,
        _entry: TrashEntry,
        _target: &Uri,
        _expected: LocalIdentity,
        context: OpContext,
    ) -> Pin<Box<dyn Future<Output = Result<(), VfsError>> + Send + Sync>> {
        Box::pin(async move {
            context.check()?;
            Err(VfsError::Unsupported { op: "restore_trash_checked", scheme: "unknown" })
        })
    }

    /// Purge a confirmed trash pair. An ambiguous partial purge must require review.
    fn purge_trash_checked(
        &self,
        _entry: TrashEntry,
        _expected: LocalIdentity,
        context: OpContext,
    ) -> Pin<Box<dyn Future<Output = Result<(), VfsError>> + Send + Sync>> {
        Box::pin(async move {
            context.check()?;
            Err(VfsError::Unsupported { op: "purge_trash_checked", scheme: "unknown" })
        })
    }

    /// Remove the confirmed directory only if still empty. Never recurse.
    fn rmdir_checked(
        &self,
        _uri: &Uri,
        _expected: LocalIdentity,
        context: OpContext,
    ) -> Pin<Box<dyn Future<Output = Result<(), VfsError>> + Send + Sync>> {
        Box::pin(async move {
            context.check()?;
            Err(VfsError::Unsupported { op: "rmdir_checked", scheme: "unknown" })
        })
    }

    /// Permanently unlink only the confirmed non-directory identity, without following a link.
    fn unlink_checked(
        &self,
        _uri: &Uri,
        _expected: LocalIdentity,
        context: OpContext,
    ) -> Pin<Box<dyn Future<Output = Result<(), VfsError>> + Send + Sync>> {
        Box::pin(async move {
            context.check()?;
            Err(VfsError::Unsupported { op: "unlink_checked", scheme: "unknown" })
        })
    }

    /// Create exactly one directory, never replacing an existing entry or creating parents.
    /// Mode is masked by the process umask. Cancellation/deadline is checked before
    /// mutation; after commit the actual result is returned, not a false cancellation.
    /// Dropping an in-flight future cannot undo a committed filesystem operation.
    fn mkdir(
        &self,
        _uri: &Uri,
        _mode: u32,
        context: OpContext,
    ) -> Pin<Box<dyn Future<Output = Result<(), VfsError>> + Send + Sync>> {
        Box::pin(async move {
            context.check()?;
            Err(VfsError::Unsupported { op: "mkdir", scheme: "unknown" })
        })
    }

    /// Copy literal source symlink bytes without opening the referent or replacing a target.
    /// Partial metadata/durability failures after symlinkat are Published, not rollback.
    fn copy_symlink(
        &self,
        _from: &Uri,
        _to: &Uri,
        _options: SymlinkCopyOptions,
        context: OpContext,
    ) -> Pin<Box<dyn Future<Output = Result<SymlinkCopyReceipt, VfsError>> + Send + Sync>> {
        Box::pin(async move {
            context.check()?;
            Err(VfsError::Unsupported { op: "copy_symlink", scheme: "unknown" })
        })
    }

    /// Apply captured source metadata to an existing captured directory after its children.
    /// No implicit chmod fallback. Any failure after the first possible mutation is Published;
    /// callers must not infer rollback of a partially applied mode/ACL/xattr/time sequence.
    fn set_directory_metadata(
        &self,
        _from: &Uri,
        _to: &Uri,
        _options: DirectoryMetadataOptions,
        context: OpContext,
    ) -> Pin<Box<dyn Future<Output = Result<DirectoryMetadataReceipt, VfsError>> + Send + Sync>>
    {
        Box::pin(async move {
            context.check()?;
            Err(VfsError::Unsupported { op: "set_directory_metadata", scheme: "unknown" })
        })
    }

    /// Add one no-clobber name for a captured regular inode under a captured parent.
    /// Never follow a user source leaf symlink or silently copy bytes as a substitute.
    /// Strict inode/parent durability is required; postpublication failures are Published.
    /// The returned identity is an observation, not ownership/Undo authority.
    fn hard_link(
        &self,
        _from: &Uri,
        _to: &Uri,
        _expected_source: LocalIdentity,
        _expected_parent: LocalIdentity,
        context: OpContext,
    ) -> Pin<Box<dyn Future<Output = Result<LocalIdentity, VfsError>> + Send + Sync>> {
        Box::pin(async move {
            context.check()?;
            Err(VfsError::Unsupported { op: "hard_link", scheme: "unknown" })
        })
    }

    /// Create one directory under a captured parent, with strict child/parent durability.
    /// The backend checks the opened parent before mutation and never degrades to unchecked mkdir.
    /// Returns a post-creation observation, not ownership or deletion authority. Any failure
    /// after mkdir publication must be Published; cancellation cannot claim rollback.
    fn mkdir_checked(
        &self,
        _uri: &Uri,
        _mode: u32,
        _expected_parent: LocalIdentity,
        context: OpContext,
    ) -> Pin<Box<dyn Future<Output = Result<LocalIdentity, VfsError>> + Send + Sync>> {
        Box::pin(async move {
            context.check()?;
            Err(VfsError::Unsupported { op: "mkdir_checked", scheme: "unknown" })
        })
    }

    /// Create an empty regular file exclusively under a captured parent.
    /// The requested rwx mode is subject to umask. Return the created FD's identity
    /// after child and parent fsync; post-publication failures must be Published.
    fn create_file_checked(
        &self,
        _uri: &Uri,
        _mode: u32,
        _expected_parent: LocalIdentity,
        context: OpContext,
    ) -> Pin<Box<dyn Future<Output = Result<LocalIdentity, VfsError>> + Send + Sync>> {
        Box::pin(async move {
            context.check()?;
            Err(VfsError::Unsupported { op: "create_file_checked", scheme: "unknown" })
        })
    }

    /// Optional preflight accelerator. None means use individual stat requests.
    /// The caller still verifies each returned identity before any mutation.
    fn stat_siblings(
        &self,
        _uris: &[Uri],
        _sync: StatSync,
        _concurrency: usize,
        _context: OpContext,
    ) -> Option<StatGroup> {
        None
    }

    /// Query one object's metadata without blocking the caller's thread.
    /// Dropping the returned future cancels queued work; an in-flight syscall may finish later.
    fn stat(
        &self,
        uri: &Uri,
        follow: Follow,
        sync: StatSync,
        context: OpContext,
    ) -> Pin<Box<dyn Future<Output = Result<StatxLike, VfsError>> + Send + Sync>>;

    /// Start asynchronous directory enumeration on an existing runtime.
    fn list(
        &self,
        uri: &Uri,
        options: ListOptions,
        context: OpContext,
    ) -> Result<DirStream, VfsError>;

    /// Replace one POSIX ACL after checking the captured previous entries.
    ///
    /// The request carries structured entries, never raw xattr bytes. The backend
    /// validates order, ids and mask before the attribute syscall, verifies the current
    /// ACL still equals `previous`, and re-reads the result from the same descriptor.
    fn set_acl_checked(
        &self,
        _uri: &Uri,
        _expected: LocalIdentity,
        _kind: AclKind,
        _previous: Vec<AclEntry>,
        _entries: Vec<AclEntry>,
        context: OpContext,
    ) -> AclRequest {
        Box::pin(async move {
            context.check()?;
            Err(VfsError::Unsupported { op: "set_acl_checked", scheme: "unknown" })
        })
    }

    /// Change an object's permission bits through a descriptor it holds (REQ-META-046).
    ///
    /// `mode` carries the nine `rwx` bits; `keep_special_bits` decides whether the set-uid,
    /// set-gid and sticky bits the object already has survive the change. A person editing a
    /// bit grid never asked about them, so dropping them would be a silent second change.
    /// A backend that cannot change permissions says so with `Unsupported`; none may fall
    /// back to `chmod(path)`, which follows a symbolic link and re-resolves the name.
    fn set_mode(
        &self,
        _uri: &Uri,
        _mode: u32,
        _keep_special_bits: bool,
        context: OpContext,
    ) -> Pin<Box<dyn Future<Output = Result<PermissionChange, VfsError>> + Send + Sync>> {
        Box::pin(async move {
            context.check()?;
            Err(VfsError::Unsupported { op: "set_mode", scheme: "unknown" })
        })
    }
}

#[cfg(test)]
mod tests {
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
        assert!(
            full.matches_observation(full),
            "identity must match its own observation: {full:?}"
        );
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
    fn override_wins_over_label_and_join_preserves_bytes() -> Result<(), Box<dyn std::error::Error>>
    {
        let parent = Uri::parse("file:///root")?;
        let mut row =
            DirEntry::new(EntryId(1), EntryName::new(b"raw-\xff".to_vec())?, EntryKind::File);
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
        assert!(matches!(stream.next().await, Some(Ok(_))));
        tokio::time::advance(mounts::FIRST_BATCH * 2).await;
        let start = tokio::time::Instant::now();
        // Dropping next() in a caller select must not reset the idle budget.
        assert!(tokio::time::timeout(mounts::FIRST_BATCH / 2, stream.next()).await.is_err());
        assert!(matches!(stream.next().await, Some(Err(VfsError::Timeout))));
        assert_eq!(start.elapsed(), mounts::FIRST_BATCH);
        assert!(token.is_cancelled());
        assert!(stream.next().await.is_none());
        assert!(matches!(stream.close().await, Err(VfsError::Timeout)));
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
        assert!(matches!(stream.next().await, Some(Ok(_))));
        assert!(stream.next().await.is_none());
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
            let _result =
                sender.send(Ok(DirectoryBatch::new(DirGeneration(1), vec![], false))).await;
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
}

/// Actual payload location and descriptor observations for an optional checked inverse.
#[derive(Debug)]
pub struct TrashReceipt {
    /// Actual, conflict-free payload URI.
    pub payload: Uri,
    /// Original parent, trash files directory and sidecar, respectively.
    pub anchors: Option<[LocalIdentity; 3]>,
}

/// One entry of `<trash>/info/<name>.trashinfo`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrashEntry {
    /// File name shared by `files/<name>` and `info/<name>.trashinfo`, exact bytes.
    pub name: std::ffi::OsString,
    /// Absolute original path, decoded bytes resolved against a known base if relative.
    pub original: std::path::PathBuf,
    /// Local-time deletion stamp exactly as recorded.
    pub deletion_date: String,
    /// Absolute path of the `.trashinfo` file backing this entry.
    pub info_path: std::path::PathBuf,
    /// Absolute path of the object inside `files/`.
    pub object_path: std::path::PathBuf,
    /// `(device, inode)` of the `.trashinfo` that was read. Removal goes through this
    /// identity: unlinking by pathname after another instance re-created the entry would
    /// delete that newer entry's description and orphan its object.
    pub info_identity: (u64, u64),
}

/// Verified ACL after a descriptor-anchored ACL edit.
pub type AclRequest = Pin<Box<dyn Future<Output = Result<AclSnapshot, VfsError>> + Send + Sync>>;

/// Verified mode and refreshed ACL on the same descriptor.
pub type PermissionRequest = Pin<
    Box<
        dyn Future<Output = Result<(PermissionChange, Option<AclSnapshot>), VfsError>>
            + Send
            + Sync,
    >,
>;

/// # Errors: returns an error when the operation fails.
/// Reject supported statx protection bits before destructive mutation.
pub fn check_mutation_flags(attributes: u64, mask: u64, uri: &Uri) -> Result<(), VfsError> {
    if immutable(attributes, mask) {
        return Err(VfsError::Immutable { uri: uri.clone() });
    }
    if attributes & mask & libc::STATX_ATTR_APPEND as u64 != 0 {
        return Err(VfsError::AppendOnly { uri: uri.clone() });
    }
    Ok(())
}

fn immutable(attributes: u64, mask: u64) -> bool {
    attributes & mask & libc::STATX_ATTR_IMMUTABLE as u64 != 0
}
