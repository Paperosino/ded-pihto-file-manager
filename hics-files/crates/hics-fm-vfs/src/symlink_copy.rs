//! Literal symbolic-link copying; no target dereference or permission mutation.
use crate::{
    CopyFileOptions, CopyWarnings, EntryKind, LocalIdentity, StatxLike, Timestamp, VfsError,
};
/// Explicit source/parent observations and link metadata policy.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct SymlinkCopyOptions {
    /// Captured source link identity (not its referent).
    pub expected_source: LocalIdentity,
    /// Captured destination parent identity.
    pub expected_parent: LocalIdentity,
    /// Initial link ctime used to reject changed metadata during preparation.
    pub source_ctime: Option<Timestamp>,
    /// Initial source-link access time, or leave newly created link time unchanged.
    pub atime: Option<Timestamp>,
    /// Initial source-link modification time, or leave unchanged.
    pub mtime: Option<Timestamp>,
    /// Preserve bounded attributes of the link inode itself, not of its referent.
    pub preserve_xattrs: bool,
    /// Permit only explicit nonfatal xattr/security losses.
    pub allow_metadata_warnings: bool,
    /// Fsync destination parent after link creation and metadata application.
    /// A symlink O_PATH descriptor itself cannot be fsynced as a regular data file.
    pub sync_parent: bool,
}
/// One newly created literal symlink, not an ownership or Undo token.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SymlinkCopyReceipt {
    /// Post-creation identity of the link inode.
    pub identity: LocalIdentity,
    /// Number of literal link bytes, not the referent's data size.
    pub link_bytes: u64,
    /// Explicit nonfatal attribute losses.
    pub warnings: CopyWarnings,
}
impl SymlinkCopyOptions {
    /// Literal link with no optional metadata, strict parent durability and no
    /// silent degradation. Callers restoring a captured policy must validate it.
    #[must_use]
    pub const fn literal(expected_source: LocalIdentity, expected_parent: LocalIdentity) -> Self {
        Self {
            expected_source,
            expected_parent,
            source_ctime: None,
            atime: None,
            mtime: None,
            preserve_xattrs: false,
            allow_metadata_warnings: false,
            sync_parent: true,
        }
    }

    /// # Errors: returns an error when the operation fails.
    /// Capture initial link metadata. Copy mode/ACL flags do not apply to Linux symlinks.
    pub fn from_source(
        source: &StatxLike,
        parent: LocalIdentity,
        policy: CopyFileOptions,
    ) -> Result<Self, VfsError> {
        if source.kind != EntryKind::Symlink {
            return Err(VfsError::InvalidInput("symlink.kind".into()));
        }
        let expected_source = source
            .local_identity
            .ok_or_else(|| VfsError::InvalidInput("symlink.identity".into()))?;
        if policy.preserve_times && (source.atime.is_none() || source.mtime.is_none()) {
            return Err(VfsError::InvalidInput("symlink.timestamps".into()));
        }
        Ok(Self {
            expected_source,
            expected_parent: parent,
            source_ctime: source.ctime,
            atime: if policy.preserve_times { source.atime } else { None },
            mtime: if policy.preserve_times { source.mtime } else { None },
            preserve_xattrs: policy.preserve_xattrs,
            allow_metadata_warnings: policy.allow_metadata_warnings,
            sync_parent: policy.strict_durability,
        })
    }
    /// # Errors: returns an error when the operation fails.
    /// Reject malformed timestamps before any destination change.
    pub fn validate(self) -> Result<(), VfsError> {
        if [self.source_ctime, self.atime, self.mtime]
            .into_iter()
            .flatten()
            .any(|t| t.nsec >= 1_000_000_000)
            || [self.expected_source.birth, self.expected_parent.birth]
                .into_iter()
                .flatten()
                .any(|(_, ns)| ns >= 1_000_000_000)
        {
            return Err(VfsError::InvalidInput("symlink.policy".into()));
        }
        Ok(())
    }
}
