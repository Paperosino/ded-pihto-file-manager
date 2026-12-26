//! Shared validated single-component paths for namespace mutations.
use hics_fm_core::{EntryName, Uri};
use hics_fm_vfs::VfsError;
use std::{
    ffi::{CStr, CString},
    fs::File,
    io,
};

pub(crate) fn split(uri: &Uri) -> Result<(&[u8], CString), VfsError> {
    let path = uri.local_bytes();
    let split = path.iter().rposition(|&byte| byte == b'/').ok_or_else(|| {
        VfsError::InvalidInput("namespace mutation requires an absolute child path".into())
    })?;
    let (parent, tail) = path
        .split_at_checked(split)
        .ok_or_else(|| VfsError::InvalidInput("missing parent".into()))?;
    let leaf = tail
        .strip_prefix(b"/")
        .ok_or_else(|| VfsError::InvalidInput("missing separator".into()))?;
    let name =
        EntryName::new(leaf.to_vec()).map_err(|error| VfsError::InvalidInput(error.to_string()))?;
    let parent = if split == 0 { b"/".as_slice() } else { parent };
    let name =
        CString::new(name.as_bytes()).map_err(|error| VfsError::InvalidInput(error.to_string()))?;
    Ok((parent, name))
}

#[must_use = "handle the opened resource or propagate the failure"]
pub(crate) fn open(parent: &[u8], uri: &Uri) -> Result<File, VfsError> {
    if !parent.starts_with(b"/") {
        return Err(VfsError::InvalidInput("absolute namespace parent required".into()));
    }
    entry(parent, libc::O_PATH | libc::O_DIRECTORY).map_err(|error| VfsError::from_io(error, uri))
}

/// Absolute namespace entry only. Ordinary absolute symlinks are valid here.
/// BENEATH starts at the acquired directory, never at the process cwd.
/// Caller-generated procfs reopenings of pinned fds are a separate operation.
pub(crate) fn entry(path: &[u8], flags: i32) -> io::Result<File> {
    absolute(path, flags, 0).map(File::from)
}

pub(crate) fn absolute(path: &[u8], flags: i32, mode: u32) -> io::Result<std::os::fd::OwnedFd> {
    use rustix::fs::{CWD, Mode, OFlags, ResolveFlags, openat2};
    if !path.starts_with(b"/") {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    retry_resolution(|| {
        openat2(
            CWD,
            path,
            OFlags::from_bits_retain(u32::from_ne_bytes(flags.to_ne_bytes())) | OFlags::CLOEXEC,
            Mode::from_raw_mode(mode),
            ResolveFlags::NO_MAGICLINKS,
        )
    })
    .map_err(io::Error::from)
}

pub(crate) fn opened(
    parent: &File,
    name: &CStr,
    flags: i32,
    mode: libc::mode_t,
) -> io::Result<File> {
    beneath(
        parent,
        name,
        rustix::fs::OFlags::from_bits_retain(u32::from_ne_bytes(flags.to_ne_bytes())),
        rustix::fs::Mode::from_raw_mode(mode),
    )
    .map(File::from)
    .map_err(io::Error::from)
}

pub(crate) fn beneath(
    parent: &File,
    name: impl rustix::path::Arg + Copy,
    flags: rustix::fs::OFlags,
    mode: rustix::fs::Mode,
) -> rustix::io::Result<std::os::fd::OwnedFd> {
    confined(parent, name, flags, mode, rustix::fs::ResolveFlags::empty())
}

/// Callers may only strengthen the resolution policy, never replace its base flags.
pub(crate) fn confined(
    parent: &impl std::os::fd::AsFd,
    name: impl rustix::path::Arg + Copy,
    flags: rustix::fs::OFlags,
    mode: rustix::fs::Mode,
    extra: rustix::fs::ResolveFlags,
) -> rustix::io::Result<std::os::fd::OwnedFd> {
    use rustix::fs::{OFlags, ResolveFlags, openat2};
    retry_resolution(|| {
        openat2(
            parent,
            name,
            flags | OFlags::CLOEXEC,
            mode,
            ResolveFlags::BENEATH | ResolveFlags::NO_MAGICLINKS | extra,
        )
    })
}

pub(crate) fn retry_resolution<T>(
    mut resolve: impl FnMut() -> rustix::io::Result<T>,
) -> rustix::io::Result<T> {
    let mut retries = 0;
    loop {
        match resolve() {
            Err(rustix::io::Errno::AGAIN) if retries < 3 => retries += 1,
            result => return result,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        os::unix::{ffi::OsStrExt, fs::symlink},
    };

    #[test]
    fn namespace_is_anchored_and_rejects_escape() -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let base = root.path().join("base");
        fs::create_dir(&base)?;
        fs::write(root.path().join("secret"), b"outside")?;
        symlink("../secret", base.join("escape"))?;
        fs::write(base.join("file"), b"original")?;
        let uri = Uri::from_absolute_bytes(base.as_os_str().as_bytes())?;
        assert!(
            matches!(open(b".", &uri), Err(VfsError::InvalidInput(_))),
            "relative parent resolved against cwd"
        );
        let dir = open(uri.local_bytes(), &uri)?;
        for name in [c"escape", c"../secret", c"/etc/passwd"] {
            assert_eq!(
                opened(&dir, name, libc::O_RDONLY, 0).err().and_then(|e| e.raw_os_error()),
                Some(libc::EXDEV)
            );
        }
        fs::rename(&base, root.path().join("old"))?;
        fs::create_dir(&base)?;
        fs::write(base.join("file"), b"replacement")?;
        assert_eq!(std::io::read_to_string(opened(&dir, c"file", libc::O_RDONLY, 0)?)?, "original");
        Ok(())
    }

    #[test]
    fn resolution_retries_only_again_three_times() {
        use rustix::io::Errno;
        for (error, limit) in [(Errno::AGAIN, 4), (Errno::ACCESS, 1), (Errno::XDEV, 1)] {
            let mut n = 0;
            let result: rustix::io::Result<()> = retry_resolution(|| {
                n += 1;
                Err(error)
            });
            assert_eq!(result, Err(error));
            assert_eq!(n, limit);
        }
        let mut n = 0;
        assert_eq!(
            retry_resolution(|| {
                n += 1;
                if n < 4 { Err(Errno::AGAIN) } else { Ok(n) }
            }),
            Ok(4)
        );
    }

    #[test]
    fn uri_boundary_rejects_implicit_paths() -> Result<(), Box<dyn std::error::Error>> {
        for input in ["relative", "../file", "/tmp/file", "file:relative", "file://host/path"] {
            assert!(Uri::parse(input).is_err(), "accepted implicit path {input}");
        }
        assert!(
            Uri::from_absolute_bytes(b"relative").is_err(),
            "relative bytes accepted as absolute"
        );
        let uri = Uri::from_absolute_bytes(b"/dir/a#%\xff")?;
        assert_eq!(Uri::parse(uri.as_str())?, uri);
        let (parent, leaf) = split(&uri)?;
        assert_eq!(parent, b"/dir");
        assert_eq!(leaf.to_bytes(), b"a#%\xff");
        Ok(())
    }

    #[test]
    fn protected_flags_are_masked_and_distinct() -> Result<(), Box<dyn std::error::Error>> {
        let uri = Uri::parse("file:///object")?;
        for (flag, code) in [
            (libc::STATX_ATTR_IMMUTABLE, "vfs.immutable"),
            (libc::STATX_ATTR_APPEND, "vfs.append_only"),
        ] {
            let flag = u64::try_from(flag)?;
            let check = crate::sys::removal::preflight;
            check(0, flag, &uri)?;
            check(flag, 0, &uri)?;
            assert_eq!(check(flag, flag, &uri).err().map(|e| e.code()), Some(code));
        }
        Ok(())
    }
}

#[test]
fn local_capabilities_exclude_replace() {
    use hics_fm_vfs::{Capability as C, VfsBackend};
    let caps = crate::LocalBackend.capabilities();
    for op in [C::RenameNoReplace, C::CopyXattrs, C::SparseCopy] {
        assert!(caps.contains(&op), "local backend missing {op:?}");
    }
    assert!(!caps.contains(&C::AtomicReplace), "local backend incorrectly advertises replacement");
}

#[tokio::test]
async fn local_refuses_archive_stream_before_lookup() -> Result<(), Box<dyn std::error::Error>> {
    use hics_fm_vfs::{Capability, OpContext, VfsBackend};
    assert!(
        !crate::LocalBackend.capabilities().contains(&Capability::Stream),
        "local backend unexpectedly advertises archive streaming"
    );
    for path in [b"/missing".as_slice(), b"/raw-\xff", b"/"] {
        let uri = Uri::from_absolute_bytes(path)?;
        let cx = OpContext::new(hics_fm_core::DirGeneration(1));
        assert!(
            matches!(
                crate::LocalBackend.open_stream_source(&uri, cx).await,
                Err(VfsError::Unsupported { .. })
            ),
            "unavailable stream looked up {uri:?}"
        );
    }
    Ok(())
}

#[test]
fn shared_opener_refuses_implicit_cwd_and_parent_escape() -> Result<(), Box<dyn std::error::Error>>
{
    let dir = tempfile::tempdir()?;
    let root = File::open(dir.path())?;
    let flags = libc::O_PATH | libc::O_DIRECTORY;
    assert_eq!(
        crate::sys::open_at(None, c".", flags, 0).err().map(|e| e.kind()),
        Some(io::ErrorKind::InvalidInput)
    );
    assert_eq!(
        crate::sys::open_at(Some(&root), c"..", flags, 0).err().and_then(|e| e.raw_os_error()),
        Some(libc::EXDEV)
    );
    let opened = File::from(crate::sys::open_at(Some(&root), c".", flags, 0)?);
    use std::os::unix::fs::MetadataExt;
    assert_eq!(opened.metadata()?.ino(), root.metadata()?.ino());
    Ok(())
}

#[test]
fn exchanged_directory_cannot_redirect_parent_lookup() -> io::Result<()> {
    use rustix::fs::{RenameFlags, renameat_with};
    use std::{fs, sync::Barrier, thread};
    let temp = tempfile::tempdir()?;
    let make = |name: &str| -> io::Result<File> {
        let base = temp.path().join(name);
        fs::create_dir_all(base.join("slot"))?;
        fs::write(base.join("marker"), name)?;
        File::open(base)
    };
    let inside = make("inside")?;
    let outside = make("outside")?;
    let read = || -> io::Result<()> {
        let file = opened(&inside, c"slot/../marker", libc::O_RDONLY, 0)?;
        assert_eq!(io::read_to_string(file)?, "inside");
        Ok(())
    };
    read()?;
    let start = Barrier::new(2);
    thread::scope(|scope| -> io::Result<()> {
        let mover = scope.spawn(|| -> io::Result<()> {
            start.wait();
            for _ in 0..2048 {
                renameat_with(&inside, "slot", &outside, "slot", RenameFlags::EXCHANGE)?;
            }
            Ok(())
        });
        start.wait();
        for _ in 0..2048 {
            match read() {
                Ok(()) => {},
                Err(e) if matches!(e.raw_os_error(), Some(libc::EAGAIN | libc::EXDEV)) => {},
                Err(e) => return Err(e),
            }
        }
        mover.join().map_err(|_| io::Error::other("rename worker failed"))?
    })?;
    read()
}
