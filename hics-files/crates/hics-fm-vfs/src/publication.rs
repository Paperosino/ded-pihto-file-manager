//! Private local state. Keep the staging name and final leaf relative to the same directory.
use crate::resolution::retry;
use rustix::fs::{self, AtFlags, Mode, OFlags, RenameFlags, ResolveFlags};
use std::{fs::File, io::Write, os::unix::fs::MetadataExt};

/// Write and sync a private stage, then ask the caller to validate the destination.
/// The caller controls directory sync and any locking of competing writers.
/// # Errors
/// Returns admission errors, invalid names, changed stages and filesystem failures.
pub fn publish<E: From<std::io::Error> + From<rustix::io::Errno>>(
    parent: &File,
    leaf: &str,
    data: &[u8],
    admit: impl FnOnce() -> Result<RenameFlags, E>,
) -> Result<(), E> {
    if matches!(leaf, "" | "." | "..") || leaf.contains('/') {
        return Err(std::io::Error::other("invalid publication name").into());
    }
    let name = format!(
        ".hics-pending-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(std::io::Error::other)?
            .as_nanos()
    );
    let tmp = File::from(retry(|| {
        fs::openat2(
            parent,
            name.as_str(),
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
            ResolveFlags::BENEATH | ResolveFlags::NO_MAGICLINKS | ResolveFlags::NO_SYMLINKS,
        )
    })?);
    let same_stage = || -> std::io::Result<bool> {
        let meta = tmp.metadata()?;
        let current = fs::statat(parent, name.as_str(), AtFlags::SYMLINK_NOFOLLOW)?;
        Ok((current.st_dev, current.st_ino, current.st_nlink) == (meta.dev(), meta.ino(), 1))
    };
    let result = (|| -> Result<(), E> {
        (&tmp).write_all(data)?;
        tmp.sync_all()?;
        let mode = admit()?;
        if !same_stage()? {
            return Err(std::io::Error::other("staging file changed").into());
        }
        fs::renameat_with(parent, name.as_str(), parent, leaf, mode)?;
        Ok(())
    })();
    if result.is_err() && same_stage()? {
        fs::unlinkat(parent, name.as_str(), AtFlags::empty())?;
    }
    result
}
