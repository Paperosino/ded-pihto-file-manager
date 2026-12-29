//! Hold the document and its parent from merge through publication.
use super::{VIEWS_BUDGET, invalid};
use hics_fm_vfs::resolution::{retry, state_directory};
use rustix::fs::{Mode, OFlags, RenameFlags, ResolveFlags, openat2};
use std::{
    fs::{File, Metadata, Permissions},
    io::{self, Read},
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::Path,
};
pub(crate) struct Document<'a> {
    parent: File,
    leaf: &'a str,
    limit: u64,
    original: Option<(File, Metadata)>,
}
impl<'a> Document<'a> {
    pub(super) fn open(path: &'a Path, create: bool) -> io::Result<Self> {
        let dir = parent(path.parent().ok_or_else(|| invalid("missing view parent"))?, create)?;
        Self::at(dir, path, VIEWS_BUDGET as u64)
    }
    pub(crate) fn existing(path: &'a Path, limit: u64) -> io::Result<Self> {
        let dir = state_directory(
            path.parent().ok_or_else(|| invalid("missing document parent"))?,
            false,
        )?;
        Self::at(dir, path, limit)
    }
    pub(crate) fn directory(&self) -> &File {
        &self.parent
    }
    pub(crate) fn at(parent: File, path: &'a Path, limit: u64) -> io::Result<Self> {
        let leaf = path
            .file_name()
            .and_then(|v| v.to_str())
            .ok_or_else(|| invalid("invalid document name"))?;

        let original = match source(&parent, leaf)? {
            Some(file) => {
                let meta = file.metadata()?;
                if !meta.is_file() || meta.len() > limit {
                    return Err(invalid("invalid state document"));
                }
                Some((file, meta))
            },
            None => None,
        };
        Ok(Self { parent, leaf, original, limit })
    }
    pub(crate) fn read(&self) -> io::Result<Option<Vec<u8>>> {
        let Some((file, before)) = &self.original else { return Ok(None) };
        let mut bytes = Vec::new();
        file.take(self.limit.saturating_add(1)).read_to_end(&mut bytes)?;
        if bytes.len() as u64 != before.len() || stamp(before) != stamp(&file.metadata()?) {
            return Err(invalid("state document changed during read"));
        }
        Ok(Some(bytes))
    }
    pub(crate) fn publish(self, data: &[u8]) -> io::Result<()> {
        self.publish_checked(data, || Ok(()))
    }

    pub(crate) fn publish_checked(
        self,
        data: &[u8],
        check: impl FnOnce() -> io::Result<()>,
    ) -> io::Result<()> {
        hics_fm_vfs::publication::publish(&self.parent, self.leaf, data, || -> io::Result<_> {
            let mode = if let Some((_, before)) = &self.original {
                let current = source(&self.parent, self.leaf)?
                    .ok_or_else(|| invalid("state document disappeared"))?;
                if stamp(before) != stamp(&current.metadata()?) {
                    return Err(invalid("state document replaced"));
                }
                RenameFlags::empty()
            } else {
                RenameFlags::NOREPLACE
            };
            // The private stage is synced. Cancellation here still leaves the target untouched.
            check()?;
            Ok(mode)
        })?;
        self.parent.sync_all()
    }
}
/// Read-only user configuration can link to another ordinary file. Resolve
/// external targets explicitly, never retry an escaping lookup with weaker flags.
pub(crate) fn open_input(path: &Path) -> io::Result<(File, File)> {
    use std::os::unix::ffi::OsStrExt;
    let base = path.parent().ok_or_else(|| invalid("missing input parent"))?;
    let dir = state_directory(base, false)?;
    let name = path.file_name().ok_or_else(|| invalid("missing input name"))?;
    let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NONBLOCK;
    let open = |parent: &File, target: &Path| {
        retry(|| {
            openat2(
                parent,
                target,
                flags,
                Mode::empty(),
                ResolveFlags::BENEATH | ResolveFlags::NO_MAGICLINKS,
            )
        })
    };
    let fd = match open(&dir, Path::new(name)) {
        Err(rustix::io::Errno::XDEV) => {
            let raw = rustix::fs::readlinkat(&dir, name, Vec::new())?;
            let target = Path::new(std::ffi::OsStr::from_bytes(raw.as_bytes()));
            let absolute = base.join(target);
            let root = state_directory(Path::new("/"), false)?;
            let fd = open(&root, absolute.strip_prefix("/").map_err(invalid)?)?;
            // A relative external link must still belong to the initial directory.
            if target.is_relative() {
                let current = state_directory(base, false)?.metadata()?;
                let held = dir.metadata()?;
                if (current.dev(), current.ino()) != (held.dev(), held.ino()) {
                    return Err(invalid("input parent replaced"));
                }
            }
            fd
        },
        result => result?,
    };
    Ok((dir, File::from(fd)))
}

pub(super) fn parent(dir: &Path, create: bool) -> io::Result<File> {
    let file = state_directory(dir, create)?;
    if dir.file_name() == Some(std::ffi::OsStr::new("hics-fm")) {
        let meta = file.metadata()?;
        if meta.uid() != hics_fm_backend_local::linux::effective_uid() {
            return Err(invalid("foreign history directory"));
        }
        if meta.mode() & 0o777 != 0o700 {
            file.set_permissions(Permissions::from_mode(0o700))?;
        }
    }
    Ok(file)
}
fn source(parent: &File, leaf: &str) -> io::Result<Option<File>> {
    match retry(|| {
        openat2(
            parent,
            leaf,
            OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NONBLOCK,
            Mode::empty(),
            ResolveFlags::BENEATH
                | ResolveFlags::NO_MAGICLINKS
                | ResolveFlags::NO_SYMLINKS
                | ResolveFlags::NO_XDEV,
        )
    }) {
        Ok(fd) => Ok(Some(File::from(fd))),
        Err(rustix::io::Errno::NOENT) => Ok(None),
        Err(e) => Err(e.into()),
    }
}
fn stamp(meta: &Metadata) -> (u64, u64, u64, i64, i64) {
    (meta.dev(), meta.ino(), meta.len(), meta.ctime(), meta.ctime_nsec())
}

#[test]
fn linked_inputs_reanchor_and_refuse_magic_targets() -> io::Result<()> {
    use std::{
        fs,
        os::{fd::AsRawFd, unix::fs::symlink},
    };
    let temp = tempfile::tempdir()?;
    let cfg = temp.path().join("cfg");
    fs::create_dir(&cfg)?;
    let target = temp.path().join("external");
    fs::write(&target, b"data")?;
    let held = File::open(&target)?;
    let link = cfg.join("input");
    for name in [Path::new("../external"), target.as_path()] {
        symlink(name, &link)?;
        assert_eq!(super::read_bounded(&link, 4)?.as_deref(), Some(b"data".as_slice()));
        assert!(super::read_bounded(&link, 3).is_err(), "byte limit bypass");
        fs::remove_file(&link)?;
    }
    symlink(format!("/proc/thread-self/fd/{}", held.as_raw_fd()), &link)?;
    assert!(super::read_bounded(&link, 4).is_err(), "read a magic target");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::symlink};
    #[test]
    fn edit_stays_with_parent_and_rejects_replaced_leaf() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let base = tmp.path().join("base");
        let saved = tmp.path().join("saved");
        let path = base.join("hics-fm/views.json");
        Document::open(&path, true)?.publish(b"original")?;
        let edit = Document::open(&path, false)?;
        assert_eq!(edit.read()?, Some(b"original".to_vec()));
        fs::rename(&base, &saved)?;
        Document::open(&path, true)?.publish(b"foreign")?;
        edit.publish(b"edited")?;
        assert_eq!(fs::read(saved.join("hics-fm/views.json"))?, b"edited");
        assert_eq!(fs::read(&path)?, b"foreign");
        let edit = Document::open(&path, false)?;
        fs::rename(&path, base.join("old"))?;
        fs::write(&path, b"changed")?;
        assert!(edit.publish(b"wrong").is_err(), "replaced leaf accepted");
        assert_eq!(fs::read(&path)?, b"changed");
        fs::remove_file(&path)?;
        let vacant = Document::open(&path, false)?;
        symlink(base.join("old"), &path)?;
        assert!(vacant.publish(b"wrong").is_err(), "occupied name replaced");
        assert!(Document::open(&path, false).is_err(), "followed leaf");
        assert_eq!(fs::read_dir(path.parent().ok_or_else(|| invalid("parent"))?)?.count(), 1);
        assert_eq!(fs::read(&path)?, b"foreign");
        Ok(())
    }
}
