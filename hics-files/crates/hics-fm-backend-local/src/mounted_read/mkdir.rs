//! Two-phase creation. The worker cannot create a file or directory until the caller
//! accepts its pinned parent. Once authorised, loss of a reply is ambiguous.
use super::{CHILDREN, launch_with, open, stat_wire};
use crate::mkdir::Creation;
use hics_fm_core::Uri;
use hics_fm_vfs::{LocalIdentity, OpContext, VfsError};
use std::{
    io::{self, Write},
    os::unix::net::UnixDatagram,
};

pub(super) const FLAG: &str = "--hics-mounted-mkdir";
pub(super) const FILE: &str = "--hics-mounted-create-file";
pub(super) const MAX_REPLY: usize = 64;
const READY: &[u8] = b"ready";
fn command(creation: Creation) -> (&'static str, &'static [u8]) {
    match creation {
        Creation::Directory(_) => (FLAG, b"mkdir"),
        Creation::File(_) => (FILE, b"file"),
    }
}

fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

pub(super) fn authorize(input: &io::Stdin, token: &[u8]) -> io::Result<()> {
    let peer = UnixDatagram::from(rustix::io::dup(input)?);
    peer.set_read_timeout(Some(std::time::Duration::from_secs(10)))?;
    if peer.send(READY)? != READY.len() {
        return Err(invalid());
    }
    let mut reply = [0; 6];
    let len = peer.recv(&mut reply)?;
    if reply.get(..len) != Some(token) {
        return Err(invalid());
    }
    Ok(())
}

pub(super) fn serve(
    operation: &str,
    input: &io::Stdin,
    out: &mut impl Write,
    mode: u64,
) -> io::Result<()> {
    let mode = u32::try_from(mode).map_err(|_| invalid())?;
    if mode & !0o777 != 0 {
        return Err(invalid());
    }
    let name = open::receive_name(input)?;
    let uri = Uri::from_absolute_bytes(&name).map_err(|_| invalid())?;
    let mut packet = vec![0; MAX_REPLY];
    open::receive_packet(input, &mut packet)?;
    let expected = stat_wire::get_identity(&packet)?;
    let creation = match operation {
        FLAG => Creation::Directory(expected),
        FILE => Creation::File(expected.ok_or_else(invalid)?),
        _ => return Err(invalid()),
    };
    let result = (|| {
        let (path, _) = crate::namespace::split_entry(&uri)?;
        let parent = crate::namespace::open(path, &uri)?;
        crate::mkdir::perform(uri, parent, mode, creation, || {
            authorize(input, command(creation).1)
                .map_err(|source| VfsError::Io { source, uri: None })
        })
    })();
    out.write_all(&0_i32.to_le_bytes())?;
    match result {
        Ok(id) => {
            out.write_all(&[0])?;
            out.write_all(&stat_wire::put_identity(id)?)?;
        },
        Err(VfsError::DestinationChanged { .. }) => out.write_all(&[1])?,
        Err(VfsError::Published { source, .. }) => {
            out.write_all(&[2])?;
            out.write_all(&source.raw_os_error().unwrap_or(libc::EIO).to_le_bytes())?;
        },
        Err(VfsError::NameTooLong { max, .. }) => {
            out.write_all(&[3])?;
            out.write_all(&max.unwrap_or(0).to_le_bytes())?;
        },
        Err(VfsError::InvalidInput(key)) if key == "rename.reserved_device" => {
            out.write_all(&[4])?
        },
        Err(VfsError::InvalidInput(key)) if key == "rename.forbidden_character" => {
            out.write_all(&[5])?
        },
        Err(error) => {
            let code = match error {
                VfsError::PermissionDenied { .. } => libc::EACCES,
                VfsError::NotFound { .. } => libc::ENOENT,
                VfsError::Io { source, .. }
                | VfsError::ReadOnly { source, .. }
                | VfsError::NoSpace { source, .. } => source.raw_os_error().unwrap_or(libc::EIO),
                _ => libc::EIO,
            };
            out.write_all(&[6])?;
            out.write_all(&code.to_le_bytes())?;
        },
    }
    out.flush()
}

pub(super) fn uncertain(uri: &Uri) -> VfsError {
    // Engine::ambiguous_backend_error keeps this operation pending for recovery.
    VfsError::Io {
        uri: Some(uri.clone()),
        source: io::Error::other("mounted mutation outcome unknown"),
    }
}

fn decode(
    data: &[u8],
    uri: &Uri,
    sent: bool,
    checked: bool,
) -> Result<Option<LocalIdentity>, VfsError> {
    let unknown = || uncertain(uri);
    match data {
        [0, bytes @ ..] if sent => {
            let id = stat_wire::get_identity(bytes).map_err(|_| unknown())?;
            if checked != id.is_some() {
                return Err(unknown());
            }
            Ok(id)
        },
        [1] if !sent && checked => Err(VfsError::DestinationChanged { uri: uri.clone() }),
        [tag @ (2 | 6), bytes @ ..] => {
            let code = i32::from_le_bytes(bytes.try_into().map_err(|_| unknown())?);
            if code <= 0 {
                return Err(unknown());
            }
            let source = io::Error::from_raw_os_error(code);
            if *tag == 6 {
                Err(VfsError::from_write(source, uri))
            } else if sent {
                Err(VfsError::Published { uri: uri.clone(), source })
            } else {
                Err(unknown())
            }
        },
        [3, bytes @ ..] => {
            let max = u64::from_le_bytes(bytes.try_into().map_err(|_| unknown())?);
            Err(VfsError::NameTooLong {
                uri: uri.clone(),
                max: (max != 0).then_some(max),
                source: io::Error::from_raw_os_error(libc::ENAMETOOLONG),
            })
        },
        [4] if !sent => Err(VfsError::InvalidInput("rename.reserved_device".into())),
        [5] if !sent => Err(VfsError::InvalidInput("rename.forbidden_character".into())),
        _ => Err(unknown()),
    }
}

pub(crate) async fn request(
    uri: Uri,
    mode: u32,
    creation: Creation,
    context: OpContext,
) -> Result<Option<LocalIdentity>, VfsError> {
    let (flag, token) = command(creation);
    let expected = creation.expected();
    let packet = stat_wire::put_identity(expected).map_err(|e| VfsError::from_io(e, &uri))?;
    let (data, sent) = exchange(&uri, mode, flag, token, &[packet], context).await?;
    decode(&data, &uri, sent, expected.is_some())
}

/// Shared two-phase admission. After sending the token a lost reply is ambiguous.
pub(super) async fn exchange(
    uri: &Uri,
    mode: u32,
    flag: &'static str,
    token: &[u8],
    packets: &[Vec<u8>],
    context: OpContext,
) -> Result<(Vec<u8>, bool), VfsError> {
    let cx = crate::handle::bounded(context.child());
    let deadline =
        cx.deadline.ok_or_else(|| VfsError::InvalidInput("missing mutation deadline".into()))?;
    let mut sent = false;
    let operation = async {
        let permit = CHILDREN
            .acquire()
            .await
            .map_err(|e| VfsError::worker_failure("mounted.mutation.admit", e))?;
        let map = |e| VfsError::from_io(e, uri);
        let (parent, child) = open::channel(uri.local_bytes()).map_err(map)?;
        for packet in packets {
            if parent.send(packet).map_err(map)? != packet.len() {
                return Err(map(invalid()));
            }
        }
        let recovery = (flag == super::deposit::FLAG)
            .then(|| super::reclaim::channel(&parent))
            .transpose()
            .map_err(map)?;
        let peer = tokio::net::UnixDatagram::from_std(parent).map_err(map)?;
        let limit = if matches!(
            flag,
            super::recycle::RESTORE | super::recycle::PURGE | super::deposit::FLAG
        ) {
            super::recycle::LIMIT
        } else if matches!(flag, super::access::MODE | super::access::ACL) {
            super::access::MAX_REPLY
        } else {
            MAX_REPLY
        };
        let child = launch_with(
            permit,
            flag,
            u64::from(mode),
            limit,
            move || Ok(child),
            move |pipe| super::receive(pipe, limit),
            recovery,
        );
        tokio::pin!(child);
        let mut buf = [0; 6];
        let result = tokio::select! {
            result=&mut child => result,
            reply=peer.recv(&mut buf) => {
                if buf.get(..reply.map_err(map)?) != Some(READY) {
                    return Err(map(invalid()));
                }
                cx.copy_step().await?;
                peer.writable().await.map_err(map)?;
                cx.check()?;
                if peer.try_send(token).map_err(map)? != token.len() {
                    return Err(map(invalid()));
                }
                sent = true;
                child.await
            }
        };
        let data = result.map_err(|_| uncertain(uri))?;
        Ok((data, sent))
    };
    tokio::select! {
        biased;
        result=operation => result,
        ()=cx.cancellation.cancelled()=>Err(if sent {uncertain(uri)}else{VfsError::Cancelled}),
        ()=tokio::time::sleep_until(deadline.into())=>Err(if sent {uncertain(uri)}else{VfsError::Timeout}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_inconsistent_and_truncated_commit_receipts() -> Result<(), Box<dyn std::error::Error>>
    {
        let target = Uri::parse("file:///share/new")?;
        let id = LocalIdentity {
            device_major: 1,
            device_minor: 2,
            inode: 3,
            mount_id: Some(4),
            birth: Some((5, 6)),
        };
        let mut bytes = vec![0];
        bytes.extend(stat_wire::put_identity(Some(id))?);
        assert_eq!(decode(&bytes, &target, true, true)?, Some(id));
        for n in 0..bytes.len() {
            assert!(
                matches!(decode(&bytes[..n], &target, true, true), Err(VfsError::Io { .. })),
                "truncated mkdir response accepted at byte {n}"
            );
        }
        for (sent, checked) in [(false, true), (true, false)] {
            assert!(
                matches!(decode(&bytes, &target, sent, checked), Err(VfsError::Io { .. })),
                "invalid authorisation or identity accepted"
            );
        }
        bytes.push(0);
        assert!(
            matches!(decode(&bytes, &target, true, true), Err(VfsError::Io { .. })),
            "trailing bytes in mkdir response accepted"
        );
        assert!(
            matches!(decode(&[1], &target, true, true), Err(VfsError::Io { .. })),
            "post-authorisation response claimed parent refusal"
        );
        Ok(())
    }
}
