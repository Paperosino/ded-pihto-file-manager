//! Private mount leases. Never traverse the mounted filesystem during startup.
use rustix::fs::{FlockOperation, flock};
use std::{
    fs::{self, File},
    io,
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

fn root(create: bool) -> io::Result<PathBuf> {
    let base = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").ok_or(io::ErrorKind::NotFound)?);
    if !base.is_absolute() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let root = base.join("hics-fm");
    for path in [&base, &root] {
        if create && path == &root {
            if let Err(e) = fs::DirBuilder::new().mode(0o700).create(path) {
                if e.kind() != io::ErrorKind::AlreadyExists {
                    return Err(e);
                }
            }
        }
        let m = fs::symlink_metadata(path)?;
        if !m.is_dir() || m.uid() != rustix::process::getuid().as_raw() || m.mode() & 0o077 != 0 {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
    }
    Ok(root)
}

/// Remove only empty, tagged, unlocked directories. An active mount itself
/// prevents rmdir even in the short window while fusermount3 is exiting.
pub fn sweep() -> io::Result<()> {
    let base = match root(false) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        result => result?,
    };
    let gate = File::open(&base)?;
    flock(&gate, FlockOperation::NonBlockingLockExclusive)?;
    for item in fs::read_dir(&base)? {
        let item = item?;
        let name = item.file_name();
        let Some(id) = name.to_str().and_then(|s| s.strip_prefix(".archive-")) else { continue };
        if !ulid::Ulid::from_string(id).is_ok_and(|value| value.to_string() == id)
            || !item.file_type()?.is_file()
        {
            continue;
        }
        let Ok(file) = File::options()
            .read(true)
            .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
            .open(item.path())
        else {
            continue;
        };
        let metadata = file.metadata()?;
        if metadata.uid() != rustix::process::getuid().as_raw()
            || metadata.mode() & 0o077 != 0
            || metadata.len() != 0
            || metadata.nlink() != 1
        {
            continue;
        }
        if flock(&file, FlockOperation::NonBlockingLockExclusive).is_err() {
            continue;
        }
        hics_fm_vfs::mounts::lease::release_on_drop(&base.join(id), &item.path(), &file);
    }
    Ok(())
}

/// Held for the entire session, including teardown.
pub struct Lease {
    path: PathBuf,
    marker: PathBuf,
    lock: File,
}
impl Lease {
    /// Reserve a fresh owner-only directory and a separate crash marker.
    pub fn acquire() -> io::Result<Self> {
        let base = root(true)?;
        sweep()?;
        let gate = File::open(&base)?;
        flock(&gate, FlockOperation::NonBlockingLockExclusive)?;
        let id = ulid::Ulid::new().to_string();
        let marker = base.join(format!(".archive-{id}"));
        let path = base.join(id);
        let file = File::options().create_new(true).write(true).mode(0o600).open(&marker)?;
        flock(&file, FlockOperation::NonBlockingLockExclusive)?;
        if let Err(e) = fs::DirBuilder::new().mode(0o700).create(&path) {
            fs::remove_file(marker)?;
            return Err(e);
        }
        Ok(Self { path, marker, lock: file })
    }
    /// The mount directory. Never use as an output directory.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }
    /// Anonymous backing files live beside the lease, outside the mount.
    #[must_use]
    pub fn backing_root(&self) -> &Path {
        self.path.parent().unwrap_or(&self.path)
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        hics_fm_vfs::mounts::lease::release_on_drop(&self.path, &self.marker, &self.lock);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn release_removes_only_empty_mount_and_matching_marker() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let marker = root.path().join(".archive-test");
        let path = root.path().join("test");
        fs::create_dir(&path)?;
        let file = File::create_new(&marker)?;
        flock(&file, FlockOperation::NonBlockingLockExclusive)?;
        let data = path.join("data");
        fs::write(&data, b"untouched")?;
        assert!(
            hics_fm_vfs::mounts::lease::release(&path, &marker, &file).is_err(),
            "nonempty mount must refuse release"
        );
        assert_eq!(fs::read(&data)?, b"untouched");
        assert!(marker.is_file(), "failed release lost marker");
        fs::remove_file(data)?;
        hics_fm_vfs::mounts::lease::release(&path, &marker, &file)?;
        for entry in [&path, &marker] {
            assert_eq!(
                fs::symlink_metadata(entry).err().map(|e| e.kind()),
                Some(std::io::ErrorKind::NotFound),
                "expected removal of {entry:?}"
            );
        }
        Ok(())
    }

    #[test]
    fn release_refuses_a_replaced_or_linked_marker() -> io::Result<()> {
        for link in [false, true] {
            let root = tempfile::tempdir()?;
            let marker = root.path().join(".archive-test");
            let path = root.path().join("test");
            fs::create_dir(&path)?;
            let file = File::create_new(&marker)?;
            flock(&file, FlockOperation::NonBlockingLockExclusive)?;
            let lease = Lease { path: path.clone(), marker: marker.clone(), lock: file };
            let original = root.path().join("old");
            fs::rename(&marker, &original)?;
            if link {
                symlink(&original, &marker)?;
            } else {
                fs::write(&marker, b"")?;
            }
            drop(lease);
            assert!(marker.try_exists()?, "replacement was unlinked");
            assert!(path.is_dir(), "directory no longer belongs to this lease");
            assert_eq!(marker.is_symlink(), link);
        }
        Ok(())
    }
}
