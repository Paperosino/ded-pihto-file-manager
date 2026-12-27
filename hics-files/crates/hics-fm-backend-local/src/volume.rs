//! Explicit, target-local capability discovery. Never probe during ordinary listing.
use hics_fm_vfs::{OpContext, UNIQUE_MOUNT_MASK};
use rustix::fs::{self, AtFlags, Mode, OFlags, StatxFlags, XattrFlags};
use std::{
    collections::VecDeque,
    fs::File,
    io::{self, Write},
    os::{
        fd::AsRawFd,
        unix::fs::{FileExt, MetadataExt},
    },
    path::Path,
    sync::Mutex,
    time::{Duration, Instant},
};

#[derive(Debug, Clone, PartialEq, Eq)]
struct Key {
    dev: u64,
    mount: u64,
    magic: i64,
    namespace: hics_fm_vfs::mounts::VolumeKey,
}
#[derive(Debug, Clone, Copy)]
/// Observations on files created under the requested directory.
pub struct VolumeCapabilities {
    /// FICLONE copied both contents and length.
    pub reflink: bool,
    /// Allocated bytes were fewer than logical bytes.
    pub sparse: bool,
    /// A user attribute survived a round trip.
    pub xattr: bool,
    /// A named POSIX ACL survived a round trip.
    pub acl: bool,
    /// The new inode provided a birth timestamp.
    pub btime: bool,
}
#[derive(Default)]
struct Cache(VecDeque<(Key, Instant, VolumeCapabilities)>);
impl Cache {
    fn lookup(&mut self, key: Key, now: Instant) -> Option<VolumeCapabilities> {
        self.0.retain(|(_, at, _)| now.saturating_duration_since(*at) < Duration::from_secs(300));
        self.0.iter().find(|row| row.0 == key).map(|row| row.2)
    }
    fn store(&mut self, key: Key, now: Instant, caps: VolumeCapabilities) {
        self.0.retain(|row| row.0 != key);
        if self.0.len() >= 128 {
            self.0.pop_front();
        }
        self.0.push_back((key, now, caps));
    }
}
static CACHE: Mutex<Cache> = Mutex::new(Cache(VecDeque::new()));

fn check(ctx: &OpContext) -> io::Result<()> {
    ctx.check().map_err(|e| io::Error::new(io::ErrorKind::Interrupted, e.to_string()))
}
fn scratch(dir: &File, name: &str) -> io::Result<File> {
    let mode = Mode::RUSR | Mode::WUSR;
    match crate::namespace::beneath(
        dir,
        ".",
        OFlags::TMPFILE | OFlags::RDWR | OFlags::CLOEXEC,
        mode,
    ) {
        Ok(fd) => return Ok(fd.into()),
        Err(rustix::io::Errno::OPNOTSUPP | rustix::io::Errno::INVAL | rustix::io::Errno::ISDIR) => {
        },
        Err(error) => return Err(error.into()),
    }
    let fd = crate::namespace::beneath(
        dir,
        name,
        OFlags::CREATE | OFlags::EXCL | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::RDWR,
        mode,
    )?;
    fs::unlinkat(dir, name, AtFlags::empty())?;
    Ok(fd.into())
}
fn attribute(file: &File, name: &str, value: &[u8]) -> io::Result<bool> {
    match fs::fsetxattr(file, name, value, XattrFlags::empty()) {
        Ok(()) => {},
        Err(rustix::io::Errno::OPNOTSUPP) => return Ok(false),
        Err(e) => return Err(e.into()),
    }
    let mut buf = [0u8; 128];
    let n = fs::fgetxattr(file, name, buf.as_mut_slice())?;
    Ok(buf.get(..n) == Some(value))
}
fn measure(dir: &File, ctx: &OpContext) -> io::Result<VolumeCapabilities> {
    check(ctx)?;
    let mut src = scratch(dir, "source")?;
    let dst = scratch(dir, "clone")?;
    src.write_all(b"probe")?;
    src.set_len(65536)?;
    let meta = src.metadata()?;
    let sparse = meta.blocks() * 512 < meta.len();
    let btime = meta.created().is_ok();
    let reflink = if crate::sys::copy_io::clone_data(dst.as_raw_fd(), src.as_raw_fd()) == 0 {
        let mut sample = [0; 5];
        dst.read_exact_at(&mut sample, 0)?;
        sample == *b"probe" && dst.metadata()?.len() == meta.len()
    } else {
        let e = io::Error::last_os_error();
        if !matches!(
            e.raw_os_error(),
            Some(libc::EOPNOTSUPP | libc::ENOTTY | libc::EINVAL | libc::EXDEV)
        ) {
            return Err(e);
        }
        false
    };
    check(ctx)?;
    let xattr = attribute(&src, "user.hics_probe", b"x")?;
    let mut bytes = 2u32.to_le_bytes().to_vec();
    for (tag, perm, id) in [
        (1u16, 6u16, u32::MAX),
        (2, 0, 65534),
        (4, 0, u32::MAX),
        (16, 0, u32::MAX),
        (32, 0, u32::MAX),
    ] {
        bytes.extend(tag.to_le_bytes());
        bytes.extend(perm.to_le_bytes());
        bytes.extend(id.to_le_bytes());
    }
    let acl = attribute(&src, "system.posix_acl_access", &bytes)?;
    check(ctx)?;
    Ok(VolumeCapabilities { reflink, sparse, xattr, acl, btime })
}
impl crate::LocalBackend {
    /// Blocking worker entry point. Returns capabilities, unique mount ID and cache hit.
    pub fn probe_volume(
        &self,
        path: &Path,
        ctx: &OpContext,
    ) -> io::Result<(VolumeCapabilities, u64, bool)> {
        check(ctx)?;
        let flags = OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW;
        let parent = hics_fm_vfs::resolution::endpoint(path, flags | OFlags::PATH)?;
        let stat = fs::statx(
            &parent,
            "",
            AtFlags::EMPTY_PATH,
            StatxFlags::from_bits_retain(UNIQUE_MOUNT_MASK),
        )?;
        if stat.stx_mask & UNIQUE_MOUNT_MASK == 0 {
            return Err(io::ErrorKind::Unsupported.into());
        }
        let key = Key {
            dev: parent.metadata()?.dev(),
            mount: stat.stx_mnt_id,
            magic: fs::fstatfs(&parent)?.f_type,
            namespace: crate::listing_volume::mounted(&parent)?,
        };
        if let Some(caps) = CACHE
            .lock()
            .map_err(|_| io::Error::other("volume cache poisoned"))?
            .lookup(key.clone(), Instant::now())
        {
            return Ok((caps, key.mount, true));
        }
        let random = crate::namespace::nonce()?;
        let name = format!(".hics-probe-{:032x}", u128::from_le_bytes(random));
        fs::mkdirat(&parent, name.as_str(), Mode::RWXU)?;
        let child = crate::namespace::beneath(
            &parent,
            name.as_str(),
            flags | OFlags::RDONLY,
            Mode::empty(),
        )
        .map(File::from);
        let result = match &child {
            Ok(dir) => measure(dir, ctx),
            Err(e) => Err((*e).into()),
        };
        if let Ok(dir) = child {
            let now = fs::statat(&parent, name.as_str(), AtFlags::SYMLINK_NOFOLLOW)?;
            let held = dir.metadata()?;
            if (now.st_dev, now.st_ino) != (held.dev(), held.ino()) {
                return Err(io::Error::other("probe directory replaced"));
            }
        }
        fs::unlinkat(&parent, name.as_str(), AtFlags::REMOVEDIR)?;
        let caps = result?;
        check(ctx)?;
        CACHE.lock().map_err(|_| io::Error::other("volume cache poisoned"))?.store(
            key.clone(),
            Instant::now(),
            caps,
        );
        Ok((caps, key.mount, false))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_probe_rejects_redirect_before_scratch_creation() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        std::fs::create_dir(root.join("target"))?;
        std::os::unix::fs::symlink(root, root.join("alias"))?;
        let ctx = OpContext::new(hics_fm_core::DirGeneration(1));
        let result = crate::LocalBackend.probe_volume(&root.join("alias/target"), &ctx);
        assert_eq!(result.err().and_then(|e| e.raw_os_error()), Some(libc::ELOOP));
        assert_eq!(std::fs::read_dir(root.join("target"))?.count(), 0);
        Ok(())
    }

    #[test]
    fn remount_and_expiry_prevent_stale_probe_hits() {
        let mut cache = Cache::default();
        let key = Key {
            dev: 1,
            mount: 2,
            magic: 3,
            namespace: hics_fm_vfs::mounts::VolumeKey {
                mount: 12,
                unique: None,
                device: (1, 0),
                filesystem: b"btrfs".to_vec(),
                root: b"/".to_vec(),
            },
        };
        let start = Instant::now();
        cache.store(
            key.clone(),
            start,
            VolumeCapabilities { reflink: true, sparse: true, xattr: true, acl: true, btime: true },
        );
        assert!(
            cache.lookup(Key { mount: 4, ..key.clone() }, start).is_none(),
            "remount must invalidate same-device observation"
        );
        assert!(
            cache.lookup(key.clone(), start + Duration::from_secs(299)).is_some(),
            "original mount must hit before expiry"
        );
        assert!(
            cache.lookup(key.clone(), start + Duration::from_secs(300)).is_none(),
            "300-second TTL must expire inclusively"
        );
    }

    #[test]
    fn scratch_stays_in_pinned_directory() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("probe");
        std::fs::create_dir(&path)?;
        let dir = File::open(&path)?;
        let moved = root.path().join("moved");
        std::fs::rename(&path, &moved)?;
        std::fs::create_dir(&path)?;
        std::fs::write(path.join("candidate"), b"keep")?;
        let mut file = scratch(&dir, "candidate")?;
        file.write_all(b"probe")?;
        assert_eq!(file.metadata()?.nlink(), 0);
        assert_eq!(file.metadata()?.dev(), dir.metadata()?.dev());
        assert_eq!(std::fs::read(path.join("candidate"))?, b"keep");
        assert_eq!(std::fs::read_dir(moved)?.count(), 0);
        Ok(())
    }
}
