//! Disk assertions shared by the test targets. No runtime or backend dependencies.
#![forbid(unsafe_code)]
pub mod supervisor;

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

/// Failure to validate an explicitly requested disk fixture.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum FixtureError {
    /// Filesystem or process error.
    #[error("{0}")]
    Io(#[from] std::io::Error),
    /// Malformed filesystem type returned by findmnt.
    #[error("{0}")]
    Encoding(#[from] std::str::Utf8Error),
    /// Fixture does not meet disk or isolation requirements.
    #[error("{0}")]
    Invalid(&'static str),
}

/// Use the runner's private TMPDIR when set. Never silently retry a bad
/// configured path on a different filesystem or default to a RAM-backed /tmp.
pub fn disk_scratch() -> std::io::Result<std::path::PathBuf> {
    let path = std::env::var_os("TMPDIR")
        .map_or_else(|| std::path::PathBuf::from("/var/tmp"), std::path::PathBuf::from);
    checked_scratch(&path)
}

fn checked_scratch(path: &std::path::Path) -> std::io::Result<std::path::PathBuf> {
    if !path.is_absolute() || !path.is_dir() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "TMPDIR must be an existing absolute directory",
        ));
    }
    let path = std::fs::canonicalize(path)?;
    verify_storage(&path).map_err(std::io::Error::other)?;
    Ok(path)
}

fn verify_storage(path: &std::path::Path) -> Result<(), FixtureError> {
    let output = std::process::Command::new("findmnt")
        .args(["--noheadings", "--output", "FSTYPE", "--target"])
        .arg(path)
        .output()?;
    if !output.status.success() {
        return Err(FixtureError::Invalid("findmnt could not verify fixture storage"));
    }
    let filesystem = std::str::from_utf8(&output.stdout)?.trim();
    if filesystem.is_empty()
        || filesystem.split_whitespace().any(|kind| matches!(kind, "tmpfs" | "ramfs"))
    {
        return Err(FixtureError::Invalid(
            "fixtures require verified disk storage, never tmpfs/ramfs",
        ));
    }
    Ok(())
}

/// Resolve an explicitly configured, distinct disk filesystem without creating files.
/// Missing optional coverage is recorded; invalid explicit configuration is an error.
pub fn verified_second_filesystem(
    first: &std::path::Path,
    test_name: &str,
) -> Result<Option<std::path::PathBuf>, FixtureError> {
    use std::os::unix::fs::MetadataExt;
    let Some(configured) = std::env::var_os("HICS_FM_TEST_SECOND_FS") else {
        hics_fm_core::test_support::skipped(
            test_name,
            "HICS_FM_TEST_SECOND_FS is unset; distinct disk filesystem coverage unavailable",
        );
        return Ok(None);
    };
    let path = std::fs::canonicalize(configured)?;
    if !path.is_dir() {
        return Err(FixtureError::Invalid(
            "HICS_FM_TEST_SECOND_FS must name an existing directory",
        ));
    }
    verify_storage(&path)?;
    if std::fs::metadata(first)?.dev() == std::fs::metadata(&path)?.dev() {
        return Err(FixtureError::Invalid("HICS_FM_TEST_SECOND_FS must have a distinct st_dev"));
    }
    Ok(Some(path))
}

/// Keep the executor aware of a pending OS wait. Tokio 1.44 inhibits automatic
/// clock jumps while a blocking task is active. The caller can still advance
/// virtual time explicitly. Do not use for tests that need automatic ticks.
/// The macro uses the test caller's Tokio runtime, not a dependency of test-fs.
#[macro_export]
macro_rules! disk_guard {
    ($limit:expr, $work:expr $(,)?) => {{
        let work = $work;
        let limit = $limit;
        async move {
            let (stop, wait) = ::std::sync::mpsc::channel::<()>();
            let mut alarm = ::tokio::task::spawn_blocking(move || wait.recv_timeout(limit));
            ::tokio::select! {
                biased;
                result = &mut alarm => {
                    let _ = result.map_err(::std::io::Error::other)?;
                    Err(::std::io::Error::from(::std::io::ErrorKind::TimedOut))
                }
                value = work => {
                    drop(stop);
                    match alarm.await.map_err(::std::io::Error::other)? {
                        Err(::std::sync::mpsc::RecvTimeoutError::Disconnected) => Ok(value),
                        _ => Err(::std::io::Error::from(::std::io::ErrorKind::TimedOut)),
                    }
                }
            }
        }
    }};
}

#[cfg(test)]
mod tests {
    use std::{fs, os::unix::fs::symlink};

    #[test]
    fn scratch_rejects_misconfiguration_without_fallback() -> std::io::Result<()> {
        let base = super::disk_scratch()?;
        let root = tempfile::tempdir_in(&base)?;
        assert_eq!(super::checked_scratch(root.path())?, root.path());
        assert!(
            super::checked_scratch(std::path::Path::new(".")).is_err(),
            "relative scratch path was accepted"
        );
        assert!(
            super::checked_scratch(&root.path().join("missing")).is_err(),
            "missing scratch directory was accepted"
        );
        let file = root.path().join("file");
        fs::write(&file, b"data")?;
        assert!(
            super::checked_scratch(&file).is_err(),
            "regular file was accepted as scratch directory"
        );
        Ok(())
    }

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
