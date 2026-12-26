//! Keep the selected directory alive across policy checks and catalog publication.
use super::*;
use rustix::fs::{AtFlags, Mode, OFlags, ResolveFlags, StatxFlags, openat2, statx};
use std::os::fd::AsRawFd;

pub(super) type Identity = (u64, u64);
pub(super) struct Scope {
    pub file: fs::File,
    pub path: PathBuf,
    pub mount: u64,
    pub id: Identity,
}
/// # Errors: returns an error when the operation fails.
pub(super) fn resolve<T>(mut call: impl FnMut() -> rustix::io::Result<T>) -> rustix::io::Result<T> {
    let mut left = 3;
    loop {
        match call() {
            Err(rustix::io::Errno::AGAIN) if left > 0 => left -= 1,
            result => return result,
        }
    }
}
impl Scope {
    /// # Errors: returns an error when the operation fails.
    pub(crate) fn select(path: &Path) -> Result<Self> {
        if !path.is_absolute() {
            return Err("absolute search root required".into());
        }
        let file = fs::File::from(resolve(|| {
            openat2(
                rustix::fs::CWD,
                path,
                OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC,
                Mode::empty(),
                ResolveFlags::NO_MAGICLINKS,
            )
        })?);
        let path = fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd()))?;
        if !path.is_absolute()
            || path == Path::new("/")
            || ["/proc", "/sys", "/dev"].iter().any(|p| path.starts_with(p))
            || !local_filesystem(rustix::fs::fstatfs(&file)?.f_type)
        {
            return Err("unsupported search root".into());
        }
        let meta = file.metadata()?;
        let stat = statx(&file, "", AtFlags::EMPTY_PATH, StatxFlags::from_bits_retain(MOUNT_MASK))?;
        if stat.stx_mask & MOUNT_MASK == 0 {
            return Err("missing root mount".into());
        }
        let scope = Self { file, path, id: (meta.dev(), meta.ino()), mount: stat.stx_mnt_id };
        scope.verify()?;
        Ok(scope)
    }
    /// # Errors: returns an error when the operation fails.
    pub(crate) fn exact(path: &Path) -> Result<Self> {
        let scope = Self::select(path)?;
        if path != scope.path {
            return Err("search root redirected".into());
        }
        Ok(scope)
    }
    /// # Errors: returns an error when the operation fails.
    pub(crate) fn verify(&self) -> Result<()> {
        let path = fs::read_link(format!("/proc/self/fd/{}", self.file.as_raw_fd()))?;
        let current = fs::symlink_metadata(&self.path)?;
        if path != self.path
            || !current.is_dir()
            || (current.dev(), current.ino()) != self.id
            || try_mount_id(&self.path)? != Some(self.mount)
        {
            return Err("search root changed".into());
        }
        Ok(())
    }
    /// # Errors: returns an error when the operation fails.
    pub(crate) fn metadata(&self, path: &Path) -> std::io::Result<fs::Metadata> {
        if path == self.path {
            return self.file.metadata();
        }
        let relative =
            path.strip_prefix(&self.path).map_err(|_| std::io::ErrorKind::InvalidInput)?;
        let fd = resolve(|| {
            openat2(
                &self.file,
                relative,
                OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::empty(),
                ResolveFlags::BENEATH
                    | ResolveFlags::NO_MAGICLINKS
                    | ResolveFlags::NO_SYMLINKS
                    | ResolveFlags::NO_XDEV,
            )
        })?;
        fs::File::from(fd).metadata()
    }
    /// # Errors: returns an error when the operation fails.
    pub(crate) fn finish<T>(&self, result: Result<T>) -> Result<T> {
        let value = result?;
        self.verify()?;
        if !indexing_allowed(&self.path)? {
            return Err("search scope excluded".into());
        }
        Ok(value)
    }
}

/// Resolve a parent once for adjacent entries. statx sees only a single leaf,
/// never an unchecked path containing intermediate links.
pub(super) struct StampReader<'a> {
    scope: &'a Scope,
    parent: Option<(PathBuf, fs::File)>,
}

impl<'a> StampReader<'a> {
    pub(crate) fn new(scope: &'a Scope) -> Self {
        Self { scope, parent: None }
    }
    /// # Errors: returns an error when the operation fails.
    pub(crate) fn read(&mut self, path: &Path) -> std::io::Result<(Stamp, bool)> {
        use std::io::ErrorKind::InvalidInput;
        if path == self.scope.path {
            return Ok((stamp(&self.scope.file.metadata()?), true));
        }
        let relative = path.strip_prefix(&self.scope.path).map_err(|_| InvalidInput)?;
        let name = relative.file_name().ok_or(InvalidInput)?;
        let parent = relative.parent().ok_or(InvalidInput)?;
        let dir = if parent.as_os_str().is_empty() {
            &self.scope.file
        } else {
            if self.parent.as_ref().is_none_or(|(p, _)| p != parent) {
                let fd = resolve(|| {
                    openat2(
                        &self.scope.file,
                        parent,
                        OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC,
                        Mode::empty(),
                        ResolveFlags::BENEATH
                            | ResolveFlags::NO_MAGICLINKS
                            | ResolveFlags::NO_SYMLINKS
                            | ResolveFlags::NO_XDEV,
                    )
                })?;
                self.parent = Some((parent.to_owned(), fd.into()));
            }
            &self.parent.as_ref().ok_or(InvalidInput)?.1
        };
        let mask =
            MOUNT_MASK | libc::STATX_TYPE | libc::STATX_INO | libc::STATX_SIZE | libc::STATX_CTIME;
        let info = statx(
            dir,
            name,
            AtFlags::SYMLINK_NOFOLLOW | AtFlags::NO_AUTOMOUNT,
            StatxFlags::from_bits_retain(mask),
        )?;
        if info.stx_mask & mask != mask || info.stx_mnt_id != self.scope.mount {
            return Err(std::io::Error::from_raw_os_error(libc::EXDEV));
        }
        let current = (
            rustix::fs::makedev(info.stx_dev_major, info.stx_dev_minor),
            info.stx_ino,
            info.stx_size,
            info.stx_ctime.tv_sec,
            i64::from(info.stx_ctime.tv_nsec),
        );
        Ok((current, u32::from(info.stx_mode) & libc::S_IFMT == libc::S_IFDIR))
    }
}

#[cfg(test)]
mod tests {
    //! tests module for scope.
    use super::*;
    use std::os::unix::fs::symlink;

    fn tree() -> Result<(tempfile::TempDir, PathBuf)> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("tree");
        fs::create_dir(&root)?;
        fs::write(root.join("original.txt"), b"original")?;
        Ok((dir, root))
    }

    fn replace(root: &Path) -> Result<()> {
        fs::rename(root, root.with_extension("before"))?;
        fs::create_dir(root)?;
        fs::write(root.join("replacement.txt"), b"replacement")?;
        Ok(())
    }

    #[test]
    fn pinned_rows_never_switch_directory() -> Result<()> {
        let (_dir, root) = tree()?;
        let scope = Scope::exact(&root)?;
        let expected = fs::metadata(root.join("original.txt"))?;
        replace(&root)?;
        assert_eq!(scope.metadata(&root.join("original.txt"))?.ino(), expected.ino());
        assert_eq!(
            scope.metadata(&root.join("replacement.txt")).err().map(|e| e.kind()),
            Some(std::io::ErrorKind::NotFound)
        );
        assert!(scope.finish(Ok(())).is_err(), "returned results after a root swap");
        Ok(())
    }

    #[test]
    fn ancestors_cannot_redirect_metadata() -> Result<()> {
        let (dir, root) = tree()?;
        let scope = Scope::exact(&root)?;
        fs::write(dir.path().join("outside"), b"private")?;
        symlink(dir.path(), root.join("alias"))?;
        assert!(scope.metadata(&root.join("alias"))?.is_symlink(), "lost link metadata");
        for p in ["alias/outside", "../outside"] {
            assert!(scope.metadata(&root.join(p)).is_err(), "read outside scope via {p}");
        }
        Ok(())
    }

    #[test]
    fn explicit_alias_and_saved_root_differ() -> Result<()> {
        let (dir, root) = tree()?;
        let alias = dir.path().join("alias");
        symlink(&root, &alias)?;
        assert_eq!(Scope::select(&alias)?.path, root);
        assert!(Scope::exact(&alias).is_err(), "saved scope followed a redirect");
        Ok(())
    }

    #[test]
    fn magic_and_virtual_roots_are_refused() -> Result<()> {
        let (_dir, root) = tree()?;
        let file = fs::File::open(root)?;
        let link = format!("/proc/self/fd/{}", file.as_raw_fd());
        for p in [link.as_str(), "/", "/sys", "/proc", "/dev", "."] {
            assert!(Scope::select(Path::new(p)).is_err(), "unexpected search root {p}");
        }
        Ok(())
    }

    #[test]
    fn late_marker_invalidates_answer() -> Result<()> {
        let (dir, root) = tree()?;
        let scope = Scope::exact(&root)?;
        symlink("missing", dir.path().join(".hics-noindex"))?;
        assert!(scope.finish(Ok("visible")).is_err(), "ancestor opt-out ignored");
        Ok(())
    }

    #[test]
    fn bounded_retry_preserves_other_errors() {
        use rustix::io::Errno;
        for (error, expected) in [(Errno::AGAIN, 4), (Errno::IO, 1), (Errno::XDEV, 1)] {
            let mut calls = 0;
            let result = resolve::<()>(|| {
                calls += 1;
                Err(error)
            });
            assert_eq!((calls, result), (expected, Err(error)));
        }
    }

    #[test]
    fn saved_catalog_requires_same_directory() -> Result<()> {
        for full in [false, true] {
            let (_dir, root) = tree()?;
            let cache = tempfile::tempdir()?;
            drop(durable::obtain(&root, cache.path(), false, full, false, &|| false)?);
            assert_eq!(durable::previous_root(cache.path(), full)?, root);
            replace(&root)?;
            assert!(
                durable::previous_root(cache.path(), full).is_err(),
                "reused selection on same mount"
            );
            assert!(
                durable::obtain(&root, cache.path(), false, full, true, &|| false).is_err(),
                "background indexed replacement"
            );
            let snap = durable::obtain(&root, cache.path(), false, full, false, &|| false)?;
            assert!(!snap.reused, "explicit request reused stale catalog");
        }
        Ok(())
    }

    #[test]
    fn pending_and_error_require_same_directory() -> Result<()> {
        for status in ["pending", "error"] {
            let (_dir, root) = tree()?;
            let scope = Scope::exact(&root)?;
            let cache = tempfile::tempdir()?;
            recovery::save(cache.path(), true, &scope, status)?;
            assert_eq!(durable::previous_root(cache.path(), true)?, root);
            replace(&root)?;
            assert!(
                durable::previous_root(cache.path(), true).is_err(),
                "resumed {status} on replacement"
            );
        }
        Ok(())
    }

    #[test]
    fn cancellation_precedes_root_io() -> Result<()> {
        let (dir, root) = tree()?;
        let paths = SearchPaths::new(dir.path().join("config"), dir.path().join("cache"))?;
        let uri = Uri::from_absolute_bytes(root.as_os_str().as_bytes())?;
        fs::remove_dir_all(&root)?;
        for mode in [false, true] {
            assert!(
                matches!(
                    search(&paths, uri.as_str(), "test", mode, || true),
                    Err(SearchError::Cancelled)
                ),
                "cancelled search reported unavailable"
            );
        }
        Ok(())
    }

    #[test]
    fn non_utf8_selection_round_trips() -> Result<()> {
        let (dir, root) = tree()?;
        let raw = dir.path().join(std::ffi::OsStr::from_bytes(b"raw-\xff"));
        fs::rename(root, &raw)?;
        let cache = tempfile::tempdir()?;
        drop(durable::obtain(&raw, cache.path(), false, false, false, &|| false)?);
        assert_eq!(durable::previous_root(cache.path(), false)?, raw);
        Ok(())
    }

    #[test]
    fn stamps_use_pinned_parent_and_reject_redirects() -> Result<()> {
        let (_dir, root) = tree()?;
        let scope = Scope::exact(&root)?;
        let folder = root.join("folder");
        fs::create_dir(&folder)?;
        let p = folder.join("leaf");
        fs::write(&p, b"first")?;
        let mut reader = StampReader::new(&scope);
        let original = stamp(&fs::symlink_metadata(&p)?);
        assert_eq!(reader.read(&p)?, (original, false));
        fs::rename(&folder, root.join("moved"))?;
        symlink("moved", &folder)?;
        assert_eq!(reader.read(&p)?, (original, false));
        assert!(StampReader::new(&scope).read(&p).is_err(), "followed redirected parent");
        assert!(reader.read(&root.join("../sibling")).is_err(), "escaped via parent");
        assert_eq!(reader.read(&folder)?, (stamp(&fs::symlink_metadata(&folder)?), false));
        Ok(())
    }
}
