//! Guarded metadata writes. Re-resolve the selection after permission to write,
//! then use one verified descriptor for mutation and readback.
use super::{mkdir, open, stat_wire::Wire};
use crate::{acl_edit::PosixAcl, namespace};
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{
    AclEntry, AclKind, AclSnapshot, Follow, LocalIdentity, OpContext, PermissionChange, StatSync,
    StatxLike, VfsError,
};
use std::{fs::File, io, os::fd::AsRawFd};

pub(super) const MODE: &str = "--hics-mounted-chmod";
pub(super) const ACL: &str = "--hics-mounted-acl";
const MAX_ACL: usize = 4 + 8 * crate::sys::acl_wire::MAX_ENTRIES;
pub(super) const MAX_REPLY: usize = MAX_ACL + 64;
const FLAGS: i32 = libc::O_PATH | libc::O_NOFOLLOW;
type Guard = Option<(LocalIdentity, Option<u32>)>;

pub(crate) struct Target {
    pin: File,
    token: Option<&'static [u8]>,
}

enum Edit {
    Mode(Guard, u32, bool),
    Acl(LocalIdentity, AclKind, Vec<AclEntry>, Vec<AclEntry>),
}
enum Applied {
    Mode(PermissionChange, Option<AclSnapshot>),
    Acl(AclSnapshot),
}
impl Target {
    #[cfg(test)]
    pub(crate) fn direct(uri: &Uri) -> io::Result<Self> {
        Ok(Self { pin: namespace::entry(uri.local_bytes(), FLAGS)?, token: None })
    }
    pub(crate) fn observe(&self) -> io::Result<StatxLike> {
        crate::sys::stat_at(self.pin.as_raw_fd(), b"", Follow::NoFollow, StatSync::Refresh)
    }
    pub(crate) fn authorize(&self) -> Result<(), VfsError> {
        if let Some(token) = self.token {
            mkdir::authorize(&io::stdin(), token)
                .map_err(|source| VfsError::Io { source, uri: None })?;
        }
        Ok(())
    }
    pub(crate) fn open_held(&self, uri: &Uri, expected: LocalIdentity) -> io::Result<File> {
        let stale = || io::Error::from_raw_os_error(libc::ESTALE);
        let pin = if self.token.is_some() {
            namespace::entry(uri.local_bytes(), FLAGS)?
        } else {
            namespace::local_entry(uri.local_bytes(), FLAGS)?
                .filter(|f| !super::remote(f))
                .ok_or_else(stale)?
        };
        if !crate::linux::observed_identity(&pin).is_some_and(|id| expected.matches_observation(id))
        {
            return Err(stale());
        }
        namespace::reopen_pin(&pin, false)
    }
}
impl Edit {
    fn command(&self) -> (&'static str, &'static [u8]) {
        match self {
            Self::Mode(..) => (MODE, b"mode"),
            Self::Acl(..) => (ACL, b"acl"),
        }
    }
    fn error(&self, e: io::Error, uri: &Uri) -> VfsError {
        match self {
            Self::Mode(..) => crate::permission_edit::path_error(e, uri),
            Self::Acl(..) => VfsError::from_io(e, uri),
        }
    }
    fn perform(self, uri: &Uri, target: Target, ctx: &OpContext) -> Result<Applied, VfsError> {
        match self {
            Self::Mode(selected, bits, keep) => {
                let (change, file) = crate::permission_edit::perform(
                    uri,
                    bits,
                    keep,
                    selected,
                    || Ok(()),
                    ctx,
                    target,
                )?;
                // Supplementary ACL inspection cannot undo an already applied chmod.
                let acl = if selected.is_some() {
                    crate::acl::access_acl(&file, ctx).ok().flatten().filter(|a| a.extended)
                } else {
                    None
                };
                Ok(Applied::Mode(change, acl))
            },
            Self::Acl(id, kind, previous, entries) => {
                crate::acl_edit::perform(uri, id, kind, previous, entries, ctx, target)
                    .map(Applied::Acl)
            },
        }
    }
    fn packets(self) -> io::Result<Vec<Vec<u8>>> {
        let mut header = Vec::new();
        match self {
            Self::Mode(guard, bits, keep) => {
                bits.put(&mut header)?;
                header.push(u8::from(keep));
                guard.map(|g| g.0).put(&mut header)?;
                guard.and_then(|g| g.1).put(&mut header)?;
                Ok(vec![header])
            },
            Self::Acl(id, kind, old, new) => {
                id.put(&mut header)?;
                header.push(match kind {
                    AclKind::Access => 0,
                    AclKind::Default => 1,
                    _ => return Err(invalid()),
                });
                Ok(vec![header, encode(old)?, encode(new)?])
            },
        }
    }
    fn read(flag: &str, input: &io::Stdin) -> io::Result<Self> {
        let packet = |size| {
            let mut buf = vec![0; size];
            open::receive_packet(input, &mut buf)?;
            Ok::<_, io::Error>(buf)
        };
        let header = packet(64)?;
        let mut data = header.as_slice();
        if flag == MODE {
            let bits = u32::get(&mut data)?;
            let keep = u8::get(&mut data)?;
            let id = Option::get(&mut data)?;
            let old = Option::get(&mut data)?;
            if keep > 1 || (id.is_none() && old.is_some()) || !data.is_empty() {
                return Err(invalid());
            }
            Ok(Self::Mode(id.map(|i| (i, old)), bits, keep != 0))
        } else {
            let id = LocalIdentity::get(&mut data)?;
            let kind = match data {
                [0] => AclKind::Access,
                [1] => AclKind::Default,
                _ => return Err(invalid()),
            };
            Ok(Self::Acl(id, kind, decode(&packet(MAX_ACL)?)?, decode(&packet(MAX_ACL)?)?))
        }
    }
}

pub(crate) async fn mode(
    uri: Uri,
    selected: Guard,
    bits: u32,
    keep: bool,
    cx: OpContext,
) -> Result<(PermissionChange, Option<AclSnapshot>), VfsError> {
    match dispatch(&uri, Edit::Mode(selected, bits, keep), cx).await? {
        Applied::Mode(change, acl) => Ok((change, acl)),
        _ => Err(mkdir::uncertain(&uri)),
    }
}
pub(crate) async fn acl(
    uri: Uri,
    id: LocalIdentity,
    kind: AclKind,
    previous: Vec<AclEntry>,
    entries: Vec<AclEntry>,
    cx: OpContext,
) -> Result<AclSnapshot, VfsError> {
    match dispatch(&uri, Edit::Acl(id, kind, previous, entries), cx).await? {
        Applied::Acl(value) => Ok(value),
        _ => Err(mkdir::uncertain(&uri)),
    }
}
fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}
pub(super) fn encode(entries: Vec<AclEntry>) -> io::Result<Vec<u8>> {
    if entries.is_empty() {
        return Ok(vec![0]);
    }
    PosixAcl::new(entries).encode()
}
pub(super) fn decode(bytes: &[u8]) -> io::Result<Vec<AclEntry>> {
    if bytes == [0] {
        return Ok(Vec::new());
    }
    let entries = crate::sys::acl_wire::decode(bytes)?;
    PosixAcl::new(entries.clone()).validate()?;
    Ok(entries)
}

async fn dispatch(uri: &Uri, edit: Edit, cx: OpContext) -> Result<Applied, VfsError> {
    let path = uri.clone();
    let pending = crate::blocking::run_mutation(cx.child(), move |ctx| {
        if super::isolate(std::slice::from_ref(&path)) {
            return Ok(Err(edit));
        }
        let Some(pin) = namespace::local_entry(path.local_bytes(), FLAGS)
            .map_err(|e| edit.error(e, &path))?
            .filter(|f| !super::remote(f))
        else {
            return Ok(Err(edit));
        };
        edit.perform(&path, Target { pin, token: None }, ctx).map(Ok)
    })
    .await?;
    let edit = match pending {
        Ok(result) => return Ok(result),
        Err(edit) => edit,
    };
    let (flag, token) = edit.command();
    let packets = edit.packets().map_err(|e| VfsError::InvalidInput(e.to_string()))?;
    let (reply, sent) = mkdir::exchange(uri, 0, flag, token, &packets, cx).await?;
    let unknown = || mkdir::uncertain(uri);
    match reply.as_slice() {
        [0, data @ ..] if sent => applied(flag, data).map_err(|_| unknown()),
        [10] => Err(VfsError::NotFound { uri: uri.clone() }),
        [1] => Err(VfsError::SourceChanged { uri: uri.clone() }),
        [2] => Err(VfsError::Unsupported {
            op: if flag == MODE { "chmod" } else { "set_acl" },
            scheme: "file",
        }),
        [3] => Err(VfsError::Immutable { uri: uri.clone() }),
        [4] => Err(VfsError::AppendOnly { uri: uri.clone() }),
        [5] => Err(VfsError::PermissionDenied { uri: uri.clone() }),
        [6, text @ ..] => {
            Err(VfsError::InvalidInput(std::str::from_utf8(text).map_err(|_| unknown())?.into()))
        },
        [tag @ (7..=9), bytes @ ..] => {
            let code = i32::from_le_bytes(bytes.try_into().map_err(|_| unknown())?);
            if code <= 0 {
                return Err(unknown());
            }
            let source = io::Error::from_raw_os_error(code);
            Err(match tag {
                7 if code == libc::EROFS || code == libc::ENAMETOOLONG => {
                    VfsError::from_io(source, uri)
                },
                7 => VfsError::Io { uri: Some(uri.clone()), source },
                8 if sent => VfsError::NfsMetadataDenied { uri: uri.clone(), source },
                9 if sent => VfsError::Published { uri: uri.clone(), source },
                _ => unknown(),
            })
        },
        _ => Err(unknown()),
    }
}
fn applied(flag: &str, mut bytes: &[u8]) -> io::Result<Applied> {
    if flag == ACL {
        return Ok(Applied::Acl(crate::acl::snapshot(&decode(bytes)?)));
    }
    let requested = u32::get(&mut bytes)?;
    let applied = u32::get(&mut bytes)?;
    if (requested | applied) > 0o7777 {
        return Err(invalid());
    }
    let acl = if bytes == [0] { None } else { Some(crate::acl::snapshot(&decode(bytes)?)) };
    Ok(Applied::Mode(
        PermissionChange {
            requested,
            applied,
            special_bits_cleared: requested & 0o7000 & !applied != 0,
        },
        acl,
    ))
}

pub(super) fn serve(flag: &str, input: &io::Stdin, out: &mut Vec<u8>) -> io::Result<()> {
    let uri = Uri::from_absolute_bytes(&open::receive_name(input)?).map_err(|_| invalid())?;
    let edit = Edit::read(flag, input)?;
    let token = Some(edit.command().1);
    let result =
        namespace::entry(uri.local_bytes(), FLAGS).map_err(|e| edit.error(e, &uri)).and_then(
            |pin| edit.perform(&uri, Target { pin, token }, &OpContext::new(DirGeneration(0))),
        );
    out.extend([0; 4]);
    match result {
        Ok(Applied::Mode(change, acl)) => {
            out.push(0);
            change.requested.put(out)?;
            change.applied.put(out)?;
            if let Some(a) = acl {
                out.extend(encode(a.entries.to_vec())?);
            } else {
                out.push(0);
            }
        },
        Ok(Applied::Acl(a)) => {
            out.push(0);
            out.extend(encode(a.entries.to_vec())?);
        },
        Err(VfsError::NotFound { .. }) => out.push(10),
        Err(VfsError::SourceChanged { .. }) => out.push(1),
        Err(VfsError::Unsupported { .. }) => out.push(2),
        Err(VfsError::Immutable { .. }) => out.push(3),
        Err(VfsError::AppendOnly { .. }) => out.push(4),
        Err(VfsError::PermissionDenied { .. }) => out.push(5),
        Err(VfsError::InvalidInput(text)) => {
            out.push(6);
            out.extend(text.as_bytes());
        },
        Err(
            VfsError::Io { source, uri: Some(_) }
            | VfsError::ReadOnly { source, .. }
            | VfsError::NameTooLong { source, .. },
        ) => {
            out.push(7);
            out.extend(source.raw_os_error().ok_or_else(invalid)?.to_le_bytes());
        },
        Err(VfsError::NfsMetadataDenied { source, .. }) => {
            out.push(8);
            out.extend(source.raw_os_error().ok_or_else(invalid)?.to_le_bytes());
        },
        Err(VfsError::Published { source, .. }) => {
            out.push(9);
            out.extend(source.raw_os_error().unwrap_or(libc::EIO).to_le_bytes());
        },
        Err(_) => return Err(invalid()),
    }
    Ok(())
}
