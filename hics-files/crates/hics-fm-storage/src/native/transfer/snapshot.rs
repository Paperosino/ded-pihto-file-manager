//! Anonymous staging for DAV bodies before publication.
use rustix::fs::{Mode, OFlags, ResolveFlags, openat2};
use std::{fs::File, os::unix::fs::MetadataExt};
pub(super) fn dav_snapshot(dir: &File) -> std::io::Result<File> {
    use hics_fm_vfs::resolution::retry;
    use rustix::fs::{AtFlags, statat, unlinkat};
    let flags = OFlags::RDWR | OFlags::CLOEXEC | OFlags::EXCL;
    let mode = Mode::RUSR | Mode::WUSR;
    let walk = ResolveFlags::BENEATH | ResolveFlags::NO_MAGICLINKS | ResolveFlags::NO_SYMLINKS;
    match retry(|| openat2(dir, c".", flags | OFlags::TMPFILE, mode, walk)) {
        Ok(fd) => return Ok(File::from(fd)),
        Err(rustix::io::Errno::OPNOTSUPP | rustix::io::Errno::ISDIR | rustix::io::Errno::INVAL) => {
        },
        Err(e) => return Err(e.into()),
    }
    // A named fallback must be unlinked before any file body is written.
    let name = format!(".dav-{}", ulid::Ulid::generate());
    let file = File::from(retry(|| {
        openat2(dir, name.as_str(), flags | OFlags::CREATE | OFlags::NOFOLLOW, mode, walk)
    })?);
    let meta = file.metadata()?;
    let current = statat(dir, name.as_str(), AtFlags::SYMLINK_NOFOLLOW)?;
    if (meta.dev(), meta.ino(), 1) != (current.st_dev, current.st_ino, current.st_nlink) {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    unlinkat(dir, name.as_str(), AtFlags::empty())?;
    if file.metadata()?.nlink() != 0 {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    Ok(file)
}
#[cfg(test)]
mod snapshot_tests {
    use super::*;
    #[test]
    fn dav_body_is_anonymous_before_first_write_after_cache_swap() -> std::io::Result<()> {
        use std::{
            fs,
            io::{Read, Seek, Write},
        };
        let temp = tempfile::tempdir()?;
        let cache = temp.path().join("cache");
        let saved = temp.path().join("original");
        let dir = hics_fm_vfs::resolution::state_directory(&cache, true)?;
        fs::rename(&cache, &saved)?;
        std::os::unix::fs::symlink(&saved, &cache)?;
        assert!(
            hics_fm_vfs::resolution::state_directory(&cache, true).is_err(),
            "followed redirected cache"
        );
        let mut file = dav_snapshot(&dir)?;
        assert_eq!(file.metadata()?.nlink(), 0);
        file.write_all(b"payload")?;
        file.rewind()?;
        let mut data = Vec::new();
        file.read_to_end(&mut data)?;
        assert_eq!(data, b"payload");
        assert_eq!(fs::read_dir(saved)?.count(), 0);
        Ok(())
    }
}
