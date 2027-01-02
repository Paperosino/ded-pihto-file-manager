//! Trash errors for FolderModel.
use super::*;

/// Checked rename may already have published the object without proving its identity.
/// Keep that outcome distinct from the legacy cross-filesystem retained-copy contract.
pub(super) fn describe_checked_trash_error(error: &VfsError) -> QString {
    match error {
        VfsError::Published { uri, source } => {
            message(codes::TRASH_PUBLISHED_UNCERTAIN, &[uri.as_str(), &source.to_string()])
        },
        VfsError::Unsupported { op: "identity-checked cross-filesystem trash", .. } => {
            message(codes::TRASH_OTHER_FILESYSTEM, &[])
        },
        other => describe_trash_error(other),
    }
}

/// Keep the stable code visible without interpolating backend-controlled strings.
pub(crate) fn vfs_guidance(error: &VfsError) -> QString {
    let ui = error.ui_error();
    message("vfs_diagnostic", &[&message(ui.guidance, &[]).to_string(), ui.code])
}

/// Localized reason for a failed trash attempt (REQ-OPS-063, REQ-I18N-002).
///
/// The backend returns a structured error; the sentence is chosen by code and translated
/// in the Qt catalog, so no display text lives in Rust.
pub(super) fn describe_trash_error(error: &VfsError) -> QString {
    match error {
        VfsError::SourceChanged { .. } => message(codes::SOURCE_CHANGED, &[]),
        VfsError::Published { uri, source } => {
            message(codes::TRASH_COPY_RETAINED, &[uri.as_str(), &source.to_string()])
        },
        VfsError::AppendOnly { .. } => message("trash_append_only", &[]),
        VfsError::Immutable { .. } => message("trash_immutable", &[]),
        VfsError::ReadOnly { .. } => message(codes::TRASH_READ_ONLY, &[]),
        VfsError::PermissionDenied { .. } => message(codes::TRASH_PERMISSION, &[]),
        VfsError::NotFound { .. } => message(codes::TRASH_MISSING, &[]),
        VfsError::InvalidInput(_) => message(codes::TRASH_REFUSED, &[error_message(error)]),
        VfsError::Io { source, .. } => match source.raw_os_error() {
            Some(libc::EROFS) => message(codes::TRASH_READ_ONLY, &[]),
            Some(libc::EBUSY | libc::ETXTBSY) => message(codes::TRASH_BUSY, &[]),
            Some(libc::EACCES) => message(codes::TRASH_NO_ACCESS, &[]),
            Some(libc::EXDEV) => message(codes::TRASH_OTHER_FILESYSTEM, &[]),
            _ => vfs_guidance(error),
        },
        other => vfs_guidance(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checked_trash_reports_uncertain_publication_without_claiming_source_kept()
    -> Result<(), Box<dyn std::error::Error>> {
        let uri = Uri::from_absolute_bytes(b"/var/tmp/dpfm/published-trash-object")?;
        let error = VfsError::Published {
            uri: uri.clone(),
            source: std::io::Error::other("published identity could not be verified"),
        };
        let text = describe_checked_trash_error(&error).to_string();
        assert_eq!(
            text,
            message(
                codes::TRASH_PUBLISHED_UNCERTAIN,
                &[uri.as_str(), "published identity could not be verified"],
            )
            .to_string()
        );
        assert!(
            text.contains(uri.as_str()),
            "partial Trash diagnostic omitted the affected URI {uri:?}: {text:?}"
        );
        assert!(
            text.contains("published identity could not be verified"),
            "partial Trash diagnostic omitted the identity verification error: {text:?}"
        );
        assert!(
            !text.contains("The source was kept"),
            "partial publication was described as a retained source: {text:?}"
        );
        assert_ne!(text, describe_trash_error(&error).to_string());
        let unsupported =
            VfsError::Unsupported { op: "identity-checked cross-filesystem trash", scheme: "file" };
        assert_eq!(
            describe_checked_trash_error(&unsupported).to_string(),
            message(codes::TRASH_OTHER_FILESYSTEM, &[]).to_string()
        );
        let changed = VfsError::SourceChanged { uri };
        assert_eq!(
            describe_checked_trash_error(&changed).to_string(),
            describe_trash_error(&changed).to_string()
        );
        Ok(())
    }

    #[test]
    fn retained_copy_is_explained_as_partial_with_its_location_and_reason()
    -> Result<(), Box<dyn std::error::Error>> {
        let uri = Uri::from_absolute_bytes(b"/var/tmp/dpfm/retained-copy")?;
        let error = VfsError::Published {
            uri: uri.clone(),
            source: std::io::Error::other("copy interrupted"),
        };
        let text = describe_trash_error(&error).to_string();
        assert!(
            text.contains("The source was kept"),
            "a partial copy must not look like a no-op refusal"
        );
        assert!(text.contains(uri.as_str()), "the retained copy must remain locatable");
        assert!(text.contains("copy interrupted"), "keep the underlying diagnostic");
        Ok(())
    }

    #[test]
    fn readonly_mount_is_not_immutable() -> Result<(), Box<dyn std::error::Error>> {
        let uri = Uri::parse("file:///media/item")?;
        let protected = describe_trash_error(&VfsError::Immutable { uri: uri.clone() });
        let readonly = describe_trash_error(&VfsError::from_io(
            std::io::Error::from_raw_os_error(libc::EROFS),
            &uri,
        ));
        assert_eq!(protected.to_string(), message("trash_immutable", &[]).to_string());
        assert_eq!(readonly.to_string(), message("trash_read_only", &[]).to_string());
        assert_ne!(protected.to_string(), readonly.to_string());
        Ok(())
    }
}
