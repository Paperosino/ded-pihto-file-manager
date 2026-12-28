//! Reject an unsupported search mount before resolving its first component.
//! Resolve aliases one pinned link at a time; a lexical prefix test alone
//! would allow a local alias pointing at an unavailable NFS export.
use super::{Mode, OFlags, ResolveFlags, openat2, resolve};
use std::{
    fs::File,
    io,
    os::unix::ffi::OsStrExt,
    path::{Component, Path, PathBuf},
};

fn supported(name: &[u8]) -> bool {
    matches!(
        name,
        b"ext2"
            | b"ext3"
            | b"ext4"
            | b"btrfs"
            | b"xfs"
            | b"tmpfs"
            | b"overlay"
            | b"zfs"
            | b"vfat"
            | b"exfat"
            | b"f2fs"
    )
}

pub(super) fn select(path: &Path) -> io::Result<File> {
    let plan = hics_fm_vfs::mounts::cached_plan()?;
    let allowed = |path: &Path| plan.permits_path(path, false, supported);
    // Keep ordinary local roots at one openat2. An alias or a path containing
    // ".." needs the full component check, including the expansion target.
    if !path.components().any(|c| c == Component::ParentDir) && allowed(path) {
        match resolve(|| {
            openat2(
                rustix::fs::CWD,
                path,
                OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC,
                Mode::empty(),
                ResolveFlags::NO_MAGICLINKS | ResolveFlags::NO_SYMLINKS,
            )
        }) {
            Ok(pin) => return Ok(pin.into()),
            Err(rustix::io::Errno::LOOP) => {},
            Err(error) => return Err(error.into()),
        }
    }
    walk(path, allowed)
}

fn walk(path: &Path, allowed: impl Fn(&Path) -> bool) -> io::Result<File> {
    let mut pending = path.to_owned();
    for _ in 0..=40 {
        let mut current = PathBuf::from("/");
        let mut parts = pending.components();
        let mut redirect = None;
        while let Some(part) = parts.next() {
            match part {
                Component::RootDir | Component::CurDir => continue,
                Component::ParentDir => {
                    current.pop();
                    continue;
                },
                Component::Normal(name) => current.push(name),
                Component::Prefix(_) => return Err(io::ErrorKind::InvalidInput.into()),
            }
            if !allowed(&current) {
                return Err(io::ErrorKind::Unsupported.into());
            }
            let pin = resolve(|| {
                openat2(
                    rustix::fs::CWD,
                    &current,
                    OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                    Mode::empty(),
                    ResolveFlags::NO_MAGICLINKS | ResolveFlags::NO_SYMLINKS,
                )
            })?;
            let metadata = File::from(pin);
            let kind = metadata.metadata()?.file_type();
            if kind.is_symlink() {
                let target = rustix::fs::readlinkat(&metadata, "", Vec::new())?;
                current.pop();
                current.push(std::ffi::OsStr::from_bytes(target.to_bytes()));
                current.push(parts.as_path());
                redirect = Some(current.clone());
                break;
            }
            if !kind.is_dir() {
                return Err(io::Error::from_raw_os_error(libc::ENOTDIR));
            }
            if parts.as_path().as_os_str().is_empty() {
                return Ok(metadata);
            }
        }
        let Some(next) = redirect else {
            if current == Path::new("/") {
                return Err(io::ErrorKind::Unsupported.into());
            }
            pending = current;
            continue;
        };
        pending = next;
    }
    Err(io::Error::from_raw_os_error(libc::ELOOP))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refuses_direct_and_redirected_mount_before_open() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let missing = temp.path().join("unavailable");
        let alias = temp.path().join("alias");
        std::os::unix::fs::symlink("unavailable", &alias)?;
        for name in [missing.clone(), alias] {
            let result = walk(&name.join("child"), |p| p != missing);
            assert!(
                matches!(result,Err(e) if e.kind()==io::ErrorKind::Unsupported),
                "remote component admitted via {name:?}"
            );
        }
        Ok(())
    }
}
