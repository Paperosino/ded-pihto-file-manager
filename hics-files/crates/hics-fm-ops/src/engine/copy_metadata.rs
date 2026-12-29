//! Preserve the NFS copy diagnosis across the recovery boundary.
use super::{OperationError, VfsError};

// Uncertain has a public string payload. Tag only a typed, post-mutation
// refusal before flattening it. Never search a filename or an arbitrary cause.
const NFS_COPY_PUBLISHED: &str = "vfs.published.nfs_metadata_denied ";

impl OperationError {
    /// An NFS copy metadata write failed, possibly after publication.
    #[must_use]
    pub fn nfs_metadata_denied(&self) -> bool {
        match self {
            Self::Backend(VfsError::NfsMetadataDenied { .. }) => true,
            Self::Uncertain { detail, .. } => detail.starts_with(NFS_COPY_PUBLISHED),
            _ => false,
        }
    }
}

pub(super) fn recovery_detail(error: &VfsError) -> String {
    let VfsError::Published { source, .. } = error else { return error.to_string() };
    if matches!(
        source.get_ref().and_then(|e| e.downcast_ref::<VfsError>()),
        Some(VfsError::NfsMetadataDenied { .. })
    ) {
        return format!("{NFS_COPY_PUBLISHED}{error}");
    }
    error.to_string()
}

pub(super) fn ambiguous_backend_error(error: &VfsError) -> bool {
    match error {
        VfsError::Cancelled
        | VfsError::Timeout
        | VfsError::PermissionDenied { .. }
        | VfsError::NfsMetadataDenied { .. }
        | VfsError::NotFound { .. }
        | VfsError::InvalidInput(_)
        | VfsError::Unsupported { .. }
        | VfsError::SourceChanged { .. }
        | VfsError::NoSpace { .. }
        | VfsError::ReadOnly { .. }
        | VfsError::NameTooLong { .. }
        | VfsError::DestinationChanged { .. } => false,
        VfsError::Io { source, .. } => !matches!(
            source.raw_os_error(),
            Some(
                libc::EEXIST
                    | libc::EMLINK
                    | libc::EACCES
                    | libc::EPERM
                    | libc::ENOENT
                    | libc::EROFS
                    | libc::ENOSPC
                    | libc::EDQUOT
                    | libc::EXDEV
                    | libc::ENAMETOOLONG
                    | libc::ENOTDIR
                    | libc::EISDIR
                    | libc::ENOTEMPTY
                    | libc::EINVAL
                    | libc::ELOOP
            )
        ),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::OpId;
    use hics_fm_core::Uri;
    use std::io;

    #[test]
    fn nfs_metadata_preserves_abort_and_recovery_boundaries()
    -> Result<(), Box<dyn std::error::Error>> {
        let uri = Uri::parse("file:///vfs.published.nfs_metadata_denied")?;
        let denied = || VfsError::NfsMetadataDenied {
            uri: uri.clone(),
            source: io::Error::from_raw_os_error(libc::EPERM),
        };
        assert!(!super::super::ambiguous_backend_error(&denied()), "private target must abort");
        assert!(OperationError::Backend(denied()).nfs_metadata_denied(), "lost strict refusal");
        for (cause, expected) in [
            (denied(), true),
            (VfsError::PermissionDenied { uri: uri.clone() }, false),
            (VfsError::InvalidInput(format!("{NFS_COPY_PUBLISHED}forged")), false),
        ] {
            let published =
                VfsError::Published { uri: uri.clone(), source: io::Error::other(cause) };
            assert!(super::super::ambiguous_backend_error(&published), "lost partial publication");
            let failure =
                OperationError::Uncertain { op: OpId::new()?, detail: recovery_detail(&published) };
            assert_eq!(failure.nfs_metadata_denied(), expected, "{failure}");
        }
        Ok(())
    }
}
