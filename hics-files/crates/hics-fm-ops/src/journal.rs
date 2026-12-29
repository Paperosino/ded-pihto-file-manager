//! journal module for src.
use crate::journal_clock::format_timestamp;
use capacity::Reservation;
use hics_fm_core::Uri;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    ffi::CString,
    fs::File,
    io::{Read, Write},
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};
mod validation;
pub use crate::journal_copy_batch::CopyBatchEntry;
pub use limits::Limits;
const IMAGE_LIMIT: usize = 2 * 1024 * 1024;
/// Globally unique operation identity, using canonical ULID serialization.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct OpId(pub ulid::Ulid);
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
/// Currently supported mutation intents. More kinds require explicit recovery policy.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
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
    /// It is a separate kind rather than a flag on the copy above, because recovery has to
    /// treat it differently: an interruption may have left a truncated file under a name
    /// that looks complete, so it can never be assumed whole.
    #[serde(rename = "copy_unsafe")]
    CopyFileUnsafe,
}
/// Version-one journal event payload.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "k")]
#[non_exhaustive]
pub enum EventKind {
    /// Bounded group header. Individual plan records follow before Ready.
    #[serde(rename = "batch.begin")]
    BatchBegin {
        /// Exact number of ordered plan records required before Ready.
        count: u64,
        /// Original committed group for an inverse operation.
        undo_of: Option<OpId>,
        /// Checked creation immediately preceding a new-folder-with-selection group.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        folder_of: Option<OpId>,
    },
    /// One ordered pair, preserving raw URI bytes without oversized records.
    #[serde(rename = "batch.plan")]
    BatchPlan {
        /// Contiguous zero-based plan position.
        index: u64,
        /// Frozen pair and its namespace/identity preconditions.
        entry: crate::batch_entry::PersistedEntry,
    },
    /// All plan records are durable; mutations may start.
    #[serde(rename = "batch.ready")]
    BatchReady,
    /// Every original name/identity has been restored and verified.
    #[serde(rename = "batch.rolled_back")]
    BatchRolledBack,

    /// Consecutive bounded records. Only a complete sequence grants Undo.
    #[serde(rename = "copy.part")]
    CopyPart {
        /// Zero-based index in this operation.
        index: usize,
        /// Total number of parts, fixed before the first append.
        count: usize,
        /// Created targets for this part.
        entries: Vec<CopyBatchEntry>,
    },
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
#[non_exhaustive]
pub enum RetirementIntent {
    /// Source retirement requiring human review, regardless of its eventual outcome.
    RetainedSource,
    /// Explicit correlated no-clobber restoration, never a generic inverse rename.
    RestoreSource,
    /// Explicit terminal removal of an already-reviewed retained payload.
    PurgeSource,
}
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
    /// A selection member carries [root, previous member], with [op, op] for
    /// the first. Its checked RestoreTrash carries [root, restored member].
    /// Legacy independent removals never gain a link during replay.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trash_chain: Option<[OpId; 2]>,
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
/// Persisted operation status, reconstructed without touching user files.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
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
    /// The OS random source failed; the native cause is preserved.
    #[error("operation ID entropy: {0}")]
    Entropy(#[source] std::io::Error),
}
/// Exclusive bounded JSONL writer. Opening/replay never removes or alters user files.
/// A torn final line remains byte-for-byte intact. Append is blocked until a future
/// recovery/segment-rotation layer reconciles it. Drop releases the flock.
pub struct Journal {
    #[cfg(test)]
    pub(crate) paired_receipts: usize,
    owner_pid: u32,
    directory: File,
    name: CString,
    file: File,
    limits: Limits,
    bytes: usize,
    image: Option<Vec<u8>>,
    events: Vec<Event>,
    states: BTreeMap<OpId, State>,
    last_steps: BTreeMap<OpId, u64>,
    pending_annotations: BTreeMap<OpId, ObjectIdentity>,
    pending_storage: std::collections::BTreeSet<OpId>,
    tail_offset: Option<usize>,
    poisoned: bool,
    read_only: bool,
    reservations: BTreeMap<OpId, Reservation>,
}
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
mod limits;
impl OpId {
    /// # Errors: returns an error when the operation fails.
    /// Create an ID using UTC milliseconds and OS randomness. Not a monotonic clock.
    pub fn new() -> Result<Self, JournalError> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_| JournalError::Clock)?;
        let millis = u64::try_from(now.as_millis()).map_err(|_| JournalError::Clock)?;
        if millis >= (1_u64 << 48) {
            return Err(JournalError::Clock);
        }
        let mut random = [0; 16];
        getrandom::fill(&mut random).map_err(|error| {
            JournalError::Entropy(std::io::Error::from_raw_os_error(
                error.raw_os_error().unwrap_or(libc::EIO),
            ))
        })?;
        Ok(Self(ulid::Ulid::from_parts(millis, u128::from_be_bytes(random))))
    }
}
impl MutationKind {
    /// Whether a completed operation of this kind may be assumed whole (REQ-OPS-950).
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
mod retention;
impl Event {
    /// # Errors: returns an error when the operation fails.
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
            trash_chain: None,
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
impl Drop for Journal {
    fn drop(&mut self) {
        // Only the owner may unlock. A fork can retain a duplicate after close.
        if self.owner_pid == std::process::id() {
            if let Err(error) = rustix::fs::flock(&self.file, rustix::fs::FlockOperation::Unlock) {
                // Last-resort stderr diagnostic. Do not recurse if the sink is closed.
                writeln!(std::io::stderr().lock(), "journal unlock failed: {error}").ok();
            }
        }
    }
}
impl Journal {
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
    /// # Errors: returns an error when the operation fails.
    /// Append a checked event. Begin/commit/abort sync all prior writes before returning.
    /// StepDone and streamed BatchPlan writes are synced by the next boundary.
    /// BatchReady therefore flushes the whole checked plan before any mutation.
    pub fn append(&mut self, event: Event) -> Result<(), JournalError> {
        self.append_record(event, false)
    }
    /// # Errors: returns an error when the operation fails.
    /// The window owns this unpublished receipt until another durable Begin
    /// or an explicit final barrier. Ordinary append never defers a Commit.
    pub(crate) fn append_window_commit(&mut self, event: Event) -> Result<(), JournalError> {
        if !matches!(event.kind, EventKind::Commit { items: 1, .. })
            || (self.window_begin(event.op).is_none()
                && !self.events.iter().rev().any(|e| {
                    e.op == event.op
                        && matches!(e.kind, EventKind::Begin { kind: MutationKind::CopyFile, .. })
                }))
        {
            return Err(JournalError::Invalid("expected a file copy commit"));
        }
        self.append_record(event, true)
    }

    fn append_record(&mut self, event: Event, defer: bool) -> Result<(), JournalError> {
        self.writable()?;
        self.validate(&event)?;
        let mut bytes =
            serde_json::to_vec(&event).map_err(|_| JournalError::Invalid("serialization"))?;
        bytes.push(b'\n');
        self.write_checked(event, &bytes, defer)
    }

    // Only called with the exact encoding of a validated event, including LF.
    fn write_checked(
        &mut self,
        event: Event,
        bytes: &[u8],
        defer: bool,
    ) -> Result<(), JournalError> {
        if bytes.len() > self.limits.record_bytes {
            return Err(JournalError::Capacity);
        }
        // Reservation admission checked the entire segment, including other
        // writers' slots. Consuming our own bytes cannot increase that sum.
        if let Some(slot) = self.reservations.get(&event.op) {
            if slot.events == 0 || slot.bytes < bytes.len() {
                return Err(JournalError::Capacity);
            }
        } else {
            self.space(
                event.op,
                1,
                bytes.len(),
                matches!(event.kind, EventKind::Begin { .. } | EventKind::BatchBegin { .. }),
            )?;
        }
        let boundary =
            !matches!(event.kind, EventKind::StepDone { .. } | EventKind::BatchPlan { .. });
        let boundary = boundary
            && !matches!(event.kind, EventKind::CopyPart { index, count, .. } if index + 1 < count);
        self.write_records(bytes, boundary && !defer)?;
        if let Some(slot) = self.reservations.get_mut(&event.op) {
            slot.events -= 1;
            slot.bytes -= bytes.len();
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

    fn write_records(&mut self, bytes: &[u8], sync: bool) -> Result<(), JournalError> {
        if let Err(error) = self
            .file
            .write_all(bytes)
            .and_then(|()| if sync { self.file.sync_all() } else { Ok(()) })
        {
            self.poisoned = true;
            return Err(error.into());
        }
        self.bytes += bytes.len();
        if self.bytes > IMAGE_LIMIT {
            self.image = None;
        } else if let Some(image) = &mut self.image {
            image.extend_from_slice(bytes);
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
            EventKind::BatchPlan { .. }
            | EventKind::BatchReady
            | EventKind::CopyPart { .. }
            | EventKind::CopyBatch { .. } => None,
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
mod capacity;
mod copy_records;
mod event_validation;
mod history;
mod opening;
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
            | "portalTrash"
    )
}
/// # Errors: returns an error when the operation fails.
pub(crate) fn history_cutoff() -> Result<String, JournalError> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_| JournalError::Clock)?;
    format_timestamp(now.saturating_sub(std::time::Duration::from_secs(30 * 86400)))
}
fn timestamp() -> Result<String, JournalError> {
    format_timestamp(SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_| JournalError::Clock)?)
}

#[cfg(test)]
mod tests {
    //! Writer lifetime and journal failure injection.

    use super::*;
    #[test]
    fn inherited_descriptor_does_not_extend_journal_ownership()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("undo.jsonl");
        let writer = Journal::open(&path, Limits::default())?;
        let inherited = writer.file.try_clone()?;
        assert!(
            matches!(Journal::open_snapshot(&path,Limits::default()), Err(JournalError::Io(e)) if e.kind()==std::io::ErrorKind::WouldBlock),
            "live writer must exclude recovery reader for {path:?}"
        );
        drop(writer);
        let reader = Journal::open_snapshot(&path, Limits::default())?;
        let inherited_reader = reader.file.try_clone()?;
        drop(reader);
        let next = Journal::open_existing(&path, Limits::default())?;
        drop((inherited, inherited_reader));
        assert!(
            matches!(Journal::open_existing(&path,Limits::default()),Err(JournalError::Io(e)) if e.kind()==std::io::ErrorKind::WouldBlock),
            "closing stale descriptors must not release the next owner's lock for {path:?}"
        );
        drop(next);
        Ok(())
    }
    #[test]
    fn failed_write_poisoning_prevents_further_append() -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("undo.jsonl");
        let mut journal = Journal::open(&path, Limits::default())?;
        // Fault injection: replace only this private test writer with a read-only FD.
        journal.file = File::open(&path)?;
        let event = Event::new(
            OpId::new()?,
            EventKind::Begin {
                symlink: None,
                directory_metadata: None,
                hardlink: None,
                mkdir: None,
                create_file: None,
                copy: None,
                observed: None,
                kind: MutationKind::Mkdir,
                source: None,
                target: "file:///tmp/new".into(),
            },
        )?;
        assert!(
            matches!(journal.append(event.clone()), Err(JournalError::Io(_))),
            "read-only journal descriptor must fail the write"
        );
        assert!(
            matches!(journal.append(event), Err(JournalError::Poisoned)),
            "append after write failure must be poisoned"
        );
        assert!(journal.events().is_empty(), "failed write must not admit an in-memory event");
        assert_eq!(
            std::fs::metadata(path)?.len(),
            0,
            "failed write must leave the empty journal unchanged"
        );
        Ok(())
    }
    #[test]
    fn boundary_sync_failure_after_write_poisoning_is_not_reported_as_success()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("undo.jsonl");
        let mut journal = Journal::open(&path, Limits::default())?;
        use rustix::pipe::{PipeFlags, pipe_with};
        let (input, output) = pipe_with(PipeFlags::CLOEXEC | PipeFlags::NONBLOCK)?;
        let mut reader = File::from(input);
        journal.file = File::from(output);
        let event = Event::new(
            OpId::new()?,
            EventKind::Begin {
                symlink: None,
                directory_metadata: None,
                hardlink: None,
                mkdir: None,
                create_file: None,
                copy: None,
                observed: None,
                kind: MutationKind::Mkdir,
                source: None,
                target: "file:///tmp/new".into(),
            },
        )?;
        assert!(
            matches!(journal.append(event.clone()), Err(JournalError::Io(_))),
            "fsync on the test pipe must reject the boundary"
        );
        let mut bytes = [0; 4096];
        assert!(
            reader.read(&mut bytes)? > 0,
            "sync failure must occur after bytes reached the pipe"
        );
        assert!(
            matches!(journal.append(event), Err(JournalError::Poisoned)),
            "append after failed fsync must remain poisoned"
        );
        assert!(journal.events().is_empty(), "unsynced boundary must not be replayable in memory");
        Ok(())
    }
    #[test]
    fn snapshot_is_not_an_append_capability() -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("undo.jsonl");
        drop(Journal::open(&path, Limits::default())?);
        let mut snapshot = Journal::open_snapshot(&path, Limits::default())?;
        let event = Event::new(
            OpId::new()?,
            EventKind::Begin {
                symlink: None,
                directory_metadata: None,
                hardlink: None,
                mkdir: None,
                create_file: None,
                copy: None,
                observed: None,
                kind: MutationKind::Mkdir,
                source: None,
                target: "file:///tmp/never-touched".into(),
            },
        )?;
        assert!(
            matches!(snapshot.append(event), Err(JournalError::ReadOnly)),
            "read-only snapshot must reject append"
        );
        assert!(
            matches!(snapshot.sync_for_recovery(), Err(JournalError::ReadOnly)),
            "read-only snapshot must reject recovery sync"
        );
        assert_eq!(std::fs::metadata(path)?.len(), 0, "snapshot must not change file length");
        Ok(())
    }

    fn archive_decl(crc: Option<u32>) -> hics_fm_vfs::ArchiveSourceIdentity {
        hics_fm_vfs::ArchiveSourceIdentity {
            container_device_major: 8,
            container_device_minor: 1,
            container_inode: 42,
            container_size: 4096,
            container_mtime_sec: 10,
            container_mtime_nsec: 11,
            container_ctime_sec: 12,
            container_ctime_nsec: 13,
            member_uri: "archive:///hics-test/source.tar!/member.bin".into(),
            member_size: 512,
            member_crc32: crc,
        }
    }

    fn archive_evidence(
        declared: &hics_fm_vfs::ArchiveSourceIdentity,
    ) -> hics_fm_vfs::VerifiedSourceIdentity {
        let crc = declared.member_crc32;
        hics_fm_vfs::VerifiedSourceIdentity {
            member_uri: declared.member_uri.clone(),
            verified_size: declared.member_size,
            declared_crc32: crc,
            verified_crc32: crc,
            crc_policy: if crc.is_some() {
                hics_fm_vfs::StreamCrcPolicy::Declared
            } else {
                hics_fm_vfs::StreamCrcPolicy::NotDeclared
            },
            container_device_major: declared.container_device_major,
            container_device_minor: declared.container_device_minor,
            container_inode: declared.container_inode,
            container_size: declared.container_size,
            container_mtime_sec: declared.container_mtime_sec,
            container_mtime_nsec: declared.container_mtime_nsec,
            container_ctime_sec: declared.container_ctime_sec,
            container_ctime_nsec: declared.container_ctime_nsec,
            container_revalidated: true,
        }
    }

    fn copy_begin(op: OpId) -> Result<Event, JournalError> {
        Event::new(
            op,
            EventKind::Begin {
                symlink: None,
                directory_metadata: None,
                hardlink: None,
                mkdir: None,
                create_file: None,
                copy: Some(crate::CopyPolicy::from(hics_fm_vfs::CopyFileOptions::private_data())),
                observed: None,
                kind: MutationKind::CopyFile,
                source: Some("archive:///hics-test/source.tar!/member.bin".into()),
                target: "file:///hics-test/target.bin".into(),
            },
        )
    }

    fn copy_commit(
        op: OpId,
        verified: Option<hics_fm_vfs::VerifiedSourceIdentity>,
    ) -> Result<Event, JournalError> {
        let mut event = Event::new(op, EventKind::Commit { warnings: None, items: 1, bytes: 512 })?;
        event.copy_method = Some(hics_fm_vfs::CopyMethod::ArchiveStream);
        event.archive_verified = verified;
        Ok(event)
    }

    fn append_rejected_pair(
        label: &str,
        begin: Event,
        commit: Event,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("undo.jsonl");
        let mut journal = Journal::open(&path, Limits::default())?;
        journal.append(begin)?;
        let result = journal.append(commit);
        assert!(
            matches!(result, Err(JournalError::Invalid(_))),
            "{label}: commit must be rejected as Invalid, got {result:?}"
        );
        drop(journal);
        let reopened = Journal::open_existing(&path, Limits::default())?;
        assert!(
            reopened.events().iter().all(|event| !matches!(event.kind, EventKind::Commit { .. })),
            "{label}: rejected commit must not be persisted: {:?}",
            reopened.events()
        );
        Ok(())
    }

    fn append_rejected_after_legacy_begin(
        label: &str,
        begin: Event,
        commit: Event,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("undo.jsonl");
        drop(Journal::open(&path, Limits::default())?);
        let line = format!("{}\n", serde_json::to_string(&begin)?);
        let mut file = std::fs::OpenOptions::new().append(true).open(&path)?;
        std::io::Write::write_all(&mut file, line.as_bytes())?;
        drop(file);
        let mut journal = Journal::open_existing(&path, Limits::default())?;
        assert_eq!(journal.events().len(), 1, "{label}: legacy Begin must be readable");
        let result = journal.append(commit);
        assert!(
            matches!(result, Err(JournalError::Invalid(_))),
            "{label}: commit must be rejected as Invalid, got {result:?}"
        );
        drop(journal);
        let reopened = Journal::open_existing(&path, Limits::default())?;
        assert!(
            reopened.events().iter().all(|event| !matches!(event.kind, EventKind::Commit { .. })),
            "{label}: rejected commit must not be persisted: {:?}",
            reopened.events()
        );
        Ok(())
    }

    #[test]
    fn legacy_archive_stream_journal_without_verified_fields_still_opens()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("undo.jsonl");
        let op = OpId::new()?;
        let legacy = archive_decl(Some(0x1234_5678));
        let mut begin = copy_begin(op)?;
        begin.archive_source = Some(legacy.clone());
        let mut commit =
            Event::new(op, EventKind::Commit { warnings: None, items: 1, bytes: 512 })?;
        commit.copy_method = Some(hics_fm_vfs::CopyMethod::ArchiveStream);
        let text =
            format!("{}\n{}\n", serde_json::to_string(&begin)?, serde_json::to_string(&commit)?);
        assert!(
            !text.contains("archive_declared") && !text.contains("archive_verified"),
            "legacy fixture must omit the new archive fields: {text}"
        );
        assert!(
            text.contains("\"member_crc32\":305419896"),
            "legacy numeric member_crc32 must be present in the old archive_source: {text}"
        );
        drop(Journal::open(&path, Limits::default())?);
        let mut file = std::fs::OpenOptions::new().append(true).open(&path)?;
        std::io::Write::write_all(&mut file, text.as_bytes())?;
        let reopened = Journal::open_existing(&path, Limits::default())?;
        assert_eq!(reopened.state(op), Some(State::Committed), "legacy archive copy state");
        assert_eq!(reopened.events().len(), 2, "legacy archive copy event count");
        let stored_begin = &reopened.events()[0];
        assert_eq!(
            stored_begin.archive_source.as_ref(),
            Some(&legacy),
            "legacy Begin archive_source must survive replay"
        );
        assert!(
            stored_begin.archive_declared.is_none(),
            "legacy Begin must not acquire archive_declared on replay"
        );
        let stored_commit = &reopened.events()[1];
        assert_eq!(
            stored_commit.copy_method,
            Some(hics_fm_vfs::CopyMethod::ArchiveStream),
            "legacy Commit copy_method must be ArchiveStream"
        );
        assert!(
            stored_commit.archive_verified.is_none(),
            "legacy Commit must not acquire archive_verified on replay"
        );
        Ok(())
    }

    #[test]
    fn new_archive_declared_and_verified_records_roundtrip_for_zip_and_tar()
    -> Result<(), Box<dyn std::error::Error>> {
        for (label, crc) in [("ZIP", Some(0x89ab_cdef)), ("TAR", None)] {
            let root = tempfile::tempdir()?;
            let path = root.path().join("undo.jsonl");
            let op = OpId::new()?;
            let declared = archive_decl(crc);
            let verified = archive_evidence(&declared);
            let mut begin = copy_begin(op)?;
            begin.archive_declared = Some(declared.clone());
            let commit = copy_commit(op, Some(verified.clone()))?;
            assert!(
                begin.archive_source.is_none() && commit.archive_source.is_none(),
                "{label}: new archive records must leave archive_source empty"
            );
            let mut journal = Journal::open(&path, Limits::default())?;
            journal.append(begin.clone())?;
            journal.append(commit.clone())?;
            assert_eq!(journal.state(op), Some(State::Committed), "{label}: append state");
            drop(journal);
            let reopened = Journal::open_existing(&path, Limits::default())?;
            assert_eq!(
                reopened.events().to_vec(),
                vec![begin, commit],
                "{label}: reopened new archive records must roundtrip"
            );
            let text = std::fs::read_to_string(&path)?;
            assert!(
                !text.contains("\"archive_source\""),
                "{label}: new records must not write legacy archive_source: {text}"
            );
            assert!(
                text.contains("\"archive_declared\"") && text.contains("\"archive_verified\""),
                "{label}: new records must persist archive_declared and archive_verified: {text}"
            );
        }
        Ok(())
    }

    #[test]
    fn archive_declaration_is_only_valid_on_file_copy_begin()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("undo.jsonl");
        let mut journal = Journal::open(&path, Limits::default())?;
        let op = OpId::new()?;
        let mut mkdir = Event::new(
            op,
            EventKind::Begin {
                symlink: None,
                directory_metadata: None,
                hardlink: None,
                mkdir: None,
                create_file: None,
                copy: None,
                observed: None,
                kind: MutationKind::Mkdir,
                source: None,
                target: "file:///hics-test/dir".into(),
            },
        )?;
        mkdir.archive_declared = Some(archive_decl(None));
        let result = journal.append(mkdir);
        assert!(
            matches!(result, Err(JournalError::Invalid(_))),
            "archive_declared on a mkdir Begin must be Invalid, got {result:?}"
        );
        let op2 = OpId::new()?;
        let begin = copy_begin(op2)?;
        journal.append(begin)?;
        let mut step = Event::new(
            op2,
            EventKind::StepDone {
                observed: None,
                step: 0,
                created: Some("file:///hics-test/target.bin".into()),
                tmp: None,
                unsafe_direct: false,
            },
        )?;
        step.archive_declared = Some(archive_decl(None));
        let result = journal.append(step);
        assert!(
            matches!(result, Err(JournalError::Invalid(_))),
            "archive_declared on StepDone must be Invalid, got {result:?}"
        );
        Ok(())
    }

    #[test]
    fn archive_commit_requires_matching_verified_evidence() -> Result<(), Box<dyn std::error::Error>>
    {
        let zip_declared = archive_decl(Some(0x1234_5678));
        let tar_declared = archive_decl(None);

        let op = OpId::new()?;
        let mut begin = copy_begin(op)?;
        begin.archive_declared = Some(zip_declared.clone());
        append_rejected_pair(
            "declared Begin without archive_verified Commit",
            begin,
            copy_commit(op, None)?,
        )?;

        let op = OpId::new()?;
        let mut begin = copy_begin(op)?;
        begin.archive_declared = Some(zip_declared.clone());
        let mut wrong = archive_evidence(&zip_declared);
        wrong.container_inode += 1;
        append_rejected_pair(
            "verified evidence with a different container inode",
            begin,
            copy_commit(op, Some(wrong))?,
        )?;

        let op = OpId::new()?;
        let begin = copy_begin(op)?;
        append_rejected_pair(
            "archive_verified Commit without archive_declared Begin",
            begin,
            copy_commit(op, Some(archive_evidence(&tar_declared)))?,
        )?;

        let op = OpId::new()?;
        let mut begin = copy_begin(op)?;
        begin.archive_source = Some(zip_declared.clone());
        append_rejected_after_legacy_begin(
            "archive_verified Commit matching only a legacy archive_source Begin",
            begin,
            copy_commit(op, Some(archive_evidence(&zip_declared)))?,
        )?;

        let op = OpId::new()?;
        let mut begin = copy_begin(op)?;
        begin.archive_declared = Some(zip_declared.clone());
        let mut policy_mismatch = archive_evidence(&zip_declared);
        policy_mismatch.crc_policy = hics_fm_vfs::StreamCrcPolicy::NotDeclared;
        policy_mismatch.verified_crc32 = None;
        append_rejected_pair(
            "ZIP declaration with NotDeclared verified CRC policy",
            begin,
            copy_commit(op, Some(policy_mismatch))?,
        )?;

        let op = OpId::new()?;
        let mut begin = copy_begin(op)?;
        begin.archive_declared = Some(tar_declared.clone());
        let mut tar_crc_claim = archive_evidence(&tar_declared);
        tar_crc_claim.declared_crc32 = Some(0);
        tar_crc_claim.verified_crc32 = Some(0);
        tar_crc_claim.crc_policy = hics_fm_vfs::StreamCrcPolicy::Declared;
        append_rejected_pair(
            "TAR declaration with a claimed content CRC",
            begin,
            copy_commit(op, Some(tar_crc_claim))?,
        )?;
        Ok(())
    }

    #[test]
    fn archive_verified_is_only_valid_on_a_matching_commit()
    -> Result<(), Box<dyn std::error::Error>> {
        let declared = archive_decl(Some(0x0bad_f00d));
        let verified = archive_evidence(&declared);

        let root = tempfile::tempdir()?;
        let path = root.path().join("undo.jsonl");
        let mut journal = Journal::open(&path, Limits::default())?;
        let op = OpId::new()?;
        let mut begin = copy_begin(op)?;
        begin.archive_verified = Some(verified.clone());
        let result = journal.append(begin);
        assert!(
            matches!(result, Err(JournalError::Invalid(_))),
            "archive_verified on Begin must be Invalid, got {result:?}"
        );

        let op = OpId::new()?;
        let mut begin = copy_begin(op)?;
        begin.archive_declared = Some(declared.clone());
        journal.append(begin)?;
        let mut step = Event::new(
            op,
            EventKind::StepDone {
                observed: None,
                step: 0,
                created: Some("file:///hics-test/target.bin".into()),
                tmp: None,
                unsafe_direct: false,
            },
        )?;
        step.archive_verified = Some(verified.clone());
        let result = journal.append(step);
        assert!(
            matches!(result, Err(JournalError::Invalid(_))),
            "archive_verified on StepDone must be Invalid, got {result:?}"
        );

        let mut commit = copy_commit(op, Some(verified))?;
        commit.archive_declared = Some(declared);
        let result = journal.append(commit);
        assert!(
            matches!(result, Err(JournalError::Invalid(_))),
            "archive_declared on Commit must be Invalid, got {result:?}"
        );
        Ok(())
    }

    #[test]
    fn copy_history_rotation_preserves_exact_suffix_and_refuses_external_edits()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("undo.jsonl");
        let limits = Limits { operations: 2, ..Limits::default() };
        let mut journal = Journal::open(&path, limits)?;
        for _ in 0..2 {
            let op = OpId::new()?;
            journal.append(copy_begin(op)?)?;
            journal.append(Event::new(
                op,
                EventKind::StepDone {
                    observed: None,
                    step: 0,
                    created: Some("file:///hics-test/target.bin".into()),
                    tmp: None,
                    unsafe_direct: false,
                },
            )?)?;
            journal.append(Event::new(
                op,
                EventKind::Commit { warnings: None, items: 1, bytes: 512 },
            )?)?;
        }
        let raw = std::fs::read(&path)?;
        let mut edited = raw.clone();
        edited[0] = b'!';
        std::fs::write(&path, edited.clone())?;
        assert!(
            matches!(journal.reserve(OpId::new()?, 3, 4096), Err(JournalError::UnsafeFile)),
            "rotation must not overwrite an external same-size edit"
        );
        assert_eq!(std::fs::read(&path)?, edited, "external bytes must survive refusal");
        std::fs::write(&path, &raw)?;
        journal.reserve(OpId::new()?, 3, 4096)?;
        let suffix =
            raw.split_inclusive(|b| *b == b'\n').skip(3).flatten().copied().collect::<Vec<_>>();
        assert_eq!(std::fs::read(&path)?, suffix, "rotation must remove exactly the oldest copy");
        drop(journal);
        let reopened = Journal::open_existing(&path, limits)?;
        assert_eq!(reopened.events().len(), 3, "the other copy must replay completely");
        Ok(())
    }

    #[test]
    fn copy_slot_reclamation_requires_exact_ordered_job_history()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("undo.jsonl");
        let limits = Limits { operations: 4, ..Limits::default() };
        let mut journal = Journal::open(&path, limits)?;
        let mut ids = Vec::new();
        for _ in 0..4 {
            let op = OpId::new()?;
            ids.push(op);
            journal.append(copy_begin(op)?)?;
            journal.append(Event::new(
                op,
                EventKind::StepDone {
                    observed: None,
                    step: 0,
                    created: Some("file:///hics-test/target.bin".into()),
                    tmp: None,
                    unsafe_direct: false,
                },
            )?)?;
            journal.append(Event::new(
                op,
                EventKind::Commit { warnings: None, items: 1, bytes: 512 },
            )?)?;
        }
        let raw = std::fs::read(&path)?;
        ids.swap(0, 1);
        journal.prepare_copy_slots(&ids, 2)?;
        assert_eq!(std::fs::read(&path)?, raw, "different history must not be rotated early");
        ids.swap(0, 1);
        journal.prepare_copy_slots(&ids, 2)?;
        let suffix =
            raw.split_inclusive(|b| *b == b'\n').skip(6).flatten().copied().collect::<Vec<_>>();
        assert_eq!(std::fs::read(&path)?, suffix, "a single rotation must retain the exact suffix");
        drop(journal);
        let reopened = Journal::open_existing(&path, limits)?;
        assert_eq!(reopened.events().len(), 6, "two complete triplets must survive");
        Ok(())
    }

    #[test]
    fn copy_validation_keeps_interleaved_evidence_and_bounds_adjacent_reads()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("undo.jsonl");
        let mut journal = Journal::open(&path, Limits::default())?;
        let step = |op| {
            Event::new(
                op,
                EventKind::StepDone {
                    observed: None,
                    step: 0,
                    created: Some("file:///hics-test/target.bin".into()),
                    tmp: None,
                    unsafe_direct: false,
                },
            )
        };
        let first = OpId::new()?;
        journal.append(copy_begin(first)?)?;
        for _ in 0..32 {
            let op = OpId::new()?;
            let begin = copy_begin(op)?;
            assert!(journal.validation_history(&begin).is_empty(), "fresh id has no prior events");
            journal.append(begin)?;
            assert!(journal.append(copy_begin(op)?).is_err(), "reused id cannot bypass validation");
            let applied = step(op)?;
            assert_eq!(journal.validation_history(&applied).len(), 1, "adjacent step needs Begin");
            journal.append(applied)?;
            let commit = copy_commit(op, None)?;
            assert_eq!(
                journal.validation_history(&commit).len(),
                2,
                "adjacent commit needs both events"
            );
            journal.append(commit)?;
        }
        let late = step(first)?;
        assert_eq!(
            journal.validation_history(&late).len(),
            97,
            "interleaving must keep full history"
        );
        journal.append(late)?;
        journal.append(copy_commit(first, None)?)?;
        drop(journal);
        let reopened = Journal::open_existing(&path, Limits::default())?;
        assert_eq!(reopened.events().len(), 99, "all operations replay after interleaving");
        Ok(())
    }

    #[test]
    fn window_barrier_failure_poisoning_blocks_further_copies()
    -> Result<(), Box<dyn std::error::Error>> {
        use rustix::pipe::{PipeFlags, pipe_with};
        let root = tempfile::tempdir()?;
        let path = root.path().join("undo.jsonl");
        let mut journal = Journal::open(&path, Limits::default())?;
        let op = OpId::new()?;
        let begin = copy_begin(op)?;
        assert!(
            matches!(journal.append_window_commit(begin.clone()), Err(JournalError::Invalid(_))),
            "Begin cannot be deferred"
        );
        journal.append(begin)?;
        // A pipe accepts writes but cannot sync. Discard its unflushed suffix to
        // model loss of all journal data since the last durable boundary.
        let (_reader, writer) = pipe_with(PipeFlags::CLOEXEC | PipeFlags::NONBLOCK)?;
        journal.file = File::from(writer);
        journal.append(Event::new(
            op,
            EventKind::StepDone {
                observed: None,
                step: 0,
                created: Some("file:///hics-test/target.bin".into()),
                tmp: None,
                unsafe_direct: false,
            },
        )?)?;
        journal.append_window_commit(copy_commit(op, None)?)?;
        assert!(
            matches!(journal.sync_for_recovery(), Err(JournalError::Io(_))),
            "failed fence cannot report success"
        );
        assert!(
            matches!(journal.append(copy_begin(OpId::new()?)?), Err(JournalError::Poisoned)),
            "poisoned writer cannot admit another mutation"
        );
        drop(journal);
        let reopened = Journal::open_existing(&path, Limits::default())?;
        assert_eq!(
            reopened.state(op),
            Some(State::Pending),
            "durable intent must remain reviewable"
        );
        Ok(())
    }

    #[test]
    fn interleaved_copy_validation_keeps_its_begin_without_rescanning_older_jobs()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("undo.jsonl");
        let mut log = Journal::open(&path, Limits::default())?;
        let prior = OpId::new()?;
        log.append(copy_begin(prior)?)?;
        log.append(copy_commit(prior, None)?)?;
        let op = OpId::new()?;
        let declared = archive_decl(Some(21));
        let mut begin = copy_begin(op)?;
        begin.archive_declared = Some(declared.clone());
        log.append(begin)?;
        let other = OpId::new()?;
        log.append(copy_begin(other)?)?;
        let applied = step(op, false)?;
        assert_eq!(log.validation_history(&applied).len(), 2, "step scanned the prior job");
        log.append(applied)?;
        drop(log);
        let mut log = Journal::open_existing(&path, Limits::default())?;
        let missing = copy_commit(op, None)?;
        assert_eq!(log.validation_history(&missing).len(), 3, "commit lost the suffix");
        assert!(log.append(missing).is_err(), "accepted unverified archive after replay");
        log.append(copy_commit(op, Some(archive_evidence(&declared)))?)?;
        assert_eq!(log.state(other), Some(State::Pending), "unrelated operation changed");
        Ok(())
    }

    #[test]
    fn interleaved_rotation_keeps_every_record_of_surviving_copies()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("undo.jsonl");
        let limits = Limits { operations: 5, ..Limits::default() };
        let mut journal = Journal::open(&path, limits)?;
        let ids = [OpId::new()?, OpId::new()?, OpId::new()?, OpId::new()?];
        for op in ids {
            journal.append(copy_begin(op)?)?;
        }
        for op in ids {
            journal.append(Event::new(
                op,
                EventKind::StepDone {
                    observed: None,
                    step: 0,
                    created: Some("file:///hics-test/target.bin".into()),
                    tmp: None,
                    unsafe_direct: false,
                },
            )?)?;
            journal.append(copy_commit(op, None)?)?;
        }
        let raw = std::fs::read(&path)?;
        let mut foreign = ids;
        foreign[1] = OpId::new()?;
        journal.prepare_copy_slots(&foreign, 3)?;
        assert_eq!(std::fs::read(&path)?, raw, "must not evict records of an unrelated job");
        let expected = journal
            .events()
            .iter()
            .filter(|e| ids[2..].contains(&e.op))
            .cloned()
            .collect::<Vec<_>>();
        journal.prepare_copy_slots(&ids, 3)?;
        drop(journal);
        let reopened = Journal::open_existing(&path, limits)?;
        assert_eq!(reopened.events(), expected, "cross-window compaction mixed up terminal events");
        for id in &ids[2..] {
            assert_eq!(reopened.state(*id), Some(State::Committed), "lost a surviving commit");
        }
        Ok(())
    }

    fn step(op: OpId, unsafe_direct: bool) -> Result<Event, JournalError> {
        Event::new(
            op,
            EventKind::StepDone {
                observed: None,
                step: 0,
                created: Some("file:///tmp/target".into()),
                tmp: None,
                unsafe_direct,
            },
        )
    }

    /// REQ-OPS-950: a step that skipped staging carries the marker, and a staged step does
    /// not. The marker has to survive serialisation, because that is the only form recovery
    /// ever reads.
    #[test]
    fn the_unsafe_flag_survives_serialisation() -> Result<(), Box<dyn std::error::Error>> {
        let op = OpId::new()?;
        let safe = serde_json::to_string(&step(op, false)?)?;
        let unsafe_line = serde_json::to_string(&step(op, true)?)?;
        assert!(
            !safe.contains("unsafe_direct"),
            "a staged step must not claim the unsafe marker: {safe}"
        );
        assert!(
            unsafe_line.contains("unsafe_direct"),
            "a direct step must carry the marker: {unsafe_line}"
        );
        let back: Event = serde_json::from_str(&unsafe_line)?;
        match back.kind {
            EventKind::StepDone { unsafe_direct, .. } => {
                assert!(unsafe_direct, "the marker must survive the round trip");
            },
            other => return Err(format!("wrong kind: {other:?}").into()),
        }
        // A record written before this field existed must still decode, and must read as
        // staged: that is what it was. Removing the field from a real encoded line is the
        // honest way to build that record.
        let legacy_line = unsafe_line.replace(",\"unsafe_direct\":true", "");
        assert!(legacy_line.contains("tmp"), "the line still carries the other fields");
        let legacy: Event = serde_json::from_str(&legacy_line)?;
        match legacy.kind {
            EventKind::StepDone { unsafe_direct, .. } => {
                assert!(!unsafe_direct, "an older record reads as staged");
            },
            other => return Err(format!("wrong kind: {other:?}").into()),
        }
        Ok(())
    }

    /// The kind itself tells recovery whether a completed copy may be assumed whole.
    #[test]
    fn the_unsafe_kind_is_marked_unsafe() {
        assert!(
            MutationKind::CopyFileUnsafe.is_unsafe(),
            "CopyFileUnsafe lost its unsafe classification"
        );
        assert!(
            !MutationKind::CopyFile.is_unsafe(),
            "staged CopyFile unexpectedly classified as unsafe"
        );
        assert_eq!(MutationKind::CopyFileUnsafe.report_name(), "copy-unsafe");
        assert_eq!(MutationKind::CopyFile.report_name(), "copy");
    }
}
