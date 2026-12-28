//! A worker may die before cleaning up its private stage. Keep one bounded record
//! on a private socket, with the original objects pinned against inode reuse.
use super::{Command, File, Stdio, io, open, receive_descriptor, send_descriptor};
use std::{
    os::{fd::OwnedFd, unix::net::UnixDatagram},
    sync::OnceLock,
};

pub(super) const FLAG: &str = "--hics-mounted-reclaim";
static CHANNEL: OnceLock<(UnixDatagram, UnixDatagram)> = OnceLock::new();

pub(super) fn channel(control: &UnixDatagram) -> io::Result<UnixDatagram> {
    let (reader, writer) = UnixDatagram::pair()?;
    writer.set_nonblocking(true)?;
    send_descriptor(control, &File::from(OwnedFd::from(writer)))?;
    send_descriptor(control, &File::from(OwnedFd::from(reader.try_clone()?)))?;
    Ok(reader)
}

pub(super) fn install(input: &io::Stdin) -> io::Result<()> {
    use rustix::net::{SocketType, sockopt};
    let fd = receive_descriptor(input)?;
    let peer = sockopt::socket_peercred(&fd)?;
    if sockopt::socket_type(&fd)? != SocketType::DGRAM
        || Some(peer.pid) != rustix::process::getppid()
        || peer.uid != rustix::process::getuid()
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let writer = UnixDatagram::from(fd);
    writer.set_nonblocking(true)?;
    let reader = receive_descriptor(input)?;
    if sockopt::socket_type(&reader)? != SocketType::DGRAM
        || sockopt::socket_peercred(&reader)?.pid != peer.pid
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    CHANNEL
        .set((writer, UnixDatagram::from(reader)))
        .map_err(|_| io::ErrorKind::AlreadyExists.into())
}

pub(crate) fn record(label: &str, parent: &File, dir: &File, payload: &File) -> io::Result<()> {
    let Some((writer, _)) = CHANNEL.get() else { return Ok(()) };
    let pin = crate::namespace::opened(dir, c"data", libc::O_PATH | libc::O_NOFOLLOW, 0)?;
    use std::os::unix::fs::MetadataExt;
    let a = pin.metadata()?;
    let b = payload.metadata()?;
    if (a.dev(), a.ino()) != (b.dev(), b.ino()) || writer.send(label.as_bytes())? != label.len() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    for file in [parent, dir, &pin] {
        send_descriptor(writer, file)?;
    }
    Ok(())
}

// A size scan can refresh many roots, but writes exactly one cache at a time.
// The temporary name is reserved even before an anonymous file gets linked.
pub(crate) fn cache(label: &str, dir: &File, file: &File) -> io::Result<()> {
    let Some((writer, _)) = CHANNEL.get() else { return Ok(()) };
    if writer.send(label.as_bytes())? != label.len() {
        return Err(io::ErrorKind::WriteZero.into());
    }
    send_descriptor(writer, dir)?;
    send_descriptor(writer, file)
}

fn recover_cache(dir: &File, label: &str, file: File) -> io::Result<()> {
    use rustix::fs::{AtFlags, statat, unlinkat};
    use std::os::unix::fs::MetadataExt;
    let suffix = label
        .strip_prefix(".directorysizes.")
        .and_then(|v| v.strip_suffix(".tmp"))
        .ok_or(io::ErrorKind::InvalidData)?;
    if suffix.len() != 32 || !suffix.bytes().all(|v| v.is_ascii_hexdigit()) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let held = file.metadata()?;
    let named = match statat(dir, label, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(meta) => meta,
        Err(rustix::io::Errno::NOENT) => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    if !held.is_file()
        || held.mode() & 0o077 != 0
        || named.st_nlink != 1
        || (held.dev(), held.ino()) != (named.st_dev, named.st_ino)
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    drop(file);
    unlinkat(dir, label, AtFlags::empty()).map_err(Into::into)
}

// The reaper never reads until wait(). Discarding ancillary data closes
// the queued pins before NFS unlink, avoiding a hidden .nfs* silly rename.
pub(crate) fn release() -> io::Result<()> {
    use rustix::net::{RecvFlags, recv};
    if let Some((_, reader)) = CHANNEL.get() {
        for _ in 0..4 {
            match recv(reader, &mut [0u8; 64], RecvFlags::DONTWAIT) {
                // A failed record() may have queued only a prefix.
                Err(rustix::io::Errno::AGAIN) => break,
                result => {
                    result?;
                },
            }
        }
    }
    Ok(())
}

pub(super) fn serve(input: &io::Stdin) -> io::Result<()> {
    let mut bytes = vec![0; 64];
    open::receive_packet(input, &mut bytes)?;
    let label = String::from_utf8(bytes).map_err(|_| io::ErrorKind::InvalidData)?;
    let parent = File::from(receive_descriptor(input)?);
    let dir = File::from(receive_descriptor(input)?);
    if label.starts_with(".directorysizes.") {
        return recover_cache(&parent, &label, dir);
    }
    let payload = File::from(receive_descriptor(input)?);
    crate::copy::nfs_stage::recover(&parent, dir, label, payload)
}

// Runs only after wait(), under the original permit. The reaper never
// resolves names on the remote mount. A failed cleanup cannot publish.
pub(super) fn run(reader: UnixDatagram) -> io::Result<()> {
    use rustix::net::{RecvFlags, recv};
    let mut tag = [0; 1];
    match recv(&reader, &mut tag, RecvFlags::PEEK | RecvFlags::DONTWAIT) {
        Err(rustix::io::Errno::AGAIN) => return Ok(()),
        result => {
            result?;
        },
    }
    let mut worker = Command::new("/proc/self/exe")
        .arg(FLAG)
        .arg(std::process::id().to_string())
        .args(["0", "0"])
        .current_dir("/")
        .env_clear()
        .stdin(Stdio::from(OwnedFd::from(reader)))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let waited = crate::sys::linux::wait_readable(worker.stderr.as_ref(), 2000);
    if !matches!(worker.try_wait(), Ok(Some(_))) {
        // Child is still ours and unreaped. Closing stderr during exit may
        // precede waitability, but the cleanup has already finished then.
        if let Err(e) = worker.kill() {
            tracing::warn!(kind=?e.kind(),"could not stop stage cleanup");
        }
    }
    let status = worker.wait()?;
    waited?;
    if status.code() != Some(i32::from(super::SUCCESS)) {
        return Err(io::Error::other("stage cleanup incomplete"));
    }
    Ok(())
}
