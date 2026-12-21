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
            (
                BackendUnavailable { scheme: "test".into(), reason: "private" },
                "backend_unavailable",
            ),
            (Protocol { scheme: "test", reason: 42 }, "protocol"),
            (NotFound { uri: uri.clone() }, "not_found"),
            (Immutable { uri: uri.clone() }, "immutable"),
            (AppendOnly { uri: uri.clone() }, "append_only"),
            (PermissionDenied { uri: uri.clone() }, "permission_denied"),
            (Unsupported { op: "private", scheme: "test" }, "unsupported"),
            (Io { source: io::Error::other("private"), uri: None }, "io"),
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
            (libc::EROFS, "EROFS"),
            (libc::EBUSY, "EBUSY"),
            (libc::ETXTBSY, "EBUSY"),
            (libc::ELOOP, "ELOOP"),
            (libc::ENAMETOOLONG, "ENAMETOOLONG"),
            (libc::ENOTDIR, "ENOTDIR"),
            (libc::EISDIR, "EISDIR"),
            (libc::EFBIG, "EFBIG"),
            (libc::EEXIST, "EEXIST"),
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
}
