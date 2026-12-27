//! Private local state. Keep the staging name and final leaf relative to the same directory.
use super::Result;
use hics_fm_vfs::resolution::retry;
use rustix::fs::{self, AtFlags, Mode, OFlags, RenameFlags, ResolveFlags};
use std::{fs::File, io::Write, os::unix::fs::MetadataExt};

pub(super) fn publish(
    parent: &File,
    leaf: &str,
    data: &[u8],
    admit: impl FnOnce() -> Result<RenameFlags>,
) -> Result<()> {
    if matches!(leaf, "" | "." | "..") || leaf.contains('/') {
        return Err("invalid publication name".into());
    }
    let name = format!(
        ".hics-pending-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| "clock")?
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
    let result = (|| -> Result<()> {
        (&tmp).write_all(data)?;
        tmp.sync_all()?;
        let mode = admit()?;
        if !same_stage()? {
            return Err("staging file changed".into());
        }
        fs::renameat_with(parent, name.as_str(), parent, leaf, mode)?;
        Ok(())
    })();
    if result.is_err() && same_stage()? {
        fs::unlinkat(parent, name.as_str(), AtFlags::empty())?;
    }
    result
}
