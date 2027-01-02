//! Optional properties gathered only on demand, from one pinned inode.
use crate::CapabilityInspection;
use crate::{metadata::EntryPath, sys};
use hics_fm_core::Uri;
use hics_fm_vfs::{
    AclEntry, AclSnapshot, EntryKind, Follow, LocalIdentity, OpContext, StatSync, StatxLike,
    VfsError,
};
use rustix::fs::{IFlags, SeekFrom, ioctl_getflags, seek};
use std::{fs::File, io, os::fd::AsRawFd};

/// Half-open interval in the logical file. Filesystems may report coarse data runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileRegion {
    /// Offset in bytes.
    pub start: u64,
    /// Exclusive end in bytes.
    pub end: u64,
    /// A reported hole, rather than a range backed by data.
    pub hole: bool,
}

/// An internally consistent snapshot. Unsupported optional probes remain absent.
#[derive(Debug)]
pub struct FileInspection {
    /// Basic fields confirmed after collecting the optional properties.
    pub stat: StatxLike,
    /// Extended access ACL, when present, for the read-only summary.
    pub acl: Option<AclSnapshot>,
    /// Every access-ACL entry (base entries included), when ACLs are readable.
    pub acl_access: Option<Vec<AclEntry>>,
    /// Default ACL entries of a directory, when ACLs are readable.
    pub acl_default: Option<Vec<AclEntry>>,
    /// An ACL read failed rather than reporting a lack of filesystem support.
    pub acl_read_failed: bool,
    /// Raw, unmodified names, including non-UTF-8 names.
    pub attributes: Option<Vec<Vec<u8>>>,
    /// Raw security label, without the trailing terminator.
    pub selinux: Option<Vec<u8>>,
    /// Typed result of reading the file capability attribute.
    pub capabilities: CapabilityInspection,
    /// Supported inode attributes, as technical identifiers.
    pub flags: Vec<&'static str>,
    /// Project number, including zero when reported by the filesystem.
    pub project: Option<u32>,
    /// Complete extent map when available within the bounded probe.
    pub regions: Option<Vec<FileRegion>>,
    /// Positive FIEMAP evidence only. False includes unsupported or incomplete probes.
    pub shared_blocks: bool,
}

// Cache only a filesystem rejection, not permission errors. Never reuse
// ordinary mount IDs across an unmount. Calls without a unique ID bypass it.
#[derive(Default)]
struct UnsupportedNames(std::sync::Mutex<std::collections::VecDeque<u64>>);
impl UnsupportedNames {
    fn probe<T>(&self, mount: Option<u64>, read: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
        let Some(id) = mount else {
            return read();
        };
        if self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).contains(&id) {
            return Err(io::Error::from_raw_os_error(libc::EOPNOTSUPP));
        }
        let result = read();
        if result.as_ref().is_err_and(|e| e.raw_os_error() == Some(libc::EOPNOTSUPP)) {
            {
                let mut set = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                if !set.contains(&id) {
                    if set.len() >= 256 {
                        set.pop_front();
                    }
                    set.push_back(id);
                }
            }
        }
        result
    }
}
fn unique_mount(file: &File) -> Option<u64> {
    use rustix::fs::{AtFlags, StatxFlags, statx};
    let mask = linux_raw_sys::general::STATX_MNT_ID_UNIQUE;
    let stat = statx(
        file,
        "",
        AtFlags::EMPTY_PATH | AtFlags::STATX_DONT_SYNC,
        StatxFlags::from_bits_retain(mask),
    )
    .ok()?;
    (stat.stx_mask & mask != 0).then_some(stat.stx_mnt_id)
}
fn names(file: &File) -> io::Result<Vec<Vec<u8>>> {
    static UNSUPPORTED: std::sync::LazyLock<UnsupportedNames> =
        std::sync::LazyLock::new(UnsupportedNames::default);
    UNSUPPORTED.probe(unique_mount(file), || read_names(file))
}
fn read_names(file: &File) -> io::Result<Vec<Vec<u8>>> {
    let mut buffer = vec![0; 4096];
    loop {
        match sys::access::list(file, &mut buffer) {
            Ok(n) => {
                buffer.truncate(n);
                let mut names: Vec<_> = buffer
                    .split(|b| *b == 0)
                    .filter(|s| !s.is_empty())
                    .map(<[u8]>::to_vec)
                    .collect();
                names.sort_unstable();
                return Ok(names);
            },
            Err(e) if e.raw_os_error() == Some(libc::ERANGE) && buffer.len() < 1024 * 1024 => {
                buffer.resize(buffer.len() * 2, 0)
            },
            Err(e) => return Err(e),
        }
    }
}

fn regions(file: &File, size: u64, cx: &OpContext) -> Option<Vec<FileRegion>> {
    let mut out = Vec::new();
    let mut offset = 0;
    while offset < size {
        cx.check().ok()?;
        if out.len() >= 512 {
            return None;
        }
        let data = match seek(file, SeekFrom::Data(offset)) {
            Ok(data) if (offset..=size).contains(&data) => data,
            Err(rustix::io::Errno::NXIO) => size,
            _ => return None,
        };
        if data > offset {
            out.push(FileRegion { start: offset, end: data, hole: true });
        }
        if data == size {
            break;
        }
        let end = seek(file, SeekFrom::Hole(data)).ok()?.min(size);
        if end <= data || out.len() >= 512 {
            return None;
        }
        out.push(FileRegion { start: data, end, hole: false });
        offset = end;
    }
    Some(out)
}

pub(crate) fn inspect(
    uri: &Uri,
    expected: LocalIdentity,
    cx: &OpContext,
    after_probe: impl Fn(&File),
) -> Result<FileInspection, VfsError> {
    let io_error = |error| VfsError::from_io(error, uri);
    let changed = || VfsError::SourceChanged { uri: uri.clone() };
    let path = EntryPath::new(uri.local_bytes()).map_err(io_error)?;
    let pin = path.open_entry().map_err(io_error)?;
    let observe = |fd: &File| {
        let stat = sys::stat_at(fd.as_raw_fd(), b"", Follow::NoFollow, StatSync::Refresh)
            .map_err(io_error)?;
        if !stat.local_identity.is_some_and(|id| expected.matches_observation(id))
            || !matches!(stat.kind, EntryKind::File | EntryKind::Directory)
        {
            return Err(changed());
        }
        Ok(stat)
    };
    observe(&pin)?;
    // Reopen only an already inspected ordinary file/directory, never a swapped
    // pathname, terminal, FIFO or device. This also isolates SEEK_DATA offsets.
    let file = crate::namespace::reopen_pin(&pin, false).map_err(io_error)?;
    for _ in 0..2 {
        cx.check()?;
        let before = observe(&file)?;
        let attributes = names(&file).ok();
        let capabilities = crate::capabilities::inspect(&file);
        let selinux = sys::acl_wire::read_attribute(&file, b"security.selinux")
            .ok()
            .flatten()
            .map(|mut bytes| {
                if bytes.last() == Some(&0) {
                    bytes.pop();
                }
                bytes
            })
            .filter(|s| !s.is_empty());
        let acl = crate::acl::access_acl(&file, cx).ok().flatten().filter(|a| a.extended);
        let access = crate::acl_edit::access_entries(&file, uri, cx);
        let defaults = if before.kind == EntryKind::Directory {
            crate::acl_edit::default_entries(&file, uri, cx)
        } else {
            Ok(None)
        };
        let acl_read_failed = access.is_err() || defaults.is_err();
        let acl_access = access.ok().flatten();
        let acl_default = defaults.ok().flatten();
        let mut flags = Vec::new();
        if let Ok(value) = ioctl_getflags(&file) {
            for (mask, key) in [
                (IFlags::IMMUTABLE, "immutable"),
                (IFlags::APPEND, "append"),
                (IFlags::NODUMP, "nodump"),
                (IFlags::COMPRESSED, "compressed"),
            ] {
                if value.contains(mask) {
                    flags.push(key);
                }
            }
        }
        let project = sys::access::project_id(&file).ok();
        let map = if before.kind == EntryKind::File {
            before.size.and_then(|size| regions(&file, size, cx))
        } else {
            None
        };
        let shared_blocks = before.kind == EntryKind::File && sys::fiemap::shared(&file, cx);
        after_probe(&file);
        cx.check()?;
        let stat = observe(&file)?;
        let live = path.observe(Follow::NoFollow, StatSync::Refresh).map_err(io_error)?;
        if !live.local_identity.is_some_and(|id| expected.matches_observation(id)) {
            return Err(changed());
        }
        if before.ctime.is_some()
            && before.ctime == stat.ctime
            && before.size == stat.size
            && stat.ctime == live.ctime
            && stat.size == live.size
        {
            return Ok(FileInspection {
                stat,
                acl,
                acl_access,
                acl_default,
                acl_read_failed,
                attributes,
                capabilities,
                selinux,
                flags,
                project,
                regions: map,
                shared_blocks,
            });
        }
    }
    Err(changed())
}

/// Read optional local file properties off the caller's thread, retrying one
/// concurrent edit. Identity substitution is terminal rather than retried.
pub async fn inspect_file(
    uri: Uri,
    expected: LocalIdentity,
    context: OpContext,
) -> Result<FileInspection, VfsError> {
    if crate::mounted_read::registered() {
        return crate::mounted_read::properties::request(uri, expected, context).await;
    }
    crate::blocking::run(context.child(), move || inspect(&uri, expected, &context, |_| {})).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        cell::Cell,
        os::unix::{ffi::OsStrExt, fs::symlink},
        path::Path,
    };
    type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
    fn fixture(path: &Path) -> Result<(Uri, LocalIdentity, OpContext)> {
        let uri = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
        let id = EntryPath::new(uri.local_bytes())?
            .observe(Follow::NoFollow, StatSync::Refresh)?
            .local_identity
            .ok_or(io::Error::other("missing fixture identity"))?;
        Ok((uri, id, OpContext::new(hics_fm_core::DirGeneration(1))))
    }
    #[test]
    fn concurrent_change_retries_only_once() -> Result<()> {
        for edits in [1, 2] {
            let file = tempfile::NamedTempFile::new()?;
            let (uri, id, cx) = fixture(file.path())?;
            let n = Cell::new(0);
            let result = inspect(&uri, id, &cx, |_| {
                n.set(n.get() + 1);
                if n.get() <= edits {
                    assert!(
                        file.as_file().set_len(n.get()).is_ok(),
                        "could not inject length change to {}",
                        n.get()
                    );
                }
            });
            assert_eq!(n.get(), 2);
            if edits == 1 {
                assert_eq!(result?.stat.size, Some(1));
            } else {
                assert!(
                    matches!(result, Err(VfsError::SourceChanged { .. })),
                    "inspection missed size race"
                );
            }
        }
        Ok(())
    }
    #[test]
    fn swapped_leaf_and_symlink_are_not_inspected() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let leaf = dir.path().join("leaf");
        File::create(&leaf)?;
        let (uri, id, cx) = fixture(&leaf)?;
        assert!(
            matches!(
                inspect(&uri, id, &cx, |_| {
                    assert!(
                        std::fs::rename(&leaf, dir.path().join("old")).is_ok(),
                        "could not move original inspection fixture {leaf:?}"
                    );
                    assert!(symlink("old", &leaf).is_ok(), "could not substitute link at {leaf:?}");
                }),
                Err(VfsError::SourceChanged { .. })
            ),
            "inspection missed replacement with symlink"
        );
        let (_, link, _) = fixture(&leaf)?;
        assert!(
            matches!(inspect(&uri, link, &cx, |_| {}), Err(VfsError::SourceChanged { .. })),
            "symlink identity passed regular inspection"
        );
        Ok(())
    }
    #[test]
    fn raw_attribute_names_are_read_from_the_held_descriptor() -> Result<()> {
        use rustix::fs::{XattrFlags, fsetxattr};
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("unlinked-with-xattr");
        File::create(&path)?;
        let file = File::open(&path)?;
        match fsetxattr(&file, &b"user.held-descriptor"[..], b"value", XattrFlags::empty()) {
            Ok(()) => {},
            Err(rustix::io::Errno::NOTSUP) => {
                hics_fm_core::test_support::skipped(
                    "raw_attribute_names_are_read_from_the_held_descriptor",
                    "the test filesystem does not support user xattrs",
                );
                return Ok(());
            },
            Err(error) => return Err(error.into()),
        }
        std::fs::remove_file(&path)?;
        let names = read_names(&file)?;
        assert!(
            names.contains(&b"user.held-descriptor".to_vec()),
            "descriptor-based listxattr lost names after the path disappeared: {names:?}"
        );
        Ok(())
    }

    #[test]
    fn sparse_regions_and_raw_names_are_read_only() -> Result<()> {
        use rustix::fs::{XattrFlags, fsetxattr};
        use std::os::unix::fs::FileExt;
        let temp = tempfile::NamedTempFile::new()?;
        let file = temp.as_file();
        file.set_len(1 << 24)?;
        file.write_at(b"hello", 0)?;
        file.sync_all()?;
        let name = b"user.hics-\xff";
        let supported = match fsetxattr(file, name.as_slice(), b"private", XattrFlags::empty()) {
            Ok(()) => true,
            Err(rustix::io::Errno::NOTSUP) => false,
            Err(e) => return Err(e.into()),
        };
        let flag = ioctl_getflags(file)
            .and_then(|v| rustix::fs::ioctl_setflags(file, v | IFlags::NODUMP))
            .is_ok();
        let (uri, id, cx) = fixture(temp.path())?;
        let result = inspect(&uri, id, &cx, |_| {})?;
        if flag {
            assert!(result.flags.contains(&"nodump"), "nodump missing from {:?}", result.flags);
        }
        assert_eq!(result.project, sys::access::project_id(file).ok());
        if supported {
            assert!(
                result.attributes.is_some_and(|names| names.contains(&name.to_vec())),
                "xattr names missing from inspection"
            );
        }
        if let Some(map) = result.regions {
            assert_eq!(map[0].start, 0);
            assert!(!map[0].hole, "first data extent reported as hole");
            assert_eq!(map[map.len() - 1].end, 1 << 24);
            assert!(map.windows(2).all(|p| p[0].end == p[1].start), "noncontiguous extent map");
            if map.len() > 1 {
                assert!(map[map.len() - 1].hole, "sparse tail not reported as hole");
            }
        }
        Ok(())
    }

    #[test]
    fn unsupported_attribute_listing_is_scoped_to_one_mount() -> io::Result<()> {
        let file = tempfile::tempfile()?;
        let mount =
            unique_mount(&file).ok_or_else(|| io::Error::other("expected unique disk mount ID"))?;
        let cache = UnsupportedNames::default();
        let mut calls = 0;
        for _ in 0..1000 {
            let result = cache.probe(Some(mount), || {
                calls += 1;
                Err::<(), _>(io::Error::from_raw_os_error(libc::EOPNOTSUPP))
            });
            assert_eq!(
                result.err().and_then(|e| e.raw_os_error()),
                Some(libc::EOPNOTSUPP),
                "unsupported mount {mount} must retain diagnosis"
            );
        }
        assert_eq!(calls, 1, "1000 sequential attribute lookups on unsupported mount {mount}");
        for other in [Some(mount.wrapping_add(1)), None] {
            let denied =
                cache.probe(other, || Err::<(), _>(io::Error::from_raw_os_error(libc::EACCES)));
            assert_eq!(
                denied.err().and_then(|e| e.raw_os_error()),
                Some(libc::EACCES),
                "independent mount {other:?}"
            );
            assert_eq!(
                cache.probe(other, || Ok(42))?,
                42,
                "access denial is not a permanent mount property"
            );
        }
        Ok(())
    }
}
