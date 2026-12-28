//! A single private datagram carries the raw absolute name. The child
//! resolves it using the same read-only namespace policy as a local open.
use super::{CHILDREN, launch, receive_descriptor, send_descriptor};
use hics_fm_core::Uri;
use hics_fm_vfs::{OpContext, VfsError};
use std::{
    fs::File,
    io::{self, Write},
    os::{fd::OwnedFd, unix::net::UnixDatagram},
    process::Stdio,
};

pub(super) const TREE_ROOT: &str = "--hics-mounted-tree-root";
pub(super) const TREE_CHILD: &str = "--hics-mounted-tree-child";
pub(super) const LIST: &str = "--hics-mounted-list-open";
pub(super) const GUARDED: &str = "--hics-mounted-list-guarded";
pub(super) const OPEN: &str = "--hics-mounted-open";

pub(super) fn receive_name(input: &io::Stdin) -> io::Result<Vec<u8>> {
    let mut bytes = vec![0; 4096];
    receive_packet(input, &mut bytes)?;
    if bytes.len() >= 4096 || !bytes.starts_with(b"/") || bytes.contains(&0) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(bytes)
}

pub(super) fn receive_packet(input: &io::Stdin, bytes: &mut Vec<u8>) -> io::Result<()> {
    use rustix::net::{RecvAncillaryBuffer, RecvFlags, ReturnFlags, SocketType, recvmsg, sockopt};
    let peer = sockopt::socket_peercred(input)?;
    if sockopt::socket_type(input)? != SocketType::DGRAM
        || Some(peer.pid) != rustix::process::getppid()
        || peer.uid != rustix::process::getuid()
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }

    let packet = recvmsg(
        input,
        &mut [io::IoSliceMut::new(bytes)],
        &mut RecvAncillaryBuffer::new(&mut []),
        RecvFlags::DONTWAIT,
    )?;
    if packet.flags.intersects(ReturnFlags::CTRUNC | ReturnFlags::TRUNC) || packet.bytes == 0 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    bytes.truncate(packet.bytes);
    Ok(())
}

pub(super) fn serve_open(
    operation: &str,
    input: &io::Stdin,
    output: &mut impl Write,
) -> io::Result<()> {
    let name = if operation == TREE_CHILD {
        let mut bytes = vec![0; 4096];
        receive_packet(input, &mut bytes)?;
        if bytes.len() >= 4096
            || bytes.starts_with(b"/")
            || bytes.contains(&0)
            || bytes.split(|c| *c == b'/').any(|part| part == b"..")
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        bytes
    } else {
        receive_name(input)?
    };
    let opened = match operation {
        OPEN => crate::handle::open_file(&name),
        LIST => crate::namespace::entry(&name, libc::O_RDONLY | libc::O_DIRECTORY),
        TREE_CHILD => {
            use rustix::fs::{Mode, OFlags, ResolveFlags};
            use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
            let root = receive_descriptor(input)?;
            crate::namespace::confined(
                &root,
                OsStr::from_bytes(&name),
                OFlags::RDONLY | OFlags::DIRECTORY,
                Mode::empty(),
                ResolveFlags::NO_XDEV | ResolveFlags::NO_SYMLINKS,
            )
            .map(File::from)
            .map_err(io::Error::from)
        },
        GUARDED | TREE_ROOT => {
            // A trailing separator otherwise makes the link an intermediate component.
            let end = name.iter().rposition(|b| *b != b'/').map_or(1, |i| i + 1);
            crate::namespace::entry(
                &name[..end],
                (if operation == TREE_ROOT { libc::O_PATH } else { libc::O_RDONLY })
                    | libc::O_DIRECTORY
                    | libc::O_NOFOLLOW,
            )
        },
        _ => return Err(io::ErrorKind::InvalidInput.into()),
    };
    let errno = match opened {
        Ok(file) => {
            send_descriptor(input, &file)?;
            0
        },
        Err(error) => error.raw_os_error().unwrap_or(libc::EIO),
    };
    output.write_all(&errno.to_le_bytes())?;
    output.flush()
}

pub(super) fn channel(path: &[u8]) -> io::Result<(UnixDatagram, Stdio)> {
    if path.len() >= 4096 {
        return Err(io::Error::from_raw_os_error(libc::ENAMETOOLONG));
    }
    let (parent, child) = UnixDatagram::pair()?;
    parent.set_nonblocking(true)?;
    if parent.send(path)? != path.len() {
        return Err(io::ErrorKind::WriteZero.into());
    }
    Ok((parent, Stdio::from(OwnedFd::from(child))))
}

async fn acquire(
    operation: &'static str,
    path: &[u8],
    anchor: Option<(&File, &[u8])>,
) -> io::Result<File> {
    let permit = CHILDREN.acquire().await.map_err(|_| io::ErrorKind::Interrupted)?;
    let (parent, child) = channel(anchor.map_or(path, |(_, name)| name))?;
    if let Some((root, _)) = anchor {
        send_descriptor(&parent, root)?;
    }
    launch(permit, operation, 0, 0, move || Ok(child)).await?;
    receive_descriptor(&parent).map(File::from)
}

pub(crate) async fn open_remote(uri: &Uri, cx: &OpContext) -> Result<File, VfsError> {
    bounded_open(OPEN, uri, cx, None).await
}

pub(crate) fn list_remote(uri: &Uri, guarded: bool, cx: &OpContext) -> Result<File, VfsError> {
    let runtime = tokio::runtime::Handle::try_current()
        .map_err(|e| VfsError::worker_failure("mounted.list.open", e))?;
    let cx = crate::handle::bounded(cx.child());
    runtime.block_on(bounded_open(if guarded { GUARDED } else { LIST }, uri, &cx, None))
}

pub(crate) async fn pin_tree(
    uri: &Uri,
    cx: &OpContext,
) -> Result<(std::sync::Arc<File>, usize), VfsError> {
    let cx = crate::handle::bounded(cx.child());
    let bytes = uri.local_bytes();
    let len = bytes.iter().rposition(|b| *b != b'/').map_or(1, |i| i + 1);
    let target = uri.clone();
    let pin = crate::blocking::run_read(cx.child(), move |_| {
        if super::isolate(std::slice::from_ref(&target)) {
            return Ok(None);
        }
        let path = target
            .local_bytes()
            .get(..len)
            .ok_or_else(|| VfsError::InvalidInput("invalid root path".into()))?;
        crate::namespace::local_entry(path, libc::O_PATH | libc::O_DIRECTORY | libc::O_NOFOLLOW)
            .map_err(|e| VfsError::from_io(e, &target))
    })
    .await?;
    let file = match pin {
        Some(file) => file,
        None => bounded_open(TREE_ROOT, uri, &cx, None).await?,
    };
    Ok((std::sync::Arc::new(file), len))
}

pub(crate) fn list_relative(
    uri: &Uri,
    root: &File,
    relative: &[u8],
    cx: &OpContext,
) -> Result<File, VfsError> {
    let runtime = tokio::runtime::Handle::try_current()
        .map_err(|e| VfsError::worker_failure("mounted.tree.open", e))?;
    let cx = crate::handle::bounded(cx.child());
    runtime.block_on(bounded_open(TREE_CHILD, uri, &cx, Some((root, relative))))
}

async fn bounded_open(
    operation: &'static str,
    uri: &Uri,
    cx: &OpContext,
    anchor: Option<(&File, &[u8])>,
) -> Result<File, VfsError> {
    cx.check()?;
    let deadline =
        cx.deadline.ok_or_else(|| VfsError::InvalidInput("missing open deadline".into()))?;
    tokio::select! {
        biased;
        () = cx.cancellation.cancelled() => Err(VfsError::Cancelled),
        () = tokio::time::sleep_until(deadline.into()) => Err(VfsError::Timeout),
        result = acquire(operation, uri.local_bytes(),anchor) => {
            cx.check()?;
            result.map_err(|e| if operation == OPEN {
                crate::handle::open_error(e, uri)
            } else {
                VfsError::from_io(e, uri)
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::MetadataExt;

    #[test]
    fn rights_keep_the_open_inode_after_replacement() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("entry");
        std::fs::write(&path, b"old")?;
        let (writer, reader) = UnixDatagram::pair()?;
        let original = crate::handle::open_file(path.as_os_str().as_encoded_bytes())?;
        let inode = original.metadata()?.ino();
        send_descriptor(&writer, &original)?;
        drop(original);
        std::fs::remove_file(&path)?;
        std::fs::write(&path, b"new")?;
        let held = File::from(receive_descriptor(&reader)?);
        assert_eq!(held.metadata()?.ino(), inode);
        assert_ne!(std::fs::metadata(path)?.ino(), inode);
        Ok(())
    }

    #[tokio::test]
    async fn cancellation_and_expiry_precede_dispatch() -> Result<(), Box<dyn std::error::Error>> {
        let uri = Uri::parse("file:///never-open")?;
        let mut cx = OpContext::new(hics_fm_core::DirGeneration(1));
        cx.deadline = Some(std::time::Instant::now());
        assert!(
            matches!(open_remote(&uri, &cx).await, Err(VfsError::Timeout)),
            "an expired open request must return Timeout before dispatch"
        );
        let cx = crate::handle::bounded(OpContext::new(hics_fm_core::DirGeneration(2)));
        cx.cancellation.cancel();
        assert!(
            matches!(open_remote(&uri, &cx).await, Err(VfsError::Cancelled)),
            "a cancelled open request must return Cancelled before dispatch"
        );
        Ok(())
    }
}
