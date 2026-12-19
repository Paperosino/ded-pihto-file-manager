use hics_fm_core::Uri;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    ffi::CString,
    fs::{File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    os::{
        fd::AsRawFd,
        unix::{
            ffi::OsStrExt,
            fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
        },
    },
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

mod validation;

/// Globally unique operation identity, using canonical ULID serialization.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct OpId(pub ulid::Ulid);
impl TryFrom<String> for OpId {
    type Error = ulid::DecodeError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        ulid::Ulid::from_string(&value).map(Self)
    }
}
impl From<OpId> for String {
    fn from(value: OpId) -> Self {
        value.0.to_string()
    }
}
impl std::fmt::Display for OpId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}
/// Observed filesystem identity, not by itself proof of ownership or permission to undo.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ObjectIdentity {
    /// Device major number.
    pub device_major: u32,
    /// Device minor number.
    pub device_minor: u32,
    /// Inode number, which can be reused after deletion.
    pub inode: u64,
    /// Optional birth timestamp (seconds, nanoseconds) strengthens reconciliation.
    pub birth: Option<(i64, u32)>,
}
impl From<hics_fm_vfs::LocalIdentity> for ObjectIdentity {
    fn from(value: hics_fm_vfs::LocalIdentity) -> Self {
        Self {
            device_major: value.device_major,
            device_minor: value.device_minor,
            inode: value.inode,
            birth: value.birth,
        }
    }
}
impl OpId {
    /// Create an ID using UTC milliseconds and OS randomness. Not a monotonic clock.
    pub fn new() -> Result<Self, JournalError> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_| JournalError::Clock)?;
        let millis = u64::try_from(now.as_millis()).map_err(|_| JournalError::Clock)?;
        if millis >= (1_u64 << 48) {
            return Err(JournalError::Clock);
        }
        let mut random = [0; 16];
        getrandom::fill(&mut random).map_err(|error| JournalError::Entropy(error.to_string()))?;
        Ok(Self(ulid::Ulid::from_parts(millis, u128::from_be_bytes(random))))
    }
}
/// Currently supported mutation intents. More kinds require explicit recovery policy.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MutationKind {
    /// The trash selects a payload name after admission. StepDone stores its actual URI.
    Trash,
    /// Explicit confirmed no-replace restore of a trash pair.
    RestoreTrash,
    /// Confirmed removal of a single leaf. Never eligible for an inverse or replay.
    DeletePermanent,
    /// In-place user annotation. Never grants an inverse or removal capability.
    UserMetadata,
    /// Remote request, with a closed action label instead of a local path.
    Storage,
    /// In-place mode change.
    Permissions,
    /// In-place POSIX ACL replacement.
    Acl,
    /// Grouped two-phase rename, valid only with the version-three streamed header.
    BatchRename,
    /// Copy literal symbolic-link bytes without following the referent.
    CopySymlink,
    /// Apply final directory metadata after child population.
    DirectoryMetadata,
    /// Add a regular-file inode name with no replacement.
    Hardlink,
    /// Creation of one directory.
    Mkdir,
    /// Exclusive creation of one empty regular file.
    CreateFile,
    /// Atomic no-clobber rename.
    Rename,
    /// Atomic publication of one complete regular-file copy.
    #[serde(rename = "copy")]
    CopyFile,
    /// A copy written straight to its final name because there was no room for a staging
    /// file (REQ-OPS-950).
    ///
    /// It is a separate kind rather than a flag on the copy above, because recovery has to
    /// treat it differently: an interruption may have left a truncated file under a name
    /// that looks complete, so it can never be assumed whole.
    #[serde(rename = "copy_unsafe")]
    CopyFileUnsafe,
}
pub(crate) fn storage_action(action: &str) -> bool {
    matches!(
        action,
        "upload"
            | "copy"
            | "replace"
            | "rename"
            | "renameReplace"
            | "delete"
            | "folder"
            | "download"
            | "importJpeg"
            | "sendCamera"
    )
}

impl MutationKind {
    /// Whether a completed operation of this kind may be assumed whole (REQ-OPS-950).
    ///
    /// Recovery reads this instead of trusting the target name: the unsafe kind means the
    /// object must be re-verified before anything depends on its contents.
    #[must_use]
    pub fn is_unsafe(self) -> bool {
        matches!(self, MutationKind::CopyFileUnsafe)
    }
    /// The stable name used in reports (REQ-OPS-955).
    #[must_use]
    pub fn report_name(self) -> &'static str {
        match self {
            MutationKind::Trash => "trash",
            MutationKind::RestoreTrash => "restore-trash",
            MutationKind::Permissions => "permissions",
            MutationKind::Acl => "acl",
            MutationKind::UserMetadata => "user-metadata",
            MutationKind::Storage => "storage",
            MutationKind::DeletePermanent => "delete-permanent-irreversible",
            MutationKind::BatchRename => "batch-rename",
            MutationKind::CopySymlink => "copy-symlink",
            MutationKind::DirectoryMetadata => "directory-metadata",
            MutationKind::Hardlink => "hardlink",
            MutationKind::Mkdir => "mkdir",
            MutationKind::CreateFile => "create-file",
            MutationKind::Rename => "rename",
            MutationKind::CopyFile => "copy",
            MutationKind::CopyFileUnsafe => "copy-unsafe",
        }
    }
}
/// Version-one journal event payload.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "k")]
pub enum EventKind {
    /// Bounded group header. Individual plan records follow before Ready.
    #[serde(rename = "batch.begin")]
    BatchBegin {
        /// Exact number of ordered plan records required before Ready.
        count: u64,
        /// Original committed group for an inverse operation.
        undo_of: Option<OpId>,
    },
    /// One ordered pair, preserving raw URI bytes without oversized records.
    #[serde(rename = "batch.plan")]
    BatchPlan {
        /// Contiguous zero-based plan position.
        index: u64,
        /// Frozen pair and its namespace/identity preconditions.
        entry: crate::engine::batch::PersistedEntry,
    },
    /// All plan records are durable; mutations may start.
    #[serde(rename = "batch.ready")]
    BatchReady,
    /// Every original name/identity has been restored and verified.
    #[serde(rename = "batch.rolled_back")]
    BatchRolledBack,

    /// One completed copy group, the single Undo record for its created targets.
    #[serde(rename = "copy.batch")]
    CopyBatch {
        /// Created targets and their observed identities, in caller order.
        entries: Vec<CopyBatchEntry>,
    },

    /// Durable intent, written before a filesystem mutation.
    #[serde(rename = "op.begin")]
    Begin {
        /// Literal symbolic-link copy intent; absent for all other kinds.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        symlink: Option<Box<crate::SymlinkCopyPolicy>>,
        /// Existing-directory finalization intent, required for directory_metadata records.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        directory_metadata: Option<Box<crate::DirectoryMetadataPolicy>>,
        /// Checked hard-link intent; required only for hardlink records.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hardlink: Option<crate::HardlinkPolicy>,
        /// Checked mkdir intent, absent for legacy mkdir and other operations.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mkdir: Option<crate::MkdirPolicy>,
        /// Exclusive empty-file creation policy, required only for create_file.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        create_file: Option<Box<crate::CreateFilePolicy>>,
        /// Explicit copy policy; absent for mkdir/rename and historical records.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        copy: Option<crate::CopyPolicy>,
        /// Source identity observed before rename/copy; absent for mkdir and legacy records.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        observed: Option<ObjectIdentity>,
        /// Mutation category.
        kind: MutationKind,
        /// Exact canonical source URI for rename/copy, absent for mkdir.
        source: Option<String>,
        /// Exact canonical destination URI.
        target: String,
    },
    /// One successful step. Flushed by the next operation boundary.
    #[serde(rename = "step.done")]
    StepDone {
        /// Target identity observed after mutation; absent if observation failed or legacy.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        observed: Option<ObjectIdentity>,
        /// Step sequence number within the operation.
        step: u64,
        /// Created object, if any; URI preserves raw filename bytes.
        created: Option<String>,
        /// Temporary object, if any; this is not permission to delete it.
        tmp: Option<String>,
        /// Set when this step ran without its staging file (REQ-OPS-950).
        ///
        /// Absent for every other step and for records written before this field existed,
        /// so an old journal reads exactly as it did. Its presence means the object under
        /// `created` must be re-verified before anything depends on its contents: an
        /// interruption may have left it truncated.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        unsafe_direct: bool,
    },
    /// Successful operation boundary.
    #[serde(rename = "op.commit")]
    Commit {
        /// Nonfatal metadata losses, absent for historical records or full preservation.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        warnings: Option<crate::MetadataWarnings>,
        /// Completed item count.
        items: u64,
        /// Completed byte count.
        bytes: u64,
    },
    /// Explicit human review of an uncertain outcome. Does not claim success,
    /// rollback or ownership and must not be offered as a verified undo entry.
    #[serde(rename = "op.reviewed")]
    Reviewed,
    /// Failed/cancelled operation boundary, not proof that side effects were rolled back.
    #[serde(rename = "op.abort")]
    Abort {
        /// Diagnostic reason without secrets.
        reason: String,
    },
}
/// Explicit intent, never an ownership, restore or deletion capability.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RetirementIntent {
    /// Source retirement requiring human review, regardless of its eventual outcome.
    RetainedSource,
    /// Explicit correlated no-clobber restoration, never a generic inverse rename.
    RestoreSource,
    /// Explicit terminal removal of an already-reviewed retained payload.
    PurgeSource,
}
pub use crate::journal_copy_batch::CopyBatchEntry;
/// One readable JSONL record. Unknown versions are rejected before any append.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Event {
    /// Record schema: one for ordinary records, two for explicitly typed retirement intent.
    pub v: u32,
    /// Last extent transfer method from a completed file copy. Absent in older journals.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy_method: Option<hics_fm_vfs::CopyMethod>,
    /// Exact archive container/member evidence for an archive→local Begin. Legacy field kept
    /// so older journals still read; new records use `archive_declared`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archive_source: Option<hics_fm_vfs::ArchiveSourceIdentity>,
    /// Declared archive member metadata persisted at Begin before payload access. TAR declares
    /// no member CRC (`member_crc32 == None`); this field never implies verified EOF.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archive_declared: Option<hics_fm_vfs::ArchiveSourceIdentity>,
    /// Verified EOF archive evidence persisted only on a successful Commit. ZIP confirms its
    /// declared CRC; TAR records size+container-stamp verification and no content CRC.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archive_verified: Option<hics_fm_vfs::VerifiedSourceIdentity>,
    /// Explicit retirement intent, valid only on a version-two rename Begin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retirement: Option<RetirementIntent>,
    /// Both parent identities for reversible moves. Ordinary renames, inverses,
    /// retirement claims and old records never acquire this authority.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub move_parents: Option<Box<[ObjectIdentity; 2]>>,
    /// Verified trash move: original parent, files directory and description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trash_anchors: Option<Box<[ObjectIdentity; 3]>>,
    /// Previous/requested on Begin, requested/applied on StepDone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_modes: Option<[u32; 2]>,
    /// Persisted descriptor observations, never a path-based mutation capability.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retained_anchor: Option<crate::RetainedSourceAnchor>,
    /// Original retirement correlated to this explicit restore Begin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restore_of: Option<OpId>,
    /// Durable intended claim URI before the first restore mutation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restore_claim: Option<String>,
    /// Typed backend outcome; only a committed confirmed observation proves restore.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restore_result: Option<crate::RetainedSourceRestore>,
    /// Operation identity.
    pub op: OpId,
    /// RFC3339 UTC timestamp with milliseconds.
    pub ts: String,
    /// Typed event payload.
    #[serde(flatten)]
    pub kind: EventKind,
}
impl Event {
    /// Construct an ordinary version-one record, using wall time for diagnostics only.
    pub fn new(op: OpId, kind: EventKind) -> Result<Self, JournalError> {
        Ok(Self {
            v: if matches!(
                kind,
                EventKind::BatchBegin { .. }
                    | EventKind::BatchPlan { .. }
                    | EventKind::BatchReady
                    | EventKind::BatchRolledBack
            ) {
                3
            } else {
                1
            },
            retirement: None,
            permission_modes: None,
            trash_anchors: None,
            move_parents: None,
            copy_method: None,
            archive_source: None,
            archive_declared: None,
            archive_verified: None,
            retained_anchor: None,
            restore_of: None,
            restore_claim: None,
            restore_result: None,
            op,
            ts: timestamp()?,
            kind,
        })
    }
}
/// Persisted operation status, reconstructed without touching user files.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// Fully verified group rollback, never an undo entry.
    RolledBack,
    /// Begin without a terminal event; requires reconciliation, not automatic undo.
    Pending,
    /// Successful terminal event.
    Committed,
    /// Aborted terminal event; side effects may need reconciliation.
    Aborted,
    /// Outcome was explicitly reviewed, without claiming a reversible successful operation.
    Reviewed,
}
/// Hard resource ceilings. Reservation can evict settled independent history.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Maximum on-disk segment size.
    pub bytes: usize,
    /// Maximum single JSONL record size including newline.
    pub record_bytes: usize,
    /// Maximum events retained in memory.
    pub events: usize,
    /// Maximum operation IDs retained in one segment.
    pub operations: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self { bytes: 64 * 1024 * 1024, record_bytes: 64 * 1024, events: 100_000, operations: 500 }
    }
}
/// Journal failure. Failure to record a boundary must prevent starting a new mutation.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum JournalError {
    /// Native open/read/write/lock/fsync failure, preserving errno.
    #[error("journal I/O: {0}")]
    Io(#[from] std::io::Error),
    /// Invalid or unsupported record; its byte offset is supplied.
    #[error("invalid journal record at offset {0}")]
    Corrupt(usize),
    /// Invalid event transition or URI.
    #[error("invalid journal event: {0}")]
    Invalid(&'static str),
    /// Limits exhausted; do not silently discard undo history.
    #[error("journal capacity reached; segment rotation required")]
    Capacity,
    /// Truncated last record must be preserved/reconciled before appending.
    #[error("journal has an incomplete tail; recovery required")]
    TornTail,
    /// A write/fsync failed; no more appends are safe on this instance.
    #[error("journal writer is poisoned; reopen and reconcile")]
    Poisoned,
    /// Inspection descriptors cannot append or acknowledge records.
    #[error("journal snapshot is read-only")]
    ReadOnly,
    /// A shared, non-regular or accessible-to-others file was rejected.
    #[error("journal must be an owner-only regular file with one link")]
    UnsafeFile,
    /// Wall time is outside the supported UTC range.
    #[error("unsupported wall clock")]
    Clock,
    /// The OS random source failed.
    #[error("operation ID entropy: {0}")]
    Entropy(String),
}
/// Exclusive bounded JSONL writer. Opening/replay never removes or alters user files.
///
/// A torn final line remains byte-for-byte intact. Append is blocked until a future
/// recovery/segment-rotation layer reconciles it. Drop releases the flock.
pub struct Journal {
    owner_pid: u32,
    directory: File,
    path: PathBuf,
    file: File,
    limits: Limits,
    bytes: usize,
    events: Vec<Event>,
    states: BTreeMap<OpId, State>,
    last_steps: BTreeMap<OpId, u64>,
    pending_annotations: BTreeMap<OpId, ObjectIdentity>,
    pending_storage: std::collections::BTreeSet<OpId>,
    tail_offset: Option<usize>,
    poisoned: bool,
    read_only: bool,
    reservations: BTreeMap<OpId, (usize, usize)>,
}
impl Drop for Journal {
    fn drop(&mut self) {
        // A fork before exec can keep a duplicate alive after close. Release
        // the lock in the owning process only, never from an inherited copy.
        if self.owner_pid == std::process::id() {
            if let Err(error) = rustix::fs::flock(&self.file, rustix::fs::FlockOperation::Unlock) {
                let _ = writeln!(std::io::stderr().lock(), "journal unlock failed: {error}");
            }
        }
    }
}
impl Journal {
    /// Open an existing parent directory and an owner-only, no-follow journal file.
    /// Takes an exclusive nonblocking advisory lock for this descriptor's lifetime.
    pub fn open(path: &Path, limits: Limits) -> Result<Self, JournalError> {
        Self::open_mode(path, limits, true, true)
    }
    /// Open an existing journal without creating a missing file or parent.
    /// Retains exclusive lock/ownership checks; inspection never appends implicitly.
    pub fn open_existing(path: &Path, limits: Limits) -> Result<Self, JournalError> {
        Self::open_mode(path, limits, false, true)
    }
    pub(crate) fn open_snapshot(path: &Path, limits: Limits) -> Result<Self, JournalError> {
        Self::open_mode(path, limits, false, false)
    }
    fn open_mode(
        path: &Path,
        limits: Limits,
        create: bool,
        write_access: bool,
    ) -> Result<Self, JournalError> {
        if !path.is_absolute()
            || limits.record_bytes == 0
            || limits.record_bytes > limits.bytes
            || limits.bytes > 64 * 1024 * 1024
            || limits.events == 0
            || limits.events > 100_000
            || limits.operations == 0
            || limits.operations > 500
        {
            return Err(JournalError::Invalid("invalid absolute path or limits"));
        }
        let parent = path.parent().ok_or(JournalError::Invalid("missing parent"))?;
        let name = path.file_name().ok_or(JournalError::Invalid("missing file name"))?;
        let name = CString::new(name.as_bytes())
            .map_err(|_| JournalError::Invalid("invalid file name"))?;
        let directory = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_CLOEXEC | libc::O_NOFOLLOW)
            .open(parent)?;
        // SAFETY: geteuid is a side-effect-free process identity query.
        let owner = rustix::process::geteuid().as_raw();
        let directory_meta = directory.metadata()?;
        if directory_meta.uid() != owner {
            return Err(JournalError::UnsafeFile);
        }
        if directory_meta.mode() & 0o077 != 0 {
            directory.set_permissions(std::fs::Permissions::from_mode(0o700))?;
            let repaired = directory.metadata()?;
            if repaired.uid() != owner || repaired.mode() & 0o077 != 0 {
                return Err(JournalError::UnsafeFile);
            }
        }
        use rustix::fs::{FlockOperation, Mode, OFlags, flock, openat};
        let open = |exclusive| -> std::io::Result<File> {
            let mut flags = OFlags::NOCTTY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
            flags |= if write_access { OFlags::RDWR | OFlags::APPEND } else { OFlags::RDONLY };
            if exclusive {
                flags |= OFlags::CREATE | OFlags::EXCL;
            }
            Ok(File::from(openat(&directory, name.as_c_str(), flags, Mode::RUSR | Mode::WUSR)?))
        };
        let mut file = match open(create) {
            Err(e) if create && e.kind() == std::io::ErrorKind::AlreadyExists => open(false)?,
            other => other?,
        };
        let meta = file.metadata()?;
        if !meta.is_file() || meta.nlink() != 1 || meta.uid() != owner || meta.mode() & 0o077 != 0 {
            return Err(JournalError::UnsafeFile);
        }
        flock(
            &file,
            if write_access {
                FlockOperation::NonBlockingLockExclusive
            } else {
                FlockOperation::NonBlockingLockShared
            },
        )
        .map_err(std::io::Error::from)?;
        // A competing open may have obtained the old inode just before rotation.
        // After flock the name must still identify the descriptor we locked.
        let pinned = PathBuf::from(format!("/proc/self/fd/{}", directory.as_raw_fd()))
            .join(std::ffi::OsStr::from_bytes(name.as_bytes()));
        check_named_file(&file, &pinned)?;
        // Also sync on reopen: a prior creation may have failed its directory sync.
        if write_access {
            directory.sync_all()?;
        }
        file.seek(SeekFrom::Start(0))?;
        let mut bytes = Vec::new();
        (&mut file)
            .take(u64::try_from(limits.bytes).map_err(|_| JournalError::Capacity)? + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() > limits.bytes {
            return Err(JournalError::Capacity);
        }
        let mut journal = Self {
            owner_pid: std::process::id(),
            directory,
            path: pinned,
            file,
            limits,
            bytes: bytes.len(),
            events: Vec::new(),
            states: BTreeMap::new(),
            last_steps: BTreeMap::new(),
            pending_annotations: BTreeMap::new(),
            pending_storage: std::collections::BTreeSet::new(),
            tail_offset: None,
            poisoned: false,
            read_only: !write_access,
            reservations: BTreeMap::new(),
        };
        let mut offset = 0;
        for line in bytes.split_inclusive(|&byte| byte == b'\n') {
            if line.len() > limits.record_bytes {
                return Err(JournalError::Capacity);
            }
            if !line.ends_with(b"\n") {
                journal.tail_offset = Some(offset);
                break;
            }
            let event: Event =
                serde_json::from_slice(line).map_err(|_| JournalError::Corrupt(offset))?;
            journal.validate(&event).map_err(|error| match error {
                JournalError::Capacity => JournalError::Capacity,
                _ => JournalError::Corrupt(offset),
            })?;
            journal.accept(event);
            offset += line.len();
        }
        Ok(journal)
    }
    /// Discover the last reversible batch without taking the process writer lock.
    /// Never offer an inverse as another forward action, or cross a later mutation.
    pub fn latest_batch(path: &Path) -> Result<Option<OpId>, JournalError> {
        Self::open_snapshot(path, Limits::default())?.last_batch()
    }
    /// Discover the latest committed undo group that can be redone.
    pub fn latest_redo(path: &Path) -> Result<Option<OpId>, JournalError> {
        Self::open_snapshot(path, Limits::default())?.last_redo()
    }

    pub(crate) fn last_batch(&self) -> Result<Option<OpId>, JournalError> {
        let journal = self;
        if journal.tail_offset.is_some() || journal.unresolved().next().is_some() {
            return Ok(None);
        }
        // Skip only fully compensated inverses of the immediately preceding
        // group. A different commit or an interrupted attempt is a barrier.
        let mut candidate = None;
        let mut rolled_back = std::collections::BTreeSet::new();
        for event in journal.events.iter().rev() {
            if rolled_back.contains(&event.op) {
                if let EventKind::BatchBegin { undo_of, .. } = event.kind {
                    let Some(id) = undo_of else { return Ok(None) };
                    if candidate.replace(id).is_some_and(|prior| prior != id) {
                        return Ok(None);
                    }
                    rolled_back.remove(&event.op);
                }
                continue;
            }
            if matches!(event.kind, EventKind::BatchRolledBack) {
                rolled_back.insert(event.op);
                continue;
            }
            return Ok((rolled_back.is_empty()
                && candidate.is_none_or(|id| id == event.op)
                && matches!(event.kind, EventKind::Commit { warnings: None, .. })
                && journal.batch_available(event.op)?
                && journal.is_original_batch(event.op))
            .then_some(event.op));
        }
        Ok(None)
    }

    pub(crate) fn is_original_batch(&self, id: OpId) -> bool {
        self.events
            .iter()
            .any(|e| e.op == id && matches!(e.kind, EventKind::BatchBegin { undo_of: None, .. }))
    }

    pub(crate) fn last_redo(&self) -> Result<Option<OpId>, JournalError> {
        let journal = self;
        if journal.tail_offset.is_some() || journal.unresolved().next().is_some() {
            return Ok(None);
        }
        let Some(last) = journal.events.last() else { return Ok(None) };
        if !matches!(last.kind, EventKind::Commit { warnings: None, .. })
            || last.ts < history_cutoff()?
        {
            return Ok(None);
        }
        let op = last.op;
        let Some(parent) = journal.events.iter().find_map(|e| match &e.kind {
            EventKind::BatchBegin { undo_of: Some(parent), .. } if e.op == op => Some(*parent),
            _ => None,
        }) else {
            return Ok(None);
        };
        if !journal.is_original_batch(parent)
            || journal.state(parent) != Some(State::Committed)
            || !journal.batch_available(op)?
        {
            return Ok(None);
        }
        Ok(Some(op))
    }

    /// Discover the latest single copy-batch undo record without the writer lock.
    pub fn latest_copy_batch(
        path: &Path,
    ) -> Result<Option<(OpId, Vec<CopyBatchEntry>)>, JournalError> {
        Self::open_snapshot(path, Limits::default())?.last_copy_batch()
    }

    pub(crate) fn last_copy_batch(
        &self,
    ) -> Result<Option<(OpId, Vec<CopyBatchEntry>)>, JournalError> {
        crate::journal_copy_batch::last(self, &history_cutoff()?)
    }

    pub(crate) fn batch_available(&self, id: OpId) -> Result<bool, JournalError> {
        let cutoff = history_cutoff()?;
        Ok(self.state(id) == Some(State::Committed)
            && self
                .events
                .iter()
                .any(|e| e.op == id && matches!(e.kind, EventKind::BatchBegin { .. }))
            && self.events.iter().any(|e| {
                e.op == id && matches!(e.kind, EventKind::Commit { .. }) && e.ts >= cutoff
            })
            && !self.events.iter().any(|e| {
                matches!(e.kind,EventKind::BatchBegin{undo_of:Some(parent),..} if parent==id)
                    && self.state(e.op) != Some(State::RolledBack)
            }))
    }

    /// Valid preceding events, in original order.
    pub fn events(&self) -> &[Event] {
        &self.events
    }
    /// Status for an operation seen in this segment.
    pub fn state(&self, id: OpId) -> Option<State> {
        self.states.get(&id).copied()
    }
    /// Byte offset of the preserved unterminated final line, if any.
    pub fn tail_offset(&self) -> Option<usize> {
        self.tail_offset
    }
    /// Operation IDs requiring reconciliation; abort with completed steps is also uncertain.
    pub fn unresolved(&self) -> impl Iterator<Item = OpId> + '_ {
        self.states.iter().filter_map(|(id, state)| {
            (*state == State::Pending
                || (*state == State::Aborted && self.last_steps.contains_key(id)))
            .then_some(*id)
        })
    }
    /// Check per-record capacity for a complete streamed intent before writing its header.
    pub(crate) fn check_records(&self, records: &[Event]) -> Result<(), JournalError> {
        for record in records {
            let bytes =
                serde_json::to_vec(record).map_err(|_| JournalError::Invalid("serialization"))?;
            if bytes.len() + 1 > self.limits.record_bytes {
                return Err(JournalError::Capacity);
            }
        }
        Ok(())
    }
    /// Reserve terminal-event capacity before mutation. The writer protects this budget
    /// from all other appends until commit/abort. This is not a retention policy.
    pub fn reserve(&mut self, op: OpId, events: usize, bytes: usize) -> Result<(), JournalError> {
        self.reserve_protecting(op, events, bytes, None)
    }
    pub(crate) fn reserve_protecting(
        &mut self,
        op: OpId,
        events: usize,
        bytes: usize,
        original: Option<OpId>,
    ) -> Result<(), JournalError> {
        self.writable()?;
        if self.states.contains_key(&op) || self.reservations.contains_key(&op) || events < 2 {
            return Err(JournalError::Invalid("invalid reservation"));
        }
        if events > self.limits.events || bytes > self.limits.bytes {
            return Err(JournalError::Capacity);
        }
        self.retain_history(original)?;
        self.space(op, events, bytes, true)?;
        self.reservations.insert(op, (events, bytes));
        Ok(())
    }
    // Compact only independent, settled operations. Never discard recovery evidence,
    // retained payloads, linked inverses or a reservation that has not yet begun.
    fn retain_history(&mut self, original: Option<OpId>) -> Result<(), JournalError> {
        use std::collections::BTreeSet;
        let reserved = self.reservations.keys().filter(|id| !self.states.contains_key(id)).count();
        let full = self.states.len() + reserved >= self.limits.operations;
        let cutoff = history_cutoff()?;
        // A persisted inverse depends on its forward plan. Retire the whole
        // connected group or keep it intact, including rolled-back retries.
        let mut roots = std::collections::BTreeMap::new();
        let mut protected = BTreeSet::new();
        let mut terminal = std::collections::BTreeMap::new();
        for (index, event) in self.events.iter().enumerate() {
            let group = match event.kind {
                EventKind::BatchBegin { undo_of: Some(id), .. } => *roots.get(&id).unwrap_or(&id),
                _ => *roots.get(&event.op).unwrap_or(&event.op),
            };
            roots.insert(event.op, group);
            if event.retirement.is_some()
                || !matches!(event.v, 1 | 3)
                || original == Some(event.op)
                || self.reservations.contains_key(&event.op)
                || matches!(self.state(event.op), Some(State::Pending) | None)
                || self.state(event.op) == Some(State::Aborted)
                    && self.last_steps.contains_key(&event.op)
                || matches!(event.kind, EventKind::Commit { warnings: Some(_), .. })
            {
                protected.insert(group);
            }
            if matches!(
                event.kind,
                EventKind::Commit { .. } | EventKind::Abort { .. } | EventKind::BatchRolledBack
            ) {
                terminal.insert(group, (index, &event.ts));
            }
        }
        terminal.retain(|group, _| !protected.contains(group));
        let mut retired: BTreeSet<_> = terminal
            .iter()
            .filter_map(|(id, (_, ts))| {
                (ts.len() == cutoff.len() && ts.ends_with('Z') && **ts < cutoff).then_some(*id)
            })
            .collect();
        if full && retired.is_empty() {
            let oldest =
                terminal.iter().min_by_key(|(_, (i, _))| *i).ok_or(JournalError::Capacity)?;
            retired.insert(*oldest.0);
        }
        let expired: BTreeSet<_> = roots
            .into_iter()
            .filter_map(|(id, group)| retired.contains(&group).then_some(id))
            .collect();
        if expired.is_empty() {
            return Ok(());
        }

        // Preserve unknown compatible fields byte-for-byte. Refuse if the file was
        // altered outside our writer, rather than replacing someone else's records.
        use std::os::unix::fs::FileExt;
        let mut raw = vec![0; self.bytes];
        self.file.read_exact_at(&mut raw, 0)?;
        let mut lines = raw.split_inclusive(|b| *b == b'\n');
        let mut kept = Vec::with_capacity(raw.len());
        for event in &self.events {
            let line = lines.next().ok_or(JournalError::UnsafeFile)?;
            if !line.ends_with(b"\n")
                || serde_json::from_slice::<Event>(line).as_ref().ok() != Some(event)
            {
                return Err(JournalError::UnsafeFile);
            }
            if !expired.contains(&event.op) {
                kept.extend_from_slice(line);
            }
        }
        if lines.next().is_some() || self.file.metadata()?.len() != self.bytes as u64 {
            return Err(JournalError::UnsafeFile);
        }
        let mut replacement =
            tempfile::NamedTempFile::new_in(self.path.parent().ok_or(JournalError::UnsafeFile)?)?;
        rustix::fs::flock(
            replacement.as_file(),
            rustix::fs::FlockOperation::NonBlockingLockExclusive,
        )
        .map_err(std::io::Error::from)?;
        replacement.write_all(&kept)?;
        replacement.as_file().sync_all()?;
        check_named_file(replacement.as_file(), replacement.path())?;
        check_named_file(&self.file, &self.path)?;
        self.file = replacement.persist(&self.path).map_err(|e| e.error)?;
        self.bytes = kept.len();
        self.events.retain(|e| !expired.contains(&e.op));
        self.states.retain(|id, _| !expired.contains(id));
        self.last_steps.retain(|id, _| !expired.contains(id));
        if let Err(error) = self.directory.sync_all() {
            self.poisoned = true;
            return Err(error.into());
        }
        Ok(())
    }
    /// Release unused admission only when no operation is pending.
    pub fn release_reservation(&mut self, op: OpId) {
        if self.state(op) != Some(State::Pending) {
            self.reservations.remove(&op);
        }
    }
    /// Flush a pending recovery boundary without claiming commit or rollback.
    pub fn sync_for_recovery(&mut self) -> Result<(), JournalError> {
        self.writable()?;
        if let Err(error) = self.file.sync_all() {
            self.poisoned = true;
            return Err(error.into());
        }
        Ok(())
    }
    fn writable(&self) -> Result<(), JournalError> {
        if self.read_only {
            return Err(JournalError::ReadOnly);
        }
        if self.poisoned {
            return Err(JournalError::Poisoned);
        }
        if self.tail_offset.is_some() {
            return Err(JournalError::TornTail);
        }
        Ok(())
    }
    fn space(
        &self,
        own: OpId,
        events: usize,
        bytes: usize,
        new_op: bool,
    ) -> Result<(), JournalError> {
        let (mut event_total, mut byte_total, mut op_total) =
            (self.events.len(), self.bytes, self.states.len());
        for (id, (reserved_events, reserved_bytes)) in &self.reservations {
            if *id == own {
                continue;
            }
            event_total =
                event_total.checked_add(*reserved_events).ok_or(JournalError::Capacity)?;
            byte_total = byte_total.checked_add(*reserved_bytes).ok_or(JournalError::Capacity)?;
            if !self.states.contains_key(id) {
                op_total += 1;
            }
        }
        if event_total.checked_add(events).is_none_or(|n| n > self.limits.events)
            || byte_total.checked_add(bytes).is_none_or(|n| n > self.limits.bytes)
            || op_total + usize::from(new_op) > self.limits.operations
        {
            return Err(JournalError::Capacity);
        }
        Ok(())
    }
    /// Append a checked event. Begin/commit/abort sync all prior writes before returning.
    /// StepDone and streamed BatchPlan writes are synced by the next boundary.
    /// BatchReady therefore flushes the whole checked plan before any mutation.
    pub fn append(&mut self, event: Event) -> Result<(), JournalError> {
        self.writable()?;
        self.validate(&event)?;
        let mut bytes =
            serde_json::to_vec(&event).map_err(|_| JournalError::Invalid("serialization"))?;
        bytes.push(b'\n');
        if bytes.len() > self.limits.record_bytes {
            return Err(JournalError::Capacity);
        }
        if self
            .reservations
            .get(&event.op)
            .is_some_and(|(events, size)| *events < 1 || *size < bytes.len())
        {
            return Err(JournalError::Capacity);
        }
        self.space(
            event.op,
            1,
            bytes.len(),
            matches!(event.kind, EventKind::Begin { .. } | EventKind::BatchBegin { .. }),
        )?;
        let boundary =
            !matches!(event.kind, EventKind::StepDone { .. } | EventKind::BatchPlan { .. });
        if let Err(error) = self
            .file
            .write_all(&bytes)
            .and_then(|()| if boundary { self.file.sync_all() } else { Ok(()) })
        {
            self.poisoned = true;
            return Err(error.into());
        }
        self.bytes += bytes.len();
        if let Some((events, size)) = self.reservations.get_mut(&event.op) {
            *events -= 1;
            *size -= bytes.len();
        }
        if matches!(
            event.kind,
            EventKind::Commit { .. }
                | EventKind::Abort { .. }
                | EventKind::Reviewed
                | EventKind::BatchRolledBack
        ) {
            self.reservations.remove(&event.op);
        }
        self.accept(event);
        Ok(())
    }
    fn validate(&self, event: &Event) -> Result<(), JournalError> {
        validation::copy_and_archive_event_valid(&self.events, event)?;
        if event.permission_modes.is_some_and(|bits| bits.iter().any(|b| *b > 0o7777)) {
            return Err(JournalError::Invalid("invalid permission bits"));
        }
        match &event.kind {
            EventKind::Begin {
                kind: MutationKind::Permissions, source, target, observed, ..
            } if source.as_ref() == Some(target)
                && observed.is_some()
                && event.permission_modes.is_some() => {},
            EventKind::Begin { kind: MutationKind::Permissions, .. } => {
                return Err(JournalError::Invalid("missing permission intent"));
            },
            EventKind::StepDone { observed, created, step, tmp, unsafe_direct } => {
                let intent = self
                    .events
                    .iter()
                    .rev()
                    .find(|e| e.op == event.op && matches!(e.kind, EventKind::Begin { .. }))
                    .and_then(|e| match e.kind {
                        EventKind::Begin { observed: original, .. } => {
                            e.permission_modes.map(|m| (m[1], original))
                        },
                        _ => None,
                    });
                if intent.is_some_and(|(_, original)| original != *observed)
                    || intent.map(|m| m.0) != event.permission_modes.map(|m| m[0])
                    || intent.is_some()
                        && (created.is_some()
                            || *step != 0
                            || tmp.is_some()
                            || *unsafe_direct
                            || observed.is_none())
                {
                    return Err(JournalError::Invalid("permission receipt mismatch"));
                }
            },
            _ if event.permission_modes.is_some() => {
                return Err(JournalError::Invalid("unexpected permissions"));
            },
            _ => {},
        }
        if let Some(anchors) = &event.trash_anchors {
            if anchors
                .iter()
                .any(|a| a.inode == 0 || a.birth.is_some_and(|(_, ns)| ns >= 1_000_000_000))
                || !matches!(
                    &event.kind,
                    EventKind::StepDone {
                        observed: Some(_),
                        created: Some(_),
                        step: 0,
                        tmp: None,
                        unsafe_direct: false
                    }
                )
                || !self.events.iter().rev().any(|e| {
                    e.op == event.op
                        && matches!(e.kind, EventKind::Begin { kind: MutationKind::Trash, .. })
                })
            {
                return Err(JournalError::Invalid("invalid trash anchors"));
            }
        }
        if let Some(parents) = &event.move_parents {
            if event.v != 1
                || event.retirement.is_some()
                || parents.iter().any(|id| id.inode == 0)
                || !matches!(&event.kind,EventKind::Begin{kind:MutationKind::Rename,source:Some(source),target,observed:Some(_),..} if source!=target)
            {
                return Err(JournalError::Invalid("invalid move anchors"));
            }
        }
        crate::journal_copy_batch::valid(event, self.limits.record_bytes)?;
        let text_fields = match &event.kind {
            EventKind::BatchBegin { .. }
            | EventKind::BatchPlan { .. }
            | EventKind::BatchReady
            | EventKind::BatchRolledBack
            | EventKind::CopyBatch { .. } => [event.ts.as_str(), "", ""],
            EventKind::Begin { source, target, .. } => {
                [event.ts.as_str(), source.as_deref().unwrap_or(""), target.as_str()]
            },
            EventKind::StepDone { created, tmp, .. } => {
                [event.ts.as_str(), created.as_deref().unwrap_or(""), tmp.as_deref().unwrap_or("")]
            },
            EventKind::Abort { reason } => [event.ts.as_str(), reason.as_str(), ""],
            EventKind::Commit { .. } | EventKind::Reviewed => [event.ts.as_str(), "", ""],
        };
        if text_fields
            .into_iter()
            .try_fold(0_usize, |sum, text| sum.checked_add(text.len()))
            .is_none_or(|bytes| bytes > self.limits.record_bytes)
        {
            return Err(JournalError::Capacity);
        }
        let batch = self
            .events
            .iter()
            .find(|e| e.op == event.op && matches!(e.kind, EventKind::BatchBegin { .. }));
        let ready =
            self.events.iter().any(|e| e.op == event.op && matches!(e.kind, EventKind::BatchReady));
        if batch.is_some() && matches!(event.kind, EventKind::Abort { .. }) {
            return Err(JournalError::Invalid("batch requires typed verified rollback or review"));
        }
        if (event.v == 3 && !matches!(event.kind, EventKind::BatchBegin { .. }) && batch.is_none())
            || (batch.is_some()
                && matches!(event.kind, EventKind::StepDone { .. } | EventKind::Commit { .. })
                && (event.v != 3 || !ready))
        {
            return Err(JournalError::Invalid("batch not ready or wrong version"));
        }
        if let (Some(begin), EventKind::Commit { items, .. }) = (batch, &event.kind) {
            if let EventKind::BatchBegin { count, .. } = begin.kind {
                let steps = self
                    .events
                    .iter()
                    .filter(|e| e.op == event.op && matches!(e.kind, EventKind::StepDone { .. }))
                    .count() as u64;
                if *items != count || steps != count * 2 {
                    return Err(JournalError::Invalid("incomplete batch commit"));
                }
            }
        }
        if !crate::journal_retirement::retirement_event_valid(&self.events, event)
            || event.op.0.is_nil()
        {
            return Err(JournalError::Invalid(
                "unknown version, invalid retirement intent or nil ID",
            ));
        }
        if self.events.len() >= self.limits.events {
            return Err(JournalError::Capacity);
        }
        let uri = |text: &str| {
            Uri::parse(text).map(|_| ()).map_err(|_| JournalError::Invalid("invalid local URI"))
        };
        match &event.kind {
            EventKind::BatchBegin { count, undo_of } => {
                if *count == 0 || *count > 10_000 || self.states.contains_key(&event.op) {
                    return Err(JournalError::Invalid("invalid batch begin"));
                }
                if self.states.len() >= self.limits.operations {
                    return Err(JournalError::Capacity);
                }
                if let Some(original) = undo_of {
                    if self.state(*original) != Some(State::Committed)
                        || !self.events.iter().any(|e| e.op == *original && matches!(e.kind, EventKind::BatchBegin { .. }))
                        || self.events.iter().any(|e| matches!(e.kind, EventKind::BatchBegin { undo_of: Some(id), .. } if id == *original) && self.state(e.op) != Some(State::RolledBack)) {
                        return Err(JournalError::Invalid("batch undo unavailable"));
                    }
                }
            },
            EventKind::BatchPlan { index, entry } => {
                let count = self.events.iter().find_map(|e| {
                    if e.op == event.op {
                        if let EventKind::BatchBegin { count, .. } = e.kind {
                            Some(count)
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                });
                let planned = self
                    .events
                    .iter()
                    .filter(|e| e.op == event.op && matches!(e.kind, EventKind::BatchPlan { .. }))
                    .count() as u64;
                if self.events.iter().any(|e| e.op == event.op && matches!(&e.kind, EventKind::BatchPlan { entry: previous, .. } if previous.source == entry.source || previous.target == entry.target || previous.staging == entry.source || previous.staging == entry.target || entry.staging == previous.source || entry.staging == previous.target)) {
                    return Err(JournalError::Invalid("duplicate or overlapping batch names"));
                }
                if self.state(event.op) != Some(State::Pending)
                    || count.is_none_or(|n| *index >= n)
                    || *index != planned
                    || self
                        .events
                        .iter()
                        .any(|e| e.op == event.op && matches!(e.kind, EventKind::BatchReady))
                    || !entry.valid(event.op, *index)
                {
                    return Err(JournalError::Invalid("invalid batch plan"));
                }
            },
            EventKind::BatchReady => {
                let count = self.events.iter().find_map(|e| {
                    if e.op == event.op {
                        if let EventKind::BatchBegin { count, .. } = e.kind {
                            Some(count)
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                });
                if count
                    != Some(
                        self.events
                            .iter()
                            .filter(|e| {
                                e.op == event.op && matches!(e.kind, EventKind::BatchPlan { .. })
                            })
                            .count() as u64,
                    )
                    || self.state(event.op) != Some(State::Pending)
                    || self
                        .events
                        .iter()
                        .any(|e| e.op == event.op && matches!(e.kind, EventKind::BatchReady))
                {
                    return Err(JournalError::Invalid("incomplete batch plan"));
                }
            },
            EventKind::BatchRolledBack => {
                if !ready
                    || self.state(event.op) != Some(State::Pending)
                    || !self
                        .events
                        .iter()
                        .any(|e| e.op == event.op && matches!(e.kind, EventKind::BatchBegin { .. }))
                {
                    return Err(JournalError::Invalid("rollback outside batch"));
                }
            },
            EventKind::Begin {
                kind,
                source,
                target,
                copy,
                mkdir,
                create_file,
                hardlink,
                observed,
                directory_metadata,
                symlink,
            } => {
                if *kind == MutationKind::BatchRename {
                    return Err(JournalError::Invalid(
                        "batch requires streamed version-three header",
                    ));
                }
                if self.states.contains_key(&event.op) {
                    return Err(JournalError::Invalid("duplicate begin"));
                }
                if self.states.len() >= self.limits.operations {
                    return Err(JournalError::Capacity);
                }
                if !matches!(
                    kind,
                    MutationKind::Mkdir | MutationKind::CreateFile | MutationKind::Storage
                ) != source.is_some()
                {
                    return Err(JournalError::Invalid("source/kind mismatch"));
                }
                if matches!(kind, MutationKind::Trash | MutationKind::RestoreTrash)
                    && (observed.is_none()
                        || (*kind == MutationKind::Trash) != (source.as_ref() == Some(target)))
                {
                    return Err(JournalError::Invalid("invalid trash operation intent"));
                }
                if matches!(
                    kind,
                    MutationKind::DeletePermanent | MutationKind::UserMetadata | MutationKind::Acl
                ) && (source.as_ref() != Some(target)
                    || !observed
                        .is_some_and(|id| id.birth.is_none_or(|(_, ns)| ns < 1_000_000_000)))
                {
                    return Err(JournalError::Invalid(
                        "in-place operation needs one observed leaf",
                    ));
                }
                if (*kind == MutationKind::CopyFile) != copy.is_some() {
                    return Err(JournalError::Invalid("copy policy/kind mismatch"));
                }
                if (*kind == MutationKind::CopySymlink) != symlink.is_some() {
                    return Err(JournalError::Invalid("symlink policy/kind mismatch"));
                }
                if let Some(policy) = symlink {
                    if !policy.valid()
                        || observed.is_none()
                        || observed
                            .is_some_and(|id| id.birth.is_some_and(|(_, ns)| ns >= 1_000_000_000))
                    {
                        return Err(JournalError::Invalid(
                            "invalid symlink metadata/source policy",
                        ));
                    }
                }
                if (*kind == MutationKind::DirectoryMetadata) != directory_metadata.is_some() {
                    return Err(JournalError::Invalid("directory metadata policy/kind mismatch"));
                }
                if let Some(policy) = directory_metadata {
                    if !policy.valid()
                        || observed.is_none()
                        || observed
                            .is_some_and(|id| id.birth.is_some_and(|(_, ns)| ns >= 1_000_000_000))
                    {
                        return Err(JournalError::Invalid(
                            "invalid directory metadata policy/source observation",
                        ));
                    }
                }
                if (*kind == MutationKind::Hardlink) != hardlink.is_some() {
                    return Err(JournalError::Invalid("hardlink policy/kind mismatch"));
                }
                if let Some(policy) = hardlink {
                    if observed.is_none()
                        || !policy.strict_durability
                        || policy
                            .expected_parent
                            .birth
                            .is_some_and(|(_, nsec)| nsec >= 1_000_000_000)
                        || observed.is_some_and(|id| {
                            id.birth.is_some_and(|(_, nsec)| nsec >= 1_000_000_000)
                        })
                    {
                        return Err(JournalError::Invalid(
                            "invalid hardlink identity/durability policy",
                        ));
                    }
                }
                if (*kind == MutationKind::CreateFile) != create_file.is_some() {
                    return Err(JournalError::Invalid("create_file policy/kind mismatch"));
                }
                if let Some(policy) = create_file {
                    if policy.mode & !0o777 != 0
                        || !policy.strict_durability
                        || observed.is_some()
                        || policy.expected_parent.birth.is_some_and(|(_, ns)| ns >= 1_000_000_000)
                    {
                        return Err(JournalError::Invalid("invalid create_file policy"));
                    }
                }
                if let Some(policy) = mkdir {
                    if *kind != MutationKind::Mkdir
                        || policy.mode & !0o777 != 0
                        || !policy.strict_durability
                        || policy
                            .expected_parent
                            .birth
                            .is_some_and(|(_, nsec)| nsec >= 1_000_000_000)
                    {
                        return Err(JournalError::Invalid(
                            "mkdir policy/kind mismatch or invalid policy",
                        ));
                    }
                }
                if let Some(source) = source {
                    uri(source)?;
                }
                if *kind == MutationKind::Storage {
                    if observed.is_some() || !storage_action(target) {
                        return Err(JournalError::Invalid("invalid storage intent"));
                    }
                } else {
                    uri(target)?;
                }
            },
            EventKind::Reviewed => {
                if !self.unresolved().any(|id| id == event.op) {
                    return Err(JournalError::Invalid(
                        "only unresolved operations can be reviewed",
                    ));
                }
            },
            EventKind::CopyBatch { .. } => {
                if self.states.contains_key(&event.op)
                    || self.events.iter().any(|e| e.op == event.op)
                {
                    return Err(JournalError::Invalid("copy batch outside its own operation"));
                }
            },
            kind => {
                if self.state(event.op) != Some(State::Pending) {
                    return Err(JournalError::Invalid("event outside pending operation"));
                }
                if self.pending_storage.contains(&event.op) {
                    let applied = self.last_steps.contains_key(&event.op);
                    match kind {
                        EventKind::StepDone {
                            observed: None,
                            step: 0,
                            created: None,
                            tmp: None,
                            unsafe_direct: false,
                        } if !applied => {},
                        EventKind::Commit { items: 1, bytes: 0, warnings: None } if applied => {},
                        EventKind::Abort { reason }
                            if !applied
                                && matches!(
                                    reason.as_str(),
                                    "storage.unconfirmed"
                                        | "storage.cancelled_unconfirmed"
                                        | "storage.timeout_unconfirmed"
                                ) => {},
                        _ => return Err(JournalError::Invalid("invalid storage transition")),
                    }
                }
                if let Some(expected) = self.pending_annotations.get(&event.op) {
                    let applied = self.last_steps.contains_key(&event.op);
                    match kind {
                        EventKind::StepDone {
                            observed: Some(id),
                            step: 0,
                            created: None,
                            tmp: None,
                            unsafe_direct: false,
                        } if !applied && id == expected => {},
                        EventKind::Commit { items: 1, bytes: 0, warnings: None } if applied => {},
                        EventKind::Abort { .. } if !applied => {},
                        _ => return Err(JournalError::Invalid("invalid annotation transition")),
                    }
                }
                if let EventKind::Commit { warnings: Some(warnings), .. } = kind {
                    let policy = self.events.iter().find_map(|previous| {
                        if previous.op == event.op {
                            if let EventKind::Begin { copy, directory_metadata, symlink, .. } =
                                &previous.kind
                            {
                                return Some(
                                    copy.is_some_and(|policy| {
                                        policy.allow_metadata_warnings && policy.preserve_xattrs
                                    }) || directory_metadata.as_ref().is_some_and(|policy| {
                                        policy.allow_metadata_warnings && policy.preserve_xattrs
                                    }) || symlink.as_ref().is_some_and(|policy| {
                                        policy.allow_metadata_warnings && policy.preserve_xattrs
                                    }),
                                );
                            }
                        }
                        None
                    });
                    if warnings.is_empty() || policy != Some(true) {
                        return Err(JournalError::Invalid(
                            "warnings require an explicit copy metadata-loss policy",
                        ));
                    }
                }
                if let EventKind::StepDone { step, created, tmp, .. } = kind {
                    if self.last_steps.get(&event.op).is_some_and(|previous| step <= previous) {
                        return Err(JournalError::Invalid("non-increasing step number"));
                    }
                    if let Some(created) = created {
                        uri(created)?;
                    }
                    if let Some(tmp) = tmp {
                        uri(tmp)?;
                    }
                }
            },
        }
        Ok(())
    }
    fn accept(&mut self, event: Event) {
        if let EventKind::Begin { kind: MutationKind::UserMetadata, observed: Some(id), .. } =
            &event.kind
        {
            self.pending_annotations.insert(event.op, *id);
        } else if matches!(&event.kind, EventKind::Begin { kind: MutationKind::Storage, .. }) {
            self.pending_storage.insert(event.op);
        } else if matches!(
            event.kind,
            EventKind::Reviewed | EventKind::Commit { .. } | EventKind::Abort { .. }
        ) {
            self.pending_annotations.remove(&event.op);
            self.pending_storage.remove(&event.op);
        }
        let state = match event.kind {
            EventKind::Begin { .. } | EventKind::BatchBegin { .. } => Some(State::Pending),
            EventKind::BatchRolledBack => Some(State::RolledBack),
            EventKind::BatchPlan { .. } | EventKind::BatchReady | EventKind::CopyBatch { .. } => {
                None
            },
            EventKind::Commit { .. } => Some(State::Committed),
            EventKind::Abort { .. } => Some(State::Aborted),
            EventKind::Reviewed => Some(State::Reviewed),
            EventKind::StepDone { step, .. } => {
                self.last_steps.insert(event.op, step);
                None
            },
        };
        if let Some(state) = state {
            self.states.insert(event.op, state);
        }
        self.events.push(event);
    }
}
fn check_named_file(file: &File, path: &Path) -> Result<(), JournalError> {
    let actual = file.metadata()?;
    let named = path.symlink_metadata()?;
    if actual.nlink() != 1
        || actual.dev() != named.dev()
        || actual.ino() != named.ino()
        || !named.is_file()
        || named.mode() & 0o077 != 0
    {
        return Err(JournalError::UnsafeFile);
    }
    Ok(())
}

pub(crate) fn history_cutoff() -> Result<String, JournalError> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_| JournalError::Clock)?;
    format_timestamp(now.saturating_sub(std::time::Duration::from_secs(30 * 86400)))
}
fn timestamp() -> Result<String, JournalError> {
    format_timestamp(SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_| JournalError::Clock)?)
}
fn format_timestamp(now: std::time::Duration) -> Result<String, JournalError> {
    let seconds = libc::time_t::try_from(now.as_secs()).map_err(|_| JournalError::Clock)?;
    let result =
        time::OffsetDateTime::from_unix_timestamp(seconds).map_err(|_| JournalError::Clock)?;
    let year = result.year();
    if !(1970..=9999).contains(&year) {
        return Err(JournalError::Clock);
    }
    Ok(format!(
        "{year:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        u8::from(result.month()),
        result.day(),
        result.hour(),
        result.minute(),
        result.second(),
        now.subsec_millis()
    ))
}
#[cfg(test)]
mod tests;
#[cfg(test)]
mod unsafe_direct_tests;
