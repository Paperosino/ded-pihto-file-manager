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

pub(super) const OPEN: &str = "--hics-mounted-open";

pub(super) fn receive_name(input: &io::Stdin) -> io::Result<Vec<u8>> {
    use rustix::net::{RecvAncillaryBuffer, RecvFlags, ReturnFlags, SocketType, recvmsg, sockopt};
    let peer = sockopt::socket_peercred(input)?;
    if sockopt::socket_type(input)? != SocketType::DGRAM
        || Some(peer.pid) != rustix::process::getppid()
        || peer.uid != rustix::process::getuid()
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut bytes = [0; 4096];
    let packet = recvmsg(
        input,
        &mut [io::IoSliceMut::new(&mut bytes)],
        &mut RecvAncillaryBuffer::new(&mut []),
        RecvFlags::DONTWAIT,
    )?;
    if packet.flags.intersects(ReturnFlags::CTRUNC | ReturnFlags::TRUNC)
        || packet.bytes >= bytes.len()
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let name = &bytes[..packet.bytes];
    if !name.starts_with(b"/") || name.contains(&0) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(name.to_vec())
}

pub(super) fn serve_open(input: &io::Stdin, output: &mut impl Write) -> io::Result<()> {
    let errno = match crate::handle::open_file(&receive_name(input)?) {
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

async fn acquire(path: &[u8]) -> io::Result<File> {
    let permit = CHILDREN.acquire().await.map_err(|_| io::ErrorKind::Interrupted)?;
    let (parent, child) = channel(path)?;
    launch(permit, OPEN, 0, 0, move || Ok(child)).await?;
    receive_descriptor(&parent).map(File::from)
}

pub(crate) async fn open_remote(uri: &Uri, cx: &OpContext) -> Result<File, VfsError> {
    cx.check()?;
    let deadline =
        cx.deadline.ok_or_else(|| VfsError::InvalidInput("missing open deadline".into()))?;
    tokio::select! {
        biased;
        () = cx.cancellation.cancelled() => Err(VfsError::Cancelled),
        () = tokio::time::sleep_until(deadline.into()) => Err(VfsError::Timeout),
        result = acquire(uri.local_bytes()) => {
            cx.check()?;
            result.map_err(|e| crate::handle::open_error(e, uri))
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
