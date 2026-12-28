//! Exercise the real dispatcher without a server, and separately stall a
//! substitute worker after a password challenge to test hard cancellation.
use gio::prelude::*;
use hics_fm_storage::{
    Cancellable, StorageError,
    mount_prompt::{Answer, Challenge},
    request_interactive,
};
use std::{
    io::{self, Read, Write},
    os::{fd::AsFd, unix::net::UnixStream},
    process::{Command, ExitCode, Termination},
    time::Duration,
};
use tokio::{
    sync::{Semaphore, mpsc},
    time::timeout,
};

type Test<T> = Result<T, Box<dyn std::error::Error>>;
const MODE: &str = "HICS_TEST_GIO_CASE";
const URI: &str = "sftp://127.0.0.1/";
static SLOTS: Semaphore = Semaphore::const_new(2);

fn main() -> ExitCode {
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--hics-gio-mount"))
        && matches!(std::env::var(MODE).as_deref(), Ok("stall" | "cancel" | "answer"))
    {
        return stall().report();
    }
    if let Some(code) = hics_fm_storage::mounted_probe_process() {
        return code;
    }
    run().report()
}
fn run() -> Test<()> {
    if let Ok(case) = std::env::var(MODE) {
        return tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(check(&case));
    }
    for case in ["local", "answer", "cancel", "stall"] {
        let status =
            Command::new("/proc/self/exe").env("GIO_USE_VFS", "local").env(MODE, case).status()?;
        if !status.success() {
            return Err(format!("GIO case {case} failed: {status}").into());
        }
        println!("PASS supervised GIO {case}");
    }
    Ok(())
}
fn frame(input: &mut UnixStream) -> Test<String> {
    let mut size = [0; 4];
    input.read_exact(&mut size)?;
    let len = usize::try_from(u32::from_le_bytes(size))?;
    if len > 4096 {
        return Err("invalid size".into());
    }
    let mut data = vec![0; len];
    input.read_exact(&mut data)?;
    Ok(String::from_utf8(data)?)
}
fn stall() -> Test<ExitCode> {
    rustix::process::set_parent_process_death_signal(Some(rustix::process::Signal::KILL))?;
    let mut peer = UnixStream::from(io::stdin().as_fd().try_clone_to_owned()?);
    let mut flag = [0];
    peer.read_exact(&mut flag)?;
    assert_eq!(flag, [1]);
    assert_eq!(frame(&mut peer)?, URI);
    peer.write_all(&[7])?;
    if std::env::var(MODE).as_deref() == Ok("answer") {
        peer.read_exact(&mut flag)?;
        assert_eq!(flag, [1]);
        if frame(&mut peer)? != "lab" || frame(&mut peer)? != "fixture" {
            return Err("answer mismatch".into());
        }
        peer.write_all(&[9])?;
        peer.write_all(&6u32.to_le_bytes())?;
        peer.write_all(b"signIn")?;
        peer.write_all(&14u32.to_le_bytes())?;
        return Ok(ExitCode::from(47));
    }
    // No poll of the socket or cancellation token. Closing the pipe cannot
    // release this worker. The supervisor must terminate it.
    loop {
        std::thread::park();
    }
}
fn has_child() -> io::Result<bool> {
    for task in std::fs::read_dir("/proc/self/task")? {
        match std::fs::read_to_string(task?.path().join("children")) {
            Ok(s) if !s.trim().is_empty() => return Ok(true),
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {},
        }
    }
    Ok(false)
}
async fn check(case: &str) -> Test<()> {
    let token = Cancellable::new();
    let (tx, mut rx) = mpsc::channel::<Challenge>(1);
    let job = request_interactive("connect", URI, token.clone(), &SLOTS, Some(tx));
    if case == "local" {
        assert_eq!(job.await, Err(StorageError::Unsupported));
        return Ok(());
    }
    let handle = tokio::spawn(hics_fm_storage::protocol::diagnosed(job));
    let c = timeout(Duration::from_secs(3), rx.recv()).await?.ok_or("no challenge")?;
    assert!(c.username && c.domain && c.password);
    assert!(has_child()?);
    if case == "answer" {
        c.reply
            .send(Answer {
                user: "lab".into(),
                password: zeroize::Zeroizing::new("fixture".into()),
            })
            .map_err(|_| "reply dropped")?;
        let (code, cause) = timeout(Duration::from_secs(3), handle).await??;
        assert_eq!(code, Err(StorageError::SignIn));
        assert!(matches!(
            cause,
            Some(hics_fm_vfs::VfsError::Protocol { scheme: "GIO", reason: 14 })
        ));
    } else {
        let (seconds, expected) = if case == "cancel" {
            token.cancel();
            (2, StorageError::Cancelled)
        } else {
            (33, StorageError::Timeout)
        };
        let (result, _) = timeout(Duration::from_secs(seconds), handle).await??;
        assert_eq!(result, Err(expected));
        drop(c);
    }
    timeout(Duration::from_secs(2), async {
        let _both = SLOTS.acquire_many(2).await?;
        while has_child()? {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        Ok::<(), Box<dyn std::error::Error>>(())
    })
    .await??;
    Ok(())
}
