//! Observations at publication, scoped to a single copy job.
use crate::{EntryKind, LocalIdentity, StatxLike, Timestamp};
use hics_fm_core::Uri;
use std::{collections::HashMap, sync::Mutex};

/// A directory changes as its children are removed. Only rmdir may remove it.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CopyUndoGuard {
    /// Destination directory verified by the publisher.
    pub parent: LocalIdentity,
    /// Size, mtime and ctime for a non-directory, absent only for directories.
    pub version: Option<(u64, Timestamp, Timestamp)>,
}

impl CopyUndoGuard {
    /// Missing version fields never authorize deleting a regular file.
    pub fn capture(parent: LocalIdentity, stat: &StatxLike) -> Option<Self> {
        let version = match stat.kind {
            EntryKind::Directory => None,
            EntryKind::File | EntryKind::Symlink => Some((stat.size?, stat.mtime?, stat.ctime?)),
            _ => return None,
        };
        Some(Self { parent, version })
    }

    /// Compare the leaf again after opening and immediately before unlink.
    pub fn matches(self, stat: &StatxLike) -> bool {
        Self::capture(self.parent, stat) == Some(self)
    }
}

/// Bounded by the maximum number of targets in a journal Undo group.
#[derive(Default, Debug)]
pub struct CopyPublications(Mutex<HashMap<Uri, (LocalIdentity, CopyUndoGuard)>>);

impl CopyPublications {
    /// Called only after verification of the created name.
    pub fn record(&self, target: &Uri, parent: LocalIdentity, stat: &StatxLike) {
        let Ok(mut rows) = self.0.lock() else { return };
        rows.remove(target);
        if rows.len() < 10_000 {
            if let Some(pair) = stat.local_identity.zip(CopyUndoGuard::capture(parent, stat)) {
                rows.insert(target.clone(), pair);
            }
        }
    }

    /// Never substitute the current filesystem state for a missing publication.
    pub fn guard(&self, target: &Uri, expected: LocalIdentity) -> Option<CopyUndoGuard> {
        let rows = self.0.lock().ok()?;
        let (actual, guard) = rows.get(target)?;
        expected.matches_observation(*actual).then_some(*guard)
    }
}

/// One unlink in a group of new names sharing an externally retained inode.
/// Only a post-unlink observation of the original pinned file may advance ctime.
#[derive(Debug)]
pub struct CopyUndoLink {
    /// Required link count before this unlink.
    pub before: u32,
    /// Filled by the local worker before releasing its descriptor.
    pub after: std::sync::OnceLock<Timestamp>,
}
