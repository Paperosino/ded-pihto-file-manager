//! Common descriptor operations for local endpoints.
use rustix::fs::{self, AtFlags, Mode, OFlags, ResolveFlags};
use std::{fs::File, io, os::unix::fs::MetadataExt, path::Path};

const WALK: ResolveFlags = ResolveFlags::BENEATH.union(ResolveFlags::NO_MAGICLINKS);
const DIR: OFlags = OFlags::PATH.union(OFlags::DIRECTORY).union(OFlags::CLOEXEC);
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
fn proc_root() -> io::Result<File> {
    let proc = endpoint(Path::new("/proc"), DIR | OFlags::NOFOLLOW)?;
    if fs::fstatfs(&proc)?.f_type != libc::PROC_SUPER_MAGIC {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(proc)
}

pub(crate) fn proc_file(dir: &File, name: &std::ffi::CStr) -> io::Result<File> {
    let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW;
    let resolve = WALK | ResolveFlags::NO_SYMLINKS | ResolveFlags::NO_XDEV;
    Ok(retry(|| fs::openat2(dir, name, flags, Mode::empty(), resolve))?.into())
}

/// Read the one-minute load used by idle maintenance.
/// # Errors
/// Returns an error if procfs is unavailable or the first field is incomplete.
pub fn load_average() -> io::Result<f64> {
    use std::io::Read;
    let mut line = String::new();
    proc_file(&proc_root()?, c"loadavg")?.take(128).read_to_string(&mut line)?;
    line.split_once(' ')
        .and_then(|(first, _)| first.parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value >= 0.0)
        .ok_or_else(|| io::ErrorKind::InvalidData.into())
}

// self and thread-self are ordinary symlinks. Allow those inside procfs,
// but never cross a bind mount or follow a kernel magic link.
pub(crate) fn proc_directory(name: &std::ffi::CStr) -> io::Result<File> {
    let proc = proc_root()?;
    Ok(File::from(retry(|| {
        fs::openat2(&proc, name, DIR, Mode::empty(), WALK | ResolveFlags::NO_XDEV)
    })?))
}

fn descriptors() -> io::Result<File> {
    proc_directory(c"thread-self/fd")
}

/// Pin a numeric link under an already verified thread-local procfs table.
/// The caller keeps both handles live through any subsequent operation.
/// # Errors
/// Rejects mount crossings, non-links and entries outside procfs.
pub fn descriptor_link(
    dir: &impl std::os::fd::AsFd,
    file: &File,
) -> io::Result<(rustix::path::DecInt, File)> {
    let name = rustix::path::DecInt::from_fd(file);
    let link = File::from(retry(|| {
        fs::openat2(
            dir,
            name.as_str(),
            OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
            WALK | ResolveFlags::NO_SYMLINKS | ResolveFlags::NO_XDEV,
        )
    })?);
    if !link.metadata()?.is_symlink() || fs::fstatfs(&link)?.f_type != libc::PROC_SUPER_MAGIC {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok((name, link))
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
    let dir = descriptors()?;
    let (_, link) = descriptor_link(&dir, file)?;
    let raw = fs::readlinkat(&link, c"", Vec::new())?;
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

/// Open an already admitted pin without any pathname traversal.
/// The caller must check the allowed file type before opening and compare
/// the returned identity while the original pin is still borrowed.
/// # Errors
/// Returns the kernel error, including EINVAL on an unknown O_EMPTYPATH.
pub fn open_empty_path(file: &File, writable: bool) -> rustix::io::Result<File> {
    try_open_empty_path(file, writable)?.ok_or(rustix::io::Errno::INVAL)
}

// A kernel rejecting an unknown flag does so before attempting resolution.
// EINVAL after a retry is not evidence that the flag was unknown.
fn retry_empty_path<T>(
    mut call: impl FnMut() -> rustix::io::Result<T>,
) -> rustix::io::Result<Option<T>> {
    let mut first = true;
    retry(|| {
        let result = call();
        if first && matches!(result, Err(rustix::io::Errno::INVAL)) {
            return Ok(None);
        }
        first = false;
        result.map(Some)
    })
}

/// Like [`open_empty_path`], but distinguish initial EINVAL for compatibility.
/// The caller must enforce the same type and identity checks.
/// # Errors
/// Returns every other error, including EINVAL following EAGAIN.
pub fn try_open_empty_path(file: &File, writable: bool) -> rustix::io::Result<Option<File>> {
    // Linux UAPI asm-generic/fcntl.h. Neither rustix 1.1.6 nor libc 0.2.192
    // exports O_EMPTYPATH yet. Unknown openat2 flags are never ignored.
    let empty_path = OFlags::from_bits_retain(1 << 26);
    let access = if writable { OFlags::RDWR } else { OFlags::RDONLY };
    let flags = access | OFlags::CLOEXEC | OFlags::NONBLOCK | OFlags::NOCTTY | empty_path;
    let strict = WALK | ResolveFlags::NO_SYMLINKS | ResolveFlags::NO_XDEV;
    retry_empty_path(|| fs::openat2(file, c"", flags, Mode::empty(), strict).map(File::from))
}

fn reopen_readonly(file: &File) -> io::Result<File> {
    if let Some(input) = try_open_empty_path(file, false)? {
        return Ok(input);
    }

    // Linux 6.18 compatibility. dup shares the cursor and may preserve write
    // access. Never fall back on permission, resolution or resource failures.
    let dir = descriptors()?;
    let (name, _link) = descriptor_link(&dir, file)?;
    let access = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NONBLOCK | OFlags::NOCTTY;
    Ok(File::from(retry(|| {
        fs::openat2(&dir, name.as_str(), access, Mode::empty(), ResolveFlags::empty())
    })?))
}

#[must_use = "check the decoder input before starting a subprocess"]
/// Open a separate read cursor, including for an unlinked file.
/// # Errors
/// Rejects non-files, reopen failures and identity changes.
pub fn read_pin(file: &File) -> io::Result<File> {
    let before = file.metadata()?;
    if !before.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let input = reopen_readonly(file)?;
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
    let (name, _link) = descriptor_link(&dir, file)?;
    fs::linkat(&dir, name.as_str(), parent, leaf, AtFlags::SYMLINK_FOLLOW)?;
    Ok(())
}

// The namespace root is the sole absolute entry. BENEATH applies to
// every subsequent lookup, including creation after an initial ENOENT.
fn namespace_root() -> rustix::io::Result<File> {
    retry(|| {
        fs::openat2(
            fs::CWD,
            c"/",
            DIR,
            Mode::empty(),
            ResolveFlags::NO_MAGICLINKS | ResolveFlags::NO_SYMLINKS,
        )
    })
    .map(File::from)
}

fn below_root(root: &File, path: &Path, flags: OFlags) -> rustix::io::Result<File> {
    let relative = path.strip_prefix("/").map_err(|_| rustix::io::Errno::INVAL)?;
    if relative.components().any(|c| c == std::path::Component::ParentDir) {
        return Err(rustix::io::Errno::INVAL);
    }
    let name = if relative.as_os_str().is_empty() { Path::new(".") } else { relative };
    retry(|| {
        fs::openat2(
            root,
            name,
            flags | OFlags::CLOEXEC,
            Mode::empty(),
            WALK | ResolveFlags::NO_SYMLINKS,
        )
    })
    .map(File::from)
}

/// Pin an absolute local path below the namespace root.
/// # Errors
/// Rejects relative paths, symlinks, parent traversal and failed lookups.
pub fn endpoint(path: &Path, flags: OFlags) -> rustix::io::Result<File> {
    below_root(&namespace_root()?, path, flags)
}

/// Pin the state directory, optionally creating missing components with mode 0700.
/// # Errors
/// Returns path validation, lookup, creation or parent sync failures.
pub fn state_directory(path: &Path, create: bool) -> io::Result<File> {
    use std::path::Component;
    let flags = OFlags::DIRECTORY | OFlags::RDONLY | OFlags::CLOEXEC;
    let mut parent = namespace_root()?;
    match below_root(&parent, path, flags) {
        Ok(dir) => return Ok(dir),
        Err(rustix::io::Errno::NOENT) if create => {},
        Err(e) => return Err(e.into()),
    }
    // below_root has already rejected relative inputs and parent traversal.
    let resolve = WALK | ResolveFlags::NO_SYMLINKS;
    for part in path.components() {
        let Component::Normal(name) = part else { continue };
        let child = || retry(|| fs::openat2(&parent, name, DIR, Mode::empty(), resolve));
        parent = File::from(match child() {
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
        });
    }
    Ok(File::from(retry(|| fs::openat2(&parent, c".", flags, Mode::empty(), resolve))?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustix::io::Errno;
    #[test]
    fn load_average_uses_confined_proc_entry() -> io::Result<()> {
        let root = proc_root()?;
        let file = proc_file(&root, c"loadavg")?;
        assert_eq!(fs::fstatfs(&file)?.f_type, libc::PROC_SUPER_MAGIC);
        assert!(load_average()?.is_finite(), "invalid one-minute load");
        for (path, code) in [(c"self/stat", libc::ELOOP), (c"../etc/passwd", libc::EXDEV)] {
            assert_eq!(proc_file(&root, path).err().and_then(|e| e.raw_os_error()), Some(code));
        }
        Ok(())
    }

    #[test]
    fn read_pin_opens_path_only_file_with_independent_cursors() -> io::Result<()> {
        use std::io::{Read, Seek};
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        let pin = endpoint(&path, OFlags::PATH)?;
        let mut reader = read_pin(&pin)?;
        let mut second = read_pin(&pin)?;
        let mut byte = [0];
        reader.read_exact(&mut byte)?;
        assert_eq!(second.stream_position()?, 0);
        assert_eq!(reader.stream_position()?, 1);
        assert_eq!(reader.metadata()?.ino(), pin.metadata()?.ino());
        Ok(())
    }

    #[test]
    fn descriptor_leaf_must_be_a_procfs_link() -> io::Result<()> {
        let file = File::open(".")?;
        descriptor_link(&descriptors()?, &file)?;
        let fake = File::open(".")?;
        assert!(descriptor_link(&fake, &file).is_err(), "accepted a foreign directory");
        Ok(())
    }

    #[test]
    fn only_initial_einval_can_select_numeric_reopen() {
        for retries in 0..=3 {
            for terminal in [Ok(()), Err(Errno::INVAL), Err(Errno::ACCESS), Err(Errno::AGAIN)] {
                let mut calls = 0;
                let result = retry_empty_path(|| {
                    calls += 1;
                    if calls <= retries { Err(Errno::AGAIN) } else { terminal }
                });
                let expected = if retries == 0 && terminal == Err(Errno::INVAL) {
                    Ok(None)
                } else {
                    terminal.map(Some)
                };
                assert_eq!(result, expected);
                assert_eq!(calls, if terminal == Err(Errno::AGAIN) { 4 } else { retries + 1 });
            }
        }
    }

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
