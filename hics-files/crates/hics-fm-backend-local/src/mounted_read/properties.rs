//! Collect all properties in one supervised process, including path resolution.
//! A local-looking path can reach a remote file through an intermediate link.
use super::{
    CHILDREN, access, launch, open,
    stat_wire::{self, Wire},
};
use crate::{
    CapabilityInspection as Caps, CapabilitySet, FileInspection, FileRegion, capabilities::NAMES,
};
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{LocalIdentity, OpContext, VfsError};
use std::io::{self, Write};
use std::{ffi::OsStr, os::unix::ffi::OsStrExt, path::Path};

pub(super) const ACL: &str = "--hics-mounted-read-acl";
pub(super) const FIELDS: &str = "--hics-mounted-fields";
pub(super) const FLAG: &str = "--hics-mounted-inspect";
pub(super) const LIMIT: usize = super::MAX;
const FLAGS: [&str; 4] = ["immutable", "append", "nodump", "compressed"];

/// Host callback for user-defined metadata, with cache and configuration roots.
pub type FieldReader = fn(&Uri, LocalIdentity, &Path, &Path) -> Option<Vec<u8>>;

impl Wire for Vec<u8> {
    fn put(self, out: &mut Vec<u8>) -> io::Result<()> {
        u32::try_from(self.len()).map_err(|_| invalid())?.put(out)?;
        out.extend(self);
        Ok(())
    }
    fn get(input: &mut &[u8]) -> io::Result<Self> {
        let len = u32::get(input)? as usize;
        let (data, tail) = input.split_at_checked(len).ok_or_else(invalid)?;
        *input = tail;
        Ok(data.to_vec())
    }
}

impl Wire for bool {
    fn put(self, out: &mut Vec<u8>) -> io::Result<()> {
        u8::from(self).put(out)
    }
    fn get(input: &mut &[u8]) -> io::Result<Self> {
        match u8::get(input)? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(invalid()),
        }
    }
}

impl Wire for Caps {
    fn put(self, out: &mut Vec<u8>) -> io::Result<()> {
        out.push(match self {
            Self::Absent => 0,
            Self::Unsupported => 1,
            Self::PermissionDenied => 2,
            Self::Unreadable => 3,
            Self::Invalid => 4,
            Self::Present(set) => {
                out.push(5);
                mask(&NAMES, &set.permitted)?.put(out)?;
                mask(&NAMES, &set.inheritable)?.put(out)?;
                set.effective.put(out)?;
                return set.root_id.put(out);
            },
        });
        Ok(())
    }
    fn get(input: &mut &[u8]) -> io::Result<Self> {
        Ok(match u8::get(input)? {
            0 => Self::Absent,
            1 => Self::Unsupported,
            2 => Self::PermissionDenied,
            3 => Self::Unreadable,
            4 => Self::Invalid,
            5 => Self::Present(CapabilitySet {
                permitted: keys(&NAMES, input)?,
                inheritable: keys(&NAMES, input)?,
                effective: bool::get(input)?,
                root_id: Option::get(input)?,
            }),
            _ => return Err(invalid()),
        })
    }
}

impl Wire for Vec<FileRegion> {
    fn put(self, out: &mut Vec<u8>) -> io::Result<()> {
        u32::try_from(self.len()).map_err(|_| invalid())?.put(out)?;
        for region in self {
            region.end.put(out)?;
            region.hole.put(out)?;
        }
        Ok(())
    }
    fn get(input: &mut &[u8]) -> io::Result<Self> {
        let count = u32::get(input)?;
        if count > 512 {
            return Err(invalid());
        }
        let mut start = 0;
        (0..count)
            .map(|_| {
                let end = u64::get(input)?;
                if end <= start {
                    return Err(invalid());
                }
                let region = FileRegion { start, end, hole: bool::get(input)? };
                start = end;
                Ok(region)
            })
            .collect()
    }
}

fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}
fn mask(names: &[&str], values: &[&str]) -> io::Result<u64> {
    values.iter().try_fold(0, |bits, k| {
        Ok(bits | (1u64 << names.iter().position(|v| v == k).ok_or_else(invalid)?))
    })
}
fn keys(names: &[&'static str], input: &mut &[u8]) -> io::Result<Vec<&'static str>> {
    let bits = u64::get(input)?;
    if bits >> names.len() != 0 {
        return Err(invalid());
    }
    Ok(names.iter().enumerate().filter_map(|(i, &s)| (bits & (1 << i) != 0).then_some(s)).collect())
}
fn encode(v: FileInspection) -> io::Result<Vec<u8>> {
    let mut out = vec![0];
    stat_wire::encode(&v.stat)?.put(&mut out)?;
    for acl in [v.acl.map(|a| a.entries.to_vec()), v.acl_access, v.acl_default] {
        acl.map(access::encode).transpose()?.put(&mut out)?;
    }
    v.attributes.map(|names| names.join(&0u8)).put(&mut out)?;
    v.selinux.put(&mut out)?;
    v.capabilities.put(&mut out)?;
    mask(&FLAGS, &v.flags)?.put(&mut out)?;
    v.project.put(&mut out)?;
    v.regions.put(&mut out)?;
    v.shared_blocks.put(&mut out)?;
    v.acl_read_failed.put(&mut out)?;
    if out.len() > LIMIT {
        return Err(invalid());
    }
    Ok(out)
}

fn decode(mut input: &[u8]) -> io::Result<FileInspection> {
    if input.len() > LIMIT || u8::get(&mut input)? != 0 {
        return Err(invalid());
    }
    let stat = stat_wire::decode(&Vec::get(&mut input)?)?;
    let mut acl_list =
        || Option::<Vec<u8>>::get(&mut input)?.as_deref().map(access::decode).transpose();
    let acl = acl_list()?.map(|entries| crate::acl::snapshot(&entries));
    let acl_access = acl_list()?;
    let acl_default = acl_list()?;
    let attributes = Option::<Vec<u8>>::get(&mut input)?
        .map(|raw| raw.split(|b| *b == 0).filter(|v| !v.is_empty()).map(<[u8]>::to_vec).collect());
    let selinux = Option::get(&mut input)?;
    let capabilities = Caps::get(&mut input)?;
    let flags = keys(&FLAGS, &mut input)?;
    let project = Option::get(&mut input)?;
    let regions = Option::<Vec<FileRegion>>::get(&mut input)?;
    let shared_blocks = bool::get(&mut input)?;
    let acl_read_failed = bool::get(&mut input)?;
    if !input.is_empty()
        || regions.as_ref().is_some_and(|r| Some(r.last().map_or(0, |x| x.end)) != stat.size)
    {
        return Err(invalid());
    }
    Ok(FileInspection {
        stat,
        acl,
        acl_access,
        acl_default,
        acl_read_failed,
        attributes,
        selinux,
        capabilities,
        flags,
        project,
        regions,
        shared_blocks,
    })
}

fn errno(error: VfsError) -> i32 {
    match error {
        VfsError::Io { source, .. } => source.raw_os_error().unwrap_or(libc::EIO),
        VfsError::NotFound { .. } => libc::ENOENT,
        VfsError::PermissionDenied { .. } => libc::EACCES,
        _ => libc::EIO,
    }
}

pub(super) fn serve_acl(input: &io::Stdin, out: &mut impl Write) -> io::Result<()> {
    let uri = Uri::from_absolute_bytes(&open::receive_name(input)?).map_err(|_| invalid())?;
    let cx = OpContext::new(DirGeneration(0));
    let value = match crate::metadata::read_acl(&uri, &cx) {
        Ok(value) => value,
        Err(e) => return out.write_all(&errno(e).to_le_bytes()),
    };
    out.write_all(&[0; 4])?;
    // Empty ACL and mode projection carry distinct information.
    if value.entries.is_empty()
        && let (Some(u), Some(g), Some(o)) = (value.owner, value.group, value.other)
    {
        out.write_all(&[1])?;
        return out.write_all(&((u << 6) | (g << 3) | o).to_le_bytes());
    }
    out.write_all(&[0])?;
    out.write_all(&access::encode(value.entries.to_vec())?)
}

pub(crate) async fn acl(uri: &Uri, cx: OpContext) -> Result<hics_fm_vfs::AclSnapshot, VfsError> {
    let cx = crate::handle::bounded(cx);
    let target = uri.clone();
    if let Some(value) = crate::blocking::run_read(cx.child(), move |context| {
        if super::locality::entry(&target, None) {
            crate::metadata::read_acl(&target, context).map(Some)
        } else {
            Ok(None)
        }
    })
    .await?
    {
        return Ok(value);
    }
    let bytes = super::stat::bounded_request(uri, &cx, ACL, 0, LIMIT).await?;
    match bytes.as_slice() {
        [0, entries @ ..] => access::decode(entries)
            .map(|v| crate::acl::snapshot(&v))
            .map_err(|e| VfsError::from_io(e, uri)),
        [1, lo, hi] if *hi <= 1 => {
            Ok(hics_fm_vfs::AclSnapshot::mirrors_mode(u16::from_le_bytes([*lo, *hi]).into()))
        },
        _ => Err(VfsError::from_io(invalid(), uri)),
    }
}

pub(super) fn serve(
    input: &io::Stdin,
    out: &mut impl Write,
    reader: Option<FieldReader>,
) -> io::Result<()> {
    let uri = Uri::from_absolute_bytes(&open::receive_name(input)?).map_err(|_| invalid())?;
    let mut bytes = vec![0; stat_wire::MAX_BYTES];
    open::receive_packet(input, &mut bytes)?;
    let expected = stat_wire::get_identity(&bytes)?.ok_or_else(invalid)?;
    if let Some(reader) = reader {
        let cache = open::receive_name(input)?;
        let config = open::receive_name(input)?;
        let data = reader(
            &uri,
            expected,
            Path::new(OsStr::from_bytes(&cache)),
            Path::new(OsStr::from_bytes(&config)),
        )
        .ok_or_else(invalid)?;
        if data.len() > LIMIT {
            return Err(invalid());
        }
        out.write_all(&[0; 4])?;
        return out.write_all(&data);
    }
    let cx = OpContext::new(DirGeneration(0));
    let data = match crate::inspection::inspect(&uri, expected, &cx, |_| {}) {
        Ok(v) => encode(v)?,
        Err(VfsError::SourceChanged { .. }) => vec![1],
        Err(error) => {
            let code = errno(error);
            return out.write_all(&code.to_le_bytes());
        },
    };
    out.write_all(&[0; 4])?;
    out.write_all(&data)
}

async fn read(
    uri: &Uri,
    expected: LocalIdentity,
    profile: Option<(&Path, &Path)>,
) -> io::Result<Vec<u8>> {
    let permit = CHILDREN.acquire().await.map_err(|_| io::ErrorKind::Interrupted)?;
    let (parent, child) = open::channel(uri.local_bytes())?;
    let identity = stat_wire::put_identity(Some(expected))?;
    if parent.send(&identity)? != identity.len() {
        return Err(invalid());
    }
    let flag = if let Some((cache, config)) = profile {
        for dir in [cache, config] {
            let bytes = dir.as_os_str().as_bytes();
            if !dir.is_absolute() || bytes.len() >= 4096 || parent.send(bytes)? != bytes.len() {
                return Err(invalid());
            }
        }
        FIELDS
    } else {
        FLAG
    };
    launch(permit, flag, 0, LIMIT, move || Ok(child)).await
}

async fn bounded(
    uri: &Uri,
    expected: LocalIdentity,
    cx: OpContext,
    profile: Option<(&Path, &Path)>,
) -> Result<Vec<u8>, VfsError> {
    let cx = crate::handle::bounded(cx);
    cx.check()?;
    tokio::runtime::Handle::try_current()
        .map_err(|e| VfsError::worker_failure("mounted.inspect.runtime", e))?;
    let deadline =
        cx.deadline.ok_or_else(|| VfsError::InvalidInput("missing inspection deadline".into()))?;
    tokio::select! {
        biased;
        () = cx.cancellation.cancelled() => Err(VfsError::Cancelled),
        () = tokio::time::sleep_until(deadline.into()) => Err(VfsError::Timeout),
        result = read(uri,expected,profile) => {
            cx.check()?;
            result.map_err(|e|VfsError::from_io(e,uri))
        }
    }
}

/// Read the host's optional fields without holding a runtime worker during filesystem I/O.
///
/// # Errors
/// Returns an error on missing child support, cancellation, deadline or failed inspection.
pub async fn inspect_fields(
    uri: &Uri,
    expected: LocalIdentity,
    cx: OpContext,
    cache: &Path,
    config: &Path,
) -> Result<Vec<u8>, VfsError> {
    if !super::registered() {
        return Err(VfsError::Unsupported { op: "inspect_fields", scheme: "file" });
    }
    let target = uri.clone();
    let dirs = (cache.to_owned(), config.to_owned());
    let cx = crate::handle::bounded(cx);
    if let Some(value) = crate::blocking::run_read(cx.child(), move |context| {
        if !super::locality::entry(&target, Some((&dirs.0, &dirs.1))) {
            return Ok(None);
        }
        context.check()?;
        super::FIELDS
            .get()
            .and_then(|reader| reader(&target, expected, &dirs.0, &dirs.1))
            .filter(|bytes| bytes.len() <= LIMIT)
            .map(Some)
            .ok_or_else(|| VfsError::from_io(invalid(), &target))
    })
    .await?
    {
        return Ok(value);
    }
    bounded(uri, expected, cx, Some((cache, config))).await
}

pub(crate) async fn request(
    uri: Uri,
    expected: LocalIdentity,
    cx: OpContext,
) -> Result<FileInspection, VfsError> {
    let target = uri.clone();
    let cx = crate::handle::bounded(cx);
    if let Some(value) = crate::blocking::run_read(cx.child(), move |context| {
        if super::locality::entry(&target, None) {
            crate::inspection::inspect(&target, expected, context, |_| {}).map(Some)
        } else {
            Ok(None)
        }
    })
    .await?
    {
        return Ok(value);
    }
    let data = bounded(&uri, expected, cx.child(), None).await?;
    if data == [1] {
        return Err(VfsError::SourceChanged { uri });
    }
    let value = decode(&data).map_err(|e| VfsError::from_io(e, &uri))?;
    if !value.stat.local_identity.is_some_and(|id| expected.matches_observation(id)) {
        return Err(VfsError::SourceChanged { uri });
    }
    cx.check()?;
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use hics_fm_vfs::{AclEntry, Follow, StatSync};

    #[test]
    fn snapshot_preserves_bytes_and_rejects_bad_frames() -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::NamedTempFile::new()?;
        temp.as_file().set_len(8192)?;
        let uri = Uri::from_absolute_bytes(temp.path().as_os_str().as_bytes())?;
        let id = crate::metadata::EntryPath::new(uri.local_bytes())?
            .observe(Follow::NoFollow, StatSync::Refresh)?
            .local_identity
            .ok_or("no identity")?;
        let mut v =
            crate::inspection::inspect(&uri, id, &OpContext::new(DirGeneration(1)), |_| {})?;
        v.acl_access = None;
        v.acl_read_failed = true;
        let failure = decode(&encode(v)?)?;
        assert!(failure.acl_read_failed && failure.acl_access.is_none(), "read failure lost");
        let mut v = failure;
        v.acl_read_failed = false;
        let acl = vec![
            AclEntry { tag: 1, id: None, permissions: 6 },
            AclEntry { tag: 2, id: Some(65534), permissions: 4 },
            AclEntry { tag: 4, id: None, permissions: 6 },
            AclEntry { tag: 16, id: None, permissions: 4 },
            AclEntry { tag: 32, id: None, permissions: 0 },
        ];
        v.acl = Some(crate::acl::snapshot(&acl));
        v.acl_access = Some(acl.clone());
        v.acl_default = Some(Vec::new());
        v.attributes = Some(vec![b"user.\xff".to_vec()]);
        v.selinux = Some(vec![255, 0, 254]);
        v.flags = FLAGS.to_vec();
        v.project = Some(0);
        v.shared_blocks = true;
        v.regions = Some(vec![
            FileRegion { start: 0, end: 4096, hole: false },
            FileRegion { start: 4096, end: 8192, hole: true },
        ]);
        let caps = Caps::Present(CapabilitySet {
            permitted: vec!["cap_checkpoint_restore"],
            inheritable: vec!["cap_chown"],
            effective: true,
            root_id: Some(123),
        });
        v.capabilities = caps.clone();
        let mut bytes = encode(v)?;
        let got = decode(&bytes)?;
        assert_eq!(got.stat.local_identity, Some(id));
        assert_eq!(got.acl.ok_or("missing ACL")?.group, Some(4));
        assert!(!got.acl_read_failed, "valid ACL marked unreadable");
        assert_eq!(got.acl_access, Some(acl));
        assert_eq!(got.acl_default, Some(Vec::new()));
        assert_eq!(got.attributes, Some(vec![b"user.\xff".to_vec()]));
        assert_eq!(got.selinux, Some(vec![255, 0, 254]));
        assert_eq!(got.flags, FLAGS);
        assert_eq!(got.project, Some(0));
        assert_eq!(got.capabilities, caps);
        assert_eq!(
            got.regions.ok_or("missing regions")?[1],
            FileRegion { start: 4096, end: 8192, hole: true }
        );
        assert!(got.shared_blocks, "missing shared flag: {bytes:?}");
        for end in 0..bytes.len() {
            assert!(decode(&bytes[..end]).is_err(), "truncated frame accepted at {end}");
        }
        bytes.push(0);
        assert!(decode(&bytes).is_err(), "accepted trailing bytes: {bytes:?}");
        Ok(())
    }

    #[test]
    fn capabilities_are_typed_and_unknown_bits_fail() -> io::Result<()> {
        for cap in [
            Caps::Absent,
            Caps::Unsupported,
            Caps::PermissionDenied,
            Caps::Unreadable,
            Caps::Invalid,
        ] {
            let mut out = Vec::new();
            cap.clone().put(&mut out)?;
            assert_eq!(Caps::get(&mut out.as_slice())?, cap);
        }
        let bits = u64::MAX.to_le_bytes();
        assert!(
            keys(&NAMES, &mut bits.as_slice()).is_err(),
            "accepted unknown capabilities {bits:?}"
        );
        assert!(keys(&FLAGS, &mut bits.as_slice()).is_err(), "accepted unknown flags {bits:?}");
        Ok(())
    }
}
