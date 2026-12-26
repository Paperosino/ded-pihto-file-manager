//! Journal intent for checked directory creation; not a durable filesystem capability.
use crate::ObjectIdentity;
use serde::{Deserialize, Serialize};
/// Captured parent and creation policy, separate from legacy unchecked mkdir records.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct MkdirPolicy {
    /// Requested rwx mode, subject to process umask.
    pub mode: u32,
    /// Parent inode/device/birth observation; must be revalidated on an opened directory.
    pub expected_parent: ObjectIdentity,
    /// Optional session mount identity; not a stable identity across reboot.
    pub expected_mount: Option<u64>,
    /// Checked mkdir currently requires child and parent fsync, without implicit fallback.
    pub strict_durability: bool,
}

impl MkdirPolicy {
    /// Capture the destination parent and require durable publication.
    pub fn strict(parent: hics_fm_vfs::LocalIdentity, mode: u32) -> Self {
        Self {
            expected_parent: parent.into(),
            mode,
            expected_mount: parent.mount_id,
            strict_durability: true,
        }
    }
}
