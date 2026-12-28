//! Admission for synchronous metadata workers. Never persist annotation contents.
use crate::{Event, EventKind, Journal, JournalError, Limits, MutationKind, ObjectIdentity, OpId};
use hics_fm_core::Uri;
use std::{
    fs::Metadata,
    os::unix::fs::{DirBuilderExt, MetadataExt},
    path::Path,
};

/// Closed set of pre-publication failures. Free-form errors may contain private values.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub enum MetadataRefusal {
    /// Concurrent change to the object or attribute.
    Conflict,
    /// Invalid input or unstable object.
    Invalid,
    /// Server refused a metadata write on an NFS descriptor.
    NfsMetadataDenied,
    /// System error classified without retaining its message.
    Io(std::io::ErrorKind),
}

/// An observed in-place annotation edit. Dropping an unsettled intent leaves a
/// reviewable begin record. It never grants authority to delete or replay a file.
#[must_use]
pub struct MetadataEdit {
    journal: Journal,
    intent: Intent,
}

pub(crate) struct Intent {
    pub(crate) op: OpId,
    observed: ObjectIdentity,
}

/// Exclusive clean journal retained between verified metadata changes.
pub struct MetadataBatch(Journal);

impl From<&std::io::Error> for MetadataRefusal {
    fn from(error: &std::io::Error) -> Self {
        use std::io::ErrorKind;
        Self::Io(match error.raw_os_error() {
            Some(libc::EOPNOTSUPP) => ErrorKind::Unsupported,
            Some(libc::ENOSPC) => ErrorKind::StorageFull,
            Some(libc::EROFS) => ErrorKind::ReadOnlyFilesystem,
            _ => error.kind(),
        })
    }
}

impl MetadataRefusal {
    fn code(self) -> &'static str {
        use std::io::ErrorKind;
        match self {
            Self::Conflict => "metadata.conflict",
            Self::Invalid => "metadata.invalid",
            Self::NfsMetadataDenied => "metadata.nfs_server_denied",
            Self::Io(ErrorKind::PermissionDenied) => "metadata.permission_denied",
            Self::Io(ErrorKind::Unsupported) => "metadata.unsupported",
            Self::Io(ErrorKind::StorageFull) => "metadata.no_space",
            Self::Io(ErrorKind::ReadOnlyFilesystem) => "metadata.read_only",
            Self::Io(ErrorKind::NotFound) => "metadata.missing",
            Self::Io(_) => "metadata.io",
        }
    }
}

impl MetadataEdit {
    /// # Errors: returns an error when the operation fails.
    /// Reserve the whole transaction before the worker touches an attribute.
    pub fn begin(path: &Path, uri: &Uri, meta: &Metadata) -> Result<Self, JournalError> {
        if !path.is_absolute() || !(meta.is_file() || meta.is_dir()) {
            return Err(JournalError::Invalid("invalid annotation request"));
        }
        let parent = path.parent().ok_or(JournalError::Invalid("missing journal parent"))?;
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(parent)?;
        let journal = Journal::open(path, Limits::default())?;
        if journal.tail_offset().is_some() || journal.unresolved().next().is_some() {
            return Err(JournalError::Invalid("operation history needs review"));
        }
        Self::resume(MetadataBatch(journal), uri, meta)
    }

    /// # Errors: returns an error when the operation fails.
    /// Take ownership of the clean writer, avoiding a full replay per inode.
    pub fn resume(batch: MetadataBatch, uri: &Uri, meta: &Metadata) -> Result<Self, JournalError> {
        let mut journal = batch.0;
        let intent = Intent::begin(&mut journal, uri, meta)?;
        Ok(Self { journal, intent })
    }

    /// Stable identifier for completion or manual review.
    pub fn id(&self) -> OpId {
        self.intent.op
    }

    /// # Errors: returns an error when the operation fails.
    /// The caller verified the pinned file and committed the local index.
    pub fn commit(self) -> Result<(), JournalError> {
        self.commit_next().map(drop)
    }

    /// # Errors: returns an error when the operation fails.
    /// Only a durable commit may hand the writer to the next step.
    pub fn commit_next(mut self) -> Result<MetadataBatch, JournalError> {
        self.intent.commit(&mut self.journal)?;
        Ok(MetadataBatch(self.journal))
    }

    /// # Errors: returns an error when the operation fails.
    /// Only for a known refusal before publication. Unknown outcomes require review.
    pub fn refused(mut self, cause: MetadataRefusal) -> Result<(), JournalError> {
        self.intent.refuse(&mut self.journal, cause)
    }
}

impl Intent {
    /// # Errors: returns an error when the operation fails.
    pub(crate) fn begin(
        journal: &mut Journal,
        uri: &Uri,
        meta: &Metadata,
    ) -> Result<Self, JournalError> {
        Self::begin_observed(journal, uri, Self::observe(meta)?)
    }

    pub(crate) fn observe(meta: &Metadata) -> Result<ObjectIdentity, JournalError> {
        if !(meta.is_file() || meta.is_dir()) {
            return Err(JournalError::Invalid("invalid annotation request"));
        }
        Ok(ObjectIdentity {
            device_major: libc::major(meta.dev()),
            device_minor: libc::minor(meta.dev()),
            inode: meta.ino(),
            birth: meta
                .created()
                .ok()
                .and_then(|b| b.duration_since(std::time::UNIX_EPOCH).ok())
                .and_then(|t| Some((t.as_secs().try_into().ok()?, t.subsec_nanos()))),
        })
    }

    pub(crate) fn begin_observed(
        journal: &mut Journal,
        uri: &Uri,
        observed: ObjectIdentity,
    ) -> Result<Self, JournalError> {
        if !uri.is_local() {
            return Err(JournalError::Invalid("invalid annotation request"));
        }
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
        Ok(Self { op, observed })
    }

    /// # Errors: returns an error when the operation fails.
    pub(crate) fn commit(self, journal: &mut Journal) -> Result<(), JournalError> {
        journal.append(Event::new(
            self.op,
            EventKind::StepDone {
                observed: Some(self.observed),
                step: 0,
                created: None,
                tmp: None,
                unsafe_direct: false,
            },
        )?)?;
        journal.append(Event::new(
            self.op,
            EventKind::Commit { items: 1, bytes: 0, warnings: None },
        )?)?;
        Ok(())
    }

    /// # Errors: returns an error when the operation fails.
    pub(crate) fn refuse(
        self,
        journal: &mut Journal,
        cause: MetadataRefusal,
    ) -> Result<(), JournalError> {
        journal.append(Event::new(self.op, EventKind::Abort { reason: cause.code().into() })?)
    }
}
