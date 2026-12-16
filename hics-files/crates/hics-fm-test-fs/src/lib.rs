//! Disk assertions shared by the test targets. No runtime or backend dependencies.
#![forbid(unsafe_code)]

/// Assert that the named entry itself is missing, including dangling links.
/// A permission error, symlink loop or non-directory parent is not proof of absence.
///
/// ```
/// use hics_fm_test_fs::assert_absent;
/// let dir = tempfile::tempdir()?;
/// assert_absent!(dir.path().join("not-created"), "empty fixture");
/// # Ok::<(), std::io::Error>(())
/// ```
#[macro_export]
macro_rules! assert_absent {
    ($path:expr $(,)?) => {
        $crate::assert_absent!($path, "expected no entry at {}", stringify!($path))
    };
    ($path:expr, $($context:tt)+) => {{
        let input = &$path;
        let path: &::std::path::Path = input.as_ref();
        let actual = path.symlink_metadata().map(|m| m.file_type()).map_err(|e| e.kind());
        assert_eq!(actual, Err(::std::io::ErrorKind::NotFound), "{}: path={:?}", format_args!($($context)+), path);
    }};
}

#[cfg(test)]
mod tests {
    use std::{fs, os::unix::fs::symlink};

    #[test]
    fn only_a_missing_entry_counts_as_absent() -> std::io::Result<()> {
        let root = tempfile::tempdir()?;
        let file = root.path().join("regular");
        let link = root.path().join("dangling");
        fs::write(&file, b"present")?;
        symlink("missing", &link)?;
        assert_absent!(root.path().join("missing"));
        for path in [file.join("child"), file, link, root.path().to_owned()] {
            let failure = std::panic::catch_unwind(|| assert_absent!(path, "rollback"));
            let Some(payload) = failure.err() else {
                return Err(std::io::Error::other(format!("false absence at {path:?}")));
            };
            let text = payload
                .downcast_ref::<String>()
                .ok_or_else(|| std::io::Error::other("missing diagnostic"))?;
            for required in ["rollback", "NotFound", "left:", "right:", &format!("{path:?}")] {
                assert!(text.contains(required), "missing {required:?} in diagnostic {text:?}");
            }
        }
        Ok(())
    }
}
