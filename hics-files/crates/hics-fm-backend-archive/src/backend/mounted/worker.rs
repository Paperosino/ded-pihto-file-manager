//! Single private request per child. A stream keeps the original descriptor
//! until its client disconnects. The client must explicitly request finish.
use super::*;
fn send(socket: &mut UnixStream, bytes: &[u8]) -> Response<()> {
    let n = u32::try_from(bytes.len()).map_err(|_| invalid())?;
    socket.write_all(&n.to_be_bytes()).map_err(channel)?;
    socket.write_all(bytes).map_err(channel)
}
fn number(socket: &mut UnixStream) -> Response<u32> {
    let mut bytes = [0; 4];
    socket.read_exact(&mut bytes).map_err(channel)?;
    Ok(u32::from_be_bytes(bytes))
}
fn serve(socket: &mut UnixStream, op: &str) -> Response<()> {
    let len = usize::try_from(number(socket)?).map_err(|_| invalid())?;
    if len > LIMIT {
        return Err(invalid());
    }
    let mut input = vec![0; len];
    socket.read_exact(&mut input).map_err(channel)?;
    let (depth, chunk, text): (usize, usize, String) =
        serde_json::from_slice(&input).map_err(|_| invalid())?;
    let b = ArchiveBackend::with_limits(depth, chunk)?;
    let u = Uri::parse(&text).map_err(|_| invalid())?;
    let c = OpContext::new(hics_fm_core::DirGeneration(1));
    match op {
        "stat" => {
            let stat = b.member_stat(&u, &c)?;
            let kind = match stat.kind {
                EntryKind::Directory => 1,
                EntryKind::Special => 2,
                EntryKind::File => 3,
                _ => return Err(invalid()),
            };
            send(
                socket,
                &serde_json::to_vec(&(kind, stat.size, stat.mtime.map(|t| t.sec)))
                    .map_err(|_| invalid())?,
            )
        },
        "list" => {
            let (key, entries) = b.list_entries(&u, &b.address(&u, "list")?, &c)?;
            send(socket, key.as_bytes())?;
            for e in entries {
                let row = (
                    e.name.as_bytes(),
                    e.label,
                    e.truncated,
                    e.uncertain,
                    matches!(e.encoding, "IBM866" | "windows-1251"),
                    e.directory,
                    e.special,
                    e.modified,
                    e.size,
                );
                send(socket, &serde_json::to_vec(&row).map_err(|_| invalid())?)?;
            }
            send(socket, &[])
        },
        "open_read" => send(socket, &b.open_bytes(&u, &c, "open_read")?.0),
        "open_stream_source" => {
            let (mut stream, identity, _) = b.declare(&u, &c)?;
            send(socket, &serde_json::to_vec(&identity).map_err(|_| invalid())?)?;
            loop {
                let n = number(socket)?;
                if n == 0 {
                    let verified = stream
                        .finish_verification(&c)
                        .map_err(|e| map_error(e, &u, "open_stream_source"))?;
                    send(socket, &serde_json::to_vec(&verified).map_err(|_| invalid())?)?;
                } else {
                    let bytes = stream
                        .read_next_chunk(n, &c)
                        .map_err(|e| map_error(e, &u, "open_stream_source"))?;
                    send(socket, &bytes)?;
                }
            }
        },
        _ => Err(invalid()),
    }
}

pub(super) fn wire_code(error: VfsError) -> i32 {
    match error {
        VfsError::ReadOnly { .. } => libc::EROFS,
        VfsError::NameTooLong { .. } => libc::ENAMETOOLONG,
        VfsError::Unsupported { op: "solid_over_limit", scheme: "archive" } => SOLID_OVER_LIMIT,
        VfsError::Unsupported { op: "read_rar", scheme: "archive" } => RAR_DISABLED,
        VfsError::NotFound { .. } => libc::ENOENT,
        VfsError::PermissionDenied { .. } => libc::EACCES,
        VfsError::Io { source, .. } => source.raw_os_error().unwrap_or(libc::EIO),
        VfsError::Unsupported { .. } => -1,
        VfsError::Cancelled => -2,
        VfsError::Timeout => -3,
        _ => 0,
    }
}

fn run() -> io::Result<()> {
    let mut socket = UnixStream::from(io::stdin().as_fd().try_clone_to_owned()?);
    socket.peer_addr()?;
    let op = std::env::args_os().nth(2).ok_or(io::ErrorKind::InvalidInput)?;
    if let Err(error) = serve(&mut socket, op.to_str().ok_or(io::ErrorKind::InvalidInput)?) {
        let code = wire_code(error);
        socket.write_all(&HEADER.to_be_bytes())?;
        socket.write_all(&code.to_be_bytes())?;
    }
    Ok(())
}
pub(crate) fn process() -> Option<bool> {
    (std::env::args_os().nth(1).as_deref() == Some(OsStr::new(FLAG))).then(|| run().is_ok())
}
