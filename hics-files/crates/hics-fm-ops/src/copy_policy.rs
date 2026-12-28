//! Journal representation of the exact requested copy policy.
use hics_fm_vfs::CopyFileOptions;
use serde::{Deserialize, Serialize};
/// Serializable intent, not a claim that a backend honored the requested capabilities.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct CopyPolicy {
    /// Permit whole-file reflink.
    pub reflink: bool,
    /// Require sparse extent preservation.
    pub preserve_sparse: bool,
    /// Preserve rwx permissions.
    pub preserve_mode: bool,
    /// Try to preserve the source uid/gid. Older records did not request ownership.
    #[serde(default)]
    pub preserve_owner: bool,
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
    /// The source uid/gid could not be preserved.
    #[serde(default)]
    pub owner_denied: bool,
    /// NFS refused an ownership or extended attribute write.
    #[serde(default)]
    pub nfs_server_denied: bool,
    /// S_ISUID/S_ISGID were removed because ownership differs.
    #[serde(default)]
    pub special_bits_cleared: bool,
}
impl From<CopyFileOptions> for CopyPolicy {
    fn from(value: CopyFileOptions) -> Self {
        Self {
            reflink: value.reflink,
            preserve_sparse: value.preserve_sparse,
            preserve_mode: value.preserve_mode,
            preserve_owner: value.preserve_owner,
            preserve_times: value.preserve_times,
            preserve_xattrs: value.preserve_xattrs,
            preserve_acl: value.preserve_acl,
            allow_metadata_warnings: value.allow_metadata_warnings,
            strict_durability: value.strict_durability,
        }
    }
}
impl From<hics_fm_vfs::CopyWarnings> for MetadataWarnings {
    fn from(value: hics_fm_vfs::CopyWarnings) -> Self {
        Self {
            xattrs_unsupported: value.xattrs_unsupported,
            selinux_denied: value.selinux_denied,
            capabilities_denied: value.capabilities_denied,
            owner_denied: value.owner_denied,
            nfs_server_denied: value.nfs_server_denied,
            special_bits_cleared: value.special_bits_cleared,
        }
    }
}

impl MetadataWarnings {
    /// No metadata losses were reported.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        !self.xattrs_unsupported
            && !self.selinux_denied
            && !self.capabilities_denied
            && !self.owner_denied
            && !self.nfs_server_denied
            && !self.special_bits_cleared
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nfs_denial_survives_journal_roundtrip() -> Result<(), Box<dyn std::error::Error>> {
        let flags = hics_fm_vfs::CopyWarnings {
            owner_denied: true,
            nfs_server_denied: true,
            ..Default::default()
        };
        let persisted = MetadataWarnings::from(flags);
        let restored: MetadataWarnings = serde_json::from_slice(&serde_json::to_vec(&persisted)?)?;
        assert!(
            restored.owner_denied && restored.nfs_server_denied,
            "lost NFS warning: {restored:?}"
        );
        Ok(())
    }

    #[test]
    fn legacy_commit_warnings_default_new_categories_to_false()
    -> Result<(), Box<dyn std::error::Error>> {
        let legacy = serde_json::json!({
            "xattrs_unsupported": true,
            "selinux_denied": false,
            "capabilities_denied": false
        });
        let restored: MetadataWarnings = serde_json::from_value(legacy)?;
        assert!(
            !restored.owner_denied && !restored.special_bits_cleared && !restored.nfs_server_denied,
            "older commit warnings must read as no ownership or privilege-bit loss: {restored:?}"
        );
        Ok(())
    }
}
