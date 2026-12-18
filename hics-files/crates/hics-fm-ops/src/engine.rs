//! Bounded journaled execution of the currently implemented namespace mutations.
use crate::{Event, EventKind, Journal, JournalError, Limits, MutationKind, ObjectIdentity, OpId};
use hics_fm_core::{EntryName, Uri};
use hics_fm_vfs::{
    BackendRegistry, CopyFileOptions, CopyReceipt, EntryKind, Follow, OpContext, RenameFlags,
    SourceIdentity, StatSync, StreamDestination, StreamSource, VfsBackend, VfsError,
};
use std::{
    collections::BTreeMap,
    future::Future,
    os::unix::fs::DirBuilderExt,
    path::PathBuf,
    sync::{
        Arc, Mutex as StdMutex, Weak,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::sync::{Mutex, Semaphore};
mod move_undo;
mod storage;
pub use storage::{StorageAttempt, StorageOutcome};
mod copy_batch_undo;
#[path = "retirement.rs"]
mod retirement;
use move_undo::MoveMode;
pub use retirement::{
    RetainedSourceAnchor, RetainedSourcePage, RetainedSourceRestore, RetainedSourceRestoreRequest,
    RetainedSourceReview, RetirementExecutionError, RetirementReview, inspect_retained_source_file,
};
pub(crate) mod batch;
pub use batch::{BatchProgress, BatchRenameEntry, BatchRenameReceipt};
const RUNNING: u32 = 4;

/// Single-object namespace intent. No replacement, recursive mkdir, or implicit shell.
#[derive(Clone, Debug)]
pub enum Mutation {
    /// Change mode from a properties snapshot.
    Permissions {
        /// Path inspected by the user.
        source: Uri,
        /// Identity at inspection.
        expected: hics_fm_vfs::LocalIdentity,
        /// Mode at inspection.
        previous: u32,
        /// Desired ordinary bits.
        mode: u32,
        /// Retain the previous special bits.
        keep_special: bool,
    },
    /// Replace one access or default POSIX ACL after checking its prior entries.
    Acl {
        /// Object selected by the properties dialog.
        source: Uri,
        /// Identity captured before the dialog edits.
        expected: hics_fm_vfs::LocalIdentity,
        /// Access ACL or directory default ACL.
        kind: hics_fm_vfs::AclKind,
        /// Entries observed when the editor opened.
        previous: Vec<hics_fm_vfs::AclEntry>,
        /// Structured replacement entries; never raw xattr bytes.
        entries: Vec<hics_fm_vfs::AclEntry>,
    },
    /// Trash a verified object without preselecting a payload name.
    Trash {
        /// Object selected by the user.
        source: Uri,
        /// Identity captured before admission.
        expected: hics_fm_vfs::LocalIdentity,
    },
    /// Restore a trash pair to a vacant name.
    RestoreTrash {
        /// Selected pair including its exact record identity.
        entry: Box<hics_fm_vfs::TrashEntry>,
        /// Original or explicitly approved alternate name.
        target: Uri,
        /// Payload identity from the confirmed listing.
        expected: hics_fm_vfs::LocalIdentity,
    },
    /// Confirmed removal of the exact trashed payload and its description.
    PurgeTrash {
        /// Entry carrying the original info identity and raw paths.
        entry: Box<hics_fm_vfs::TrashEntry>,
        /// Identity of the payload observed in the trash.
        expected: hics_fm_vfs::LocalIdentity,
    },
    /// Explicitly confirmed permanent removal, never offered as Undo.
    DeletePermanent {
        /// Captured leaf URI.
        source: Uri,
        /// Identity from before confirmation, not reconstructed at commit.
        expected: hics_fm_vfs::LocalIdentity,
    },
    /// Copy the literal bytes and selected metadata of one captured symlink.
    CopySymlink {
        /// Source link URI, never the referent URI.
        source: Uri,
        /// New no-clobber destination name.
        target: Uri,
        /// Captured identities/initial times and link metadata policy.
        options: hics_fm_vfs::SymlinkCopyOptions,
    },
    /// Apply captured source directory metadata to an existing copied directory.
    DirectoryMetadata {
        /// Original directory whose initial metadata was captured.
        source: Uri,
        /// Existing copied target directory.
        target: Uri,
        /// Captured identity/initial metadata and preservation choices.
        options: hics_fm_vfs::DirectoryMetadataOptions,
    },
    /// Add a no-clobber hard-link name for an already captured regular inode.
    Hardlink {
        /// Existing regular inode location (normally the first copied group member).
        source: Uri,
        /// New destination name.
        target: Uri,
        /// Captured source identity, not a path-based guess.
        expected_source: hics_fm_vfs::LocalIdentity,
        /// Captured destination parent identity.
        expected_parent: hics_fm_vfs::LocalIdentity,
    },
    /// Copy one regular file with no-clobber publication and explicit policy.
    CopyFile {
        /// Source URI.
        source: Uri,
        /// Final destination URI.
        target: Uri,
        /// Exact preservation/durability request.
        options: CopyFileOptions,
    },
    /// Create a directory under a captured parent with strict child/parent durability.
    MkdirChecked {
        /// Destination URI.
        target: Uri,
        /// Initial rwx bits, subject to umask; recursive copying normally uses 0700.
        mode: u32,
        /// Parent observation captured during traversal/execution.
        expected_parent: hics_fm_vfs::LocalIdentity,
    },
    /// Create one empty regular file, exclusively, under a captured parent.
    CreateFileChecked {
        /// Destination URI.
        target: Uri,
        /// Initial rwx bits, subject to umask (normally 0666).
        mode: u32,
        /// Parent observation captured before admission.
        expected_parent: hics_fm_vfs::LocalIdentity,
    },
    /// Create exactly one directory.
    Mkdir {
        /// Destination URI.
        target: Uri,
        /// rwx bits, subject to umask.
        mode: u32,
    },
    /// Rename/move one entry using RENAME_NOREPLACE.
    Rename {
        /// Original URI.
        source: Uri,
        /// Destination URI.
        target: Uri,
        /// Optional earlier observation (for example the selected UI object).
        /// With no earlier observation, engine admission captures the fresh source.
        expected_source: Option<hics_fm_vfs::LocalIdentity>,
    },
}
/// Successful filesystem result with a durable journal terminal event.
#[derive(Clone, Debug)]
pub struct Receipt {
    /// Applied mode and optional extended ACL after chmod.
    pub permissions: Option<(hics_fm_vfs::PermissionChange, Option<hics_fm_vfs::AclSnapshot>)>,
    /// Verified ACL after an ACL-only edit, absent for other operations.
    pub acl: Option<hics_fm_vfs::AclSnapshot>,
    /// Durable operation ID.
    pub op: OpId,
    /// Actual destination.
    pub target: Uri,
    /// Post-mutation observation, or last pre-unlink identity for permanent deletion.
    /// Never an authorization token for deletion.
    pub observed: ObjectIdentity,
    /// Copy transfer receipt, absent for namespace-only operations.
    pub copied: Option<CopyReceipt>,
    /// Full session-local observation of a checked created directory, including mount id.
    /// Used as the next child operation's precondition; not an owned descriptor/capability.
    pub created_directory: Option<hics_fm_vfs::LocalIdentity>,
    /// Created empty file observation, never deletion or undo authority.
    pub created_file: Option<hics_fm_vfs::LocalIdentity>,
    /// Existing-directory metadata application result, absent for namespace/data operations.
    pub directory_metadata: Option<hics_fm_vfs::DirectoryMetadataReceipt>,
    /// Literal symlink copy observation, absent for all other operations.
    pub symlink: Option<hics_fm_vfs::SymlinkCopyReceipt>,
}
/// Failure stage matters: Uncertain/Worker must not be treated as proof of rollback.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum OperationError {
    /// Backend/preflight failure. A backend error does not prove remote atomic rollback.
    #[error("{0}")]
    Backend(#[from] VfsError),
    /// Journal failure before starting the namespace syscall.
    #[error("operation journal unavailable: {0}")]
    Journal(#[from] JournalError),
    /// Bounded admission queue exhausted.
    #[error("operation queue is full")]
    Busy,
    /// Existing incomplete/uncertain history requires reconciliation.
    #[error("operation journal requires recovery")]
    RecoveryRequired,
    /// The filesystem may have changed, but the journal/identity was not confirmed.
    #[error("operation {op} needs reconciliation: {detail}")]
    Uncertain {
        /// Operation whose begin was persisted.
        op: OpId,
        /// Bounded diagnostic cause.
        detail: String,
    },
    /// Worker failed; callers must not infer successful mutation.
    #[error("operation worker failed: {0}")]
    Worker(String),
}
struct Inner {
    backend: Arc<dyn VfsBackend>,
    sources: Arc<BackendRegistry>,
    stream_destination: Option<Arc<dyn StreamDestination>>,
    journal: Arc<Mutex<Journal>>,
    queue: Arc<Semaphore>,
    running: Arc<Semaphore>,
    directories: StdMutex<BTreeMap<String, Weak<Mutex<()>>>>,
    paused: AtomicBool,
    closing: AtomicBool,
}
/// Shared process engine handle. Current admission is FIFO, not the full priority scheduler.
#[derive(Clone)]
pub struct OperationEngine(Arc<Inner>);
struct CancelOnDrop(OpContext);
impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.cancellation.cancel();
    }
}
impl OperationEngine {
    /// Execute a prepared tree sequentially with per-step durable receipts.
    /// A failure retains successful steps; no automatic cleanup, overwrite or resume.
    pub async fn copy_tree(
        &self,
        plan: &crate::TreePlan,
        target: Uri,
        expected_parent: hics_fm_vfs::LocalIdentity,
        policy: CopyFileOptions,
        context: OpContext,
    ) -> Result<Vec<Receipt>, crate::TreeCopyError> {
        crate::tree_execute::execute(
            self,
            self.0.backend.as_ref(),
            plan,
            target,
            expected_parent,
            policy,
            context,
        )
        .await
    }

    /// Create private state parents and open/replay the journal off-thread.
    /// Pending/torn history prevents namespace changes; no recovery cleanup is performed.
    pub async fn open(
        path: PathBuf,
        backend: Arc<dyn VfsBackend>,
        limits: Limits,
    ) -> Result<Self, OperationError> {
        let journal = tokio::task::spawn_blocking(move || {
            if !path.is_absolute() {
                return Err(JournalError::Invalid("journal path must be absolute"));
            }
            let parent = path.parent().ok_or(JournalError::Invalid("journal parent required"))?;
            std::fs::DirBuilder::new().recursive(true).mode(0o700).create(parent)?;
            Journal::open(&path, limits)
        })
        .await
        .map_err(|error| OperationError::Worker(error.to_string()))??;
        if journal.tail_offset().is_some() || journal.unresolved().next().is_some() {
            return Err(OperationError::RecoveryRequired);
        }
        Ok(Self(Arc::new(Inner {
            backend,
            sources: Arc::new(BackendRegistry::default()),
            stream_destination: None,
            journal: Arc::new(Mutex::new(journal)),
            queue: Arc::new(Semaphore::new(64)),
            running: Arc::new(Semaphore::new(RUNNING as usize)),
            directories: StdMutex::new(BTreeMap::new()),
            paused: AtomicBool::new(false),
            closing: AtomicBool::new(false),
        })))
    }
    /// Open an engine with typed source routing and a local stream destination.
    ///
    /// `sources` resolves non-local schemes (for example `archive`) to a read-only
    /// `VfsBackend`; `stream_destination` is the local backend boundary that owns staging,
    /// publication, metadata and durability for stream copies. Existing single-backend
    /// callers use [`OperationEngine::open`] and keep their local→local behavior.
    pub async fn open_with_providers(
        path: PathBuf,
        backend: Arc<dyn VfsBackend>,
        sources: Arc<BackendRegistry>,
        stream_destination: Option<Arc<dyn StreamDestination>>,
        limits: Limits,
    ) -> Result<Self, OperationError> {
        let journal = tokio::task::spawn_blocking(move || {
            if !path.is_absolute() {
                return Err(JournalError::Invalid("journal path must be absolute"));
            }
            let parent = path.parent().ok_or(JournalError::Invalid("journal parent required"))?;
            std::fs::DirBuilder::new().recursive(true).mode(0o700).create(parent)?;
            Journal::open(&path, limits)
        })
        .await
        .map_err(|error| OperationError::Worker(error.to_string()))??;
        if journal.tail_offset().is_some() || journal.unresolved().next().is_some() {
            return Err(OperationError::RecoveryRequired);
        }
        Ok(Self(Arc::new(Inner {
            backend,
            sources,
            stream_destination,
            journal: Arc::new(Mutex::new(journal)),
            queue: Arc::new(Semaphore::new(64)),
            running: Arc::new(Semaphore::new(RUNNING as usize)),
            directories: StdMutex::new(BTreeMap::new()),
            paused: AtomicBool::new(false),
            closing: AtomicBool::new(false),
        })))
    }
    /// Explicit recovery admission for an existing private journal only.
    /// Never creates a missing file/parent or repairs a torn tail. Ordinary execute
    /// stays paused while unresolved history exists; clean journals admit ordinary
    /// work. Correlated restore acquires the exclusive running permit in either case.
    pub async fn open_for_recovery(
        path: PathBuf,
        backend: Arc<dyn VfsBackend>,
        limits: Limits,
    ) -> Result<Self, OperationError> {
        Self::open_for_recovery_with_providers(
            path,
            backend,
            Arc::new(BackendRegistry::default()),
            None,
            limits,
        )
        .await
    }
    /// Recovery admission retaining the same typed source/destination providers as the
    /// ordinary engine. Recovery never turns an archive source into a local path.
    pub async fn open_for_recovery_with_providers(
        path: PathBuf,
        backend: Arc<dyn VfsBackend>,
        sources: Arc<BackendRegistry>,
        stream_destination: Option<Arc<dyn StreamDestination>>,
        limits: Limits,
    ) -> Result<Self, OperationError> {
        let journal = tokio::task::spawn_blocking(move || Journal::open_existing(&path, limits))
            .await
            .map_err(|error| OperationError::Worker(error.to_string()))??;
        if journal.tail_offset().is_some() {
            return Err(JournalError::TornTail.into());
        }
        let paused = journal.unresolved().next().is_some();
        Ok(Self(Arc::new(Inner {
            backend,
            sources,
            stream_destination,
            journal: Arc::new(Mutex::new(journal)),
            queue: Arc::new(Semaphore::new(64)),
            running: Arc::new(Semaphore::new(RUNNING as usize)),
            directories: StdMutex::new(BTreeMap::new()),
            paused: AtomicBool::new(paused),
            closing: AtomicBool::new(false),
        })))
    }
    /// Admit at most 64 requests and 4 running jobs. Dropping the caller cancels
    /// pre-commit work; an admitted task still records the actual mutation outcome.
    pub async fn execute(
        &self,
        mutation: Mutation,
        context: OpContext,
    ) -> Result<Receipt, OperationError> {
        self.execute_mode(mutation, context, MoveMode::Ordinary).await
    }
    /// Copy one verified archive member stream into a local destination.
    ///
    /// This is the narrow OPS-020 engine route: the engine must have been opened with
    /// [`OperationEngine::open_with_providers`], a registry containing the `archive` source
    /// backend, and a local [`StreamDestination`]. A local→archive target is refused by
    /// `execute` with a typed `Unsupported`; no local-path fallback is attempted.
    ///
    /// The §5.2 archive row is authoritative: `reflink`/`preserve_sparse` are normalized off
    /// for an archive source and the copy is reported as `CopyMethod::ArchiveStream`.
    /// Archive entries carry no Unix owner/mode/xattr/ACL or atime evidence, so options that
    /// request those metadata classes are refused with typed `Unsupported` before intent.
    pub async fn copy_archive_to_local(
        &self,
        source: Uri,
        target: Uri,
        options: CopyFileOptions,
        context: OpContext,
    ) -> Result<Receipt, OperationError> {
        self.execute(Mutation::CopyFile { source, target, options }, context).await
    }
    async fn execute_mode(
        &self,
        mutation: Mutation,
        context: OpContext,
        mode: MoveMode,
    ) -> Result<Receipt, OperationError> {
        let context = context.child();
        let guard = CancelOnDrop(context.clone());
        self.ready()?;
        context.check()?;
        let queued = self.0.queue.clone().try_acquire_owned().map_err(|_| OperationError::Busy)?;
        let running = wait(&context, self.0.running.clone().acquire_owned())
            .await?
            .map_err(|error| OperationError::Worker(error.to_string()))?;
        self.ready()?;
        context.check()?;
        let engine = self.clone();
        let (sender, receiver) = tokio::sync::oneshot::channel();
        tokio::spawn(async move {
            let (_queued, _running) = (queued, running);
            let result = engine.run(mutation, context, mode).await;
            drop(engine);
            drop((_queued, _running));
            let _ = sender.send(result);
        });
        let result = match receiver.await {
            Ok(result) => result,
            Err(error) => {
                self.0.paused.store(true, Ordering::Release);
                return Err(OperationError::Worker(error.to_string()));
            },
        };
        drop(guard);
        result
    }
    /// Inspect unresolved entries after an uncertain result. Running operations are
    /// not exposed as recovery work. All journal access stays off the calling thread.
    pub async fn recovery_entries(&self) -> Result<Vec<crate::RecoveryEntry>, OperationError> {
        self.recovery_report().await.map(|report| report.pending)
    }
    /// Coherent bounded snapshot of pending recovery work and completed warnings.
    pub async fn recovery_report(&self) -> Result<crate::RecoveryReport, OperationError> {
        if self.0.closing.load(Ordering::Acquire) {
            return Err(VfsError::Cancelled.into());
        }
        let admission =
            self.0.queue.clone().try_acquire_owned().map_err(|_| OperationError::Busy)?;
        let shared = self.0.clone();
        self.journal(move |journal| {
            let _admission = admission;
            if journal.tail_offset().is_some() {
                return Err(JournalError::TornTail.into());
            }
            Ok(crate::RecoveryReport {
                pending: if shared.paused.load(Ordering::Acquire) {
                    crate::recovery_entries(journal)
                } else {
                    Vec::new()
                },
                torn_tail_offset: None,
                warnings: crate::warning_entries(journal),
            })
        })
        .await
    }
    /// Explicitly acknowledge one reviewed uncertain result without touching its
    /// filesystem objects. Waits for owned jobs before persisting the decision.
    /// This does not assert success or make the operation eligible for undo.
    pub async fn acknowledge_reviewed(
        &self,
        op: OpId,
        context: OpContext,
    ) -> Result<(), OperationError> {
        if self.0.closing.load(Ordering::Acquire) {
            return Err(VfsError::Cancelled.into());
        }
        let context = context.child();
        let _cancel = CancelOnDrop(context.clone());
        context.check()?;
        let admission =
            self.0.queue.clone().try_acquire_owned().map_err(|_| OperationError::Busy)?;
        let exclusive = wait(&context, self.0.running.clone().acquire_many_owned(RUNNING))
            .await?
            .map_err(|error| OperationError::Worker(error.to_string()))?;
        if self.0.closing.load(Ordering::Acquire) {
            return Err(VfsError::Cancelled.into());
        }
        let shared = self.0.clone();
        self.journal(move |journal| {
            let (_exclusive, _admission) = (exclusive, admission);
            context.check()?;
            crate::acknowledge_reviewed(journal, op)?;
            if journal.tail_offset().is_none() && journal.unresolved().next().is_none() {
                shared.paused.store(false, Ordering::Release);
            }
            Ok(())
        })
        .await
    }
    /// Stop admission and wait for owned jobs within a bounded shutdown budget.
    pub async fn drain(&self, timeout: Duration) -> bool {
        self.0.closing.store(true, Ordering::Release);
        matches!(
            tokio::time::timeout(timeout, self.0.running.clone().acquire_many_owned(RUNNING)).await,
            Ok(Ok(_))
        )
    }
    fn ready(&self) -> Result<(), OperationError> {
        if self.0.paused.load(Ordering::Acquire) {
            return Err(OperationError::RecoveryRequired);
        }
        if self.0.closing.load(Ordering::Acquire) {
            return Err(VfsError::Cancelled.into());
        }
        Ok(())
    }
    async fn journal<T: Send + 'static>(
        &self,
        work: impl FnOnce(&mut Journal) -> Result<T, OperationError> + Send + 'static,
    ) -> Result<T, OperationError> {
        let mut journal = self.0.journal.clone().lock_owned().await;
        let result = tokio::task::spawn_blocking(move || {
            let result = work(&mut journal);
            // Release the owned journal/lock before Tokio publishes the task result.
            // Otherwise execute/drain can finish while the task cell still retains the
            // last journal Arc, and immediate recovery inspection races its flock.
            drop(journal);
            result
        })
        .await;
        let result = match result {
            Ok(result) => result,
            Err(error) => {
                self.0.paused.store(true, Ordering::Release);
                return Err(OperationError::Worker(error.to_string()));
            },
        };
        if matches!(
            &result,
            Err(OperationError::Journal(
                JournalError::Io(_) | JournalError::Poisoned | JournalError::TornTail
            ))
        ) {
            self.0.paused.store(true, Ordering::Release);
        }
        result
    }
    async fn run(
        &self,
        mutation: Mutation,
        mut context: OpContext,
        mode: MoveMode,
    ) -> Result<Receipt, OperationError> {
        self.ready()?;
        context.check()?;
        // The §5.2 archive row is authoritative: an archive source is copied as a bounded
        // stream, not through local-fd reflink or sparse-extent discovery. Normalize the
        // strategy-only options before they become durable policy evidence.
        let mutation = match mutation {
            Mutation::CopyFile { source, target, mut options } if source.is_archive() => {
                options.reflink = false;
                options.preserve_sparse = false;
                Mutation::CopyFile { source, target, options }
            },
            other => other,
        };
        let archive_copy = match &mutation {
            Mutation::CopyFile { source, target, .. } => {
                if !target.is_local() {
                    return Err(VfsError::Unsupported {
                        op: "copy",
                        scheme: target.scheme().as_str(),
                    }
                    .into());
                }
                if source.is_archive() {
                    Some(source.clone())
                } else if source.is_local() {
                    None
                } else {
                    return Err(VfsError::Unsupported {
                        op: "copy",
                        scheme: source.scheme().as_str(),
                    }
                    .into());
                }
            },
            _ => None,
        };
        let (source, mut target, kind) = match &mutation {
            Mutation::Trash { source, .. } => {
                (Some(source.clone()), source.clone(), MutationKind::Trash)
            },
            Mutation::RestoreTrash { entry, target, .. } => {
                let uri =
                    Uri::from_absolute_bytes(entry.object_path.as_os_str().as_encoded_bytes())
                        .map_err(|e| VfsError::InvalidInput(e.to_string()))?;
                (Some(uri), target.clone(), MutationKind::RestoreTrash)
            },
            Mutation::Permissions { source, .. } => {
                (Some(source.clone()), source.clone(), MutationKind::Permissions)
            },
            Mutation::Acl { source, .. } => {
                (Some(source.clone()), source.clone(), MutationKind::Acl)
            },
            Mutation::PurgeTrash { entry, .. } => {
                let uri =
                    Uri::from_absolute_bytes(entry.object_path.as_os_str().as_encoded_bytes())
                        .map_err(|e| VfsError::InvalidInput(e.to_string()))?;
                (Some(uri.clone()), uri, MutationKind::DeletePermanent)
            },
            Mutation::DeletePermanent { source, .. } => {
                (Some(source.clone()), source.clone(), MutationKind::DeletePermanent)
            },
            Mutation::Mkdir { target, mode } | Mutation::MkdirChecked { target, mode, .. } => {
                if mode & !0o777 != 0 {
                    return Err(VfsError::InvalidInput("invalid mkdir mode".into()).into());
                }
                (None, target.clone(), MutationKind::Mkdir)
            },
            Mutation::CreateFileChecked { target, mode, .. } => {
                if mode & !0o777 != 0 {
                    return Err(VfsError::InvalidInput("invalid file mode".into()).into());
                }
                (None, target.clone(), MutationKind::CreateFile)
            },
            Mutation::CopySymlink { source, target, options } => {
                options.validate()?;
                (Some(source.clone()), target.clone(), MutationKind::CopySymlink)
            },
            Mutation::DirectoryMetadata { source, target, options } => {
                options.validate()?;
                (Some(source.clone()), target.clone(), MutationKind::DirectoryMetadata)
            },
            Mutation::Hardlink { source, target, .. } => {
                (Some(source.clone()), target.clone(), MutationKind::Hardlink)
            },
            Mutation::Rename { source, target, .. } => {
                (Some(source.clone()), target.clone(), MutationKind::Rename)
            },
            Mutation::CopyFile { source, target, .. } => {
                (Some(source.clone()), target.clone(), MutationKind::CopyFile)
            },
        };
        if target.as_str().len() > 32 * 1024
            || source.as_ref().is_some_and(|source| source.as_str().len() > 32 * 1024)
        {
            return Err(VfsError::InvalidInput("namespace URI exceeds journal bound".into()).into());
        }
        let mut keys = vec![parent_key(&target)?];
        if let Some(source) = &source {
            if source.is_local() {
                keys.push(parent_key(source)?);
            }
        }
        keys.sort();
        keys.dedup();
        let locks = {
            let mut registry = self
                .0
                .directories
                .lock()
                .map_err(|_| OperationError::Worker("directory registry poisoned".into()))?;
            registry.retain(|_, lock| lock.strong_count() > 0);
            keys.into_iter()
                .map(|key| {
                    let lock = registry
                        .get(&key)
                        .and_then(Weak::upgrade)
                        .unwrap_or_else(|| Arc::new(Mutex::new(())));
                    registry.insert(key, Arc::downgrade(&lock));
                    lock
                })
                .collect::<Vec<_>>()
        };
        let mut held = Vec::new();
        for lock in locks {
            held.push(wait(&context, lock.lock_owned()).await?);
        }
        context.check()?;
        self.ready()?;
        let move_parents = self.prepare_move(&mode, source.as_ref(), &target, &mut context).await?;
        let mut archive_stream: Option<StreamSource> = None;
        let mut archive_identity: Option<hics_fm_vfs::ArchiveSourceIdentity> = None;
        if let Some(source_uri) = &archive_copy {
            if let Mutation::CopyFile { options, .. } = &mutation {
                if options.expected_source.is_some() {
                    return Err(VfsError::Unsupported {
                        op: "archive source local identity",
                        scheme: "archive",
                    }
                    .into());
                }
                if options.preserve_mode
                    || options.preserve_owner
                    || options.preserve_times
                    || options.preserve_xattrs
                    || options.preserve_acl
                {
                    return Err(VfsError::Unsupported {
                        op: "archive metadata preservation",
                        scheme: "archive",
                    }
                    .into());
                }
            }
            if self.0.stream_destination.is_none() {
                return Err(VfsError::Unsupported {
                    op: "copy_file_from_stream",
                    scheme: "archive",
                }
                .into());
            }
            let source_backend = self.0.sources.resolve_uri(source_uri, None)?;
            let opened = source_backend.open_stream_source(source_uri, context.child()).await?;
            let identity = match &opened.identity {
                SourceIdentity::Archive(identity) => identity.clone(),
                _ => {
                    return Err(VfsError::Unsupported {
                        op: "archive source identity",
                        scheme: "archive",
                    }
                    .into());
                },
            };
            archive_identity = Some(identity);
            archive_stream = Some(opened);
        }
        let source_metadata = if let Some(source) = &source {
            if archive_copy.is_some() {
                None
            } else {
                Some(
                    self.0
                        .backend
                        .stat(source, Follow::NoFollow, StatSync::Refresh, context.child())
                        .await?,
                )
            }
        } else {
            None
        };
        let expected_source = source_metadata.as_ref().and_then(|metadata| metadata.local_identity);
        let permission_modes =
            if let Mutation::Permissions { source, expected, previous, mode, keep_special } =
                &mutation
            {
                if *mode > 0o7777
                    || *previous > 0o7777
                    || !expected_source.is_some_and(|id| expected.matches_observation(id))
                    || !source_metadata.as_ref().is_some_and(|m| {
                        matches!(
                            m.kind,
                            hics_fm_vfs::EntryKind::File | hics_fm_vfs::EntryKind::Directory
                        ) && m.mode.map(|bits| bits & 0o7777) == Some(*previous)
                    })
                {
                    return Err(VfsError::SourceChanged { uri: source.clone() }.into());
                }
                Some([
                    *previous,
                    (*mode & 0o777) | if *keep_special { *previous & 0o7000 } else { 0 },
                ])
            } else {
                None
            };
        if let Mutation::PurgeTrash { expected, .. }
        | Mutation::Trash { expected, .. }
        | Mutation::RestoreTrash { expected, .. } = &mutation
        {
            if !expected_source.is_some_and(|actual| expected.matches_observation(actual)) {
                return Err(VfsError::SourceChanged { uri: target.clone() }.into());
            }
        }
        if let Mutation::DeletePermanent { source, expected } = &mutation {
            if !expected_source.is_some_and(|actual| expected.matches_observation(actual))
                || !source_metadata.as_ref().is_some_and(|m| {
                    matches!(m.kind, EntryKind::File | EntryKind::Symlink | EntryKind::Special)
                })
            {
                return Err(VfsError::SourceChanged { uri: source.clone() }.into());
            }
        }
        if let Mutation::Rename { source, expected_source: Some(expected), .. } = &mutation {
            if !expected_source.is_some_and(|actual| expected.matches_observation(actual)) {
                return Err(VfsError::SourceChanged { uri: source.clone() }.into());
            }
        }
        if let Mutation::CopyFile { source, options, .. } = &mutation {
            if options.expected_source.is_some() && options.expected_source != expected_source {
                return Err(VfsError::SourceChanged { uri: source.clone() }.into());
            }
        }
        if let Mutation::Hardlink { source, expected_source: expected, .. } = &mutation {
            if !source_metadata.as_ref().is_some_and(|metadata| {
                metadata.kind == EntryKind::File
                    && metadata
                        .local_identity
                        .is_some_and(|actual| expected.matches_observation(actual))
            }) {
                return Err(VfsError::SourceChanged { uri: source.clone() }.into());
            }
        }
        let hardlink_policy = match &mutation {
            Mutation::Hardlink { expected_source, expected_parent, .. } => {
                Some(crate::HardlinkPolicy {
                    expected_parent: (*expected_parent).into(),
                    expected_parent_mount: expected_parent.mount_id,
                    expected_source_mount: expected_source.mount_id,
                    strict_durability: true,
                })
            },
            _ => None,
        };
        if let Mutation::DirectoryMetadata { source, options, .. } = &mutation {
            if !source_metadata.as_ref().is_some_and(|metadata| {
                metadata.kind == EntryKind::Directory
                    && metadata
                        .local_identity
                        .is_some_and(|id| options.expected_source.matches_observation(id))
                    && options.source_ctime.is_none_or(|stamp| metadata.ctime == Some(stamp))
            }) {
                return Err(VfsError::SourceChanged { uri: source.clone() }.into());
            }
        }
        let directory_metadata_policy = match &mutation {
            Mutation::DirectoryMetadata { options, .. } => {
                Some(crate::DirectoryMetadataPolicy::from(*options))
            },
            _ => None,
        };
        if let Mutation::CopySymlink { source, options, .. } = &mutation {
            if !source_metadata.as_ref().is_some_and(|meta| {
                meta.kind == EntryKind::Symlink
                    && meta
                        .local_identity
                        .is_some_and(|id| options.expected_source.matches_observation(id))
                    && options.source_ctime.is_none_or(|t| meta.ctime == Some(t))
            }) {
                return Err(VfsError::SourceChanged { uri: source.clone() }.into());
            }
        }
        let symlink_policy = match &mutation {
            Mutation::CopySymlink { options, .. } => Some(crate::SymlinkCopyPolicy::from(*options)),
            _ => None,
        };
        let before = source_metadata.map(identity).transpose()?;
        let copy_policy = match &mutation {
            Mutation::CopyFile { options, .. } => Some(crate::CopyPolicy::from(*options)),
            _ => None,
        };
        let mkdir_policy = match &mutation {
            Mutation::MkdirChecked { mode, expected_parent, .. } => Some(crate::MkdirPolicy {
                mode: *mode,
                expected_parent: (*expected_parent).into(),
                expected_mount: expected_parent.mount_id,
                strict_durability: true,
            }),
            _ => None,
        };
        let create_file_policy = match &mutation {
            Mutation::CreateFileChecked { mode, expected_parent, .. } => {
                Some(crate::CreateFilePolicy {
                    mode: *mode,
                    expected_parent: (*expected_parent).into(),
                    expected_mount: expected_parent.mount_id,
                    strict_durability: true,
                })
            },
            _ => None,
        };
        let begin_source = source.as_ref().map(ToString::to_string);
        let begin_target = target.to_string();
        let admission_context = context.clone();
        let op = self
            .journal(move |journal| {
                admission_context.check()?;
                let op = OpId::new()?;
                if let MoveMode::Inverse { op, .. } = mode {
                    if journal.last_move()?.map(|plan| plan.op) != Some(op) {
                        return Err(VfsError::InvalidInput(
                            "move no longer at journal head".into(),
                        )
                        .into());
                    }
                }
                let mut begin = Event::new(
                    op,
                    EventKind::Begin {
                        copy: copy_policy,
                        mkdir: mkdir_policy,
                        create_file: create_file_policy.map(Box::new),
                        hardlink: hardlink_policy,
                        directory_metadata: directory_metadata_policy.map(Box::new),
                        symlink: symlink_policy.map(Box::new),
                        observed: before,
                        kind,
                        source: begin_source,
                        target: begin_target.clone(),
                    },
                )?;
                begin.archive_source = archive_identity;
                begin.permission_modes = permission_modes;
                begin.move_parents = move_parents.map(Box::new);
                let step = Event::new(
                    op,
                    EventKind::StepDone {
                        observed: None,
                        step: 0,
                        created: (!matches!(
                            kind,
                            MutationKind::DirectoryMetadata
                                | MutationKind::DeletePermanent
                                | MutationKind::Permissions
                                | MutationKind::Acl
                        ))
                        .then_some(begin_target),
                        tmp: None,
                        unsafe_direct: false,
                    },
                )?;
                let size = serde_json::to_vec(&begin)
                    .map_err(|_| JournalError::Invalid("begin encoding"))?
                    .len()
                    + serde_json::to_vec(&step)
                        .map_err(|_| JournalError::Invalid("step encoding"))?
                        .len()
                    + 2
                    + 512
                    + 4096; // identity (fixed numeric fields) + bounded terminal record.
                // The freedesktop backend chooses a collision-free name only after Begin.
                let extra = if kind == MutationKind::Trash { 32 * 1024 } else { 0 };
                journal.reserve(op, 3, size + extra)?;
                if let Err(error) = journal.append(begin) {
                    journal.release_reservation(op);
                    return Err(error.into());
                }
                Ok(op)
            })
            .await?;
        let mut created_directory = None;
        let mut created_file = None;
        let mut linked_file = None;
        let mut applied_metadata = None;
        let mut permissions = None;
        let mut acl = None;
        let mut trash_anchors = None;
        let mut copied_symlink = None;
        let result = if self.0.paused.load(Ordering::Acquire) {
            Err(VfsError::Cancelled)
        } else {
            match mutation {
                Mutation::CopySymlink { source, target, options } => {
                    match self
                        .0
                        .backend
                        .copy_symlink(&source, &target, options, context.child())
                        .await
                    {
                        Ok(receipt) => {
                            copied_symlink = Some(receipt);
                            Ok(None)
                        },
                        Err(error) => Err(error),
                    }
                },
                Mutation::DirectoryMetadata { source, target, options } => {
                    match self
                        .0
                        .backend
                        .set_directory_metadata(&source, &target, options, context.child())
                        .await
                    {
                        Ok(receipt) => {
                            applied_metadata = Some(receipt);
                            Ok(None)
                        },
                        Err(error) => Err(error),
                    }
                },
                Mutation::Hardlink { source, target, expected_source, expected_parent } => {
                    match self
                        .0
                        .backend
                        .hard_link(
                            &source,
                            &target,
                            expected_source,
                            expected_parent,
                            context.child(),
                        )
                        .await
                    {
                        Ok(observed) => {
                            linked_file = Some(observed);
                            Ok(None)
                        },
                        Err(error) => Err(error),
                    }
                },
                Mutation::CreateFileChecked { target, mode, expected_parent } => {
                    match self
                        .0
                        .backend
                        .create_file_checked(&target, mode, expected_parent, context.child())
                        .await
                    {
                        Ok(observed) => {
                            created_file = Some(observed);
                            Ok(None)
                        },
                        Err(error) => Err(error),
                    }
                },
                Mutation::MkdirChecked { target, mode, expected_parent } => {
                    match self
                        .0
                        .backend
                        .mkdir_checked(&target, mode, expected_parent, context.child())
                        .await
                    {
                        Ok(observed) => {
                            created_directory = Some(observed);
                            Ok(None)
                        },
                        Err(error) => Err(error),
                    }
                },
                Mutation::Trash { source, .. } => match expected_source {
                    Some(id) => {
                        self.0.backend.trash_checked(&source, id, context.child()).await.map(
                            |receipt| {
                                target = receipt.payload;
                                trash_anchors = receipt
                                    .anchors
                                    .map(|ids| Box::new(ids.map(ObjectIdentity::from)));
                                None
                            },
                        )
                    },
                    None => Err(VfsError::SourceChanged { uri: source }),
                },
                Mutation::RestoreTrash { entry, .. } => match expected_source {
                    Some(id) => self
                        .0
                        .backend
                        .restore_trash_checked(*entry, &target, id, context.child())
                        .await
                        .map(|()| None),
                    None => Err(VfsError::SourceChanged { uri: target.clone() }),
                },
                Mutation::Permissions { source, expected, previous, mode, keep_special } => self
                    .0
                    .backend
                    .set_mode_checked(
                        &source,
                        expected,
                        previous,
                        mode,
                        keep_special,
                        context.child(),
                    )
                    .await
                    .map(|p| {
                        permissions = Some(p);
                        None
                    }),
                Mutation::Acl { source, expected, kind, previous, entries } => self
                    .0
                    .backend
                    .set_acl_checked(
                        &source,
                        expected,
                        kind,
                        previous.clone(),
                        entries.clone(),
                        context.child(),
                    )
                    .await
                    .map(|value| {
                        acl = Some(value);
                        None
                    }),
                Mutation::PurgeTrash { entry, .. } => match expected_source {
                    Some(id) => self
                        .0
                        .backend
                        .purge_trash_checked(*entry, id, context.child())
                        .await
                        .map(|()| None),
                    None => Err(VfsError::SourceChanged { uri: target.clone() }),
                },
                Mutation::DeletePermanent { source, .. } => match expected_source {
                    Some(id) => self
                        .0
                        .backend
                        .unlink_checked(&source, id, context.child())
                        .await
                        .map(|()| None),
                    None => Err(VfsError::SourceChanged { uri: source }),
                },
                Mutation::Mkdir { target, mode } => {
                    self.0.backend.mkdir(&target, mode, context.child()).await.map(|()| None)
                },
                Mutation::Rename { source, target, .. } => match expected_source {
                    Some(expected_source) => self
                        .0
                        .backend
                        .rename(
                            &source,
                            &target,
                            RenameFlags::NoReplaceChecked { expected_source },
                            context.child(),
                        )
                        .await
                        .map(|()| None),
                    None => {
                        Err(VfsError::Unsupported { op: "rename source identity", scheme: "file" })
                    },
                },
                Mutation::CopyFile { source, target, mut options } => {
                    options.expected_source = expected_source;
                    if let Some(stream) = archive_stream.take() {
                        if let Some(destination) = self.0.stream_destination.as_ref() {
                            destination
                                .copy_file_from_stream(
                                    &source,
                                    stream,
                                    &target,
                                    options,
                                    context.child(),
                                )
                                .await
                                .map(Some)
                        } else {
                            Err(VfsError::Unsupported {
                                op: "copy_file_from_stream",
                                scheme: "archive",
                            })
                        }
                    } else if source.is_archive() {
                        Err(VfsError::Unsupported {
                            op: "copy_file_from_stream",
                            scheme: "archive",
                        })
                    } else {
                        self.0
                            .backend
                            .copy_file(&source, &target, options, context.child())
                            .await
                            .map(Some)
                    }
                },
            }
        };
        if let Err(error) = result {
            if ambiguous_backend_error(&error) {
                let detail = error.to_string();
                let flushed = self
                    .journal(|journal| {
                        journal.sync_for_recovery()?;
                        Ok(())
                    })
                    .await;
                return Err(self.uncertain(
                    op,
                    match flushed {
                        Ok(()) => detail,
                        Err(log) => format!("{detail}; {log}"),
                    },
                ));
            }
            let reason = error.to_string().chars().take(256).collect::<String>();
            if let Err(log_error) = self
                .journal(move |journal| {
                    journal.append(Event::new(op, EventKind::Abort { reason })?)?;
                    Ok(())
                })
                .await
            {
                return Err(self.uncertain(op, log_error.to_string()));
            }
            return Err(error.into());
        }
        let copied = result?;
        // Namespace commit happened: cancellation must not mask the result or skip journal completion.
        let mut observation = OpContext::new(context.generation);
        observation.deadline = Some(Instant::now() + Duration::from_secs(5));
        // An immediately re-created pathname is a different object. Never claim
        // it as our result, nor infer that the completed unlink failed.
        let after = if kind == MutationKind::DeletePermanent {
            before.ok_or_else(|| VfsError::SourceChanged { uri: target.clone() })
        } else {
            self.0
                .backend
                .stat(&target, Follow::NoFollow, StatSync::Refresh, observation)
                .await
                .and_then(|metadata| {
                    if let Some((change, _)) = &permissions {
                        if metadata.mode.map(|b| b & 0o7777) != Some(change.applied) {
                            return Err(VfsError::SourceChanged { uri: target.clone() });
                        }
                    }
                    if let Some(copy) = copied {
                        if metadata.kind != EntryKind::File
                            || metadata.size != Some(copy.logical_bytes)
                            || copy.published_identity.is_none()
                            || metadata.local_identity != copy.published_identity
                        {
                            return Err(VfsError::InvalidInput(
                                "published copy identity/type/size changed before observation"
                                    .into(),
                            ));
                        }
                    }
                    if let Some(receipt) = copied_symlink {
                        if metadata.kind != EntryKind::Symlink
                            || metadata.size != Some(receipt.link_bytes)
                            || !metadata
                                .local_identity
                                .is_some_and(|id| receipt.identity.matches_observation(id))
                        {
                            return Err(VfsError::InvalidInput(
                                "published symlink identity/type/length changed before observation"
                                    .into(),
                            ));
                        }
                        if let Some(policy) = symlink_policy {
                            if policy.atime.is_some_and(|(sec, nsec)| {
                                metadata.atime != Some(hics_fm_vfs::Timestamp { sec, nsec })
                            }) || policy.mtime.is_some_and(|(sec, nsec)| {
                                metadata.mtime != Some(hics_fm_vfs::Timestamp { sec, nsec })
                            }) {
                                return Err(VfsError::InvalidInput(
                                    "symlink times changed before observation".into(),
                                ));
                            }
                        }
                    }
                    if let Some(receipt) = applied_metadata {
                        if metadata.kind != EntryKind::Directory
                            || !metadata
                                .local_identity
                                .is_some_and(|id| receipt.identity.matches_observation(id))
                        {
                            return Err(VfsError::InvalidInput(
                                "directory metadata target changed before observation".into(),
                            ));
                        }
                        if let Some(policy) = directory_metadata_policy {
                            if policy.mode.is_some_and(|m| {
                                metadata.mode.map(|value| value & 0o7777) != Some(m)
                            }) || policy.atime.is_some_and(|(sec, nsec)| {
                                metadata.atime != Some(hics_fm_vfs::Timestamp { sec, nsec })
                            }) || policy.mtime.is_some_and(|(sec, nsec)| {
                                metadata.mtime != Some(hics_fm_vfs::Timestamp { sec, nsec })
                            }) {
                                return Err(VfsError::InvalidInput(
                                    "directory metadata changed before observation".into(),
                                ));
                            }
                        }
                    }
                    if let Some(expected) = linked_file {
                        if metadata.kind != EntryKind::File
                            || !metadata
                                .local_identity
                                .is_some_and(|actual| expected.matches_observation(actual))
                        {
                            return Err(VfsError::InvalidInput(
                                "hard link identity changed before observation".into(),
                            ));
                        }
                    }
                    if let Some(expected) = created_file {
                        if metadata.kind != EntryKind::File
                            || metadata.size != Some(0)
                            || !metadata
                                .local_identity
                                .is_some_and(|actual| expected.matches_observation(actual))
                        {
                            return Err(VfsError::InvalidInput(
                                "created file identity/type/size changed before observation".into(),
                            ));
                        }
                    }
                    if let Some(expected) = created_directory {
                        if metadata.kind != EntryKind::Directory
                            || !metadata
                                .local_identity
                                .is_some_and(|actual| expected.matches_observation(actual))
                        {
                            return Err(VfsError::InvalidInput(
                                "created directory identity changed before observation".into(),
                            ));
                        }
                    }
                    if kind == MutationKind::Rename
                        && !expected_source.is_some_and(|expected| {
                            metadata
                                .local_identity
                                .is_some_and(|actual| expected.matches_observation(actual))
                        })
                    {
                        return Err(VfsError::InvalidInput(
                            "renamed source identity changed before observation".into(),
                        ));
                    }
                    identity(metadata)
                })
        };
        let observed =
            after.as_ref().ok().copied().filter(|_| kind != MutationKind::DeletePermanent);
        let changed_identity = before.is_some()
            && match kind {
                MutationKind::Acl
                | MutationKind::Permissions
                | MutationKind::Trash
                | MutationKind::UserMetadata
                | MutationKind::RestoreTrash
                | MutationKind::Rename
                | MutationKind::Hardlink
                | MutationKind::BatchRename => observed != before,
                MutationKind::CopyFile
                | MutationKind::CopyFileUnsafe
                | MutationKind::CopySymlink => {
                    before.zip(observed).is_some_and(|(source, target)| {
                        source.device_major == target.device_major
                            && source.device_minor == target.device_minor
                            && source.inode == target.inode
                    })
                },
                MutationKind::Storage
                | MutationKind::Mkdir
                | MutationKind::CreateFile
                | MutationKind::DeletePermanent
                | MutationKind::DirectoryMetadata => false,
            };
        // Never attribute a completed chmod to a replacement at this pathname.
        if kind == MutationKind::Permissions && after.as_ref().ok() != before.as_ref() {
            return Err(self.uncertain(op, "permission target could not be verified".into()));
        }
        let applied_modes = permissions.as_ref().map(|(p, _)| [p.requested, p.applied]);
        let needs_recovery = after.is_err() || changed_identity;
        let logged_target = target.to_string();
        if let Err(error) = self
            .journal(move |journal| {
                let mut step = Event::new(
                    op,
                    EventKind::StepDone {
                        observed,
                        step: 0,
                        created: (!matches!(
                            kind,
                            MutationKind::DirectoryMetadata
                                | MutationKind::DeletePermanent
                                | MutationKind::Permissions
                                | MutationKind::Acl
                        ))
                        .then_some(logged_target),
                        tmp: None,
                        // REQ-OPS-950: the backend is the only thing that knows whether the
                        // file went through staging, so the journal records what it reported
                        // rather than assuming the safe path.
                        unsafe_direct: copied
                            .is_some_and(|copy| copy.safety == hics_fm_vfs::CopySafety::Direct),
                    },
                )?;
                if !needs_recovery {
                    step.permission_modes = applied_modes;
                    step.trash_anchors = trash_anchors;
                }
                journal.append(step)?;
                if needs_recovery {
                    journal.sync_for_recovery()?;
                } else {
                    let mut commit = Event::new(
                        op,
                        EventKind::Commit {
                            warnings: copied
                                .filter(|copy| !copy.warnings.is_empty())
                                .map(|copy| copy.warnings.into())
                                .or_else(|| {
                                    applied_metadata
                                        .filter(|receipt| !receipt.warnings.is_empty())
                                        .map(|receipt| receipt.warnings.into())
                                })
                                .or_else(|| {
                                    copied_symlink
                                        .filter(|receipt| !receipt.warnings.is_empty())
                                        .map(|receipt| receipt.warnings.into())
                                }),
                            items: 1,
                            bytes: copied.map_or(0, |copy| copy.logical_bytes),
                        },
                    )?;
                    commit.copy_method = copied.map(|copy| copy.method);
                    journal.append(commit)?;
                }
                Ok(())
            })
            .await
        {
            return Err(self.uncertain(op, error.to_string()));
        }
        match after {
            Ok(observed) if !changed_identity => Ok(Receipt {
                permissions,
                acl,
                op,
                target,
                observed,
                copied,
                created_directory,
                created_file,
                directory_metadata: applied_metadata,
                symlink: copied_symlink,
            }),
            Ok(_) => Err(self.uncertain(op, "source/target identity changed externally".into())),
            Err(error) => Err(self.uncertain(op, error.to_string())),
        }
    }
    fn uncertain(&self, op: OpId, detail: String) -> OperationError {
        self.0.paused.store(true, Ordering::Release);
        OperationError::Uncertain { op, detail }
    }
}
fn parent_key(uri: &Uri) -> Result<String, VfsError> {
    let path = uri.local_bytes();
    let split = path
        .iter()
        .rposition(|&byte| byte == b'/')
        .ok_or_else(|| VfsError::InvalidInput("absolute child URI required".into()))?;
    EntryName::new(path[split + 1..].to_vec())
        .map_err(|error| VfsError::InvalidInput(error.to_string()))?;
    let parent = if split == 0 { b"/".as_slice() } else { &path[..split] };
    Uri::from_absolute_bytes(parent)
        .map(|uri| uri.to_string())
        .map_err(|error| VfsError::InvalidInput(error.to_string()))
}
fn identity(metadata: hics_fm_vfs::StatxLike) -> Result<ObjectIdentity, VfsError> {
    metadata
        .local_identity
        .map(ObjectIdentity::from)
        .ok_or(VfsError::Unsupported { op: "persistent object identity", scheme: "file" })
}
async fn wait<T>(context: &OpContext, future: impl Future<Output = T>) -> Result<T, VfsError> {
    context.check()?;
    tokio::select! {
        biased;
        _ = context.cancellation.cancelled() => Err(VfsError::Cancelled),
        _ = async { match context.deadline { Some(at) => tokio::time::sleep_until(tokio::time::Instant::from_std(at)).await, None => std::future::pending().await } } => Err(VfsError::Timeout),
        result = future => Ok(result),
    }
}

#[cfg(test)]
mod archive_copy_tests {
    use super::*;
    use hics_fm_backend_local::LocalBackend;
    use hics_fm_core::DirGeneration;
    use hics_fm_vfs::{
        BackendRegistry, CopyMethod, DirStream, FileHandle, ListOptions, ReadRequest, ReadSource,
        SourceIdentity, StatxLike, StreamDestination, StreamSource, StreamSourceRequest,
        VfsBackend,
    };
    use std::sync::Arc;

    struct Memory(Arc<[u8]>);

    impl ReadSource for Memory {
        fn read_at(&self, offset: u64, length: usize, cx: OpContext) -> ReadRequest {
            let bytes = Arc::clone(&self.0);
            Box::pin(async move {
                cx.check()?;
                let Ok(start) = usize::try_from(offset) else {
                    return Ok(Vec::new());
                };
                if start >= bytes.len() {
                    return Ok(Vec::new());
                }
                let end = start.saturating_add(length).min(bytes.len());
                Ok(bytes[start..end].to_vec())
            })
        }
    }

    struct ArchiveSource {
        payload: Arc<[u8]>,
    }

    impl VfsBackend for ArchiveSource {
        fn stat(
            &self,
            _uri: &Uri,
            _follow: Follow,
            _sync: StatSync,
            cx: OpContext,
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<StatxLike, VfsError>> + Send>>
        {
            Box::pin(async move {
                cx.check()?;
                Err(VfsError::Unsupported { op: "stat", scheme: "archive" })
            })
        }

        fn list(
            &self,
            _uri: &Uri,
            _options: ListOptions,
            cx: OpContext,
        ) -> Result<DirStream, VfsError> {
            cx.check()?;
            Err(VfsError::Unsupported { op: "list", scheme: "archive" })
        }

        fn open_stream_source(&self, uri: &Uri, cx: OpContext) -> StreamSourceRequest {
            let bytes = Arc::clone(&self.payload);
            let member_uri = uri.as_str().to_owned();
            Box::pin(async move {
                cx.check()?;
                let size = u64::try_from(bytes.len())
                    .map_err(|error| VfsError::InvalidInput(error.to_string()))?;
                Ok(StreamSource {
                    handle: FileHandle::new(Memory(Arc::clone(&bytes))),
                    identity: SourceIdentity::Archive(hics_fm_vfs::ArchiveSourceIdentity {
                        container_device_major: 1,
                        container_device_minor: 2,
                        container_inode: 3,
                        container_size: 4,
                        container_mtime_sec: 5,
                        container_mtime_nsec: 6,
                        container_ctime_sec: 7,
                        container_ctime_nsec: 8,
                        member_uri,
                        member_size: size,
                        member_crc32: 0,
                    }),
                    logical_bytes: size,
                })
            })
        }
    }

    #[tokio::test]
    async fn engine_routes_typed_archive_source_to_local_destination()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let payload = Arc::<[u8]>::from(b"engine archive payload".to_vec());
        let source_uri = Uri::parse("archive:///tmp/container.zip!/member")?;
        let target_path = root.path().join("target");
        let target_uri = Uri::from_absolute_bytes(target_path.as_os_str().as_encoded_bytes())?;
        let mut registry = BackendRegistry::default();
        registry.register(
            "archive",
            "fake-archive",
            0,
            Arc::new(ArchiveSource { payload: Arc::clone(&payload) }),
        )?;
        let engine = OperationEngine::open_with_providers(
            root.path().join("undo.jsonl"),
            Arc::new(LocalBackend),
            Arc::new(registry),
            Some(Arc::new(LocalBackend) as Arc<dyn StreamDestination>),
            Limits::default(),
        )
        .await?;
        let receipt = engine
            .copy_archive_to_local(
                source_uri.clone(),
                target_uri.clone(),
                CopyFileOptions::private_data(),
                OpContext::new(DirGeneration(1)),
            )
            .await?;
        assert_eq!(
            receipt.copied.as_ref().map(|copy| copy.method),
            Some(CopyMethod::ArchiveStream),
            "engine must persist the archive stream transfer method"
        );
        assert_eq!(std::fs::read(&target_path)?, payload.to_vec(), "destination bytes");

        let local_path = root.path().join("local");
        std::fs::write(&local_path, b"local")?;
        let local_source = Uri::from_absolute_bytes(local_path.as_os_str().as_encoded_bytes())?;
        let archive_target = Uri::parse("archive:///tmp/container.zip!/other")?;
        let error = engine
            .copy_archive_to_local(
                local_source,
                archive_target,
                CopyFileOptions::private_data(),
                OpContext::new(DirGeneration(1)),
            )
            .await;
        assert!(
            matches!(
                error,
                Err(OperationError::Backend(VfsError::Unsupported {
                    op: "copy",
                    scheme: "archive"
                }))
            ),
            "local→archive must be a typed refusal, got {error:?}"
        );
        Ok(())
    }
}

fn ambiguous_backend_error(error: &VfsError) -> bool {
    match error {
        VfsError::Cancelled
        | VfsError::Timeout
        | VfsError::PermissionDenied { .. }
        | VfsError::NotFound { .. }
        | VfsError::InvalidInput(_)
        | VfsError::Unsupported { .. }
        | VfsError::SourceChanged { .. }
        | VfsError::DestinationChanged { .. } => false,
        VfsError::Io { source, .. } => !matches!(
            source.raw_os_error(),
            Some(
                libc::EEXIST
                    | libc::EMLINK
                    | libc::EACCES
                    | libc::EPERM
                    | libc::ENOENT
                    | libc::EROFS
                    | libc::ENOSPC
                    | libc::EDQUOT
                    | libc::EXDEV
                    | libc::ENAMETOOLONG
                    | libc::ENOTDIR
                    | libc::EISDIR
                    | libc::ENOTEMPTY
                    | libc::EINVAL
                    | libc::ELOOP
            )
        ),
        _ => true,
    }
}
