//! Shared two-phase protocol for links and post-order directory metadata.
use super::{mkdir, mutation_wire, open, stat_wire::Wire};
use crate::namespace;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{
    CopyWarnings, DirectoryMetadataOptions, DirectoryMetadataReceipt, LocalIdentity, OpContext,
    SymlinkCopyOptions, SymlinkCopyReceipt, VfsError,
};
use std::{
    fs::File,
    io::{self, Write},
};

pub(super) const META: &str = "--hics-mounted-directory-metadata";
pub(super) const HARD: &str = "--hics-mounted-hardlink";
pub(super) const SOFT: &str = "--hics-mounted-symlink";

#[derive(Clone, Copy)]
pub(crate) enum Plan {
    Directory(DirectoryMetadataOptions),
    Hard(LocalIdentity, LocalIdentity),
    Soft(SymlinkCopyOptions),
}
pub(crate) enum Receipt {
    Directory(DirectoryMetadataReceipt),
    Hard(LocalIdentity),
    Soft(SymlinkCopyReceipt),
}

pub(crate) struct Parents {
    pub(crate) source: File,
    pub(crate) target: File,
    token: Option<&'static [u8]>,
}

fn local(uri: &Uri) -> Result<Option<File>, VfsError> {
    let path = namespace::split_entry(uri)?.0;
    let file = namespace::local_entry(path, libc::O_PATH | libc::O_DIRECTORY)
        .map_err(|e| VfsError::from_io(e, uri))?;
    Ok(file.filter(|f| !super::remote(f)))
}

pub(crate) fn directory(uri: &Uri, isolated: bool) -> Result<Option<File>, VfsError> {
    namespace::split(uri)?;
    let flags = libc::O_PATH | libc::O_DIRECTORY | libc::O_NOFOLLOW;
    let map = |e| VfsError::from_io(e, uri);
    let pin = if isolated {
        namespace::entry(uri.local_bytes(), flags).map_err(map)?
    } else {
        let Some(pin) = namespace::local_entry(uri.local_bytes(), flags)
            .map_err(map)?
            .filter(|f| !super::remote(f))
        else {
            return Ok(None);
        };
        pin
    };
    namespace::reopen_pin(&pin, false).map(Some).map_err(map)
}
impl Parents {
    pub(crate) fn directories(a: &Uri, b: &Uri) -> Result<Self, VfsError> {
        Ok(Self {
            source: directory(a, true)?.ok_or_else(|| unknown(a))?,
            target: directory(b, true)?.ok_or_else(|| unknown(b))?,
            token: None,
        })
    }
    pub(crate) fn isolated(&self) -> bool {
        self.token.is_some()
    }

    pub(crate) fn open(from: &Uri, to: &Uri) -> Result<Self, VfsError> {
        Ok(Self {
            source: namespace::open(namespace::split_entry(from)?.0, from)?,
            target: namespace::open(namespace::split_entry(to)?.0, to)?,
            token: None,
        })
    }
    pub(crate) fn authorize(&self) -> Result<(), VfsError> {
        if let Some(token) = self.token {
            mkdir::authorize(&io::stdin(), token)
                .map_err(|source| VfsError::Io { source, uri: None })?;
        }
        Ok(())
    }
    pub(crate) fn reopen(&self, to: &Uri) -> Result<File, VfsError> {
        if self.token.is_some() {
            namespace::open(namespace::split_entry(to)?.0, to)
        } else {
            local(to)?.ok_or_else(|| VfsError::DestinationChanged { uri: to.clone() })
        }
    }
}
fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}
pub(crate) fn unknown(uri: &Uri) -> VfsError {
    mkdir::uncertain(uri)
}

impl Plan {
    fn command(self) -> (&'static str, &'static [u8]) {
        match self {
            Self::Directory(_) => (META, b"meta"),
            Self::Hard(..) => (HARD, b"hard"),
            Self::Soft(_) => (SOFT, b"soft"),
        }
    }
    fn perform(
        self,
        from: Uri,
        to: Uri,
        cx: &OpContext,
        parents: Parents,
    ) -> Result<Receipt, VfsError> {
        match self {
            Self::Directory(o) => {
                crate::directory_metadata::perform(from, to, o, cx, parents, || Ok(()))
                    .map(Receipt::Directory)
            },
            Self::Hard(id, parent) => {
                crate::hardlink::perform(from, to, id, parent, cx, parents, || Ok(()))
                    .map(Receipt::Hard)
            },
            Self::Soft(options) => {
                crate::symlink_copy::perform(from, to, options, cx, parents, || Ok(()))
                    .map(Receipt::Soft)
            },
        }
    }
    fn encode(self) -> io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        let (source, parent) = match self {
            Self::Directory(o) => (o.expected_source, o.expected_target),
            Self::Hard(s, p) => (s, p),
            Self::Soft(o) => (o.expected_source, o.expected_parent),
        };
        source.put(&mut bytes)?;
        parent.put(&mut bytes)?;
        if let Self::Soft(o) = self {
            o.source_ctime.put(&mut bytes)?;
            o.atime.put(&mut bytes)?;
            o.mtime.put(&mut bytes)?;
            bytes.extend([
                o.preserve_xattrs as u8,
                o.allow_metadata_warnings as u8,
                o.sync_parent as u8,
            ]);
        }
        if let Self::Directory(o) = self {
            o.source_ctime.put(&mut bytes)?;
            o.atime.put(&mut bytes)?;
            o.mtime.put(&mut bytes)?;
            o.mode.put(&mut bytes)?;
            bytes.extend(
                [o.preserve_xattrs, o.preserve_acl, o.allow_metadata_warnings, o.strict_durability]
                    .map(u8::from),
            );
        }
        Ok(bytes)
    }
    fn decode(flag: &str, mut bytes: &[u8]) -> io::Result<Self> {
        let expected_source = LocalIdentity::get(&mut bytes)?;
        let expected_parent = LocalIdentity::get(&mut bytes)?;
        if flag == HARD && bytes.is_empty() {
            return Ok(Self::Hard(expected_source, expected_parent));
        }
        if flag != SOFT && flag != META {
            return Err(invalid());
        }
        let source_ctime = Option::get(&mut bytes)?;
        let atime = Option::get(&mut bytes)?;
        let mtime = Option::get(&mut bytes)?;
        if flag == META {
            let mut o = DirectoryMetadataOptions::identities(expected_source, expected_parent);
            o.source_ctime = source_ctime;
            o.atime = atime;
            o.mtime = mtime;
            o.mode = Option::get(&mut bytes)?;
            let [x @ 0..=1, a @ 0..=1, w @ 0..=1, d @ 0..=1] = bytes else { return Err(invalid()) };
            o.preserve_xattrs = *x != 0;
            o.preserve_acl = *a != 0;
            o.allow_metadata_warnings = *w != 0;
            o.strict_durability = *d != 0;
            o.validate().map_err(|_| invalid())?;
            return Ok(Self::Directory(o));
        }
        let [x @ 0..=1, w @ 0..=1, s @ 0..=1] = bytes else { return Err(invalid()) };
        let mut options = SymlinkCopyOptions::literal(expected_source, expected_parent);
        options.source_ctime = source_ctime;
        options.atime = atime;
        options.mtime = mtime;
        options.preserve_xattrs = *x != 0;
        options.allow_metadata_warnings = *w != 0;
        options.sync_parent = *s != 0;
        Ok(Self::Soft(options))
    }
}

pub(crate) async fn dispatch(
    from: Uri,
    to: Uri,
    plan: Plan,
    cx: OpContext,
) -> Result<Receipt, VfsError> {
    cx.check()?;
    if let Plan::Soft(options) = plan {
        options.validate()?;
    }
    if let Plan::Directory(o) = plan {
        o.validate()?;
    }
    let pair = [from.clone(), to.clone()];
    let done = crate::blocking::run_mutation(cx.child(), move |context| {
        if super::isolate(&pair) {
            return Ok(None);
        }
        let [a, b] = pair;
        let resolve = |uri: &Uri| {
            if matches!(plan, Plan::Directory(_)) { directory(uri, false) } else { local(uri) }
        };
        let Some(source) = resolve(&a)? else { return Ok(None) };
        let Some(target) = resolve(&b)? else { return Ok(None) };
        plan.perform(a, b, context, Parents { source, target, token: None }).map(Some)
    })
    .await?;
    if let Some(result) = done {
        return Ok(result);
    }
    if to.local_bytes().len() >= 4096 {
        return Err(VfsError::from_io(io::Error::from_raw_os_error(libc::ENAMETOOLONG), &to));
    }
    let (flag, token) = plan.command();
    let packets =
        [to.local_bytes().to_vec(), plan.encode().map_err(|e| VfsError::from_io(e, &from))?];
    let (data, sent) = mkdir::exchange(&from, 0, flag, token, &packets, cx).await?;
    match data.as_slice() {
        [0, bytes @ ..] if sent => receipt(plan, bytes).map_err(|_| unknown(&to)),
        [10, bytes @ ..] if sent => {
            let code = i32::from_le_bytes(bytes.try_into().map_err(|_| unknown(&to))?);
            if code <= 0 {
                return Err(unknown(&to));
            }
            Err(VfsError::Published { uri: to, source: io::Error::from_raw_os_error(code) })
        },
        [2] => Err(VfsError::DestinationChanged { uri: to }),
        [4] if flag == META => Err(VfsError::Immutable { uri: to }),
        [5] if flag == META => Err(VfsError::AppendOnly { uri: to }),
        [6] if !sent && flag == META => {
            Err(VfsError::Unsupported { op: "directory metadata", scheme: "file" })
        },
        [6] if !sent && flag == SOFT => Err(VfsError::Unsupported {
            op: "copy xattr namespace requires a dedicated metadata API",
            scheme: "file",
        }),
        [6] if !sent && flag == HARD => {
            Err(VfsError::Unsupported { op: "hard link requires a regular file", scheme: "file" })
        },
        [1 | 4 | 5] | [7, ..] | [8 | 9, ..] => {
            mutation_wire::decode(&data, sent, from, to.clone())?;
            Err(unknown(&to))
        },
        _ => Err(unknown(&to)),
    }
}

pub(super) fn warnings(bytes: &[u8], allow: bool) -> io::Result<CopyWarnings> {
    let [x, s, c, u, n, b] = bytes else { return Err(invalid()) };
    if bytes.iter().any(|v| *v > 1 || (*v != 0 && !allow)) {
        return Err(invalid());
    }
    Ok(CopyWarnings {
        xattrs_unsupported: *x != 0,
        selinux_denied: *s != 0,
        capabilities_denied: *c != 0,
        owner_denied: *u != 0,
        nfs_server_denied: *n != 0,
        special_bits_cleared: *b != 0,
    })
}
fn receipt(plan: Plan, mut bytes: &[u8]) -> io::Result<Receipt> {
    let identity = LocalIdentity::get(&mut bytes)?;
    match plan {
        Plan::Hard(expected, _) if bytes.is_empty() && expected.matches_observation(identity) => {
            Ok(Receipt::Hard(identity))
        },
        Plan::Soft(o) => {
            let link_bytes = u64::get(&mut bytes)?;
            if !(1..=65536).contains(&link_bytes)
                || crate::ancestry::key(o.expected_source) == crate::ancestry::key(identity)
            {
                return Err(invalid());
            }
            Ok(Receipt::Soft(SymlinkCopyReceipt {
                identity,
                link_bytes,
                warnings: warnings(bytes, o.allow_metadata_warnings)?,
            }))
        },
        Plan::Directory(o) if o.expected_target.matches_observation(identity) => {
            Ok(Receipt::Directory(DirectoryMetadataReceipt {
                identity,
                warnings: warnings(bytes, o.allow_metadata_warnings)?,
            }))
        },
        _ => Err(invalid()),
    }
}

pub(super) fn serve(flag: &str, input: &io::Stdin, out: &mut Vec<u8>) -> io::Result<()> {
    let read = || Uri::from_absolute_bytes(&open::receive_name(input)?).map_err(|_| invalid());
    let from = read()?;
    let to = read()?;
    let mut packet = vec![0; 128];
    open::receive_packet(input, &mut packet)?;
    let plan = Plan::decode(flag, &packet)?;
    let pair =
        if flag == META { Parents::directories(&from, &to) } else { Parents::open(&from, &to) };
    let result = pair.and_then(|mut parents| {
        parents.token = Some(plan.command().1);
        plan.perform(from.clone(), to, &OpContext::new(DirGeneration(0)), parents)
    });
    match result {
        Ok(value) => {
            out.write_all(&[0; 5])?;
            let warnings = match value {
                Receipt::Hard(id) => {
                    id.put(out)?;
                    None
                },
                Receipt::Directory(r) => {
                    r.identity.put(out)?;
                    Some(r.warnings)
                },
                Receipt::Soft(r) => {
                    r.identity.put(out)?;
                    r.link_bytes.put(out)?;
                    Some(r.warnings)
                },
            };
            if let Some(w) = warnings {
                out.extend(
                    [
                        w.xattrs_unsupported,
                        w.selinux_denied,
                        w.capabilities_denied,
                        w.owner_denied,
                        w.nfs_server_denied,
                        w.special_bits_cleared,
                    ]
                    .map(u8::from),
                );
            }
        },
        Err(VfsError::Published { source, .. }) => {
            out.extend([0, 0, 0, 0, 10]);
            out.extend(source.raw_os_error().unwrap_or(libc::EIO).to_le_bytes());
        },
        Err(e) => mutation_wire::encode(out, &from, Err(e))?,
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use hics_fm_vfs::Timestamp;

    #[test]
    fn rejects_damaged_policy_and_preserves_every_warning() -> io::Result<()> {
        let id = LocalIdentity {
            device_major: 8,
            device_minor: 2,
            inode: 30,
            mount_id: Some(50),
            birth: Some((91, 23)),
        };
        let parent = LocalIdentity { inode: 31, ..id };
        let mut o = SymlinkCopyOptions::literal(id, parent);
        o.source_ctime = Some(Timestamp { sec: -3, nsec: 1 });
        o.atime = Some(Timestamp { sec: 11, nsec: 456 });
        o.mtime = Some(Timestamp { sec: 22, nsec: 789 });
        o.preserve_xattrs = true;
        o.allow_metadata_warnings = true;
        let mut packet = Plan::Soft(o).encode()?;
        assert!(packet.len() <= 128, "policy exceeds child packet limit");
        let Plan::Soft(decoded) = Plan::decode(SOFT, &packet)? else { return Err(invalid()) };
        assert_eq!(decoded.source_ctime, o.source_ctime);
        assert_eq!(decoded.atime, o.atime);
        assert_eq!(decoded.mtime, o.mtime);
        assert_eq!(decoded.expected_source, id);
        assert_eq!(decoded.expected_parent, parent);
        assert!(
            decoded.preserve_xattrs && decoded.allow_metadata_warnings && decoded.sync_parent,
            "symlink policy flags lost in transit"
        );
        assert!(Plan::decode(HARD, &packet).is_err(), "hard link accepted a symlink policy");
        *packet.last_mut().ok_or_else(invalid)? = 2;
        assert!(Plan::decode(SOFT, &packet).is_err(), "invalid durability flag accepted");
        let mut bytes = Vec::new();
        LocalIdentity { inode: 32, ..id }.put(&mut bytes)?;
        15_u64.put(&mut bytes)?;
        bytes.extend([1, 0, 1, 0, 1, 0]);
        assert!(bytes.len() < mkdir::MAX_REPLY, "receipt exceeds reply limit");
        let Receipt::Soft(r) = receipt(Plan::Soft(o), &bytes)? else { return Err(invalid()) };
        assert_eq!(
            r.warnings,
            CopyWarnings {
                xattrs_unsupported: true,
                capabilities_denied: true,
                nfs_server_denied: true,
                ..CopyWarnings::default()
            }
        );
        o.allow_metadata_warnings = false;
        assert!(receipt(Plan::Soft(o), &bytes).is_err(), "strict policy accepted metadata losses");
        o.allow_metadata_warnings = true;
        *bytes.last_mut().ok_or_else(invalid)? = 3;
        assert!(receipt(Plan::Soft(o), &bytes).is_err(), "invalid warning bit accepted");
        bytes.pop();
        assert!(receipt(Plan::Soft(o), &bytes).is_err(), "truncated warning set accepted");
        Ok(())
    }
}
