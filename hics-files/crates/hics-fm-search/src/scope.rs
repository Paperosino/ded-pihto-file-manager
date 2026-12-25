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

#[cfg(test)]
mod tests;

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
