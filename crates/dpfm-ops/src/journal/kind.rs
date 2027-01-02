//! Stable mutation labels and safety classification.
use super::MutationKind;

impl MutationKind {
    /// Whether a completed operation of this kind may be assumed whole (REQ-OPS-950).
    /// Recovery reads this instead of trusting the target name: the unsafe kind means the
    /// object must be re-verified before anything depends on its contents.
    #[must_use]
    pub fn is_unsafe(self) -> bool {
        matches!(self, MutationKind::CopyFileUnsafe)
    }
    /// The stable name used in reports (REQ-OPS-955).
    #[must_use]
    pub fn report_name(self) -> &'static str {
        match self {
            MutationKind::Trash => "trash",
            MutationKind::RestoreTrash => "restore-trash",
            MutationKind::Permissions => "permissions",
            MutationKind::Acl => "acl",
            MutationKind::UserMetadata => "user-metadata",
            MutationKind::Storage => "storage",
            MutationKind::DeletePermanent => "delete-permanent-irreversible",
            MutationKind::BatchRename => "batch-rename",
            MutationKind::CopySymlink => "copy-symlink",
            MutationKind::DirectoryMetadata => "directory-metadata",
            MutationKind::Hardlink => "hardlink",
            MutationKind::Mkdir => "mkdir",
            MutationKind::CreateFile => "create-file",
            MutationKind::Rename => "rename",
            MutationKind::Exchange => "exchange",
            MutationKind::CopyFile => "copy",
            MutationKind::CopyFileUnsafe => "copy-unsafe",
        }
    }
}
