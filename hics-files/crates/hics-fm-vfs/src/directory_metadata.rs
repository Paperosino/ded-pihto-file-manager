//! Explicit post-order directory preservation, separate from data-transfer options.
use crate::{
    CopyFileOptions, CopyWarnings, EntryKind, LocalIdentity, StatxLike, Timestamp, VfsError,
};
/// Captured source values and target identity. No implicit defaults or ownership changes.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct DirectoryMetadataOptions {
    /// Captured source directory identity.
    pub expected_source: LocalIdentity,
    /// Captured target directory identity from its creation receipt.
    pub expected_target: LocalIdentity,
    /// Source ctime at initial observation; changed source metadata invalidates preparation.
    pub source_ctime: Option<Timestamp>,
    /// Requested final permission/special bits; None leaves mode unchanged.
    pub mode: Option<u32>,
    /// Initial source atime (enumeration may have subsequently changed its atime).
    pub atime: Option<Timestamp>,
    /// Initial source mtime.
    pub mtime: Option<Timestamp>,
    /// Preserve bounded visible non-ACL attributes.
    pub preserve_xattrs: bool,
    /// Preserve access AND default ACL; never degrade ACL failure to a warning.
    pub preserve_acl: bool,
    /// Permit only documented xattr/security metadata losses.
    pub allow_metadata_warnings: bool,
    /// Sync the modified directory before success.
    pub strict_durability: bool,
}
impl DirectoryMetadataOptions {
    /// Start with only the required identity guards, preserving no optional metadata.
    /// Call validate after restoring any additional policy fields.
    #[must_use]
    pub fn identities(expected_source: LocalIdentity, expected_target: LocalIdentity) -> Self {
        Self {
            expected_source,
            expected_target,
            source_ctime: None,
            mode: None,
            atime: None,
            mtime: None,
            preserve_xattrs: false,
            preserve_acl: false,
            allow_metadata_warnings: false,
            strict_durability: false,
        }
    }

    /// # Errors: returns an error when the operation fails.
    /// Capture initial values from a source stat using ONLY CopyFileOptions preservation flags.
    /// File-copy source/parent preconditions and data-transfer flags are not reused here.
    pub fn from_source(
        source: &StatxLike,
        target: LocalIdentity,
        policy: CopyFileOptions,
    ) -> Result<Self, VfsError> {
        if source.kind != EntryKind::Directory {
            return Err(VfsError::InvalidInput("directory.kind".into()));
        }
        let expected_source = source
            .local_identity
            .ok_or_else(|| VfsError::InvalidInput("directory.identity".into()))?;
        if policy.preserve_acl && !policy.preserve_mode {
            return Err(VfsError::InvalidInput("directory.acl_requires_mode".into()));
        }
        let mode = if policy.preserve_mode {
            Some(
                source.mode.ok_or_else(|| VfsError::InvalidInput("directory.mode".into()))?
                    & 0o7777,
            )
        } else {
            None
        };
        if policy.preserve_times && (source.atime.is_none() || source.mtime.is_none()) {
            return Err(VfsError::InvalidInput("directory.timestamps".into()));
        }
        Ok(Self {
            expected_source,
            expected_target: target,
            source_ctime: source.ctime,
            mode,
            atime: if policy.preserve_times { source.atime } else { None },
            mtime: if policy.preserve_times { source.mtime } else { None },
            preserve_xattrs: policy.preserve_xattrs,
            preserve_acl: policy.preserve_acl,
            allow_metadata_warnings: policy.allow_metadata_warnings,
            strict_durability: policy.strict_durability,
        })
    }
    /// # Errors: returns an error when the operation fails.
    /// Validate request ranges before any metadata is changed.
    pub fn validate(self) -> Result<(), VfsError> {
        if self.mode.is_some_and(|mode| mode & !0o7777 != 0)
            || (self.preserve_acl && self.mode.is_none())
            || [self.atime, self.mtime, self.source_ctime]
                .into_iter()
                .flatten()
                .any(|time| time.nsec >= 1_000_000_000)
            || [self.expected_source.birth, self.expected_target.birth]
                .into_iter()
                .flatten()
                .any(|(_, nsec)| nsec >= 1_000_000_000)
        {
            return Err(VfsError::InvalidInput("directory.policy".into()));
        }
        Ok(())
    }
}
/// Applied metadata observation; never an Undo/ownership capability.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DirectoryMetadataReceipt {
    /// Modified target's identity from its owned descriptor.
    pub identity: LocalIdentity,
    /// Explicit nonfatal xattr/security losses.
    pub warnings: CopyWarnings,
}
