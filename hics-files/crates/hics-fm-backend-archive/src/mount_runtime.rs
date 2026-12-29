//! Private mount leases. Never traverse the mounted filesystem during startup.
use hics_fm_vfs::mounts::lease::{PinnedLease, Root};
use std::{
    io,
    path::{Path, PathBuf},
};

/// Held for the entire session, including teardown.
pub struct Lease(PinnedLease);
impl Lease {
    /// Reserve a fresh owner-only directory and a separate crash marker.
    /// # Errors
    /// Returns runtime or reservation failures.
    pub fn acquire() -> io::Result<Self> {
        let base = root(true)?;
        base.sweep(usize::MAX, marker_id)?;
        let id = ulid::Ulid::generate().to_string();
        Ok(Self(base.reserve(&id, &format!(".archive-{id}"))?))
    }
    /// The mount directory. Never use as an output directory.
    #[must_use]
    pub fn path(&self) -> &Path {
        self.0.path()
    }
    /// Anonymous backing files live beside the lease, outside the mount.
    #[must_use]
    pub fn backing_root(&self) -> &Path {
        self.path().parent().unwrap_or(self.path())
    }
}

fn root(create: bool) -> io::Result<Root> {
    let base = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").ok_or(io::ErrorKind::NotFound)?);
    Root::open(&base, rustix::process::getuid().as_raw(), create)
}

fn marker_id(name: &str) -> Option<&str> {
    let id = name.strip_prefix(".archive-")?;
    ulid::Ulid::from_string(id).is_ok_and(|value| value.to_string() == id).then_some(id)
}

/// Remove only empty, tagged, unlocked directories.
/// # Errors
/// Returns errors opening and enumerating the private runtime directory.
pub fn sweep() -> io::Result<()> {
    let base = match root(false) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        result => result?,
    };
    base.sweep(usize::MAX, marker_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustix::fs::{FlockOperation, flock};
    use std::{
        fs::{self, File},
        os::unix::fs::{PermissionsExt, symlink},
    };

    #[test]
    fn concurrent_sweep_defers_and_next_scan_reaps_only_abandoned_marker() -> io::Result<()> {
        let tmp =
            tempfile::Builder::new().permissions(fs::Permissions::from_mode(0o700)).tempdir()?;
        let root = Root::open(tmp.path(), rustix::process::getuid().as_raw(), true)?;
        let dir = tmp.path().join("hics-fm");
        let guard = File::open(&dir)?;
        flock(&guard, FlockOperation::NonBlockingLockExclusive)?;
        let id = ulid::Ulid::generate().to_string();
        let marker = dir.join(format!(".archive-{id}"));
        let mount = dir.join(&id);
        fs::create_dir(&mount)?;
        fs::set_permissions(&mount, fs::Permissions::from_mode(0o700))?;
        let held = File::create_new(&marker)?;
        held.set_permissions(fs::Permissions::from_mode(0o600))?;
        root.sweep(64, marker_id)?;
        assert!(mount.is_dir() && marker.is_file(), "crossed another creator's lock");
        flock(&held, FlockOperation::NonBlockingLockExclusive)?;
        drop(guard);
        root.sweep(64, marker_id)?;
        assert!(mount.is_dir() && marker.is_file(), "reaped a live marker");
        drop(held);
        root.sweep(64, marker_id)?;
        assert_eq!(fs::read_dir(dir)?.count(), 0);
        Ok(())
    }

    #[test]
    fn release_removes_only_empty_mount_and_matching_marker() -> io::Result<()> {
        let root =
            tempfile::Builder::new().permissions(fs::Permissions::from_mode(0o700)).tempdir()?;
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
            let root = tempfile::Builder::new()
                .permissions(fs::Permissions::from_mode(0o700))
                .tempdir()?;
            let runtime = Root::open(root.path(), rustix::process::getuid().as_raw(), true)?;
            let lease = Lease(runtime.reserve("test", ".archive-test")?);
            let marker = lease.backing_root().join(".archive-test");
            let path = lease.path().to_owned();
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
