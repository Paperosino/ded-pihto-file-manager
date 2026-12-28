//! GVfs may ignore GCancellable in a provider or in a synchronous query_info.
//! Keep admission, prompts and telemetry in the caller. Only the child enters GIO.
//! The private socket is duplex: neither addresses nor answers appear in argv.
use crate::{
    Cancellable, Result, StorageError,
    mount_prompt::{Answer, Challenge},
    protocol,
    shares::isolated,
};
use gio::prelude::*;
use hics_fm_vfs::{VfsError, child_guard::clean_descriptors};
use rustix::{
    net::{SocketType, sockopt},
    process::{self, Signal},
};
use serde_json::{Value, json};
use std::{
    io::{self, Read, Write},
    net::Shutdown,
    os::{
        fd::{AsFd, OwnedFd},
        unix::net::UnixStream,
    },
    process::{Command, ExitCode, Stdio},
    time::Duration,
};
use tokio::sync::{mpsc, oneshot};
use zeroize::Zeroizing;

pub(crate) const FLAG: &str = "--hics-gio-mount";
const DONE: u8 = 47;
const OPEN: u8 = 8;
const ERROR: u8 = 9;
const MAX: usize = 65536;

fn write_field(out: &mut impl Write, value: &str) -> io::Result<()> {
    if value.len() > MAX || value.contains('\0') {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let len = u32::try_from(value.len()).map_err(|_| io::ErrorKind::InvalidInput)?;
    out.write_all(&len.to_le_bytes())?;
    out.write_all(value.as_bytes())
}
fn number(input: &mut impl Read) -> io::Result<u32> {
    let mut bytes = [0; 4];
    input.read_exact(&mut bytes)?;
    Ok(u32::from_le_bytes(bytes))
}
fn field(input: &mut impl Read) -> io::Result<String> {
    let size = usize::try_from(number(input)?).map_err(|_| io::ErrorKind::InvalidData)?;
    if size > MAX {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = Zeroizing::new(vec![0; size]);
    input.read_exact(&mut bytes)?;
    if bytes.contains(&0) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(std::str::from_utf8(&bytes).map_err(|_| io::ErrorKind::InvalidData)?.to_owned())
}
fn byte(input: &mut impl Read) -> io::Result<u8> {
    let mut b = [0];
    input.read_exact(&mut b)?;
    Ok(b[0])
}

// Runs only in the killable worker. Zeroize even a partially read password.
pub(super) fn ask(mut socket: &UnixStream, c: Challenge) -> io::Result<()> {
    let flags = u8::from(c.username) | (u8::from(c.password) << 1) | (u8::from(c.domain) << 2);
    socket.write_all(&[flags])?;
    match byte(&mut socket)? {
        0 => Ok(()), // dropping reply makes the operation answer Aborted
        1 => {
            let answer =
                Answer { user: field(&mut socket)?, password: Zeroizing::new(field(&mut socket)?) };
            c.reply.send(answer).map_err(|_| io::ErrorKind::BrokenPipe.into())
        },
        _ => Err(io::ErrorKind::InvalidData.into()),
    }
}

fn relay(
    mut socket: UnixStream,
    prompt: Option<mpsc::Sender<Challenge>>,
    stop: &Cancellable,
) -> io::Result<Result<Value>> {
    loop {
        match byte(&mut socket)? {
            OPEN => {
                let uri = field(&mut socket)?;
                if !uri.starts_with("file:///") || hics_fm_core::Uri::parse(&uri).is_err() {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                return Ok(Ok(json!({"open":uri})));
            },
            ERROR => {
                let code = StorageError::from_code(&field(&mut socket)?)
                    .ok_or(io::ErrorKind::InvalidData)?;
                let reason = number(&mut socket)?;
                return Ok(Err(if reason == u32::MAX {
                    code
                } else {
                    protocol::status("GIO", reason, code)
                }));
            },
            flags @ 1..=7 => {
                let tx = prompt.as_ref().ok_or(io::ErrorKind::InvalidData)?;
                let (reply, answer) = oneshot::channel();
                let challenge = Challenge {
                    username: flags & 1 != 0,
                    password: flags & 2 != 0,
                    domain: flags & 4 != 0,
                    reply,
                };
                let response = if tx.try_send(challenge).is_ok() {
                    futures::executor::block_on(async {
                        tokio::select! {
                            biased;
                            _=stop.future()=>None,
                            result=answer=>result.ok(),
                        }
                    })
                } else {
                    None
                };
                if let Some(answer) = response.filter(|a| {
                    a.user.len() <= MAX
                        && !a.user.contains('\0')
                        && a.password.len() <= MAX
                        && !a.password.contains('\0')
                }) {
                    socket.write_all(&[1])?;
                    write_field(&mut socket, &answer.user)?;
                    write_field(
                        &mut socket,
                        if flags & 2 != 0 { answer.password.as_str() } else { "" },
                    )?;
                } else {
                    socket.write_all(&[0])?;
                }
            },
            _ => return Err(io::ErrorKind::InvalidData.into()),
        }
    }
}

pub(super) fn run(
    text: &str,
    scheme: &str,
    cancel: &Cancellable,
    prompt: Option<mpsc::Sender<Challenge>>,
) -> Result<Value> {
    if !isolated::registered() {
        return Err(StorageError::Unavailable);
    }
    let limit = Duration::from_secs(if scheme == "mtp" { 4 } else { 30 });
    let (mut socket, worker) = UnixStream::pair().map_err(|_| StorageError::Unavailable)?;
    let mut cmd = Command::new("/proc/self/exe");
    cmd.arg(FLAG)
        .arg(std::process::id().to_string())
        .current_dir("/")
        .stdin(Stdio::from(OwnedFd::from(worker)))
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // Request is validated by network_with, MTP or NFS before entering here.
    if text.len() > 4096 {
        return Err(StorageError::Invalid);
    }
    socket
        .write_all(&[u8::from(prompt.is_some())])
        .and_then(|()| write_field(&mut socket, text))
        .map_err(|_| StorageError::Unavailable)?;
    let channel = socket.try_clone().map_err(|_| StorageError::Unavailable)?;
    let stop = Cancellable::new();
    let token = stop.clone();
    let reader = std::thread::Builder::new()
        .name("gio-prompt".into())
        .spawn(protocol::worker(move || relay(channel, prompt, &token)))
        .map_err(|_| StorageError::Unavailable)?;
    let status = isolated::supervise(cmd, cancel, limit);
    // Wake both a pending UI response and any socket I/O, even if a killed
    // worker has not yet been reaped. Successful workers send a complete frame.
    stop.cancel();
    if status != Ok(i32::from(DONE)) {
        let _shutdown = socket.shutdown(Shutdown::Both);
    }
    let result = reader.join().map_err(|_| StorageError::Unavailable)?;
    if status? != i32::from(DONE) {
        return Err(StorageError::Unavailable);
    }
    result.map_err(|_| StorageError::Unavailable)?
}

pub(crate) fn entry(mut args: impl Iterator<Item = std::ffi::OsString>) -> ExitCode {
    let parent = args
        .next()
        .and_then(|s| s.to_str()?.parse::<i32>().ok())
        .filter(|n| *n > 0)
        .and_then(process::Pid::from_raw);
    if args.next().is_some()
        || parent.is_none()
        || process::set_parent_process_death_signal(Some(Signal::KILL)).is_err()
        || process::getppid() != parent
        || !clean_descriptors().unwrap_or(false)
        || serve().is_err()
    {
        return ExitCode::FAILURE;
    }
    ExitCode::from(DONE)
}

fn serve() -> io::Result<()> {
    let stdin = io::stdin();
    let peer = sockopt::socket_peercred(&stdin)?;
    if sockopt::socket_type(&stdin)? != SocketType::STREAM
        || Some(peer.pid) != process::getppid()
        || peer.uid != process::getuid()
    {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let mut socket = UnixStream::from(stdin.as_fd().try_clone_to_owned()?);
    let interactive = byte(&mut socket)?;
    let text = field(&mut socket)?;
    let (scheme, _) = text.split_once("://").ok_or(io::ErrorKind::InvalidData)?;
    let scheme = scheme.to_ascii_lowercase();
    let cloud = crate::cloud(&text).map_err(|_| io::ErrorKind::InvalidData)?.is_some();
    if text.len() > 4096
        || (scheme == "nfs" && crate::shares::nfs::source(&text).is_err())
        || (!cloud && scheme != "nfs" && crate::address(&text).is_err())
        || interactive > 1
        || (interactive == 1 && cloud)
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let prompt = (interactive == 1).then(|| socket.try_clone()).transpose()?;
    let (result, cause) = futures::executor::block_on(protocol::diagnosed(async {
        crate::mount_in_worker(&text, &scheme, &Cancellable::new(), prompt)
    }));
    match result {
        Ok(value) => {
            let uri = value["open"].as_str().ok_or(io::ErrorKind::InvalidData)?;
            socket.write_all(&[OPEN])?;
            write_field(&mut socket, uri)
        },
        Err(code) => {
            let reason = match cause {
                Some(VfsError::Protocol { scheme: "GIO", reason }) => reason,
                _ => u32::MAX,
            };
            socket.write_all(&[ERROR])?;
            write_field(&mut socket, code.code())?;
            socket.write_all(&reason.to_le_bytes())
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_bad_frames_before_asking_or_opening() -> io::Result<()> {
        for bytes in [
            vec![1], // no interactive channel
            vec![0],
            vec![OPEN, 3, 0, 0, 0, b'x', b'y', b'z'],
            vec![OPEN, 1, 0, 1, 0], // 65537
            vec![OPEN, 1, 0, 0, 0, 0],
            vec![OPEN, 1, 0, 0, 0, 255],
            vec![ERROR, 1, 0, 0, 0, b'x'],
        ] {
            let (mut child, host) = UnixStream::pair()?;
            child.write_all(&bytes)?;
            child.shutdown(Shutdown::Write)?;
            assert!(
                matches!(relay(host,None,&Cancellable::new()),Err(e) if e.kind()==io::ErrorKind::InvalidData),
                "malformed GIO frame was not rejected as InvalidData"
            );
        }
        Ok(())
    }

    #[test]
    fn abort_and_retry_keep_credentials_per_challenge() -> io::Result<()> {
        let (child, host) = UnixStream::pair()?;
        let limit = Duration::from_secs(2);
        child.set_read_timeout(Some(limit))?;
        host.set_read_timeout(Some(limit))?;
        let (tx, mut rx) = mpsc::channel::<Challenge>(1);
        let relay = std::thread::spawn(move || relay(host, Some(tx), &Cancellable::new()));
        let answers = std::thread::spawn(move || {
            drop(rx.blocking_recv());
            if let Some(challenge) = rx.blocking_recv() {
                let _sent = challenge.reply.send(Answer {
                    user: "test".into(),
                    password: Zeroizing::new("not-requested".into()),
                });
            }
        });
        for aborted in [true, false] {
            let (reply, rx) = oneshot::channel();
            ask(&child, Challenge { username: true, password: false, domain: false, reply })?;
            let result = rx.blocking_recv();
            if aborted {
                assert!(result.is_err(), "aborted challenge received credentials");
            } else {
                assert!(
                    result.is_ok_and(|a| a.user == "test" && a.password.is_empty()),
                    "retry lost username or forwarded an unrequested password"
                );
            }
        }
        let mut out = &child;
        out.write_all(&[OPEN])?;
        write_field(&mut out, "file:///gvfs")?;
        assert!(answers.join().is_ok(), "challenge responder panicked");
        assert!(
            matches!(relay.join(),Ok(Ok(Ok(v))) if v==json!({"open":"file:///gvfs"})),
            "relay did not return the final open URI"
        );
        Ok(())
    }
}
