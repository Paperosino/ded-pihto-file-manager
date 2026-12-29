//! Ephemeral preconditions for publishing a prepared local replacement.
use crate::{EntryKind, LocalIdentity, StatxLike, Timestamp};
use hics_fm_core::Uri;
use std::collections::BTreeMap;

/// Content and metadata observation, never an atomic compare-and-swap token.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Version {
    /// Identity of the object itself, without following a leaf link.
    pub identity: LocalIdentity,
    /// Entry type at capture.
    pub kind: EntryKind,
    /// Logical length.
    pub size: u64,
    /// Last data modification.
    pub modified: Timestamp,
    /// Last inode change, including metadata edits.
    pub changed: Timestamp,
}

impl Version {
    /// Partial observations cannot authorize publication.
    #[must_use]
    pub fn capture(info: &StatxLike) -> Option<Self> {
        Some(Self {
            identity: info.local_identity?,
            kind: info.kind,
            size: info.size?,
            modified: info.mtime?,
            changed: info.ctime?,
        })
    }
}

/// One completed entry, including the original regular file for byte verification.
#[derive(Debug)]
pub struct Prepared {
    /// The observed stage must also match its creation receipt.
    pub version: Version,
    /// Original regular file and its selected identity, absent for directories and links.
    pub source: Option<(Uri, LocalIdentity)>,
}

/// One replacement, propagated through child contexts only for the exchange.
#[derive(Debug)]
pub struct Guard {
    /// Original target as approved in the conflict dialog.
    pub original: Version,
    /// Exact stage membership keyed by raw relative paths. Empty denotes the root.
    pub staged: BTreeMap<Vec<u8>, Prepared>,
}
