//! Descriptor-only metadata access. No reads of the user's file contents.
use crate::{Error, Result};
use hics_fm_vfs::resolution;
use rustix::{
    fs::{self, Mode, OFlags, ResolveFlags, XattrFlags},
    io::Errno,
};
use std::{fs::File, path::Path};

/// # Errors: returns an error when the operation fails.
pub(crate) fn pin(path: &Path) -> Result<File> {
    if !path.is_absolute() {
        return Err(Error::Invalid("absolute path required"));
    }
    let held = resolution::endpoint(path, OFlags::PATH | OFlags::NOFOLLOW)?;
    reopen(held)
}

/// # Errors: returns an error when the operation fails.
pub(crate) fn reopen(held: File) -> Result<File> {
    let meta = held.metadata()?;
    if !meta.is_file() && !meta.is_dir() {
        return Err(Error::Invalid("regular file or directory required"));
    }
    if meta.is_file() {
        return Ok(resolution::read_pin(&held)?);
    }
    let file = resolution::retry(|| {
        fs::openat2(
            &held,
            c".",
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::empty(),
            ResolveFlags::BENEATH
                | ResolveFlags::NO_MAGICLINKS
                | ResolveFlags::NO_SYMLINKS
                | ResolveFlags::NO_XDEV,
        )
    })?;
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
        Err(error) => Err(attribute_write_error(error, old.is_some(), || {
            fs::fstatfs(file).is_ok_and(|stat| stat.f_type == 0x6969)
        })),
        Ok(()) => Ok(()),
    }
}

// A readable native value cannot be superseded by a cache-only update.
// Preserve the EACCES fallback only when the snapshot lacked the attribute.
fn attribute_write_error(error: Errno, replacing: bool, on_nfs: impl FnOnce() -> bool) -> Error {
    if (error == Errno::PERM || (replacing && error == Errno::ACCESS)) && on_nfs() {
        Error::NfsMetadataDenied
    } else {
        error.into()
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
    fn metadata_rejects_redirects_and_keeps_original_inode() -> Result<()> {
        use std::{
            fs as disk,
            os::unix::fs::{MetadataExt, symlink},
        };
        let base = tempfile::tempdir()?;
        let root = base.path().join("root");
        let alias = base.path().join("alias");
        disk::create_dir(&root)?;
        symlink(&root, &alias)?;
        let path = root.join("original");
        let original = File::create(&path)?;
        assert!(
            pin(&alias.join("original")).is_err(),
            "Pinning must reject a symlink in a parent component"
        );
        assert!(pin(&alias).is_err(), "Pinning must reject a final symlink");
        assert!(
            pin(&root.join("../root/original")).is_err(),
            "Pinning must reject parent directory traversal"
        );
        let held = resolution::endpoint(&path, OFlags::PATH)?;
        disk::rename(&path, root.join("saved"))?;
        disk::write(&path, b"replacement")?;
        assert_eq!(reopen(held)?.metadata()?.ino(), original.metadata()?.ino());
        assert_eq!(pin(&root)?.metadata()?.ino(), disk::metadata(root)?.ino());
        Ok(())
    }

    #[test]
    fn nfs_metadata_annotation_denial_is_descriptor_specific() {
        for (error, replacing) in [(Errno::PERM, false), (Errno::PERM, true), (Errno::ACCESS, true)]
        {
            assert!(
                matches!(
                    attribute_write_error(error, replacing, || true),
                    Error::NfsMetadataDenied
                ),
                "NFS denial lost its classification: {error}, replacing={replacing}"
            );
            assert!(
                matches!(attribute_write_error(error, replacing, || false), Error::Io(e)
                    if e.raw_os_error() == Some(error.raw_os_error())),
                "local error changed: {error}, replacing={replacing}"
            );
        }
        let mut queried = false;
        let error = attribute_write_error(Errno::ACCESS, false, || {
            queried = true;
            true
        });
        assert!(
            !queried && matches!(error, Error::Io(_)),
            "EACCES must preserve fallback semantics"
        );
    }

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
