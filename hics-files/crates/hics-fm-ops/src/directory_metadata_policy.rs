//! Recorded directory finalization intent; observations are not durable capabilities.
use crate::ObjectIdentity;
use hics_fm_vfs::DirectoryMetadataOptions;
use serde::{Deserialize, Serialize};
/// Explicit final mode/times/ACL policy for an existing directory.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct DirectoryMetadataPolicy {
    /// Expected target device/inode/birth.
    pub expected_target: ObjectIdentity,
    /// Known session mount for the target.
    pub expected_target_mount: Option<u64>,
    /// Known session mount for the source (Begin.observed).
    pub expected_source_mount: Option<u64>,
    /// Initial source ctime (seconds,nanoseconds).
    pub source_ctime: Option<(i64, u32)>,
    /// Final rwx/special bits, or leave unchanged.
    pub mode: Option<u32>,
    /// Initial source access time, or leave unchanged.
    pub atime: Option<(i64, u32)>,
    /// Initial source modification time, or leave unchanged.
    pub mtime: Option<(i64, u32)>,
    /// Preserve bounded visible non-ACL attributes.
    pub preserve_xattrs: bool,
    /// Preserve access and default ACL.
    pub preserve_acl: bool,
    /// Explicit allowed nonfatal xattr/security losses.
    pub allow_metadata_warnings: bool,
    /// Require directory fsync.
    pub strict_durability: bool,
}
impl From<DirectoryMetadataOptions> for DirectoryMetadataPolicy {
    fn from(value: DirectoryMetadataOptions) -> Self {
        Self {
            expected_target: value.expected_target.into(),
            expected_target_mount: value.expected_target.mount_id,
            expected_source_mount: value.expected_source.mount_id,
            source_ctime: value.source_ctime.map(|t| (t.sec, t.nsec)),
            mode: value.mode,
            atime: value.atime.map(|t| (t.sec, t.nsec)),
            mtime: value.mtime.map(|t| (t.sec, t.nsec)),
            preserve_xattrs: value.preserve_xattrs,
            preserve_acl: value.preserve_acl,
            allow_metadata_warnings: value.allow_metadata_warnings,
            strict_durability: value.strict_durability,
        }
    }
}
impl DirectoryMetadataPolicy {
    pub(crate) fn valid(self) -> bool {
        self.mode.is_none_or(|mode| mode & !0o7777 == 0)
            && (!self.preserve_acl || self.mode.is_some())
            && [self.source_ctime, self.atime, self.mtime, self.expected_target.birth]
                .into_iter()
                .flatten()
                .all(|(_, nsec)| nsec < 1_000_000_000)
    }
}
