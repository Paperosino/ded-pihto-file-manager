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
        match fs::remove_dir(base.join(id)) {
            Ok(()) => {},
            Err(e) if e.kind() == io::ErrorKind::NotFound => {},
            Err(_) => continue,
        }
        fs::remove_file(item.path())?;
    }
    Ok(())
}

/// Held for the entire session, including teardown.
pub struct Lease {
    path: PathBuf,
    marker: PathBuf,
    _file: File,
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
        Ok(Self { path, marker, _file: file })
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
        if fs::remove_dir(&self.path).is_ok() {
            let _ = fs::remove_file(&self.marker);
        }
    }
}
