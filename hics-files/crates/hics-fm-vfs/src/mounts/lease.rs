//! Private mount leases. All mutation happens under the same runtime directory pin.
use crate::resolution::{endpoint, retry};
use rustix::fs::{
    self, AtFlags, FlockOperation, Mode, OFlags, ResolveFlags, flock, statat, unlinkat,
};
use rustix::io::Errno;
use std::{
    ffi::OsStr,
    fs::File,
    io,
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
    path::{Path, PathBuf},
};

const DIRECTORY: OFlags = OFlags::DIRECTORY.union(OFlags::RDONLY);
const LOCK: FlockOperation = FlockOperation::NonBlockingLockExclusive;

/// A pinned owner-only hics-fm directory in the runtime area.
pub struct Root {
    dir: File,
    path: PathBuf,
    uid: u32,
}

/// Holds the underlying directory, marker lock and parent until teardown.
pub struct PinnedLease {
    root: Root,
    mount: File,
    lock: File,
    path: PathBuf,
    marker: String,
}

impl Root {
    /// # Errors
    /// Rejects redirected or non-private roots, and propagates creation failures.
    pub fn open(base: &Path, uid: u32, create: bool) -> io::Result<Self> {
        let parent = endpoint(base, DIRECTORY)?;
        private(&parent, uid)?;
        if create {
            match fs::mkdirat(&parent, "hics-fm", Mode::RWXU) {
                Ok(()) | Err(Errno::EXIST) => {},
                Err(error) => return Err(error.into()),
            }
        }
        let dir = child(&parent, "hics-fm", DIRECTORY, Mode::empty())?;
        private(&dir, uid)?;
        Ok(Self { dir, path: base.join("hics-fm"), uid })
    }

    /// Only considers empty, unlocked markers recognized by the caller.
    /// # Errors
    /// Returns directory enumeration or metadata errors.
    pub fn sweep(&self, limit: usize, parse: fn(&str) -> Option<&str>) -> io::Result<()> {
        let scan = child(&self.dir, ".", DIRECTORY, Mode::empty())?;
        // A concurrent window can own the scan or be between mkdir and
        // locking its marker. Defer this opportunistic sweep without waiting.
        match flock(&scan, LOCK) {
            Err(Errno::AGAIN) => {
                tracing::debug!("mount sweep deferred while runtime is busy");
                return Ok(());
            },
            result => result?,
        }
        for entry in fs::Dir::new(scan)?.take(limit.saturating_add(2)) {
            let entry = entry?;
            let Ok(marker) = entry.file_name().to_str() else { continue };
            let Some(name) = parse(marker) else { continue };
            leaf(name.as_ref())?;
            if name == marker || entry.file_type() != fs::FileType::RegularFile {
                continue;
            }
            let Ok(lock) =
                child(&self.dir, marker, OFlags::RDONLY | OFlags::NONBLOCK, Mode::empty())
            else {
                continue;
            };
            let meta = lock.metadata()?;
            if !meta.is_file()
                || meta.uid() != self.uid
                || meta.mode() & 0o077 != 0
                || meta.nlink() != 1
                || meta.len() != 0
                || meta.ino() != entry.ino()
                || flock(&lock, LOCK).is_err()
            {
                continue;
            }
            if let Err(error) = release_at(&self.dir, name.as_ref(), marker.as_ref(), &lock, None) {
                tracing::warn!(kind = ?error.kind(), errno = error.raw_os_error(), "mount lease cleanup deferred");
            }
        }
        Ok(())
    }

    /// Reserve a fresh directory.
    /// # Errors
    /// Rejects collisions or marker substitution.
    pub fn reserve(self, name: &str, marker: &str) -> io::Result<PinnedLease> {
        leaf(name.as_ref())?;
        leaf(marker.as_ref())?;
        if name == marker {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        // The lock on the marker takes over once creation finishes. The
        // directory guard closes the O_EXCL-to-flock gap against sweepers.
        let guard = child(&self.dir, ".", DIRECTORY, Mode::empty())?;
        flock(&guard, LOCK)?;
        let lock = child(
            &self.dir,
            marker,
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL,
            Mode::RUSR | Mode::WUSR,
        )?;
        flock(&lock, LOCK)?;
        verify(&self.dir, marker.as_ref(), &lock)?;
        if let Err(error) = fs::mkdirat(&self.dir, name, Mode::RWXU) {
            verify(&self.dir, marker.as_ref(), &lock)?;
            unlinkat(&self.dir, marker, AtFlags::empty())?;
            return Err(error.into());
        }
        let mount = child(&self.dir, name, OFlags::PATH | OFlags::DIRECTORY, Mode::empty())?;
        private(&mount, self.uid)?;
        let path = self.path.join(name);
        let lease = PinnedLease { root: self, mount, lock, path, marker: marker.to_owned() };
        verify(&lease.root.dir, marker.as_ref(), &lease.lock)?;
        Ok(lease)
    }
}

impl PinnedLease {
    /// Path for external mount helpers. Internal cleanup always uses the pinned parent.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for PinnedLease {
    fn drop(&mut self) {
        if let Some(name) = self.path.file_name() {
            if let Err(error) = release_at(
                &self.root.dir,
                name,
                self.marker.as_ref(),
                &self.lock,
                Some(&self.mount),
            ) {
                tracing::warn!(kind = ?error.kind(), errno = error.raw_os_error(), "mount lease cleanup deferred");
            }
        }
    }
}

fn leaf(name: &OsStr) -> io::Result<()> {
    if name.is_empty() || name == "." || name == ".." || name.as_bytes().contains(&b'/') {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(())
}

fn child(dir: &File, name: &str, flags: OFlags, mode: Mode) -> rustix::io::Result<File> {
    retry(|| {
        fs::openat2(
            dir,
            name,
            flags | OFlags::CLOEXEC | OFlags::NOFOLLOW,
            mode,
            ResolveFlags::BENEATH
                | ResolveFlags::NO_MAGICLINKS
                | ResolveFlags::NO_SYMLINKS
                | ResolveFlags::NO_XDEV,
        )
    })
    .map(File::from)
}

fn private(dir: &File, uid: u32) -> io::Result<()> {
    let meta = dir.metadata()?;
    if !meta.is_dir() || meta.uid() != uid || meta.mode() & 0o077 != 0 {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(())
}

fn verify(dir: &File, name: &OsStr, lock: &File) -> io::Result<()> {
    let held = lock.metadata()?;
    let current = statat(dir, name, AtFlags::SYMLINK_NOFOLLOW)?;
    if !held.is_file()
        || held.len() != 0
        || current.st_size != 0
        || current.st_nlink != 1
        || current.st_dev != held.dev()
        || current.st_ino != held.ino()
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(())
}

fn release_at(
    dir: &File,
    mount: &OsStr,
    name: &OsStr,
    lock: &File,
    expected: Option<&File>,
) -> io::Result<()> {
    verify(dir, name, lock)?;
    if let Some(pin) = expected {
        // NO_XDEV refuses live mounts without entering them. A replacement
        // directory must never be treated as our original empty mount point.
        let original = pin.metadata()?;
        match child(
            dir,
            mount.to_str().ok_or(io::ErrorKind::InvalidInput)?,
            OFlags::PATH | OFlags::DIRECTORY,
            Mode::empty(),
        ) {
            Ok(current) => {
                let current = current.metadata()?;
                if (current.dev(), current.ino()) != (original.dev(), original.ino()) {
                    // Retire only our marker. It must not authorize deletion
                    // of the replacement by the next startup sweep.
                    remove_marker(dir, name, lock)?;
                    return Err(io::ErrorKind::InvalidData.into());
                }
            },
            Err(Errno::NOENT) => return remove_marker(dir, name, lock),
            Err(error) => return Err(error.into()),
        }
    }
    match unlinkat(dir, mount, AtFlags::REMOVEDIR) {
        Ok(()) | Err(Errno::NOENT) => {},
        Err(error) => return Err(error.into()),
    }
    remove_marker(dir, name, lock)
}

fn remove_marker(dir: &File, name: &OsStr, lock: &File) -> io::Result<()> {
    // Linux unlinkat cannot make the final identity check and unlink atomic.
    verify(dir, name, lock)?;
    unlinkat(dir, name, AtFlags::empty())?;
    Ok(())
}

/// Remove a private lease without opening or walking a mounted directory.
/// A live or nonempty mount retains its marker for the next sweep.
/// # Errors
/// Returns an error if the marker no longer names the locked inode or cleanup fails.
pub fn release(path: &Path, marker: &Path, lock: &File) -> io::Result<()> {
    let invalid = io::ErrorKind::InvalidInput;
    let parent = marker.parent().ok_or(invalid)?;
    let name = marker.file_name().ok_or(invalid)?;
    let mount = path.file_name().ok_or(invalid)?;
    if path.parent() != Some(parent) || mount == name {
        return Err(invalid.into());
    }
    let dir = endpoint(parent, OFlags::PATH | OFlags::DIRECTORY)?;
    release_at(&dir, mount, name, lock, None)
}

/// Best effort after teardown. Never include a mount path or remote identity in logs.
pub fn release_on_drop(path: &Path, marker: &Path, lock: &File) {
    if let Err(error) = release(path, marker, lock) {
        tracing::warn!(kind = ?error.kind(), errno = error.raw_os_error(), "mount lease cleanup deferred");
    }
}
