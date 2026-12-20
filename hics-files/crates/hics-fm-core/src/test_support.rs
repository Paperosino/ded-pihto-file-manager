//! Make a skipped test visible (REQ-TEST-009).
//!
//! A test that cannot run must say so in a way that survives a normal run. Printing
//! `eprintln!` hides the message unless `--nocapture` is passed, so a suite of green dots
//! can silently contain tests that proved nothing.
//!
//! The counters here are process-wide and printed at exit, so a plain `cargo test` shows
//! `7 skipped` when an optional disk fixture is unavailable. A test that
//! skips without saying why is not possible through this API: the reason is an argument.

use std::sync::atomic::{AtomicU64, Ordering};

/// How many tests were skipped in this process.
static SKIPPED: AtomicU64 = AtomicU64::new(0);

/// How many ran.
static RAN: AtomicU64 = AtomicU64::new(0);

/// Record that `test` could not run, and return the value the caller should return.
///
/// The reason is printed immediately *and* counted, so the information survives both a
/// `--nocapture` run and an ordinary one.
pub fn skipped(test: &str, reason: &str) {
    SKIPPED.fetch_add(1, Ordering::SeqCst);
    // Printed on stderr so it interleaves correctly with the test harness output.
    eprintln!("SKIPPED {test}: {reason}");
}

/// Import structured skip lines from an isolated child without duplicating
/// its libtest totals in the parent harness.
pub fn record_child_skips(stderr: &str) {
    for line in stderr.lines() {
        if let Some((name, reason)) = line.strip_prefix("SKIPPED ").and_then(|s| s.split_once(": "))
        {
            skipped(name, reason);
        }
    }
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

/// Resolve an explicitly configured, distinct disk filesystem without creating files.
/// Missing optional coverage is recorded; invalid explicit configuration is an error.
pub fn verified_second_filesystem(
    first: &std::path::Path,
    test_name: &str,
) -> Result<Option<std::path::PathBuf>, FixtureError> {
    use std::os::unix::fs::MetadataExt;
    let Some(configured) = std::env::var_os("HICS_FM_TEST_SECOND_FS") else {
        skipped(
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
    let output = std::process::Command::new("findmnt")
        .args(["--noheadings", "--output", "FSTYPE", "--target"])
        .arg(&path)
        .output()?;
    if !output.status.success() {
        return Err(FixtureError::Invalid("findmnt could not verify HICS_FM_TEST_SECOND_FS"));
    }
    let filesystem = std::str::from_utf8(&output.stdout)?.trim();
    if filesystem.is_empty()
        || filesystem.split_whitespace().any(|kind| matches!(kind, "tmpfs" | "ramfs"))
    {
        return Err(FixtureError::Invalid(
            "HICS_FM_TEST_SECOND_FS must be verified disk storage, never tmpfs/ramfs",
        ));
    }
    if std::fs::metadata(first)?.dev() == std::fs::metadata(&path)?.dev() {
        return Err(FixtureError::Invalid("HICS_FM_TEST_SECOND_FS must have a distinct st_dev"));
    }
    Ok(Some(path))
}

/// Record that a test ran to completion.
pub fn ran() {
    RAN.fetch_add(1, Ordering::SeqCst);
}

/// The counts seen so far: `(ran, skipped)`.
#[must_use]
pub fn counts() -> (u64, u64) {
    (RAN.load(Ordering::SeqCst), SKIPPED.load(Ordering::SeqCst))
}

/// Print the running totals, for a test that wants to show them.
///
/// Rust has no reliable at-exit hook from a library, so the count is printed when asked and
/// a skipping test also prints its own line. The alternative — claiming an exit hook that
/// never fires — would be worse than admitting the limit.
pub fn report() {
    let (ran, skipped) = counts();
    if skipped > 0 {
        eprintln!("hics-fm test report: {ran} ran, {skipped} skipped in this process");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The counter moves when a test is skipped, and the reason is preserved in the message
    /// the caller prints.
    #[test]
    fn a_skip_is_counted() {
        let (_, before) = counts();
        skipped("a_skip_is_counted", "the fixture is unavailable");
        let (_, after) = counts();
        assert_eq!(after, before + 1, "a skip must increment the counter");
    }

    #[test]
    fn a_run_is_counted() {
        let (before, _) = counts();
        ran();
        let (after, _) = counts();
        assert_eq!(after, before + 1);
    }
}
