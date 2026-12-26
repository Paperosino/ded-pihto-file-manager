//! Real OS containment for tests that may hang in an uninterruptible API.
//! This deadline is independent of the test executor's paused clock.
use rustix::{
    event::{PollFd, PollFlags, poll},
    process::{Pid, PidfdFlags, pidfd_open},
};
use std::{
    io,
    process::{Command, ExitStatus, Stdio},
    time::{Duration, Instant},
};

/// Wait for a child via its pidfd. A watchdog kill must never count as a
/// successful crash injection, even if the expected signal is SIGKILL.
///
/// # Errors
/// Returns an error on spawn, deadline, poll or reap failure.
pub fn bounded_child(command: &mut Command, limit: Duration) -> io::Result<ExitStatus> {
    let mut child = command.spawn()?;
    let ready = || -> io::Result<()> {
        let start = Instant::now();
        let fd = pidfd_open(Pid::from_child(&child), PidfdFlags::empty())?;
        let mut fds = [PollFd::new(&fd, PollFlags::IN)];
        loop {
            let left = limit.saturating_sub(start.elapsed());
            if left.is_zero() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            let timeout = left.try_into().map_err(io::Error::other)?;
            match poll(&mut fds, Some(&timeout)) {
                Err(rustix::io::Errno::INTR) => continue,
                Err(error) => return Err(error.into()),
                Ok(0) => return Err(io::ErrorKind::TimedOut.into()),
                Ok(_) if fds.first().is_some_and(|fd| fd.revents().contains(PollFlags::IN)) => {
                    return Ok(());
                },
                Ok(_) => return Err(io::Error::other("unexpected pidfd event")),
            }
        }
    };
    if let Err(error) = ready() {
        // We still own the unreaped child. Its PID cannot have been reused.
        if child.try_wait()?.is_none() {
            child.kill()?;
            child.wait()?;
        }
        return Err(error);
    }
    child.wait()
}

/// Re-execute exactly one libtest case. The parent owns the watchdog and
/// verifies a completion marker so a stale filter cannot pass with zero tests.
///
/// # Errors
/// Returns an error on launcher failure, timeout or missing successful test.
pub fn isolated_case(name: &str, limit: Duration, directory: &std::path::Path) -> io::Result<bool> {
    const KEY: &str = "HICS_FM_ISOLATED_CASE";
    if std::env::var_os(KEY).as_deref() == Some(std::ffi::OsStr::new(name)) {
        return Ok(false);
    }
    let log = directory.join("isolated.log");
    let status = bounded_child(
        Command::new(std::env::current_exe()?)
            .args(["--exact", name, "--format", "pretty", "--color", "never"])
            .env(KEY, name)
            .env("TMPDIR", directory)
            .stdout(Stdio::from(std::fs::File::create_new(&log)?)),
        limit,
    )?;
    let text = std::fs::read_to_string(log)?;
    let expected = format!("test {name} ... ok");
    if !status.success() || !text.lines().any(|line| line == expected) {
        return Err(io::Error::other(format!("{name} exited with {status}: {text}")));
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn killed_child_is_not_a_crash_receipt() {
        let mut command = Command::new("/usr/bin/cat");
        command.stdin(Stdio::piped());
        // Zero budget exercises kill and reap without a scheduling delay.
        assert_eq!(
            bounded_child(&mut command, Duration::ZERO).err().map(|e| e.kind()),
            Some(io::ErrorKind::TimedOut)
        );
    }

    #[tokio::test(start_paused = true)]
    async fn missing_test_cannot_pass() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let err = isolated_case("does_not_exist", Duration::from_secs(3), tmp.path());
        assert!(
            err.is_err_and(|e| e.to_string().contains("0 passed")),
            "stale test filter must report zero executed tests"
        );
        Ok(())
    }
}
