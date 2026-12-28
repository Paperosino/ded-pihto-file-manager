//! Common descriptor operations for local endpoints.
use rustix::fs::{self, AtFlags, Mode, OFlags, ResolveFlags};
use std::{
    fs::File,
    io,
    os::{fd::AsRawFd, unix::fs::MetadataExt},
    path::Path,
};
/// Retry a lookup at most three times.
/// # Errors
/// Propagates persistent lookup failures.
pub fn retry<T>(mut call: impl FnMut() -> rustix::io::Result<T>) -> rustix::io::Result<T> {
    for _ in 0..3 {
        match call() {
            Err(rustix::io::Errno::AGAIN) => continue,
            other => return other,
        }
    }
    call()
}

const WALK: ResolveFlags = ResolveFlags::BENEATH.union(ResolveFlags::NO_MAGICLINKS);
const DIR: OFlags = OFlags::PATH.union(OFlags::DIRECTORY).union(OFlags::CLOEXEC);
// Resolve the ordinary "thread-self" symlink inside a verified procfs. NO_XDEV
// also excludes bind mounts over this process's fd directory.
fn descriptors() -> io::Result<File> {
    let proc = endpoint(Path::new("/proc"), DIR | OFlags::NOFOLLOW)?;
    if fs::fstatfs(&proc)?.f_type != libc::PROC_SUPER_MAGIC {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(File::from(retry(|| {
        fs::openat2(&proc, c"thread-self/fd", DIR, Mode::empty(), WALK | ResolveFlags::NO_XDEV)
    })?))
}

/// Enumerate this task's descriptors under verified procfs.
/// # Errors
/// Fails closed on missing procfs, mount crossings or lookup errors.
pub fn descriptor_entries() -> io::Result<fs::Dir> {
    let dir = descriptors()?;
    let entries = retry(|| {
        fs::openat2(
            &dir,
            c".",
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
            WALK | ResolveFlags::NO_SYMLINKS | ResolveFlags::NO_XDEV,
        )
    })?;
    Ok(fs::Dir::new(entries)?)
}

/// Obtain a path hint for an already pinned object. Revalidate it before use.
/// # Errors
/// Returns the lookup failure if the descriptor directory is unavailable.
pub fn path_hint(file: &File) -> io::Result<std::path::PathBuf> {
    use std::{ffi::OsString, os::unix::ffi::OsStringExt};
    let name = file.as_raw_fd().to_string();
    let raw = fs::readlinkat(descriptors()?, name.as_str(), Vec::new())?;
    Ok(OsString::from_vec(raw.into_bytes()).into())
}

fn mount(file: &File) -> io::Result<u64> {
    let id = fs::StatxFlags::MNT_ID;
    let value = fs::statx(file, c"", AtFlags::EMPTY_PATH | AtFlags::STATX_DONT_SYNC, id)?;
    if value.stx_mask & id.bits() == 0 {
        return Err(io::ErrorKind::Unsupported.into());
    }
    Ok(value.stx_mnt_id)
}

// dup shares the original seek position and write access. Only the final
// kernel-generated decimal component may traverse a magic link. Keep the
// source borrowed across that lookup and compare identity before handoff.
#[must_use = "check the decoder input before starting a subprocess"]
/// Open a separate read cursor.
/// # Errors
/// Rejects non-files, missing procfs and identity changes.
pub fn read_pin(file: &File) -> io::Result<File> {
    let before = file.metadata()?;
    if !before.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let dir = descriptors()?;
    let name = file.as_raw_fd().to_string();
    let input = File::from(retry(|| {
        fs::openat2(
            &dir,
            name.as_str(),
            OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NONBLOCK,
            Mode::empty(),
            ResolveFlags::empty(),
        )
    })?);
    let after = input.metadata()?;
    if !after.is_file()
        || mount(file)? != mount(&input)?
        || (before.dev(), before.ino()) != (after.dev(), after.ino())
    {
        return Err(io::Error::from_raw_os_error(libc::ESTALE));
    }
    Ok(input)
}
/// Publish a file without replacing an existing name.
/// # Errors
/// Rejects invalid leaves and propagates publication failures.
pub fn link_anonymous(file: &File, parent: &File, leaf: &[u8]) -> io::Result<()> {
    if leaf.is_empty() || leaf.contains(&b'/') || matches!(leaf, b"." | b"..") {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    match fs::linkat(file, c"", parent, leaf, AtFlags::EMPTY_PATH) {
        Ok(()) => return Ok(()),
        // Some kernels require CAP_DAC_READ_SEARCH for AT_EMPTY_PATH.
        Err(rustix::io::Errno::NOENT | rustix::io::Errno::PERM | rustix::io::Errno::INVAL) => {},
        Err(error) => return Err(error.into()),
    }
    let dir = descriptors()?;
    let name = file.as_raw_fd().to_string();
    fs::linkat(&dir, name.as_str(), parent, leaf, AtFlags::SYMLINK_FOLLOW)?;
    Ok(())
}

/// Pin an absolute local path below the namespace root.
/// # Errors
/// Rejects relative paths, symlinks, parent traversal and failed lookups.
pub fn endpoint(path: &Path, flags: OFlags) -> rustix::io::Result<File> {
    let relative = path.strip_prefix("/").map_err(|_| rustix::io::Errno::INVAL)?;
    if relative.components().any(|c| c == std::path::Component::ParentDir) {
        return Err(rustix::io::Errno::INVAL);
    }
    let root = fs::open("/", DIR, Mode::empty())?;
    let name = if relative.as_os_str().is_empty() { Path::new(".") } else { relative };
    retry(|| {
        fs::openat2(
            &root,
            name,
            flags | OFlags::CLOEXEC,
            Mode::empty(),
            WALK | ResolveFlags::NO_SYMLINKS,
        )
    })
    .map(File::from)
}

/// Pin the state directory, optionally creating missing components with mode 0700.
/// # Errors
/// Returns path validation, lookup, creation or parent sync failures.
pub fn state_directory(path: &Path, create: bool) -> io::Result<File> {
    use std::path::Component;
    let flags = OFlags::DIRECTORY | OFlags::RDONLY | OFlags::CLOEXEC;
    match endpoint(path, flags) {
        Ok(dir) => return Ok(dir),
        Err(rustix::io::Errno::NOENT) if create => {},
        Err(e) => return Err(e.into()),
    }
    // endpoint has already rejected relative inputs and parent traversal.
    let mut parent = fs::open("/", DIR, Mode::empty())?;
    let resolve = WALK | ResolveFlags::NO_SYMLINKS;
    for part in path.components() {
        let Component::Normal(name) = part else { continue };
        let child = || retry(|| fs::openat2(&parent, name, DIR, Mode::empty(), resolve));
        parent = match child() {
            Err(rustix::io::Errno::NOENT) => {
                match fs::mkdirat(&parent, name, Mode::RWXU) {
                    Ok(()) => File::from(retry(|| {
                        fs::openat2(&parent, c".", flags, Mode::empty(), resolve)
                    })?)
                    .sync_all()?,
                    Err(rustix::io::Errno::EXIST) => {},
                    Err(e) => return Err(e.into()),
                }
                child()?
            },
            result => result?,
        };
    }
    Ok(File::from(retry(|| fs::openat2(&parent, c".", flags, Mode::empty(), resolve))?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustix::io::Errno;
    #[test]
    fn three_retries_only_for_unstable_resolution() {
        for (error, expected) in
            [(Errno::AGAIN, 4), (Errno::XDEV, 1), (Errno::LOOP, 1), (Errno::ACCESS, 1)]
        {
            let mut calls = 0;
            let result = retry(|| {
                calls += 1;
                Err::<(), _>(error)
            });
            assert_eq!(result, Err(error));
            assert_eq!(calls, expected);
        }
        let mut calls = 0;
        assert_eq!(
            retry(|| {
                calls += 1;
                if calls < 4 { Err(Errno::AGAIN) } else { Ok(()) }
            }),
            Ok(())
        );
    }
}
