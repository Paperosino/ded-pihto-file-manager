//! Literal symlink copy intent; no dereference/ownership capability.
use crate::ObjectIdentity;
use hics_fm_vfs::SymlinkCopyOptions;
use serde::{Deserialize, Serialize};
/// Recorded target parent and explicit link-inode metadata choices.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct SymlinkCopyPolicy {
    /// Expected destination parent inode/device/birth.
    pub expected_parent: ObjectIdentity,
    /// Known session mount for that parent.
    pub expected_parent_mount: Option<u64>,
    /// Known source-link mount.
    pub expected_source_mount: Option<u64>,
    /// Source ctime at request capture.
    pub source_ctime: Option<(i64, u32)>,
    /// Initial link atime to preserve, or leave unchanged.
    pub atime: Option<(i64, u32)>,
    /// Initial link mtime to preserve, or leave unchanged.
    pub mtime: Option<(i64, u32)>,
    /// Preserve visible link-inode attributes, not referent attributes.
    pub preserve_xattrs: bool,
    /// Explicit nonfatal metadata-loss policy.
    pub allow_metadata_warnings: bool,
    /// Fsync target parent after creation/metadata; no regular-file inode fsync claim.
    pub sync_parent: bool,
}
impl From<SymlinkCopyOptions> for SymlinkCopyPolicy {
    fn from(options: SymlinkCopyOptions) -> Self {
        Self {
            expected_parent: options.expected_parent.into(),
            expected_parent_mount: options.expected_parent.mount_id,
            expected_source_mount: options.expected_source.mount_id,
            source_ctime: options.source_ctime.map(|t| (t.sec, t.nsec)),
            atime: options.atime.map(|t| (t.sec, t.nsec)),
            mtime: options.mtime.map(|t| (t.sec, t.nsec)),
            preserve_xattrs: options.preserve_xattrs,
            allow_metadata_warnings: options.allow_metadata_warnings,
            sync_parent: options.sync_parent,
        }
    }
}
impl SymlinkCopyPolicy {
    pub(crate) fn valid(self) -> bool {
        [self.source_ctime, self.atime, self.mtime, self.expected_parent.birth]
            .into_iter()
            .flatten()
            .all(|(_, ns)| ns < 1_000_000_000)
    }
}
