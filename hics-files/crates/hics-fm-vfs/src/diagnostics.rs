//! Stable presentation contract. The Qt catalog owns both explanation and next step.
use crate::VfsError;

/// Safe to display without serialising native causes or URIs.
#[derive(Debug, PartialEq, Eq)]
pub struct UiError {
    /// Stable category for diagnostics.
    pub code: &'static str,
    /// Translation key for a complete sentence pair including recovery guidance.
    pub guidance: &'static str,
}

impl VfsError {
    /// Classify a destination write before publication. Never apply to watch allocation.
    pub fn from_write(source: std::io::Error, uri: &hics_fm_core::Uri) -> Self {
        match source.raw_os_error() {
            Some(errno @ (libc::ENOSPC | libc::EDQUOT)) => Self::NoSpace {
                uri: uri.clone(),
                quota: errno == libc::EDQUOT,
                needed: None,
                source,
            },
            _ => Self::from_io(source, uri),
        }
    }

    /// Reject a predicted shortage without truncating the allocation estimate.
    pub fn insufficient_space(uri: &hics_fm_core::Uri, needed: u128) -> Self {
        Self::NoSpace {
            uri: uri.clone(),
            quota: false,
            needed: Some(needed),
            source: std::io::Error::from_raw_os_error(libc::ENOSPC),
        }
    }

    /// Attach the write destination to capacity failures from shared transfer code.
    #[must_use]
    pub fn at_write_target(self, uri: &hics_fm_core::Uri) -> Self {
        match self {
            Self::Io { source, uri: None }
                if matches!(source.raw_os_error(), Some(libc::ENOSPC | libc::EDQUOT)) =>
            {
                Self::from_write(source, uri)
            },
            other => other,
        }
    }

    /// Use the exhaustive code mapping for every variant. Only plain I/O may
    /// refine its guidance by errno. Publication always takes precedence.
    #[must_use]
    pub fn ui_error(&self) -> UiError {
        let code = self.code();
        let guidance = if let Self::Io { source, .. } = self {
            match source.raw_os_error() {
                Some(libc::ENOSPC) => "vfs.ENOSPC",
                Some(libc::EDQUOT) => "vfs.EDQUOT",
                Some(libc::EROFS) => "vfs.EROFS",
                Some(libc::EBUSY) => "vfs.EBUSY",
                Some(libc::ELOOP) => "vfs.ELOOP",
                Some(libc::ENAMETOOLONG) => "vfs.ENAMETOOLONG",
                Some(libc::ENOTDIR) => "vfs.ENOTDIR",
                Some(libc::EISDIR) => "vfs.EISDIR",
                Some(libc::EFBIG) => "vfs.EFBIG",
                Some(libc::EEXIST) => "vfs.EEXIST",
                Some(libc::ESTALE) => "vfs.ESTALE",
                Some(libc::ENODEV) => "vfs.ENODEV",
                Some(libc::ENOTCONN) => "vfs.ENOTCONN",
                Some(libc::ETIMEDOUT) => "vfs.ETIMEDOUT",
                Some(libc::EXDEV) => "vfs.EXDEV",
                Some(libc::ENOTEMPTY) => "vfs.ENOTEMPTY",
                Some(libc::EMFILE) => "vfs.EMFILE",
                Some(libc::ENFILE) => "vfs.ENFILE",
                Some(libc::ENOMEM) => "vfs.ENOMEM",
                Some(libc::EOPNOTSUPP) => "vfs.EOPNOTSUPP",
                Some(libc::ETXTBSY) => "vfs.EBUSY",
                _ => code,
            }
        } else {
            code
        };
        UiError { code, guidance }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hics_fm_core::Uri;
    use std::io;

    #[test]
    fn all_error_variants_mapped() -> Result<(), Box<dyn std::error::Error>> {
        use VfsError::*;
        let uri = Uri::parse("file:///private")?;
        let cases = [
            (VfsError::insufficient_space(&uri, u128::MAX), "no_space"),
            (VfsError::from_write(io::Error::from_raw_os_error(libc::EDQUOT), &uri), "quota"),
            (
                BackendUnavailable { scheme: "test".into(), reason: "private" },
                "backend_unavailable",
            ),
            (Protocol { scheme: "test", reason: 42 }, "protocol"),
            (NotFound { uri: uri.clone() }, "not_found"),
            (Immutable { uri: uri.clone() }, "immutable"),
            (AppendOnly { uri: uri.clone() }, "append_only"),
            (PermissionDenied { uri: uri.clone() }, "permission_denied"),
            (
                NfsMetadataDenied {
                    uri: uri.clone(),
                    source: io::Error::from_raw_os_error(libc::EPERM),
                },
                "permission_denied",
            ),
            (Unsupported { op: "private", scheme: "test" }, "unsupported"),
            (Io { source: io::Error::other("private"), uri: None }, "io"),
            (
                NameTooLong {
                    uri: uri.clone(),
                    max: None,
                    source: io::Error::from_raw_os_error(libc::ENAMETOOLONG),
                },
                "ENAMETOOLONG",
            ),
            (
                ReadOnly { uri: uri.clone(), source: io::Error::from_raw_os_error(libc::EROFS) },
                "EROFS",
            ),
            (
                Published { uri: uri.clone(), source: io::Error::from_raw_os_error(libc::ENOSPC) },
                "published",
            ),
            (SourceChanged { uri: uri.clone() }, "source_changed"),
            (DestinationChanged { uri: uri.clone() }, "destination_changed"),
            (DestinationInsideSource { uri }, "destination_inside_source"),
            (Cancelled, "cancelled"),
            (Timeout, "timeout"),
            (Worker("private".into()), "worker"),
            (VfsError::worker_failure("test", io::Error::other("private")), "worker"),
            (UnsupportedRelease("private".into()), "unsupported_release"),
            (InvalidInput("private".into()), "invalid_input"),
        ];
        for (error, expected) in cases {
            let ui = error.ui_error();
            assert_eq!(ui.code, format!("vfs.{expected}"));
            assert_eq!(ui.guidance, ui.code);
        }
        Ok(())
    }

    #[test]
    fn error_source_chain_preserved() -> Result<(), Box<dyn std::error::Error>> {
        use std::error::Error;
        let uri = Uri::parse("file:///private")?;
        for (errno, key) in [
            (libc::ENOSPC, "ENOSPC"),
            (libc::EDQUOT, "EDQUOT"),
            (libc::EBUSY, "EBUSY"),
            (libc::ETXTBSY, "EBUSY"),
            (libc::ELOOP, "ELOOP"),
            (libc::ENOTDIR, "ENOTDIR"),
            (libc::EISDIR, "EISDIR"),
            (libc::EFBIG, "EFBIG"),
            (libc::EEXIST, "EEXIST"),
            (libc::ESTALE, "ESTALE"),
            (libc::ENODEV, "ENODEV"),
            (libc::ENOTCONN, "ENOTCONN"),
            (libc::ETIMEDOUT, "ETIMEDOUT"),
            (libc::EXDEV, "EXDEV"),
            (libc::ENOTEMPTY, "ENOTEMPTY"),
            (libc::EMFILE, "EMFILE"),
            (libc::ENFILE, "ENFILE"),
            (libc::ENOMEM, "ENOMEM"),
            (libc::EOPNOTSUPP, "EOPNOTSUPP"),
            (libc::EIO, "io"),
        ] {
            let error = VfsError::from_io(io::Error::from_raw_os_error(errno), &uri);
            assert_eq!(error.ui_error().guidance, format!("vfs.{key}"));
            assert_eq!(error.code(), "vfs.io");
            assert_eq!(
                error
                    .source()
                    .and_then(|e| e.downcast_ref::<io::Error>())
                    .and_then(io::Error::raw_os_error),
                Some(errno)
            );
            assert!(
                matches!(error,VfsError::Io{uri:Some(ref path),..} if path==&uri),
                "URI lost for {key}"
            );
        }
        Ok(())
    }

    #[test]
    fn path_length_refusal_never_invents_a_component_limit()
    -> Result<(), Box<dyn std::error::Error>> {
        use std::error::Error;
        let uri = Uri::parse("file:///fixture/long")?;
        let error = VfsError::from_io(io::Error::from_raw_os_error(libc::ENAMETOOLONG), &uri);
        assert_eq!(error.code(), "vfs.ENAMETOOLONG");
        assert!(
            matches!(&error, VfsError::NameTooLong { uri: path, max: None, .. } if path == &uri),
            "missing name limit should remain unknown: {error:?}"
        );
        assert_eq!(
            error
                .source()
                .and_then(|e| e.downcast_ref::<io::Error>())
                .and_then(io::Error::raw_os_error),
            Some(libc::ENAMETOOLONG)
        );
        assert_eq!(
            VfsError::Published { uri, source: io::Error::from_raw_os_error(libc::ENAMETOOLONG) }
                .ui_error()
                .code,
            "vfs.published"
        );
        Ok(())
    }

    #[test]
    fn read_only_error_keeps_native_errno_and_distinct_category()
    -> Result<(), Box<dyn std::error::Error>> {
        use std::error::Error;
        let uri = Uri::parse("file:///volume/item")?;
        for error in [
            VfsError::from_io(io::Error::from_raw_os_error(libc::EROFS), &uri),
            VfsError::from_write(io::Error::from_raw_os_error(libc::EROFS), &uri),
        ] {
            assert_eq!(error.code(), "vfs.EROFS");
            assert!(
                matches!(&error, VfsError::ReadOnly { uri: path, .. } if path == &uri),
                "read-only error must retain its URI: {error:?}"
            );
            assert_eq!(error.ui_error().guidance, "vfs.EROFS");
            assert_eq!(
                error
                    .source()
                    .and_then(|e| e.downcast_ref::<io::Error>())
                    .and_then(io::Error::raw_os_error),
                Some(libc::EROFS)
            );
        }
        assert_eq!(
            VfsError::Published {
                uri: uri.clone(),
                source: io::Error::from_raw_os_error(libc::EROFS)
            }
            .ui_error()
            .code,
            "vfs.published"
        );
        assert_ne!(VfsError::Immutable { uri }.code(), "vfs.EROFS");
        Ok(())
    }

    #[test]
    fn capacity_context_preserves_source_and_publication() -> Result<(), Box<dyn std::error::Error>>
    {
        let uri = Uri::parse("file:///private")?;
        for errno in [libc::ENOSPC, libc::EDQUOT] {
            let cause = || io::Error::from_raw_os_error(errno);
            let failure = VfsError::from_write(cause(), &uri);
            assert_eq!(
                std::error::Error::source(&failure)
                    .and_then(|e| e.downcast_ref::<io::Error>())
                    .and_then(io::Error::raw_os_error),
                Some(errno)
            );
            assert!(
                matches!(failure,VfsError::NoSpace{uri:ref dest,needed:None,quota,..} if dest==&uri && quota==(errno==libc::EDQUOT)),
                "retain the destination and quota flag without guessing bytes"
            );
            let published =
                VfsError::Published { uri: uri.clone(), source: cause() }.at_write_target(&uri);
            assert_eq!(published.ui_error().guidance, "vfs.published");
            let read =
                VfsError::Io { uri: Some(uri.clone()), source: cause() }.at_write_target(&uri);
            assert_eq!(read.code(), "vfs.io");
        }
        Ok(())
    }
}
