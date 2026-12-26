//! Journal intent for checked hard links, not a persisted filesystem capability.
use crate::ObjectIdentity;
use serde::{Deserialize, Serialize};
/// Explicit parent and durability preconditions for a regular-file hard link.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct HardlinkPolicy {
    /// Expected destination parent device/inode/birth observation.
    pub expected_parent: ObjectIdentity,
    /// Known session mount observation for the destination parent.
    pub expected_parent_mount: Option<u64>,
    /// Known session mount observation for the source inode (Begin.observed).
    pub expected_source_mount: Option<u64>,
    /// Inode and destination-parent fsync required; no implicit fallback.
    pub strict_durability: bool,
}

impl HardlinkPolicy {
    /// Capture the destination parent and require durable publication.
    pub fn strict(parent: hics_fm_vfs::LocalIdentity, source_mount: Option<u64>) -> Self {
        Self {
            expected_parent: parent.into(),
            expected_parent_mount: parent.mount_id,
            expected_source_mount: source_mount,
            strict_durability: true,
        }
    }
}
