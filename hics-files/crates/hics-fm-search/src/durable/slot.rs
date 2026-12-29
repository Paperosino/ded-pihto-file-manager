//! Only a directory with a private empty ownership marker may be retired.
use super::Result;
use hics_fm_vfs::resolution::retry;
use rustix::fs::{self, Mode, OFlags, RenameFlags, ResolveFlags};
use std::{
    ffi::{CStr, CString, OsStr},
    fs::File,
    io,
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
};

const DIR: OFlags = OFlags::DIRECTORY.union(OFlags::RDONLY);
const STRICT: ResolveFlags = ResolveFlags::BENEATH
    .union(ResolveFlags::NO_MAGICLINKS)
    .union(ResolveFlags::NO_SYMLINKS)
    .union(ResolveFlags::NO_XDEV);

pub(super) fn child(parent: &File, leaf: &CStr, flags: OFlags, mode: Mode) -> io::Result<File> {
    Ok(File::from(retry(|| {
        let access = if flags.contains(OFlags::PATH) { flags } else { flags | OFlags::NONBLOCK };
        fs::openat2(parent, leaf, access | OFlags::CLOEXEC, mode, STRICT)
    })?))
}
pub(super) fn marker(dir: &File) -> io::Result<File> {
    let file = child(dir, CString::new(super::MARK)?.as_c_str(), OFlags::RDONLY, Mode::empty())?;
    let m = file.metadata()?;
    if !m.is_file()
        || m.nlink() != 1
        || m.len() != 0
        || m.uid() != rustix::process::geteuid().as_raw()
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(file)
}
pub(super) fn name(full: bool) -> &'static CStr {
    if full { c"text-v3" } else { c"catalog-v3" }
}
pub(super) fn existing(parent: &File, full: bool) -> io::Result<Option<File>> {
    let dir = match child(parent, name(full), DIR, Mode::empty()) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        result => result?,
    };
    marker(&dir)?;
    Ok(Some(dir))
}
// A duplicate would share the offset. Dir::read_from reopens "." with plain openat.
fn cursor(dir: &File) -> io::Result<fs::Dir> {
    Ok(fs::Dir::new(child(dir, c".", DIR, Mode::empty())?)?)
}

pub(super) fn purge_staging(parent: &File, cancel: &impl Fn() -> bool) -> Result<()> {
    for entry in cursor(parent)? {
        crate::checkpoint(cancel)?;
        let entry = entry?;
        let leaf = entry.file_name();
        if !leaf.to_bytes().starts_with(b".catalog-") {
            continue;
        }
        let dir = match child(parent, leaf, DIR, Mode::empty()) {
            Ok(dir) => dir,
            Err(e)
                if matches!(
                    e.raw_os_error(),
                    Some(libc::ENOENT | libc::ENOTDIR | libc::ELOOP | libc::EXDEV)
                ) =>
            {
                continue;
            },
            Err(e) => return Err(e.into()),
        };
        if marker(&dir).is_ok() {
            crate::checkpoint(cancel)?;
            retire(parent, leaf, &dir)?;
        }
    }
    Ok(())
}
pub(super) fn files(dir: &File) -> io::Result<Vec<(std::ffi::OsString, std::fs::Metadata)>> {
    files_until(dir, &|| false)
}
pub(super) fn files_until(
    dir: &File,
    cancel: &impl Fn() -> bool,
) -> io::Result<Vec<(std::ffi::OsString, std::fs::Metadata)>> {
    let mut entries = Vec::new();
    for row in cursor(dir)? {
        if cancel() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let row = row?;
        let name = row.file_name();
        if matches!(name.to_bytes(), b"." | b"..") {
            continue;
        }
        let file = match child(dir, name, OFlags::PATH, Mode::empty()) {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        };
        let meta = file.metadata()?;
        if !meta.is_file() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        entries.push((OsStr::from_bytes(name.to_bytes()).to_owned(), meta));
    }
    Ok(entries)
}
pub(super) fn bytes(dir: &File) -> io::Result<u64> {
    Ok(files(dir)?.iter().fold(0_u64, |sum, (_, m)| sum.saturating_add(m.len())))
}
pub(super) fn retire(base: &File, name: &CStr, slot: &File) -> Result<()> {
    let _marker = marker(slot)?;
    hics_fm_backend_local::purge_directory(base, name, slot)?;
    Ok(())
}

pub(super) fn create(base: &File, full: bool) -> Result<File> {
    let name = format!(
        ".catalog-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| "clock")?
            .as_nanos()
    );
    let pending = CString::new(name).map_err(io::Error::other)?;
    fs::mkdirat(base, &pending, Mode::RWXU)?;
    let dir = child(base, &pending, DIR, Mode::empty())?;
    let lock = child(
        &dir,
        c".hics-index",
        OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL,
        Mode::RUSR | Mode::WUSR,
    )?;
    lock.sync_all()?;
    dir.sync_all()?;
    let original = dir.metadata()?;
    let check = child(base, &pending, DIR, Mode::empty())?.metadata()?;
    if (original.dev(), original.ino()) != (check.dev(), check.ino()) {
        return Err("replaced index staging directory".into());
    }
    let dest = if full { "text-v3" } else { "catalog-v3" };
    fs::renameat_with(base, &pending, base, dest, RenameFlags::NOREPLACE)
        .map_err(crate::SearchError::Publish)?;
    base.sync_all()?;
    Ok(dir)
}

pub(super) fn make_private(dir: &File, name: &OsStr) -> io::Result<()> {
    let name = CString::new(name.as_bytes())?;
    let file = child(dir, &name, OFlags::RDONLY, Mode::empty())?;
    let m = file.metadata()?;
    if !m.is_file() || m.nlink() != 1 || m.uid() != rustix::process::geteuid().as_raw() {
        return Err(io::Error::other("unexpected index file"));
    }
    fs::fchmod(file, Mode::RUSR | Mode::WUSR)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use hics_fm_vfs::resolution::state_directory;
    #[test]
    fn catalog_parent_exchange_never_enters_a_redirected_tree() -> Result<()> {
        use std::{os::unix::fs::symlink, sync::Barrier, thread};
        let temp = tempfile::tempdir()?;
        let root = state_directory(temp.path(), false)?;
        let live = temp.path().join("live");
        let parent = state_directory(&live.join("cache"), true)?;
        let expected = create(&parent, false)?.metadata()?;
        let foreign = temp.path().join("foreign");
        create(&state_directory(&foreign.join("cache"), true)?, false)?;
        symlink(&foreign, temp.path().join("redirect"))?;
        let exchange =
            || fs::renameat_with(&root, c"live", &root, c"redirect", RenameFlags::EXCHANGE);
        let observe = || -> Result<bool> {
            match state_directory(&live.join("cache"), false) {
                Ok(pin) => {
                    let actual = existing(&pin, false)?.ok_or("lost catalog")?.metadata()?;
                    assert_eq!((actual.dev(), actual.ino()), (expected.dev(), expected.ino()));
                    Ok(true)
                },
                Err(e)
                    if matches!(
                        e.raw_os_error(),
                        Some(libc::ELOOP | libc::ENOTDIR | libc::EAGAIN)
                    ) =>
                {
                    Ok(false)
                },
                Err(e) => Err(e.into()),
            }
        };
        exchange()?;
        assert!(!observe()?, "accepted a symlink ancestor");
        exchange()?;
        let start = Barrier::new(2);
        thread::scope(|scope| -> Result<()> {
            let mover = scope.spawn(|| -> io::Result<()> {
                start.wait();
                for _ in 0..256 {
                    exchange()?;
                }
                Ok(())
            });
            start.wait();
            for _ in 0..256 {
                observe()?;
            }
            mover.join().map_err(|_| io::Error::other("catalog exchange worker failed"))??;
            Ok(())
        })?;
        assert!(observe()?, "original catalog did not return");
        Ok(())
    }

    #[test]
    fn catalog_retirement_refuses_alias_and_stays_with_locked_parent() -> Result<()> {
        let d = tempfile::tempdir()?;
        let root = d.path().join("base");
        let parent = state_directory(&root, true)?;
        create(&parent, false)?;
        let saved = d.path().join("saved");
        std::fs::rename(&root, &saved)?;
        let replacement = state_directory(&root, true)?;
        create(&replacement, false)?;
        let sentinel = root.join("catalog-v3/keep");
        std::fs::write(&sentinel, b"survivor")?;
        std::os::unix::fs::symlink(&sentinel, saved.join("catalog-v3/link"))?;
        retire(&parent, name(false), &existing(&parent, false)?.ok_or("lost slot")?)?;
        assert_eq!(std::fs::read_dir(&saved)?.count(), 0);
        std::os::unix::fs::symlink(root.join("catalog-v3"), saved.join("text-v3"))?;
        assert!(existing(&parent, true).is_err(), "followed redirected slot");
        assert_eq!(std::fs::read(&sentinel)?, b"survivor");
        Ok(())
    }
}
