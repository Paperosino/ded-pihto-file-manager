//! Shared validated single-component paths for namespace mutations.
use hics_fm_core::{EntryName, Uri};
use hics_fm_vfs::VfsError;
use std::{
    ffi::{CStr, CString},
    fs::File,
    io,
};

pub(crate) fn split(uri: &Uri) -> Result<(&[u8], CString), VfsError> {
    let (parent, name) = split_entry(uri)?;
    let name = CString::new(name).map_err(|error| VfsError::InvalidInput(error.to_string()))?;
    Ok((parent, name))
}

// rustix accepts raw bytes directly. Keep one validated name for all probes
// of a child and reserve owned C strings for callers that require them.
pub(crate) fn split_entry(uri: &Uri) -> Result<(&[u8], &[u8]), VfsError> {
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
    EntryName::validate(leaf).map_err(|error| VfsError::InvalidInput(error.to_string()))?;
    let parent = if split == 0 { b"/".as_slice() } else { parent };
    Ok((parent, leaf))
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

/// Only explicit navigation may leave the current directory through a
/// symbolic link. Never accept arbitrary relative paths, data access flags
/// or a caller-specified resolution mask at this boundary.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Observation {
    Follow,
    Listing,
    AnchoredListing,
}

pub(crate) fn observe_target(
    parent: &File,
    name: &[u8],
    policy: Observation,
) -> rustix::io::Result<std::os::fd::OwnedFd> {
    use rustix::fs::{Mode, OFlags, openat2};
    if name != b"." {
        EntryName::validate(name).map_err(|_| rustix::io::Errno::INVAL)?;
    }
    resolve_observation(policy, |flags| {
        openat2(parent, name, OFlags::PATH | OFlags::CLOEXEC, Mode::empty(), flags)
    })
}

fn resolve_observation<T>(
    policy: Observation,
    mut lookup: impl FnMut(rustix::fs::ResolveFlags) -> rustix::io::Result<T>,
) -> rustix::io::Result<T> {
    use rustix::fs::ResolveFlags;
    let mut flags = ResolveFlags::NO_MAGICLINKS | ResolveFlags::BENEATH;
    if policy != Observation::Follow {
        flags |= ResolveFlags::NO_XDEV;
    }
    // A symlink to a sibling (or absolute path) is valid during ordinary
    // browsing. Keep the same pinned parent and single component. Never
    // expand a magic link or relax confinement for recursive scans.
    // Share the EAGAIN budget across both lookups.
    retry_resolution(|| match lookup(flags) {
        Err(rustix::io::Errno::XDEV)
            if policy != Observation::AnchoredListing && flags.contains(ResolveFlags::BENEATH) =>
        {
            flags.remove(ResolveFlags::BENEATH);
            lookup(flags)
        },
        result => result,
    })
}

/// Random names for private scratch entries. Creation still requires exclusivity.
pub(crate) fn nonce() -> io::Result<[u8; 16]> {
    let mut nonce = [0u8; 16];
    let mut filled = 0;
    while filled < nonce.len() {
        let remaining =
            nonce.get_mut(filled..).ok_or_else(|| io::Error::other("invalid entropy offset"))?;
        match rustix::rand::getrandom(&mut *remaining, rustix::rand::GetRandomFlags::empty()) {
            Ok(0) => return Err(io::Error::other("no entropy returned")),
            Ok(count) if count <= remaining.len() => filled += count,
            Ok(_) => return Err(io::Error::other("invalid entropy length")),
            Err(rustix::io::Errno::INTR) => {},
            Err(error) => return Err(error.into()),
        }
    }
    Ok(nonce)
}

/// Scoped to a single blocking task. Never persist across a fork or a
/// worker handoff. Only the verified directory is shared within a window.
/// The numeric components must always come from live, borrowed files.
pub(crate) struct ProcDirectory(std::os::fd::OwnedFd);

impl ProcDirectory {
    pub(crate) fn open() -> io::Result<Self> {
        use rustix::fs::{Mode, OFlags, ResolveFlags};
        let proc = entry(b"/proc", libc::O_PATH | libc::O_DIRECTORY | libc::O_NOFOLLOW)?;
        if crate::sys::copy_io::filesystem(&proc)?.f_type != libc::PROC_SUPER_MAGIC {
            return Err(io::Error::from_raw_os_error(libc::EXDEV));
        }
        let descriptors = confined(
            &proc,
            c"self/fd",
            OFlags::PATH | OFlags::DIRECTORY,
            Mode::empty(),
            ResolveFlags::NO_XDEV,
        )?;

        Ok(Self(descriptors))
    }

    fn component(file: &File) -> String {
        use std::os::fd::AsRawFd;
        file.as_raw_fd().to_string()
    }

    pub(crate) fn publish(&self, file: &File, parent: &File, name: &CStr) -> io::Result<()> {
        use rustix::fs::{AtFlags, linkat};
        linkat(&self.0, Self::component(file), parent, name, AtFlags::SYMLINK_FOLLOW)?;
        Ok(())
    }

    pub(crate) fn reopen_regular(&self, pin: &File, writable: bool) -> io::Result<File> {
        self.reopen_checked(pin, writable, &pin.metadata()?)
    }

    fn reopen_checked(
        &self,
        pin: &File,
        writable: bool,
        original: &std::fs::Metadata,
    ) -> io::Result<File> {
        use rustix::fs::{Mode, OFlags, ResolveFlags, openat2};
        use std::os::unix::fs::MetadataExt;
        if !original.is_file() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let name = Self::component(pin);
        let access = if writable { OFlags::RDWR } else { OFlags::RDONLY };
        let file = File::from(retry_resolution(|| {
            openat2(
                &self.0,
                name.as_str(),
                access | OFlags::CLOEXEC | OFlags::NONBLOCK | OFlags::NOCTTY,
                Mode::empty(),
                ResolveFlags::empty(),
            )
        })?);
        let actual = file.metadata()?;
        if !actual.is_file() || original.dev() != actual.dev() || original.ino() != actual.ino() {
            return Err(io::Error::from_raw_os_error(libc::ESTALE));
        }
        Ok(file)
    }
}

/// Keep both descriptors alive through the syscall.
pub(crate) struct ProcPin<'a> {
    directory: ProcDirectory,
    file: &'a File,
}

impl<'a> ProcPin<'a> {
    pub(crate) fn new(file: &'a File) -> io::Result<Self> {
        Ok(Self { directory: ProcDirectory::open()?, file })
    }

    /// The kernel-reported name is observational. Callers must still check
    /// identity before treating a reopened path as the original object.
    pub(crate) fn path(&self) -> io::Result<std::path::PathBuf> {
        use std::os::unix::ffi::OsStringExt;
        let path = rustix::fs::readlinkat(
            &self.directory.0,
            ProcDirectory::component(self.file),
            Vec::new(),
        )?;
        Ok(std::ffi::OsString::from_vec(path.into_bytes()).into())
    }

    pub(crate) fn publish(&self, parent: &File, name: &CStr) -> io::Result<()> {
        self.directory.publish(self.file, parent, name)
    }
}

/// Obtain a fresh file description without resolving the caller's pathname twice.
/// Directory pins need no procfs. Linux has no AT_EMPTY_PATH for reopening a
/// regular O_PATH fd: only the generated numeric component can be a magic link.
pub(crate) fn reopen_pin(pin: &File, writable: bool) -> io::Result<File> {
    let original = pin.metadata()?;
    if original.is_dir() && !writable {
        return opened(pin, c".", libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW, 0);
    }
    if !original.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    ProcDirectory::open()?.reopen_checked(pin, writable, &original)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        os::unix::{ffi::OsStrExt, fs::symlink},
    };

    #[test]
    fn split_entry_preserves_raw_children_and_declines_root()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = Uri::from_absolute_bytes(b"/")?;
        assert!(split_entry(&root).is_err(), "root must not become a batch child");
        for directory in [root, Uri::from_absolute_bytes(b"/sub")?] {
            let child = directory.join(b"%2F-\xff")?;
            let (parent, name) = split_entry(&child)?;
            assert_eq!(parent, directory.local_bytes());
            assert!(
                std::ptr::eq(name.as_ptr_range().end, child.local_bytes().as_ptr_range().end),
                "batch component must borrow the URI storage"
            );
            assert_eq!(name, b"%2F-\xff");
        }
        Ok(())
    }

    #[test]
    fn published_inode_and_raw_name_survive_replacement() -> io::Result<()> {
        use std::os::unix::fs::MetadataExt;
        let root = tempfile::tempdir()?;
        let source = root.path().join("source");
        let renamed = root.path().join(std::ffi::OsStr::from_bytes(b"moved-\xff"));
        fs::write(&source, b"original")?;
        let file = entry(source.as_os_str().as_bytes(), libc::O_PATH)?;
        let dir = File::open(root.path())?;
        let pinned = ProcPin::new(&file)?;
        fs::rename(&source, &renamed)?;
        fs::write(&source, b"foreign")?;
        assert_eq!(pinned.path()?, renamed);
        assert_eq!(
            pinned.publish(&dir, c"source").err().map(|e| e.kind()),
            Some(io::ErrorKind::AlreadyExists)
        );
        pinned.publish(&dir, c"copy")?;
        assert_eq!(fs::metadata(root.path().join("copy"))?.ino(), file.metadata()?.ino());
        assert_eq!(fs::read(source)?, b"foreign");
        Ok(())
    }

    #[test]
    fn regular_pin_requires_numeric_magic_link() -> io::Result<()> {
        use rustix::fs::{Mode, OFlags, ResolveFlags, openat2};
        let root = tempfile::tempdir()?;
        let path = root.path().join("item");
        fs::write(&path, b"old")?;
        let pin = entry(path.as_os_str().as_bytes(), libc::O_PATH)?;
        let descriptor = ProcPin::new(&pin)?;
        fs::remove_file(&path)?;
        let component = ProcDirectory::component(&pin);
        assert!(
            component.bytes().all(|byte| byte.is_ascii_digit()),
            "procfs component must be a decimal fd"
        );
        for flags in [ResolveFlags::BENEATH, ResolveFlags::NO_MAGICLINKS] {
            let result = retry_resolution(|| {
                openat2(
                    &descriptor.directory.0,
                    component.as_str(),
                    OFlags::RDONLY | OFlags::CLOEXEC,
                    Mode::empty(),
                    flags,
                )
            });
            assert!(
                matches!(result, Err(rustix::io::Errno::XDEV | rustix::io::Errno::LOOP)),
                "unexpected procfs lookup {result:?} for {flags:?}"
            );
        }
        assert_eq!(reopen_pin(&pin, false)?.metadata()?.len(), 3);
        Ok(())
    }

    #[test]
    fn reopening_survives_unlink_and_keeps_offsets_independent() -> io::Result<()> {
        use std::io::{Read, Write};
        let root = tempfile::tempdir()?;
        let path = root.path().join("item");
        fs::write(&path, b"old")?;
        let pin = entry(path.as_os_str().as_bytes(), libc::O_PATH)?;
        fs::remove_file(&path)?;
        fs::write(&path, b"new")?;
        let mut reader = reopen_pin(&pin, false)?;
        reopen_pin(&pin, true)?.write_all(b"O")?;
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes)?;
        assert_eq!(bytes, b"Old");
        assert_eq!(fs::read(path)?, b"new");
        Ok(())
    }

    #[test]
    fn reopening_refuses_links_devices_and_writable_directories() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let link = root.path().join("link");
        symlink("/dev/null", &link)?;
        let dir = entry(root.path().as_os_str().as_bytes(), libc::O_PATH)?;
        assert!(reopen_pin(&dir, false)?.metadata()?.is_dir(), "lost directory type");
        assert!(reopen_pin(&dir, true).is_err(), "accepted writable directory");
        for path in [link.as_os_str().as_bytes(), b"/dev/null"] {
            let pin = entry(path, libc::O_PATH | libc::O_NOFOLLOW)?;
            for write in [false, true] {
                assert!(
                    matches!(reopen_pin(&pin, write), Err(e) if e.kind() == io::ErrorKind::InvalidInput),
                    "unexpected reopen result for {path:?} write={write}"
                );
            }
        }
        Ok(())
    }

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
    fn navigation_relaxes_only_on_boundary_with_shared_retry_budget() {
        use rustix::{fs::ResolveFlags as R, io::Errno};
        let strict = R::BENEATH | R::NO_MAGICLINKS | R::NO_XDEV;
        for (error, expected_calls) in [(Errno::AGAIN, 4), (Errno::LOOP, 1), (Errno::ACCESS, 1)] {
            let mut attempts = Vec::new();
            let result: rustix::io::Result<()> =
                resolve_observation(Observation::Listing, |mask| {
                    attempts.push(mask);
                    Err(error)
                });
            assert_eq!(result, Err(error));
            assert_eq!(attempts, vec![strict; expected_calls]);
        }
        let mut attempts = Vec::new();
        let result: rustix::io::Result<()> = resolve_observation(Observation::Listing, |mask| {
            attempts.push(mask);
            Err(if attempts.len() == 2 { Errno::XDEV } else { Errno::AGAIN })
        });
        let sibling = R::NO_MAGICLINKS | R::NO_XDEV;
        assert_eq!(result, Err(Errno::AGAIN));
        assert_eq!(attempts, [strict, strict, sibling, sibling, sibling]);
    }

    #[test]
    fn sibling_navigation_is_metadata_only_and_never_escapes_anchored_scans()
    -> Result<(), Box<dyn std::error::Error>> {
        use rustix::io::Errno;
        use std::{io::Read, os::unix::fs::MetadataExt};
        let root = tempfile::tempdir()?;
        let base = root.path().join("base");
        fs::create_dir(&base)?;
        let sibling = root.path().join("neighbor");
        fs::write(&sibling, b"outside")?;
        symlink("../neighbor", base.join("link"))?;
        let dir = File::open(&base)?;
        for name in [b"..".as_slice(), b"../neighbor", b"/", b"link/child", b""] {
            assert_eq!(observe_target(&dir, name, Observation::Follow).err(), Some(Errno::INVAL));
        }
        assert_eq!(
            observe_target(&dir, b"link", Observation::AnchoredListing).err(),
            Some(Errno::XDEV)
        );
        for mode in [Observation::Listing, Observation::Follow] {
            let mut observed = File::from(observe_target(&dir, b"link", mode)?);
            assert_eq!(observed.metadata()?.ino(), fs::metadata(&sibling)?.ino());
            assert_eq!(
                observed.read(&mut [0]).err().and_then(|e| e.raw_os_error()),
                Some(libc::EBADF)
            );
        }
        let pin = File::open(&sibling)?;
        use std::os::fd::AsRawFd;
        symlink(format!("/proc/self/fd/{}", pin.as_raw_fd()), base.join("magic"))?;
        assert_eq!(observe_target(&dir, b"magic", Observation::Follow).err(), Some(Errno::LOOP));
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

    #[test]
    fn local_capabilities_exclude_replace() {
        use hics_fm_vfs::{Capability as C, VfsBackend};
        let caps = crate::LocalBackend.capabilities();
        for op in [C::RenameNoReplace, C::CopyXattrs, C::SparseCopy] {
            assert!(caps.contains(&op), "local backend missing {op:?}");
        }
        assert!(
            !caps.contains(&C::AtomicReplace),
            "local backend incorrectly advertises replacement"
        );
    }

    #[tokio::test]
    async fn local_refuses_archive_stream_before_lookup() -> Result<(), Box<dyn std::error::Error>>
    {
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
    fn shared_opener_refuses_implicit_cwd_and_parent_escape()
    -> Result<(), Box<dyn std::error::Error>> {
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
}
