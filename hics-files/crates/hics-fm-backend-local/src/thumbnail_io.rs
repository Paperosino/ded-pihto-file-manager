//! Descriptor-relative cache I/O. No pathname check authorizes a later pathname open.
use rustix::{
    fd::OwnedFd,
    fs::{self, AtFlags, Mode, OFlags, RenameFlags},
    io::Errno,
};
use std::{
    ffi::{OsStr, OsString},
    fs::File,
    io::{self, Read, Write},
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
    path::{Component, Path},
};

pub(super) const MAX_PNG_BYTES: usize = 4 * 1024 * 1024;
pub(super) const MAX_FAIL_BYTES: usize = 64 * 1024;
pub(super) const MAX_FAIL_APPS: usize = 1024;
/// Upper bound of the private L2 metadata record stored beside an encoded raster.
pub(super) const MAX_L2_RECORD_BYTES: usize = 32 * 1024;
const DIR_FLAGS: OFlags =
    OFlags::RDONLY.union(OFlags::DIRECTORY).union(OFlags::NOFOLLOW).union(OFlags::CLOEXEC);

fn invalid(reason: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, reason)
}
fn leaf(name: &OsStr) -> io::Result<()> {
    // Path::components normalizes "dir/." and trailing separators. mkdirat
    // and unlinkat must receive exactly one raw component, including on errors.
    let bytes = name.as_bytes();
    if matches!(bytes, b"" | b"." | b"..") || bytes.contains(&b'/') || bytes.contains(&0) {
        return Err(invalid("cache.component"));
    }
    Ok(())
}
fn owned(fd: &OwnedFd) -> io::Result<()> {
    let stat = fs::fstat(fd)?;
    if stat.st_uid != rustix::process::geteuid().as_raw() {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "cache.foreign_directory"));
    }
    Ok(())
}
fn cache_open(
    parent: &OwnedFd,
    name: impl AsRef<OsStr>,
    flags: OFlags,
    mode: Mode,
) -> rustix::io::Result<OwnedFd> {
    crate::namespace::confined(parent, name.as_ref(), flags, mode, fs::ResolveFlags::NO_SYMLINKS)
}

fn directory_at(parent: &OwnedFd, name: &OsStr, create: bool) -> io::Result<OwnedFd> {
    leaf(name)?;
    match cache_open(parent, name, DIR_FLAGS, Mode::empty()) {
        Ok(fd) => Ok(fd),
        Err(Errno::NOENT) if create => {
            match fs::mkdirat(parent, name, Mode::from_raw_mode(0o700)) {
                Ok(()) | Err(Errno::EXIST) => {},
                Err(error) => return Err(error.into()),
            }
            // A concurrent substitution is rejected by NOFOLLOW, including after mkdir.
            cache_open(parent, name, DIR_FLAGS, Mode::empty()).map_err(Into::into)
        },
        Err(error) => Err(error.into()),
    }
}

pub(super) struct CacheDir {
    fd: OwnedFd,
}
impl CacheDir {
    /// Reject every symlink in the path, including ancestors. Only the cache root
    /// itself and requested child directories are chmod'ed; never HOME or /tmp.
    #[must_use = "handle the opened resource or propagate the failure"]
    pub(super) fn open(base: &Path, children: &[&OsStr], create: bool) -> io::Result<Option<Self>> {
        let components: Vec<_> = base.components().collect();
        if !components.iter().any(|part| matches!(part, Component::Normal(_))) {
            return Err(invalid("cache.empty_root"));
        }
        if !base.is_absolute() {
            return Err(invalid("cache.relative_root"));
        }
        // Reject malformed tails before mkdirat or chmod can touch any prefix.
        for component in &components {
            match component {
                Component::Normal(name) => leaf(name)?,
                Component::RootDir | Component::CurDir => {},
                _ => return Err(invalid("cache.traversal")),
            }
        }
        for &name in children {
            leaf(name)?;
        }
        let mut fd = crate::namespace::absolute(b"/", libc::O_DIRECTORY | libc::O_PATH, 0)?;
        for component in components {
            match component {
                Component::RootDir | Component::CurDir => {},
                Component::Normal(name) => match directory_at(&fd, name, create) {
                    Ok(next) => fd = next,
                    Err(error) if !create && error.kind() == io::ErrorKind::NotFound => {
                        return Ok(None);
                    },
                    Err(error) => return Err(error),
                },
                _ => return Err(invalid("cache.traversal")),
            }
        }
        owned(&fd)?;
        if create {
            fs::fchmod(&fd, Mode::from_raw_mode(0o700))?;
        }
        for &name in children {
            fd = match directory_at(&fd, name, create) {
                Ok(next) => next,
                Err(error) if !create && error.kind() == io::ErrorKind::NotFound => {
                    return Ok(None);
                },
                Err(error) => return Err(error),
            };
            owned(&fd)?;
            if create {
                fs::fchmod(&fd, Mode::from_raw_mode(0o700))?;
            }
        }
        Ok(Some(Self { fd }))
    }
    pub(super) fn require_private(&self) -> io::Result<()> {
        let stat = fs::fstat(&self.fd)?;
        owned(&self.fd)?;
        if stat.st_mode & 0o777 != 0o700 {
            return Err(invalid("cache.private_mode"));
        }
        Ok(())
    }
    pub(super) fn ensure_child(&self, name: &OsStr) -> io::Result<Self> {
        let fd = directory_at(&self.fd, name, true)?;
        owned(&fd)?;
        fs::fchmod(&fd, Mode::from_raw_mode(0o700))?;
        Ok(Self { fd })
    }
    pub(super) fn try_lock(&self) -> io::Result<Option<File>> {
        let fd = cache_open(
            &self.fd,
            ".hics-admission.lock",
            OFlags::RDWR | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CREATE,
            Mode::from_raw_mode(0o600),
        )?;
        let stat = fs::fstat(&fd)?;
        if fs::FileType::from_raw_mode(stat.st_mode) != fs::FileType::RegularFile
            || stat.st_uid != rustix::process::geteuid().as_raw()
            || stat.st_mode & 0o077 != 0
            || stat.st_nlink != 1
        {
            return Err(invalid("cache.unsafe_lock"));
        }
        match fs::flock(&fd, fs::FlockOperation::NonBlockingLockExclusive) {
            Ok(()) => Ok(Some(File::from(fd))),
            Err(Errno::WOULDBLOCK) => Ok(None),
            Err(error) => Err(error.into()),
        }
    }
    pub(super) fn entries(&self) -> io::Result<Vec<(OsString, u64, i64, u64)>> {
        self.names()?
            .into_iter()
            .map(|name| {
                let stat = fs::statat(&self.fd, &name, AtFlags::SYMLINK_NOFOLLOW)?;
                if fs::FileType::from_raw_mode(stat.st_mode) != fs::FileType::RegularFile
                    || stat.st_uid != rustix::process::geteuid().as_raw()
                    || stat.st_mode & 0o022 != 0
                    || stat.st_size < 0
                {
                    return Err(invalid("cache.unsafe_entry"));
                }
                Ok((
                    name,
                    u64::try_from(stat.st_blocks)
                        .ok()
                        .and_then(|b| b.checked_mul(512))
                        .ok_or_else(|| invalid("cache.size_overflow"))?,
                    stat.st_mtime,
                    stat.st_mtime_nsec,
                ))
            })
            .collect()
    }
    pub(super) fn child(&self, name: &OsStr) -> io::Result<Self> {
        let fd = directory_at(&self.fd, name, false)?;
        owned(&fd)?;
        Ok(Self { fd })
    }
    pub(super) fn names(&self) -> io::Result<Vec<OsString>> {
        let mut directory = fs::Dir::read_from(&self.fd)?;
        let mut names = Vec::new();
        while let Some(entry) = directory.read() {
            let entry = entry?;
            let name = OsStr::from_bytes(entry.file_name().to_bytes());
            if name == "." || name == ".." {
                continue;
            }
            if names.len() >= MAX_FAIL_APPS {
                return Err(invalid("cache.fail_apps_limit"));
            }
            names.push(name.to_owned());
        }
        Ok(names)
    }
    pub(super) fn read(&self, name: &OsStr, limit: usize) -> io::Result<Option<Vec<u8>>> {
        self.read_observed(name, limit, || {})
    }
    fn read_observed(
        &self,
        name: &OsStr,
        limit: usize,
        opened: impl FnOnce(),
    ) -> io::Result<Option<Vec<u8>>> {
        leaf(name)?;
        let fd = match cache_open(
            &self.fd,
            name,
            OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK,
            Mode::empty(),
        ) {
            Ok(fd) => fd,
            Err(Errno::NOENT) => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        let mut file = File::from(fd);
        let before = file.metadata()?;
        if !before.is_file() {
            return Err(invalid("cache.not_regular"));
        }
        if before.mode() & 0o022 != 0 {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, "cache.writable"));
        }
        if before.uid() != rustix::process::geteuid().as_raw() {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, "cache.foreign_owner"));
        }
        if before.len() > u64::try_from(limit).map_err(|_| invalid("cache.size_limit"))? {
            return Err(invalid("cache.read_limit"));
        }
        opened();
        let mut bytes = Vec::new();
        (&mut file)
            .take(u64::try_from(limit).map_err(|_| invalid("cache.size_limit"))? + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() > limit {
            return Err(invalid("cache.read_limit"));
        }
        let after = file.metadata()?;
        let stamp = |m: &std::fs::Metadata| {
            (
                m.dev(),
                m.ino(),
                m.len(),
                m.mode(),
                m.nlink(),
                m.mtime(),
                m.mtime_nsec(),
                m.ctime(),
                m.ctime_nsec(),
            )
        };
        if stamp(&before) != stamp(&after) {
            return Err(io::Error::other("cache.changed"));
        }
        Ok(Some(bytes))
    }
    pub(super) fn write(&self, name: &OsStr, bytes: &[u8]) -> io::Result<()> {
        self.write_observed(name, bytes, |_| Ok(()))
    }
    fn write_observed(
        &self,
        name: &OsStr,
        bytes: &[u8],
        prepared: impl FnOnce(&OsStr) -> io::Result<()>,
    ) -> io::Result<()> {
        leaf(name)?;
        if bytes.len() > MAX_PNG_BYTES {
            return Err(invalid("cache.write_limit"));
        }
        let nonce = crate::namespace::nonce()?;
        fn hex(n: u8) -> char {
            char::from(if n < 10 { b'0' + n } else { b'a' + (n - 10) })
        }
        let nonce: String =
            nonce.iter().flat_map(|byte| [hex(byte >> 4), hex(byte & 15)]).collect();
        let temporary = OsString::from(format!(".hics-{nonce}.tmp"));
        let fd = cache_open(
            &self.fd,
            &temporary,
            OFlags::WRONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::CREATE | OFlags::EXCL,
            Mode::from_raw_mode(0o600),
        )?;
        struct Temporary<'a> {
            directory: &'a OwnedFd,
            name: &'a OsStr,
            file: File,
            published: bool,
        }
        impl Temporary<'_> {
            fn verify(&self) -> io::Result<()> {
                let expected = fs::fstat(&self.file)?;
                let named = fs::statat(self.directory, self.name, AtFlags::SYMLINK_NOFOLLOW)?;
                if (named.st_dev, named.st_ino, named.st_mode)
                    != (expected.st_dev, expected.st_ino, expected.st_mode)
                {
                    return Err(io::Error::other("cache.replaced"));
                }
                Ok(())
            }
        }
        impl Drop for Temporary<'_> {
            fn drop(&mut self) {
                if !self.published && self.verify().is_ok() {
                    // Best effort during unwinding or an existing write failure. Preserve
                    // the primary error. As for rename, unlinkat cannot compare an inode.
                    fs::unlinkat(self.directory, self.name, AtFlags::empty()).ok();
                }
            }
        }
        let mut pending = Temporary {
            directory: &self.fd,
            name: &temporary,
            file: File::from(fd),
            published: false,
        };
        // Creation with EXCL never truncates an existing regular file, hardlink or
        // symlink. fchmod also defeats a restrictive/nonstandard inherited umask.
        fs::fchmod(&pending.file, Mode::from_raw_mode(0o600))?;
        pending.file.write_all(bytes)?;
        pending.file.sync_all()?;
        prepared(&temporary)?;
        // Detect a replacement already present at this boundary. A malicious process
        // with the same UID can still race between statat and renameat; POSIX offers
        // no conditional rename by inode. NOREPLACE always protects the destination.
        pending.verify()?;
        if let Err(error) =
            fs::renameat_with(&self.fd, &temporary, &self.fd, name, RenameFlags::NOREPLACE)
        {
            // NOREPLACE decides publication. Classify an occupied symlink as
            // refused input rather than reporting a regular competing publisher.
            if error == Errno::EXIST
                && fs::statat(&self.fd, name, AtFlags::SYMLINK_NOFOLLOW).is_ok_and(|stat| {
                    fs::FileType::from_raw_mode(stat.st_mode) == fs::FileType::Symlink
                })
            {
                return Err(Errno::LOOP.into());
            }
            return Err(error.into());
        }
        pending.published = true;
        fs::fsync(&self.fd)?;
        Ok(())
    }
    pub(super) fn remove(&self, name: &OsStr) -> io::Result<()> {
        leaf(name)?;
        // unlinkat removes this directory entry, never the target of a symlink.
        match fs::unlinkat(&self.fd, name, AtFlags::empty()) {
            Ok(()) | Err(Errno::NOENT) => Ok(()),
            Err(error) => Err(error.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;
    use std::{
        fs as stdfs,
        sync::{Arc, Barrier},
        thread,
    };

    fn directory(root: &Path) -> io::Result<CacheDir> {
        CacheDir::open(root, &[], true)?.ok_or_else(|| io::Error::other("missing directory"))
    }

    #[test]
    fn invalid_cache_suffix_cannot_create_a_prefix() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let base = root.path().join("absent");
        for bad in ["..", "bad\0name"] {
            assert!(CacheDir::open(&base.join(bad), &[], true).is_err(), "bad base accepted");
            assert!(
                CacheDir::open(&base, &[OsStr::new("ok"), OsStr::new(bad)], true).is_err(),
                "bad child accepted"
            );
            hics_fm_test_fs::assert_absent!(base, "invalid tail created a directory");
        }
        Ok(())
    }

    #[test]
    fn admission_lock_rejects_symlink_and_stays_exclusive() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let dir = directory(root.path())?;
        let path = root.path().join(".hics-admission.lock");
        dir.write(OsStr::new("other"), b"original")?;
        symlink("other", &path)?;
        assert_eq!(dir.try_lock().err().and_then(|e| e.raw_os_error()), Some(libc::ELOOP));
        stdfs::remove_file(path)?;
        let held = dir.try_lock()?.ok_or_else(|| io::Error::other("missing lock"))?;
        assert!(dir.try_lock()?.is_none(), "second owner acquired the same lock");
        drop(held);
        assert!(dir.try_lock()?.is_some(), "unreleased cache lock");
        assert_eq!(stdfs::read(root.path().join("other"))?, b"original");
        Ok(())
    }

    #[test]
    fn exact_cache_components_and_no_symlink_traversal() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let dir = directory(root.path())?;
        for bad in ["", ".", "..", "sub/", "sub/.", "sub//", "sub/file", "/sub", "nul\0"] {
            let name = OsStr::new(bad);
            assert_eq!(
                directory_at(&dir.fd, name, true).err().map(|e| e.kind()),
                Some(io::ErrorKind::InvalidInput),
                "{bad:?}"
            );
            assert_eq!(
                dir.remove(name).err().map(|e| e.kind()),
                Some(io::ErrorKind::InvalidInput),
                "{bad:?}"
            );
        }
        let raw = OsStr::from_bytes(b"raw-\xff");
        dir.write(raw, b"data")?;
        assert_eq!(dir.read(raw, 4)?, Some(b"data".to_vec()));
        stdfs::create_dir(root.path().join("real"))?;
        symlink("real", root.path().join("alias"))?;
        assert_eq!(
            cache_open(&dir.fd, "alias/member", OFlags::CREATE | OFlags::WRONLY, Mode::RUSR).err(),
            Some(Errno::LOOP)
        );
        assert_eq!(stdfs::read_dir(root.path().join("real"))?.count(), 0);
        Ok(())
    }

    #[test]
    fn l2_metadata_record_limit_is_bounded() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let dir = directory(root.path())?;
        let accepted = vec![0u8; MAX_L2_RECORD_BYTES];
        dir.write(OsStr::new("record"), &accepted)?;
        assert_eq!(dir.read(OsStr::new("record"), MAX_L2_RECORD_BYTES)?, Some(accepted.clone()));
        assert!(
            dir.read(OsStr::new("record"), MAX_L2_RECORD_BYTES - 1).is_err(),
            "oversized L2 record read was accepted"
        );
        Ok(())
    }

    #[test]
    fn sparse_cache_usage_counts_allocated_sectors() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let file = std::fs::File::create(root.path().join("sparse"))?;
        file.set_len(1 << 28)?;
        let m = file.metadata()?;
        let entries = directory(root.path())?.entries()?;
        assert_eq!(
            entries[0].1,
            std::os::unix::fs::MetadataExt::blocks(&m) * 512,
            "sparse allocation"
        );
        assert!(entries[0].1 < m.len(), "fixture must be sparse, allocated {}", entries[0].1);
        Ok(())
    }
    #[test]
    fn pinned_parent_survives_path_substitution() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let base = root.path().join("cache");
        let dir = directory(&base)?;
        let outside = root.path().join("outside");
        stdfs::create_dir(&outside)?;
        let pinned = root.path().join("pinned");
        stdfs::rename(&base, &pinned)?;
        symlink(&outside, &base)?;
        dir.write(OsStr::new("entry"), b"original")?;
        assert_eq!(stdfs::read(pinned.join("entry"))?, b"original");
        hics_fm_test_fs::assert_absent!(outside.join("entry"));
        assert!(
            CacheDir::open(&base, &[], true).is_err(),
            "cache followed substituted parent {base:?}"
        );
        Ok(())
    }

    #[test]
    fn opened_leaf_is_pinned_when_name_becomes_symlink() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let dir = directory(root.path())?;
        let entry = root.path().join("entry");
        let victim = root.path().join("victim");
        stdfs::write(&entry, b"cached")?;
        stdfs::write(&victim, b"secret")?;
        // The rendezvous occurs after open/fstat and before reading.
        let rendezvous = Arc::new(Barrier::new(2));
        thread::scope(|scope| -> io::Result<()> {
            let gate = Arc::clone(&rendezvous);
            let entry = &entry;
            let victim = &victim;
            let root = &root;
            let writer = scope.spawn(move || -> io::Result<()> {
                gate.wait();
                stdfs::rename(entry, root.path().join("old"))?;
                symlink(victim, entry)?;
                gate.wait();
                Ok(())
            });
            let result = dir.read_observed(OsStr::new("entry"), 1024, || {
                rendezvous.wait();
                rendezvous.wait();
            });
            writer.join().map_err(|_| io::Error::other("writer panic"))??;
            // Rename may change ctime; either reject or return the pinned bytes.
            if let Ok(Some(bytes)) = result {
                assert_eq!(bytes, b"cached");
            }
            Ok(())
        })?;
        assert_eq!(stdfs::read(victim)?, b"secret");
        assert!(
            dir.read(OsStr::new("entry"), 1024).is_err(),
            "reopened cache entry followed symlink"
        );
        Ok(())
    }

    #[test]
    fn substituted_temporary_and_existing_destination_do_not_touch_victim() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let dir = directory(root.path())?;
        let victim = root.path().join("victim");
        stdfs::write(&victim, b"secret")?;
        let mut replaced = root.path().to_path_buf();
        let result = dir.write_observed(OsStr::new("entry"), b"cached", |temporary| {
            replaced.push(temporary);
            stdfs::remove_file(root.path().join(temporary))?;
            symlink(&victim, root.path().join(temporary))?;
            Ok(())
        });
        assert!(result.is_err(), "substituted temporary entry published");
        assert_eq!(stdfs::read_link(replaced)?, victim, "cleanup removed a different inode");
        hics_fm_test_fs::assert_absent!(root.path().join("entry"));
        symlink(&victim, root.path().join("entry"))?;
        assert!(
            dir.write(OsStr::new("entry"), b"cached")
                .is_err_and(|error| error.raw_os_error() == Some(Errno::LOOP.raw_os_error())),
            "cache write did not reject link with ELOOP"
        );
        assert!(
            dir.read(OsStr::new("entry"), 32)
                .is_err_and(|error| error.raw_os_error() == Some(Errno::LOOP.raw_os_error())),
            "cache read did not reject link with ELOOP"
        );
        assert_eq!(stdfs::read(victim)?, b"secret");
        Ok(())
    }

    #[test]
    fn aborted_publication_leaves_no_final_or_temporary_file() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let dir = directory(root.path())?;
        let result = dir.write_observed(OsStr::new("entry.png"), b"complete", |temp| {
            assert_eq!(stdfs::read(root.path().join(temp))?, b"complete");
            hics_fm_test_fs::assert_absent!(root.path().join("entry.png"));
            Err(io::Error::other("injected before publish"))
        });
        assert!(
            result.is_err_and(|e| e.to_string() == "injected before publish"),
            "injected pre-publication error lost"
        );
        assert_eq!(stdfs::read_dir(root.path())?.count(), 0);
        Ok(())
    }

    #[test]
    fn concurrent_publish_has_exactly_one_winner() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let gate = Arc::new(Barrier::new(2));
        let results = thread::scope(|scope| -> io::Result<Vec<io::Result<()>>> {
            let handles: Vec<_> = [b"first".as_slice(), b"second".as_slice()]
                .into_iter()
                .map(|bytes| {
                    let gate = Arc::clone(&gate);
                    let path = root.path();
                    scope.spawn(move || -> io::Result<()> {
                        directory(path)?.write_observed(OsStr::new("entry"), bytes, |_| {
                            gate.wait();
                            Ok(())
                        })
                    })
                })
                .collect();
            handles
                .into_iter()
                .map(|handle| handle.join().map_err(|_| io::Error::other("publisher panic")))
                .collect()
        })?;
        assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 1);
        assert_eq!(
            results
                .iter()
                .filter(|result| result
                    .as_ref()
                    .is_err_and(|error| error.kind() == io::ErrorKind::AlreadyExists))
                .count(),
            1
        );
        let bytes = stdfs::read(root.path().join("entry"))?;
        assert!(
            bytes == b"first" || bytes == b"second",
            "concurrent cache writes produced torn bytes: {bytes:?}"
        );
        assert_eq!(stdfs::read_dir(root.path())?.count(), 1, "temporary files cleaned up");
        Ok(())
    }

    #[test]
    fn fifo_directory_symlinks_and_oversized_leaf_are_refused() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let dir = directory(root.path())?;
        fs::mknodat(&dir.fd, "pipe", fs::FileType::Fifo, Mode::from_raw_mode(0o600), 0)?;
        assert!(dir.read(OsStr::new("pipe"), 1024).is_err(), "FIFO accepted as cached image");
        symlink(root.path(), root.path().join("app"))?;
        assert!(dir.child(OsStr::new("app")).is_err(), "symlink accepted as child cache directory");
        stdfs::write(root.path().join("large"), b"12345")?;
        assert!(dir.read(OsStr::new("large"), 4).is_err(), "read exceeded four-byte limit");
        Ok(())
    }
}
