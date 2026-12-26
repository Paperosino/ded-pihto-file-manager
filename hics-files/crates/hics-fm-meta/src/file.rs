//! Descriptor-only metadata access. No reads of the user's file contents.
use crate::{Error, Result};
use rustix::{
    fs::{self, Mode, OFlags, XattrFlags},
    io::Errno,
};
use std::{fs::File, os::fd::AsRawFd, path::Path};

/// # Errors: returns an error when the operation fails.
pub(crate) fn pin(path: &Path) -> Result<File> {
    if !path.is_absolute() {
        return Err(Error::Invalid("absolute path required"));
    }
    let held = File::from(fs::open(
        path,
        OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )?);
    reopen(held)
}

/// # Errors: returns an error when the operation fails.
pub(crate) fn reopen(held: File) -> Result<File> {
    let meta = held.metadata()?;
    if !meta.is_file() && !meta.is_dir() {
        return Err(Error::Invalid("regular file or directory required"));
    }
    let file = fs::open(
        format!("/proc/self/fd/{}", held.as_raw_fd()),
        OFlags::RDONLY | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    )?;
    Ok(file.into())
}
/// # Errors: returns an error when the operation fails.
pub(crate) fn read(file: &File, key: &str) -> Result<Option<String>> {
    let mut buffer = vec![0; 65536];
    match fs::fgetxattr(file, key, buffer.as_mut_slice()) {
        Err(Errno::NODATA) => Ok(None),
        Err(Errno::RANGE) => Err(Error::Invalid("attribute exceeds 64 KiB")),
        Err(e) => Err(e.into()),
        Ok(n) => {
            buffer.truncate(n);
            Ok(Some(
                String::from_utf8(buffer)
                    .map_err(|_| Error::Invalid("invalid UTF-8 attribute, original retained"))?,
            ))
        },
    }
}
/// # Errors: returns an error when the operation fails.
pub(crate) fn write(file: &File, key: &str, old: Option<&str>, new: &str) -> Result<()> {
    if read(file, key)?.as_deref() != old {
        return Err(Error::Conflict);
    }
    let mode = if old.is_some() { XattrFlags::REPLACE } else { XattrFlags::CREATE };
    match fs::fsetxattr(file, key, new.as_bytes(), mode) {
        Err(Errno::EXIST | Errno::NODATA) => Err(Error::Conflict),
        other => Ok(other?),
    }
}
/// # Errors: returns an error when the operation fails.
pub(crate) fn verify(file: &File, key: &str, expected: &str) -> Result<()> {
    if read(file, key)?.as_deref() != Some(expected) {
        return Err(Error::Conflict);
    }
    Ok(())
}
/// # Errors: returns an error when the operation fails.
pub(crate) fn names(file: &File) -> Result<Vec<Vec<u8>>> {
    let mut buf = vec![0; 65536];
    let n = fs::flistxattr(file, buf.as_mut_slice())?;
    Ok(buf
        .get(..n)
        .ok_or(Error::Invalid("invalid xattr buffer length"))?
        .split(|b| *b == 0)
        .filter(|k| !k.is_empty())
        .map(<[u8]>::to_vec)
        .collect())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn writer_before_or_after_publication_is_detected() -> Result<()> {
        let file = tempfile::tempfile()?;
        let key = "user.hics.comment";
        write(&file, key, None, "first")?;
        assert!(
            matches!(write(&file, key, None, "stale"), Err(Error::Conflict)),
            "create after external insert must conflict"
        );
        write(&file, key, Some("first"), "mine")?;
        std::thread::scope(|s| {
            s.spawn(|| fs::fsetxattr(&file, key, b"external", XattrFlags::REPLACE))
                .join()
                .map_err(|_| Error::Invalid("writer panicked"))?
                .map_err(Error::from)
        })?;
        assert!(
            matches!(verify(&file, key, "mine"), Err(Error::Conflict)),
            "external update before verification must conflict"
        );
        assert_eq!(
            read(&file, key)?.as_deref(),
            Some("external"),
            "verification must not revert external update"
        );
        Ok(())
    }
}
