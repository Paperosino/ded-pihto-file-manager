//! Journal representation of the exact requested copy policy.
use hics_fm_vfs::CopyFileOptions;
use serde::{Deserialize, Serialize};
/// Serializable intent, not a claim that a backend honored the requested capabilities.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CopyPolicy {
    /// Permit whole-file reflink.
    pub reflink: bool,
    /// Require sparse extent preservation.
    pub preserve_sparse: bool,
    /// Preserve rwx permissions.
    pub preserve_mode: bool,
    /// Preserve atime/mtime.
    pub preserve_times: bool,
    /// Require visible non-ACL extended attributes.
    pub preserve_xattrs: bool,
    /// Preserve POSIX access ACL. Older records did not have this capability.
    #[serde(default)]
    pub preserve_acl: bool,
    /// Permit only documented nonfatal metadata losses, never data/ACL errors.
    #[serde(default)]
    pub allow_metadata_warnings: bool,
    /// Sync completed inode and published directory.
    pub strict_durability: bool,
}
impl From<CopyFileOptions> for CopyPolicy {
    fn from(value: CopyFileOptions) -> Self {
        Self {
            reflink: value.reflink,
            preserve_sparse: value.preserve_sparse,
            preserve_mode: value.preserve_mode,
            preserve_times: value.preserve_times,
            preserve_xattrs: value.preserve_xattrs,
            preserve_acl: value.preserve_acl,
            allow_metadata_warnings: value.allow_metadata_warnings,
            strict_durability: value.strict_durability,
        }
    }
}

/// Durable copy warnings, independent of the runtime-neutral VFS serialization policy.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MetadataWarnings {
    /// Missing xattr support.
    pub xattrs_unsupported: bool,
    /// Denied SELinux context preservation.
    pub selinux_denied: bool,
    /// Denied capability preservation.
    pub capabilities_denied: bool,
}
impl From<hics_fm_vfs::CopyWarnings> for MetadataWarnings {
    fn from(value: hics_fm_vfs::CopyWarnings) -> Self {
        Self {
            xattrs_unsupported: value.xattrs_unsupported,
            selinux_denied: value.selinux_denied,
            capabilities_denied: value.capabilities_denied,
        }
    }
}

impl MetadataWarnings {
    /// No metadata losses were reported.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        !self.xattrs_unsupported && !self.selinux_denied && !self.capabilities_denied
    }
}
