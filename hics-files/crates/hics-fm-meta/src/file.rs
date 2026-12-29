//! Descriptor-only metadata access. No reads of the user's file contents.
use crate::{Error, Result};
use hics_fm_vfs::resolution;
use rustix::{
    fs::{self, Mode, OFlags, ResolveFlags, XattrFlags},
    io::Errno,
};
use std::{
    borrow::Cow,
    fs::{File, Metadata},
    os::unix::fs::MetadataExt,
    path::{Component, Path},
};

pub(crate) const WALK: ResolveFlags =
    ResolveFlags::BENEATH.union(ResolveFlags::NO_MAGICLINKS).union(ResolveFlags::NO_SYMLINKS);

/// Keep the namespace entry across admission. A pinned parent alone cannot
/// detect a redirect of an ancestor back to the original directory.
pub(crate) struct Target<'a> {
    root: File,
    relative: Cow<'a, Path>,
}

impl<'a> Target<'a> {
    pub(crate) fn new(path: &'a Path) -> Result<Self> {
        let relative =
            path.strip_prefix("/").map_err(|_| Error::Invalid("absolute path required"))?;
        if relative.components().any(|c| c == Component::ParentDir) {
            return Err(Error::Invalid("parent traversal"));
        }
        let relative = if relative.as_os_str().is_empty() { Path::new(".") } else { relative };
        let root = resolution::endpoint(Path::new("/"), OFlags::PATH | OFlags::DIRECTORY)?;
        Ok(Self { root, relative: Cow::Borrowed(relative) })
    }

    pub(crate) fn into_owned(self) -> Target<'static> {
        Target { root: self.root, relative: Cow::Owned(self.relative.into_owned()) }
    }

    pub(crate) fn directory(&self) -> Result<File> {
        open_at(&self.root, &self.relative, OFlags::DIRECTORY | OFlags::RDONLY, WALK)
    }

    fn lookup(&self) -> Result<File> {
        open_at(&self.root, &self.relative, OFlags::PATH, WALK)
    }

    pub(crate) fn pin(&self) -> Result<File> {
        reopen(&self.root, &self.relative, self.lookup()?, WALK)
    }

    pub(crate) fn confirm(&self, file: &File) -> Result<Metadata> {
        let named = match self.lookup() {
            Err(Error::Io(e))
                if matches!(e.raw_os_error(), Some(libc::ENOENT | libc::ENOTDIR | libc::ELOOP)) =>
            {
                return Err(Error::Conflict);
            },
            other => other?,
        };
        same_file(file, &named)
    }
}

pub(crate) fn pin(path: &Path) -> Result<File> {
    Target::new(path)?.pin()
}

pub(crate) fn same_file(file: &File, named: &File) -> Result<Metadata> {
    use rustix::fs::{AtFlags, StatxFlags};
    let mount = |fd: &File| -> Result<u64> {
        let id = StatxFlags::MNT_ID;
        let info = fs::statx(fd, c"", AtFlags::EMPTY_PATH | AtFlags::STATX_DONT_SYNC, id)?;
        if info.stx_mask & id.bits() == 0 {
            return Err(Error::Invalid("missing mount identity"));
        }
        Ok(info.stx_mnt_id)
    };
    let held = file.metadata()?;
    let current = named.metadata()?;
    if held.file_type() != current.file_type()
        || (held.dev(), held.ino()) != (current.dev(), current.ino())
        || mount(file)? != mount(named)?
    {
        return Err(Error::Conflict);
    }
    Ok(held)
}

pub(crate) fn open_at(dir: &File, name: &Path, flags: OFlags, walk: ResolveFlags) -> Result<File> {
    Ok(File::from(resolution::retry(|| {
        fs::openat2(dir, name, flags | OFlags::CLOEXEC | OFlags::NOFOLLOW, Mode::empty(), walk)
    })?))
}

// O_PATH cannot service flistxattr. Acquire the readable fd under the same
// lookup restrictions, retaining the probe until identity has been compared.
pub(crate) fn reopen(dir: &File, name: &Path, held: File, walk: ResolveFlags) -> Result<File> {
    let meta = held.metadata()?;
    let flags = OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOCTTY;
    if meta.is_dir() {
        return open_at(
            &held,
            Path::new("."),
            flags | OFlags::DIRECTORY,
            WALK | ResolveFlags::NO_XDEV,
        );
    }
    if !meta.is_file() {
        return Err(Error::Invalid("regular file or directory required"));
    }
    let file = open_at(dir, name, flags, walk)?;
    same_file(&held, &file)?;
    Ok(file)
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
        let target = Target::new(&path)?;
        let held = target.lookup()?;
        let readable = target.pin()?;
        disk::rename(&path, root.join("saved"))?;
        disk::write(&path, b"replacement")?;
        assert_eq!(readable.metadata()?.ino(), original.metadata()?.ino());
        assert!(
            matches!(target.confirm(&readable), Err(Error::Conflict)),
            "confirmation missed the replacement at {path:?}"
        );
        assert!(
            matches!(reopen(&target.root, &target.relative, held, WALK), Err(Error::Conflict)),
            "reopening the pinned inode accepted a replacement at {path:?}"
        );
        assert_eq!(pin(&root)?.metadata()?.ino(), disk::metadata(root)?.ino());
        Ok(())
    }

    #[test]
    fn xattr_names_stay_on_held_file_and_directory() -> Result<()> {
        use std::{fs as disk, os::unix::fs::symlink};
        for directory in [false, true] {
            let tmp = tempfile::tempdir()?;
            let path = tmp.path().join("item");
            let saved = tmp.path().join("saved");
            if directory {
                disk::create_dir(&path)?;
            } else {
                disk::write(&path, b"original")?;
            }
            let held = pin(&path)?;
            write(&held, "user.hics.marker", None, "before")?;
            disk::rename(&path, &saved)?;
            symlink(&saved, &path)?;
            assert!(crate::names(&path).is_err(), "followed symlink");
            disk::remove_file(&path)?;
            disk::write(&path, b"replacement")?;
            assert!(
                names(&held)?.iter().any(|key| key == b"user.hics.marker"),
                "held inode lost its marker after rename to {saved:?} (directory={directory})"
            );
            assert_eq!(read(&pin(&path)?, "user.hics.marker")?, None);
            let dangling = tmp.path().join("dangling");
            symlink(tmp.path().join("missing"), &dangling)?;
            assert!(crate::names(&dangling).is_err(), "accepted dangling link");
        }
        Ok(())
    }

    #[test]
    fn proc_descriptor_is_not_a_metadata_path() -> Result<()> {
        use std::os::fd::AsRawFd;
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("held");
        let file = File::options().read(true).write(true).create_new(true).open(&path)?;
        let alias = format!("/proc/{}/fd/{}", std::process::id(), file.as_raw_fd());
        let alias = Path::new(&alias);
        assert!(alias.symlink_metadata()?.is_symlink(), "missing procfs fixture");
        assert!(
            crate::names(alias).is_err(),
            "xattr listing accepted the procfs descriptor {alias:?}"
        );
        assert!(
            crate::edit(tmp.path(), alias, ("comment", "wrong"), |_| Ok(())).is_err(),
            "comment edit accepted the procfs descriptor {alias:?}"
        );
        assert_eq!(read(&file, "user.hics.comment")?, None);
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
