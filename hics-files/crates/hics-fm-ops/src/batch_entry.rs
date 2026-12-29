//! Durable batch identities shared by the engine and journal.
use crate::ObjectIdentity;
use hics_fm_vfs::LocalIdentity;
use serde::{Deserialize, Serialize};

/// Durable identity including mount observation; not a filesystem capability.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct BatchIdentity {
    pub(crate) object: ObjectIdentity,
    mount_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) copy_undo: Option<Box<hics_fm_vfs::CopyUndoGuard>>,
}
/// Bounded durable plan row; names are evidence, never permission to delete.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PersistedEntry {
    /// Exact source URI.
    pub source: String,
    /// Exact target URI.
    pub target: String,
    /// Reserved staging URI.
    pub staging: String,
    /// Expected source object.
    pub identity: BatchIdentity,
    /// Expected source directory.
    pub parent: BatchIdentity,
    /// Only cross-directory moves carry this field. Legacy rows stay local to one parent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_parent: Option<Box<BatchIdentity>>,
}
impl From<LocalIdentity> for BatchIdentity {
    fn from(id: LocalIdentity) -> Self {
        Self { object: id.into(), mount_id: id.mount_id, copy_undo: None }
    }
}
impl BatchIdentity {
    pub(crate) fn local(&self) -> LocalIdentity {
        LocalIdentity {
            device_major: self.object.device_major,
            device_minor: self.object.device_minor,
            inode: self.object.inode,
            birth: self.object.birth,
            mount_id: self.mount_id,
        }
    }
}
