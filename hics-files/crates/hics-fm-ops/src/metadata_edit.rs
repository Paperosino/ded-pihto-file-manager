//! Admission for synchronous metadata workers. Never persist annotation contents.
use crate::{Event, EventKind, Journal, JournalError, Limits, MutationKind, ObjectIdentity, OpId};
use hics_fm_core::Uri;
use std::{
    fs::Metadata,
    os::unix::fs::{DirBuilderExt, MetadataExt},
    path::Path,
};

/// An observed in-place annotation edit. Dropping an unsettled intent leaves a
/// reviewable begin record. It never grants authority to delete or replay a file.
#[must_use]
pub struct MetadataEdit {
    journal: Journal,
    op: OpId,
    observed: ObjectIdentity,
}

impl MetadataEdit {
    /// Reserve the whole transaction before the worker touches an attribute.
    pub fn begin(path: &Path, uri: &Uri, meta: &Metadata) -> Result<Self, JournalError> {
        if !path.is_absolute() || !(meta.is_file() || meta.is_dir()) {
            return Err(JournalError::Invalid("invalid annotation request"));
        }
        let parent = path.parent().ok_or(JournalError::Invalid("missing journal parent"))?;
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(parent)?;
        let mut journal = Journal::open(path, Limits::default())?;
        if journal.tail_offset().is_some() || journal.unresolved().next().is_some() {
            return Err(JournalError::Invalid("operation history needs review"));
        }
        let observed = ObjectIdentity {
            device_major: libc::major(meta.dev()),
            device_minor: libc::minor(meta.dev()),
            inode: meta.ino(),
            birth: meta
                .created()
                .ok()
                .and_then(|b| b.duration_since(std::time::UNIX_EPOCH).ok())
                .and_then(|t| Some((t.as_secs().try_into().ok()?, t.subsec_nanos()))),
        };
        let op = OpId::new()?;
        let begin = Event::new(
            op,
            EventKind::Begin {
                kind: MutationKind::UserMetadata,
                observed: Some(observed),
                source: Some(uri.to_string()),
                target: uri.to_string(),
                copy: None,
                symlink: None,
                mkdir: None,
                hardlink: None,
                create_file: None,
                directory_metadata: None,
            },
        )?;
        // The fixed-size terminal records contain only IDs, timestamp and counters.
        let bytes = serde_json::to_vec(&begin)
            .map_err(|_| JournalError::Invalid("metadata intent encoding"))?
            .len();
        journal.reserve(op, 3, bytes + 4096)?;
        journal.append(begin)?;
        Ok(Self { journal, op, observed })
    }

    /// Stable identifier for completion or manual review.
    pub fn id(&self) -> OpId {
        self.op
    }

    /// The caller verified the pinned file and committed the local index.
    pub fn commit(mut self) -> Result<(), JournalError> {
        self.journal.append(Event::new(
            self.op,
            EventKind::StepDone {
                observed: Some(self.observed),
                step: 0,
                created: None,
                tmp: None,
                unsafe_direct: false,
            },
        )?)?;
        self.journal
            .append(Event::new(self.op, EventKind::Commit { items: 1, bytes: 0, warnings: None })?)
    }

    /// Only for a known refusal before publication. Unknown outcomes require review.
    pub fn refused(mut self) -> Result<(), JournalError> {
        self.journal.append(Event::new(
            self.op,
            EventKind::Abort { reason: "metadata edit refused".into() },
        )?)
    }
}
