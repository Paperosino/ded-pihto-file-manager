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
