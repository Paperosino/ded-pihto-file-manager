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
    /// Both names were created by this job in a checked one-to-two link transition.
    #[serde(default, skip_serializing_if = "unpaired")]
    pub paired: bool,
}

fn unpaired(value: &bool) -> bool {
    !*value
}

impl CopyUndoGuard {
    /// Missing version fields never authorize deleting a regular file.
    pub fn capture(parent: LocalIdentity, stat: &StatxLike) -> Option<Self> {
        let version = match stat.kind {
            EntryKind::Directory => None,
            EntryKind::File | EntryKind::Symlink => Some((stat.size?, stat.mtime?, stat.ctime?)),
            _ => return None,
        };
        Some(Self { parent, version, paired: false })
    }

    /// Compare the leaf again after opening and immediately before unlink.
    pub fn matches(self, stat: &StatxLike) -> bool {
        Self::capture(self.parent, stat).is_some_and(|guard| guard.version == self.version)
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

    /// Advance only ctime on the original verified inode. The first parent
    /// stays unchanged even when the new name is in a different directory.
    pub fn record_link(
        &self,
        from: &Uri,
        to: &Uri,
        parent: LocalIdentity,
        before: &StatxLike,
        after: &StatxLike,
    ) {
        let Ok(mut rows) = self.0.lock() else { return };
        if rows.len() >= 10_000 || rows.contains_key(to) {
            return;
        }
        let Some((id, original)) = rows.get_mut(from) else { return };
        let Some(mut next) = CopyUndoGuard::capture(parent, after) else { return };
        if original.paired
            || before.kind != EntryKind::File
            || after.kind != EntryKind::File
            || before.local_identity != Some(*id)
            || after.local_identity != Some(*id)
            || !original.matches(before)
            || before.nlink != Some(1)
            || after.nlink != Some(2)
            || before.size != after.size
            || before.mtime != after.mtime
        {
            return;
        }
        let identity = *id;
        next.paired = true;
        original.version = next.version;
        original.paired = true;
        rows.insert(to.clone(), (identity, next));
    }

    /// Never substitute the current filesystem state for a missing publication.
    pub fn guard(&self, target: &Uri, expected: LocalIdentity) -> Option<CopyUndoGuard> {
        let rows = self.0.lock().ok()?;
        let (actual, guard) = rows.get(target)?;
        expected.matches_observation(*actual).then_some(*guard)
    }
}

/// One unlink in a group of new names sharing a checked inode.
/// Only a post-unlink observation of the original pinned file may advance ctime.
#[derive(Debug)]
pub struct CopyUndoLink {
    /// Required link count before this unlink.
    pub before: u32,
    /// Filled by the local worker before releasing its descriptor.
    pub after: std::sync::OnceLock<Timestamp>,
}
