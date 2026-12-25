//! Teardown of an empty private mount and its locked sibling marker.
use rustix::fs::{AtFlags, Mode, OFlags, open, statat, unlinkat};
use std::{fs::File, io, os::unix::fs::MetadataExt, path::Path};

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
    let dir = open(
        parent,
        OFlags::PATH | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )?;
    let held = lock.metadata()?;
    let verify = || -> io::Result<()> {
        let current = statat(&dir, name, AtFlags::SYMLINK_NOFOLLOW)?;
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
    };
    verify()?;
    match unlinkat(&dir, mount, AtFlags::REMOVEDIR) {
        Ok(()) | Err(rustix::io::Errno::NOENT) => {},
        Err(error) => return Err(error.into()),
    }
    // Linux unlinkat cannot make the final identity check and unlink atomic.
    verify()?;
    unlinkat(&dir, name, AtFlags::empty())?;
    Ok(())
}

/// Best effort after teardown. Never include a mount path or remote identity in logs.
pub fn release_on_drop(path: &Path, marker: &Path, lock: &File) {
    if let Err(error) = release(path, marker, lock) {
        tracing::warn!(kind = ?error.kind(), errno = error.raw_os_error(), "mount lease cleanup deferred");
    }
}
