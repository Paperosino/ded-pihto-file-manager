//! The pinned file and SQLite transaction stay in the child. Only the
//! original writer can admit the mutation and settle the journal.
use super::{Handler, Intent, MetadataRefusal, OpContext, OperationError, Outcome};
use crate::ObjectIdentity;
use hics_fm_vfs::child_guard::{Kill, clean_descriptors};
use std::{
    io::{self, ErrorKind, Read, Write},
    os::{
        fd::{AsFd, OwnedFd},
        unix::net::UnixStream,
    },
    process::{Command, ExitCode, Stdio},
};
use tokio::{
    net::UnixStream as Socket,
    sync::{Semaphore, oneshot},
};

const FLAG: &str = "--hics-mounted-annotation";
const LIMIT: usize = 8 * 1024 * 1024;
const READY: u8 = 64;
const GRANT: u8 = 95;
static CHILDREN: Semaphore = Semaphore::const_new(2);

fn refusal_code(result: Outcome) -> u8 {
    match result {
        Ok(()) => 0,
        Err(Some(MetadataRefusal::Invalid)) => 1,
        Err(Some(MetadataRefusal::Conflict)) => 2,
        Err(Some(MetadataRefusal::NfsMetadataDenied)) => 3,
        Err(Some(MetadataRefusal::Io(ErrorKind::PermissionDenied))) => 4,
        Err(Some(MetadataRefusal::Io(ErrorKind::StorageFull))) => 5,
        Err(Some(MetadataRefusal::Io(ErrorKind::ReadOnlyFilesystem))) => 6,
        Err(Some(MetadataRefusal::Io(ErrorKind::Unsupported))) => 7,
        Err(Some(MetadataRefusal::Io(ErrorKind::NotFound))) => 8,
        Err(Some(MetadataRefusal::Io(_))) => 9,
        Err(None) => 10,
    }
}
fn outcome(code: u8) -> Outcome {
    Err(Some(match code {
        0 => return Ok(()),
        1 => MetadataRefusal::Invalid,
        2 => MetadataRefusal::Conflict,
        3 => MetadataRefusal::NfsMetadataDenied,
        4 => MetadataRefusal::Io(ErrorKind::PermissionDenied),
        5 => MetadataRefusal::Io(ErrorKind::StorageFull),
        6 => MetadataRefusal::Io(ErrorKind::ReadOnlyFilesystem),
        7 => MetadataRefusal::Io(ErrorKind::Unsupported),
        8 => MetadataRefusal::Io(ErrorKind::NotFound),
        9 => MetadataRefusal::Io(ErrorKind::Other),
        _ => return Err(None),
    }))
}

pub(super) fn process(handler: Handler) -> Option<ExitCode> {
    let mut args = std::env::args_os().skip(1);
    if args.next()?.as_os_str() != FLAG {
        return None;
    }
    Some(if args.next().is_none() && serve(handler).is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

fn serve(handler: Handler) -> io::Result<()> {
    use rustix::{
        net::{SocketType, sockopt},
        process,
    };
    let stdin = io::stdin();
    let peer = sockopt::socket_peercred(&stdin)?;
    let uid = process::getuid();
    if uid.is_root()
        || uid != process::geteuid()
        || peer.uid != uid
        || Some(peer.pid) != process::getppid()
        || sockopt::socket_type(&stdin)? != SocketType::STREAM
        || !clean_descriptors()?
    {
        return Err(ErrorKind::PermissionDenied.into());
    }
    let mut socket = UnixStream::from(stdin.as_fd().try_clone_to_owned()?);
    let mut size = [0; 4];
    socket.read_exact(&mut size)?;
    let len = u32::from_be_bytes(size) as usize;
    if !(1..=LIMIT).contains(&len) {
        return Err(ErrorKind::InvalidInput.into());
    }
    let mut request = vec![0; len];
    socket.read_exact(&mut request)?;
    let mut asked = false;
    let result = handler(&request, &mut |meta| {
        if std::mem::replace(&mut asked, true) {
            return false;
        }
        let Ok(observed) = Intent::observe(meta) else { return false };
        let Ok(info) = serde_json::to_vec(&observed) else { return false };
        let Ok(len) = u8::try_from(info.len()) else { return false };
        let mut answer = [0];
        socket
            .write_all(&[READY, len])
            .and_then(|()| socket.write_all(&info))
            .and_then(|()| socket.read_exact(&mut answer))
            .is_ok()
            && answer == [GRANT]
    });
    socket.write_all(&[refusal_code(result)])
}

async fn send(socket: &Socket, mut bytes: &[u8]) -> io::Result<()> {
    while !bytes.is_empty() {
        socket.writable().await?;
        match socket.try_write(bytes) {
            Ok(0) => return Err(ErrorKind::WriteZero.into()),
            Ok(n) => bytes = &bytes[n..],
            Err(e) if e.kind() == ErrorKind::WouldBlock => {},
            Err(e) => return Err(e),
        }
    }
    Ok(())
}
async fn receive(socket: &Socket, mut bytes: &mut [u8]) -> io::Result<()> {
    while !bytes.is_empty() {
        socket.readable().await?;
        match socket.try_read(bytes) {
            Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
            Ok(n) => bytes = &mut bytes[n..],
            Err(e) if e.kind() == ErrorKind::WouldBlock => {},
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

pub(super) fn exchange(
    cx: &OpContext,
    expected: (u32, u32, u64),
    request: Vec<u8>,
    admit: &mut dyn FnMut(ObjectIdentity) -> bool,
) -> Result<Outcome, OperationError> {
    if !(1..=LIMIT).contains(&request.len()) {
        return Ok(Err(Some(MetadataRefusal::Invalid)));
    }
    let permit = CHILDREN.try_acquire().map_err(|_| OperationError::Busy)?;
    let (parent, child) = UnixStream::pair().map_err(failure)?;
    parent.set_nonblocking(true).map_err(failure)?;
    let (start, started) = oneshot::channel();
    let (finish, finished) = oneshot::channel();
    // Reserve the reaper before spawn. Its permit survives cancellation and
    // stays occupied until the kernel actually releases a blocked child.
    std::thread::Builder::new()
        .name("annotation-reap".into())
        .spawn(move || {
            let _slot = permit;
            let Ok(mut child) = Command::new("/proc/self/exe")
                .arg(FLAG)
                .stdin(Stdio::from(OwnedFd::from(child)))
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .current_dir("/")
                .spawn()
            else {
                return;
            };
            match Kill::arm(&child) {
                Ok(guard) => {
                    let _sent = start.send(guard);
                },
                Err(_) => {
                    let _killed = child.kill();
                },
            }
            let _sent = finish.send(child.wait().is_ok_and(|s| s.success()));
        })
        .map_err(failure)?;
    tokio::runtime::Handle::current()
        .block_on(super::super::wait(cx, async {
            let _guard = started.await.map_err(|_| io::Error::from(ErrorKind::BrokenPipe))?;
            let socket = Socket::from_std(parent)?;
            let size = u32::try_from(request.len()).map_err(|_| ErrorKind::InvalidInput)?;
            send(&socket, &size.to_be_bytes()).await?;
            send(&socket, &request).await?;
            let mut byte = [0];
            receive(&socket, &mut byte).await?;
            if byte == [READY] {
                receive(&socket, &mut byte).await?;
                let mut info = vec![0; usize::from(byte[0])];
                receive(&socket, &mut info).await?;
                let id: ObjectIdentity = serde_json::from_slice(&info)?;
                if (id.device_major, id.device_minor, id.inode) != expected || !admit(id) {
                    return Ok(Err(Some(MetadataRefusal::Conflict)));
                }
                if cx.check().is_err() {
                    return Ok(Err(Some(MetadataRefusal::Conflict)));
                }
                send(&socket, &[GRANT]).await?;
                receive(&socket, &mut byte).await?;
            }
            if !finished.await.unwrap_or(false) {
                return Err(ErrorKind::BrokenPipe.into());
            }
            Ok(outcome(byte[0]))
        }))?
        .map_err(failure)
}
fn failure(e: io::Error) -> OperationError {
    OperationError::Backend(hics_fm_vfs::VfsError::Io { source: e, uri: None })
}
