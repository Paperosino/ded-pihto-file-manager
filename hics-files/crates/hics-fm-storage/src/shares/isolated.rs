//! An in-process timeout cannot interrupt a mounted filesystem syscall.
//! Only numeric mount and parent IDs cross exec. The child obtains the path from
//! its own mount table; the parent independently verifies the row again.
use super::{Cancellable, Result, probe};
use crate::StorageError;
use gio::prelude::*;
use hics_fm_vfs::child_guard::{Kill, clean_descriptors};
use rustix::io::Errno;
use rustix::process::{Pid, Signal};
use std::{
    path::Path,
    process::{Command, ExitCode, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

const FLAG: &str = "--hics-mounted-read-probe";
static REGISTERED: AtomicBool = AtomicBool::new(false);
static CHILDREN: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);

// Distinct from ordinary host success/failure, including an unrecognised flag.
const OPENED: u8 = 40;
const CHANGED: u8 = 41;
const STALE: u8 = 42;
const NOTCONN: u8 = 43;
const IO: u8 = 44;
const DENIED: u8 = 45;
const FAILED: u8 = 46;

enum Event {
    Started(Kill),
    Finished(i32),
    Failed,
    Cancelled,
}

fn inspect(id: u64) -> Result<u8> {
    let table = hics_fm_vfs::mounts::mountinfo_bytes().map_err(|_| StorageError::Unavailable)?;
    let wanted = id.to_string();
    for row in table.split(|byte| *byte == b'\n').filter_map(super::entry) {
        if row["id"].as_str() != Some(&wanted) {
            continue;
        }
        let text = row["uri"].as_str().ok_or(StorageError::Invalid)?;
        let uri = hics_fm_core::Uri::parse(text).map_err(|_| StorageError::Invalid)?;
        use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
        return Ok(match probe(Path::new(OsStr::from_bytes(uri.local_bytes())), id) {
            Ok(true) => OPENED,
            Ok(false) => CHANGED,
            Err(Errno::STALE) => STALE,
            Err(Errno::NOTCONN) => NOTCONN,
            Err(Errno::IO) => IO,
            Err(Errno::PERM | Errno::ACCESS) => DENIED,
            Err(_) => CHANGED,
        });
    }
    Ok(CHANGED)
}

/// Call once at startup, before Qt or Tokio. Return immediately on worker entry.
/// Embedders without this dispatch cannot safely re-execute themselves.
#[must_use]
pub fn mounted_probe_process() -> Option<ExitCode> {
    let mut args = std::env::args_os().skip(1);
    let flag = args.next();
    if flag.as_deref() == Some(std::ffi::OsStr::new(crate::gio_worker::FLAG)) {
        return Some(crate::gio_worker::entry(args));
    }
    if flag.as_deref() != Some(std::ffi::OsStr::new(FLAG)) {
        REGISTERED.store(true, Ordering::Release);
        return None;
    }
    let id = args.next().and_then(|v| v.to_str()?.parse::<u64>().ok());
    let parent = args
        .next()
        .and_then(|v| v.to_str()?.parse::<i32>().ok())
        .filter(|n| *n > 0)
        .and_then(Pid::from_raw);
    // Arm before checking PPID so a parent exit cannot strand a blocked reader.
    if rustix::process::set_parent_process_death_signal(Some(Signal::KILL)).is_err()
        || parent.is_none()
        || rustix::process::getppid() != parent
        || !clean_descriptors().unwrap_or(false)
    {
        return Some(ExitCode::from(FAILED));
    }
    let code = id.filter(|_| args.next().is_none()).and_then(|n| inspect(n).ok());
    Some(ExitCode::from(code.unwrap_or(FAILED)))
}

fn reap(mut cmd: Command, tx: mpsc::Sender<Event>, _slot: tokio::sync::SemaphorePermit<'static>) {
    let Ok(mut child) = cmd.spawn() else {
        let _sent = tx.send(Event::Failed);
        return;
    };
    match Kill::arm(&child) {
        Ok(guard) => {
            // A disconnected receiver drops the guard immediately.
            let _sent = tx.send(Event::Started(guard));
        },
        Err(_) => {
            let _sent = tx.send(Event::Failed);
            if let Err(error) = child.kill() {
                tracing::warn!(target:"hics_files", component="mount_probe", kind=?error.kind(), "worker termination failed");
            }
            let _reaped = child.wait();
            return;
        },
    }
    let event =
        child.wait().ok().and_then(|status| status.code()).map_or(Event::Failed, Event::Finished);
    let _sent = tx.send(event);
}

fn accept_exit(code: i32, cancel: &Cancellable, elapsed: Duration, limit: Duration) -> Result<i32> {
    if cancel.is_cancelled() {
        Err(StorageError::Cancelled)
    } else if elapsed >= limit {
        Err(StorageError::Timeout)
    } else {
        Ok(code)
    }
}

pub(crate) fn registered() -> bool {
    REGISTERED.load(Ordering::Acquire)
}

pub(crate) fn supervise(cmd: Command, cancel: &Cancellable, limit: Duration) -> Result<i32> {
    let started = Instant::now();
    if cancel.is_cancelled() {
        return Err(StorageError::Cancelled);
    }
    let permit = CHILDREN.try_acquire().map_err(|_| StorageError::Busy)?;
    let (tx, rx) = mpsc::channel();
    let stop = tx.clone();
    // Establish the waiter and reserve its budget before spawning. Even a
    // kernel D-state child keeps this slot until wait actually reaps it.
    std::thread::Builder::new()
        .name("mount-reaper".into())
        .spawn(move || reap(cmd, tx, permit))
        .map_err(|_| StorageError::Unavailable)?;
    let hook = cancel.connect_cancelled(move |_| {
        let _sent = stop.send(Event::Cancelled);
    });
    let mut guard = None;
    let result = loop {
        match rx.recv_timeout(limit.saturating_sub(started.elapsed())) {
            Ok(Event::Started(kill)) => guard = Some(kill),
            Ok(Event::Finished(code)) => break accept_exit(code, cancel, started.elapsed(), limit),
            Ok(Event::Failed) => break Err(StorageError::Unavailable),
            Ok(Event::Cancelled) => break Err(StorageError::Cancelled),
            Err(mpsc::RecvTimeoutError::Timeout) => break Err(StorageError::Timeout),
            Err(mpsc::RecvTimeoutError::Disconnected) => break Err(StorageError::Unavailable),
        }
    };
    drop(guard);
    if let Some(hook) = hook {
        cancel.disconnect_cancelled(hook);
    }
    result
}

pub(super) fn run(id: u64, cancel: &Cancellable) -> Result<rustix::io::Result<bool>> {
    if !REGISTERED.load(Ordering::Acquire) {
        return Err(StorageError::Unavailable);
    }
    let mut cmd = Command::new("/proc/self/exe");
    cmd.arg(FLAG)
        .arg(id.to_string())
        .arg(std::process::id().to_string())
        .current_dir("/")
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    Ok(match supervise(cmd, cancel, Duration::from_secs(30))? {
        n if n == i32::from(OPENED) => Ok(true),
        n if n == i32::from(CHANGED) => Ok(false),
        n if n == i32::from(STALE) => Err(Errno::STALE),
        n if n == i32::from(NOTCONN) => Err(Errno::NOTCONN),
        n if n == i32::from(IO) => Err(Errno::IO),
        n if n == i32::from(DENIED) => Err(Errno::ACCESS),
        _ => return Err(StorageError::Unavailable),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        os::{fd::OwnedFd, unix::net::UnixStream},
    };

    // Both watchdog tests reclaim the entire process budget.
    static BUDGET_TEST: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    #[test]
    fn completion_loses_to_cancellation_or_expiry() {
        let token = Cancellable::new();
        let limit = Duration::from_secs(4);
        let done = i32::from(OPENED);
        assert_eq!(
            accept_exit(done, &token, limit, limit),
            Err(StorageError::Timeout),
            "accepted expired response"
        );
        token.cancel();
        assert_eq!(
            accept_exit(done, &token, Duration::ZERO, limit),
            Err(StorageError::Cancelled),
            "late success superseded cancellation"
        );
    }

    #[test]
    fn unexpected_open_descriptor_refuses_worker_entry() -> std::io::Result<()> {
        let _foreign = std::fs::File::open("/dev/null")?;
        assert!(!clean_descriptors()?, "foreign descriptor was allowed");
        Ok(())
    }

    #[tokio::test]
    async fn cancellation_stops_running_reader_and_returns_budget()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let _serial = BUDGET_TEST.lock().await;
        let (mut peer, input) = UnixStream::pair()?;
        let wait = Duration::from_secs(2);
        peer.set_read_timeout(Some(wait))?;
        let mut cmd = Command::new("/usr/bin/cat");
        cmd.env_clear()
            .stdout(Stdio::from(OwnedFd::from(input.try_clone()?)))
            .stdin(Stdio::from(OwnedFd::from(input)))
            .stderr(Stdio::null());
        let token = Cancellable::new();
        std::thread::scope(|scope| -> std::io::Result<()> {
            let worker = scope.spawn(|| supervise(cmd, &token, Duration::from_secs(10)));
            // An echo proves exec and a successful read. Keep stdin open so
            // neither EOF nor the watchdog can explain a timely shutdown.
            peer.write_all(b"x")?;
            let mut echo = [0];
            peer.read_exact(&mut echo)?;
            assert_eq!(echo, *b"x");
            assert_eq!(CHILDREN.available_permits(), 3);
            token.cancel();
            assert_eq!(peer.read(&mut echo)?, 0, "cancelled reader still connected");
            let result = worker.join().map_err(|_| std::io::Error::other("supervisor panicked"))?;
            assert_eq!(result, Err(StorageError::Cancelled));
            Ok(())
        })?;
        let _all = tokio::time::timeout(wait, CHILDREN.acquire_many(4)).await??;
        Ok(())
    }

    #[tokio::test]
    async fn stall_is_killed_and_reaped_before_budget_is_returned()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let _serial = BUDGET_TEST.lock().await;
        // Keep stdin open without writing, so cat cannot finish normally.
        let (mut peer, input) = UnixStream::pair()?;
        let mut cmd = Command::new("/usr/bin/cat");
        cmd.env_clear()
            .stdin(Stdio::from(OwnedFd::from(input)))
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let token = Cancellable::new();
        let limit = Duration::from_millis(200);
        assert_eq!(
            supervise(cmd, &token, limit),
            Err(StorageError::Timeout),
            "stalled reader escaped watchdog"
        );
        peer.set_read_timeout(Some(Duration::from_secs(2)))?;
        assert_eq!(peer.read(&mut [0])?, 0, "worker retained its input");
        let all = tokio::time::timeout(Duration::from_secs(2), CHILDREN.acquire_many(4)).await??;
        assert_eq!(CHILDREN.available_permits(), 0, "unexpected free slot");
        assert_eq!(
            supervise(Command::new("/usr/bin/cat"), &token, limit),
            Err(StorageError::Busy),
            "overcommitted worker budget"
        );
        drop(all);
        token.cancel();
        assert_eq!(
            supervise(Command::new("/usr/bin/cat"), &token, limit),
            Err(StorageError::Cancelled),
            "cancelled request admitted"
        );
        Ok(())
    }
}
