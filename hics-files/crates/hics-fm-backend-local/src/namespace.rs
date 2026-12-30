//! Shared validated single-component paths for namespace mutations.
use hics_fm_core::{EntryName, Uri};
use hics_fm_vfs::VfsError;
use std::{
    ffi::{CStr, CString},
    fs::File,
    io,
};

/// Only explicit navigation may leave the current directory through a
/// symbolic link. Never accept arbitrary relative paths, data access flags
/// or a caller-specified resolution mask at this boundary.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Observation {
    Follow,
    Listing,
    AnchoredListing,
}

/// Scoped to a single blocking task. Never persist across a fork or a
/// worker handoff. Only the verified directory is shared within a window.
/// The numeric components must always come from live, borrowed files.
pub(crate) struct ProcDirectory {
    fd: std::os::fd::OwnedFd,
    process: u32,
    // The verified procfs table belongs to the opening task or process.
    // Moving the directory or a reference to another worker is invalid.
    task_local: std::marker::PhantomData<std::rc::Rc<()>>,
}

// Both handles stay live, so a mount ID cannot be recycled between observations.
// Device and inode alone cannot distinguish a bind mount of the same file.
#[derive(PartialEq, Eq)]
struct PinIdentity {
    kind: rustix::fs::FileType,
    mount: u64,
    device: (u32, u32),
    inode: u64,
}

/// Keep the mount observation tied to its borrowed O_PATH descriptor.
/// A copy can reuse the admission statx for the *original* half of the
/// reopen check, but must always verify the newly opened descriptor.
pub(crate) struct CopyObservation<'a> {
    pin: &'a File,
    identity: Option<hics_fm_vfs::LocalIdentity>,
    regular: bool,
}

/// Keep both descriptors alive through the syscall.
pub(crate) struct ProcPin<'a> {
    directory: ProcDirectory,
    file: &'a File,
}

impl PinIdentity {
    fn read(file: &File) -> io::Result<Self> {
        use rustix::fs::{AtFlags, FileType, StatxFlags, statx};
        let fields = StatxFlags::TYPE | StatxFlags::MNT_ID | StatxFlags::INO;
        let info = statx(file, "", AtFlags::EMPTY_PATH | AtFlags::STATX_DONT_SYNC, fields)?;
        if info.stx_mask & fields.bits() != fields.bits() {
            return Err(io::ErrorKind::Unsupported.into());
        }
        Ok(Self {
            kind: FileType::from_raw_mode(u32::from(info.stx_mode)),
            mount: info.stx_mnt_id,
            device: (info.stx_dev_major, info.stx_dev_minor),
            inode: info.stx_ino,
        })
    }
}

impl<'a> CopyObservation<'a> {
    pub(crate) fn read(pin: &'a File, sync: hics_fm_vfs::StatSync) -> io::Result<Self> {
        use std::os::fd::AsRawFd;
        let info = crate::sys::stat_at(pin.as_raw_fd(), b"", hics_fm_vfs::Follow::NoFollow, sync)?;
        Ok(Self {
            pin,
            identity: info.local_identity,
            regular: info.kind == hics_fm_vfs::EntryKind::File,
        })
    }

    pub(crate) fn identity(&self) -> Option<hics_fm_vfs::LocalIdentity> {
        self.identity
    }

    pub(crate) fn reopen(
        self,
        slot: &mut Option<ProcDirectory>,
        same_local_mount: bool,
    ) -> io::Result<(File, Option<hics_fm_vfs::StatxLike>)> {
        use hics_fm_vfs::{EntryKind, Follow, StatSync};
        use std::os::fd::AsRawFd;
        // Never compare a legacy mount ID with STATX_MNT_ID_UNIQUE.
        if !self.regular {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        if self.identity.and_then(|id| id.mount_id).is_none() {
            return reopen_with_slot(self.pin, false, slot).map(|file| (file, None));
        }
        let file = open_in_window(self.pin, false, slot)?;
        // Only a window admitted on this same local mount can combine the
        // new handle's identity check with the mandatory pre-read refresh.
        let sync = if same_local_mount { StatSync::Refresh } else { StatSync::Cached };
        let current = crate::sys::stat_at(file.as_raw_fd(), b"", Follow::NoFollow, sync)?;
        if current.kind != EntryKind::File || current.local_identity != self.identity {
            return Err(io::Error::from_raw_os_error(libc::ESTALE));
        }
        Ok((file, same_local_mount.then_some(current)))
    }
}

impl ProcDirectory {
    pub(crate) fn open() -> io::Result<Self> {
        Self::open_table(c"thread-self/fd")
    }

    fn open_table(relative: &CStr) -> io::Result<Self> {
        use rustix::fs::{Mode, OFlags, ResolveFlags};
        let proc = entry(b"/proc", libc::O_PATH | libc::O_DIRECTORY | libc::O_NOFOLLOW)?;
        if crate::sys::copy_io::filesystem(&proc)?.f_type != libc::PROC_SUPER_MAGIC {
            return Err(io::Error::from_raw_os_error(libc::EXDEV));
        }
        let descriptors = confined(
            &proc,
            relative,
            OFlags::PATH | OFlags::DIRECTORY,
            Mode::empty(),
            ResolveFlags::NO_XDEV,
        )?;

        Ok(Self {
            fd: descriptors,
            process: std::process::id(),
            task_local: std::marker::PhantomData,
        })
    }

    fn descriptors(&self) -> io::Result<&std::os::fd::OwnedFd> {
        if self.process != std::process::id() {
            return Err(io::Error::from_raw_os_error(libc::ESTALE));
        }
        Ok(&self.fd)
    }

    pub(crate) fn publish(&self, file: &File, parent: &File, name: &CStr) -> io::Result<()> {
        use rustix::fs::{AtFlags, linkat};
        EntryName::validate(name.to_bytes()).map_err(|_| io::ErrorKind::InvalidInput)?;
        let dir = self.descriptors()?;
        let (number, _link) = hics_fm_vfs::resolution::descriptor_link(dir, file)?;
        linkat(dir, number, parent, name, AtFlags::SYMLINK_FOLLOW)?;
        Ok(())
    }

    pub(crate) fn reopen_regular(&self, pin: &File, writable: bool) -> io::Result<File> {
        self.reopen_checked(pin, writable, &PinIdentity::read(pin)?)
    }

    fn reopen_checked(
        &self,
        pin: &File,
        writable: bool,
        original: &PinIdentity,
    ) -> io::Result<File> {
        if original.kind != rustix::fs::FileType::RegularFile {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        verify_reopened(self.open_numeric(pin, writable)?, original)
    }

    fn open_numeric(&self, pin: &File, writable: bool) -> io::Result<File> {
        // Even a direct reopen must reject a table inherited after fork.
        self.descriptors()?;
        open_admitted(pin, writable, || Ok(self))
    }
}

fn verify_reopened(file: File, original: &PinIdentity) -> io::Result<File> {
    if &PinIdentity::read(&file)? != original {
        return Err(io::Error::from_raw_os_error(libc::ESTALE));
    }
    Ok(file)
}

fn open_admitted<'a>(
    pin: &File,
    writable: bool,
    legacy: impl FnOnce() -> io::Result<&'a ProcDirectory>,
) -> io::Result<File> {
    use rustix::fs::{Mode, OFlags, ResolveFlags, openat2};
    if let Some(file) = hics_fm_vfs::resolution::try_open_empty_path(pin, writable)? {
        return Ok(file);
    }

    // Only kernels without empty-path reopen need the numeric procfs lookup.
    let descriptors = legacy()?.descriptors()?;
    let (name, _link) = hics_fm_vfs::resolution::descriptor_link(descriptors, pin)?;
    let access = if writable { OFlags::RDWR } else { OFlags::RDONLY };
    Ok(File::from(retry_resolution(|| {
        openat2(
            descriptors,
            name.as_c_str(),
            access | OFlags::CLOEXEC | OFlags::NONBLOCK | OFlags::NOCTTY,
            Mode::empty(),
            ResolveFlags::empty(),
        )
    })?))
}

impl<'a> ProcPin<'a> {
    pub(crate) fn new(file: &'a File) -> io::Result<Self> {
        Ok(Self { directory: ProcDirectory::open()?, file })
    }

    /// Keep the checked procfs leaf and the descriptor table alive for one
    /// relative operation. The callback never receives the original path.
    pub(crate) fn with_xattr_descriptor<T>(
        file: &File,
        operation: impl FnOnce(std::os::fd::BorrowedFd<'_>, &CStr) -> io::Result<T>,
    ) -> io::Result<T> {
        use std::os::fd::AsFd;
        use std::os::unix::fs::MetadataExt;
        // META-060 permits only the process table. Reject a different object
        // if the caller has a private descriptor table.
        let directory = ProcDirectory::open_table(c"self/fd")?;
        let table = directory.descriptors()?;
        let (number, _link) = hics_fm_vfs::resolution::descriptor_link(table, file)?;
        let alias = rustix::fs::statat(table, number.as_c_str(), rustix::fs::AtFlags::empty())?;
        let pin = file.metadata()?;
        if alias.st_dev != pin.dev() || alias.st_ino != pin.ino() {
            return Err(io::Error::from_raw_os_error(libc::ESTALE));
        }
        operation(table.as_fd(), number.as_c_str())
    }

    /// The kernel-reported name is observational. Callers must still check
    /// identity before treating a reopened path as the original object.
    pub(crate) fn path(&self) -> io::Result<std::path::PathBuf> {
        use std::os::unix::ffi::OsStringExt;
        let (_, link) =
            hics_fm_vfs::resolution::descriptor_link(self.directory.descriptors()?, self.file)?;
        let path = rustix::fs::readlinkat(&link, c"", Vec::new())?;
        Ok(std::ffi::OsString::from_vec(path.into_bytes()).into())
    }

    /// Reuse the checked worker-local table for the sync handle and link fallback.
    pub(crate) fn reader(&self) -> io::Result<File> {
        self.directory.reopen_regular(self.file, false)
    }

    pub(crate) fn publish(&self, parent: &File, name: &CStr) -> io::Result<()> {
        self.directory.publish(self.file, parent, name)
    }
}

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

mod observation;

#[must_use = "handle the opened resource or propagate the failure"]
pub(crate) fn open(parent: &[u8], uri: &Uri) -> Result<File, VfsError> {
    if !parent.starts_with(b"/") {
        return Err(VfsError::InvalidInput("absolute namespace parent required".into()));
    }
    entry(parent, libc::O_PATH | libc::O_DIRECTORY).map_err(|error| VfsError::from_io(error, uri))
}

/// Enter the process namespace through a pinned root. This is the only
/// boundary where ordinary absolute symlinks may restart at that root.
/// Caller-generated procfs reopenings of pinned fds are a separate operation.
pub(crate) fn entry(path: &[u8], flags: i32) -> io::Result<File> {
    absolute(path, flags, 0).map(File::from)
}

pub(crate) fn absolute(path: &[u8], flags: i32, mode: u32) -> io::Result<std::os::fd::OwnedFd> {
    resolve_absolute(path, flags, mode, false, None)
}

/// Retain the descriptor from the no-links lookup. Never reopen the spelling
/// after checking it: an ancestor could turn into a network link in between.
pub(crate) fn local_entry(path: &[u8], flags: i32) -> io::Result<Option<File>> {
    if !crate::mounted_read::registered() {
        return entry(path, flags).map(Some);
    }
    local_entry_at(path, flags, None)
}

// Only the process root is shared within one bounded worker lane. Every
// component below it is resolved again under the normal no-links policy.
pub(crate) struct LocalRoot(File);

impl LocalRoot {
    pub(crate) fn pin() -> io::Result<Self> {
        use rustix::fs::{CWD, Mode, OFlags, ResolveFlags, openat2};
        let root = File::from(retry_resolution(|| {
            openat2(
                CWD,
                c"/",
                OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC,
                Mode::empty(),
                ResolveFlags::NO_MAGICLINKS | ResolveFlags::NO_SYMLINKS,
            )
        })?);
        Ok(Self(root))
    }
}

pub(crate) fn local_entry_at(
    path: &[u8],
    flags: i32,
    pinned: Option<&LocalRoot>,
) -> io::Result<Option<File>> {
    match resolve_absolute(path, flags, 0, true, pinned) {
        Ok(fd) => Ok(Some(File::from(fd))),
        Err(e) if matches!(e.raw_os_error(), Some(libc::ELOOP | libc::EXDEV)) => Ok(None),
        Err(e) => Err(e),
    }
}

fn resolve_absolute(
    path: &[u8],
    flags: i32,
    mode: u32,
    no_links: bool,
    pinned: Option<&LocalRoot>,
) -> io::Result<std::os::fd::OwnedFd> {
    use rustix::fs::{Mode, OFlags, ResolveFlags, openat2};
    if !path.starts_with(b"/") {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    if path.len() >= 4096 {
        return Err(io::Error::from_raw_os_error(libc::ENAMETOOLONG));
    }
    // Trim only the leading separators. A trailing slash still requires
    // a directory and neither '..' nor non-UTF-8 bytes may be normalized.
    let mut path = path;
    while let Some(tail) = path.strip_prefix(b"/") {
        path = tail;
    }
    let path = if path.is_empty() { b".".as_slice() } else { path };
    let owned;
    let root = match pinned {
        Some(root) => &root.0,
        None => {
            owned = LocalRoot::pin()?;
            &owned.0
        },
    };
    let flags = OFlags::from_bits_retain(u32::from_ne_bytes(flags.to_ne_bytes())) | OFlags::CLOEXEC;
    let mode = Mode::from_raw_mode(mode);
    let mut mask = ResolveFlags::BENEATH | ResolveFlags::NO_MAGICLINKS;
    if no_links {
        mask |= ResolveFlags::NO_SYMLINKS;
    }
    retry_resolution(|| match openat2(root, path, flags, mode, mask) {
        Err(rustix::io::Errno::XDEV) if !no_links => {
            observation::enter(root, path, flags, mode, mask)
        },
        result => result,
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

pub(crate) fn observe_target(
    parent: &File,
    name: &[u8],
    policy: Observation,
) -> rustix::io::Result<std::os::fd::OwnedFd> {
    use rustix::fs::{Mode, OFlags, openat2};
    if name != b"." {
        EntryName::validate(name).map_err(|_| rustix::io::Errno::INVAL)?;
    }
    resolve_observation(policy, |flags, redirect| {
        if redirect {
            return observation::redirect(parent, name, flags);
        }
        openat2(parent, name, OFlags::PATH | OFlags::CLOEXEC, Mode::empty(), flags)
    })
}

fn resolve_observation<T>(
    policy: Observation,
    mut lookup: impl FnMut(rustix::fs::ResolveFlags, bool) -> rustix::io::Result<T>,
) -> rustix::io::Result<T> {
    use rustix::fs::ResolveFlags;
    let mut flags = ResolveFlags::NO_MAGICLINKS | ResolveFlags::BENEATH;
    if policy != Observation::Follow {
        flags |= ResolveFlags::NO_XDEV;
    }
    // The slow path changes descriptors, never resolution flags. The two
    // phases share the same retry budget even when an ancestor races.
    let mut redirect = false;
    retry_resolution(|| match lookup(flags, redirect) {
        Err(rustix::io::Errno::XDEV) if policy != Observation::AnchoredListing && !redirect => {
            redirect = true;
            lookup(flags, redirect)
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

/// Obtain a fresh file description without resolving the caller's pathname twice.
/// Directory pins use dot. Regular pins need procfs only on older kernels.
pub(crate) fn reopen_pin(pin: &File, writable: bool) -> io::Result<File> {
    reopen_with_slot(pin, writable, &mut None)
}

/// The slot belongs to a single synchronous copy window. Even with a
/// populated slot every source tries the kernel-native operation first.
pub(crate) fn reopen_with_slot(
    pin: &File,
    writable: bool,
    slot: &mut Option<ProcDirectory>,
) -> io::Result<File> {
    let original = PinIdentity::read(pin)?;
    if original.kind == rustix::fs::FileType::Directory && !writable {
        return opened(pin, c".", libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW, 0);
    }
    if original.kind != rustix::fs::FileType::RegularFile {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    verify_reopened(open_in_window(pin, writable, slot)?, &original)
}

// Only PinIdentity and CopyObservation may consume this unverified result.
// Check an existing table's owner even if the empty-path attempt succeeds.
fn open_in_window(
    pin: &File,
    writable: bool,
    slot: &mut Option<ProcDirectory>,
) -> io::Result<File> {
    if let Some(table) = slot {
        return table.open_numeric(pin, writable);
    }
    open_admitted(pin, writable, move || Ok(&*slot.insert(ProcDirectory::open()?)))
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
        for name in [c"", c".", c"..", c"./copy", c"sub/copy"] {
            assert_eq!(
                pinned.publish(&dir, name).err().map(|e| e.kind()),
                Some(io::ErrorKind::InvalidInput)
            );
        }
        pinned.publish(&dir, c"copy")?;
        assert_eq!(fs::metadata(root.path().join("copy"))?.ino(), file.metadata()?.ino());
        assert_eq!(fs::read(source)?, b"foreign");
        Ok(())
    }

    #[test]
    fn proc_directory_belongs_to_the_worker_and_rejects_stale_ownership() -> io::Result<()> {
        use std::os::unix::fs::MetadataExt;
        let root = tempfile::tempdir()?;
        let source = root.path().join("original");
        fs::write(&source, b"worker")?;
        let file = File::open(source)?;
        let parent = File::open(root.path())?;
        let mut pinned = ProcPin::new(&file)?;
        let expected = fs::metadata("/proc/thread-self/fd")?;
        let actual = rustix::fs::fstat(pinned.directory.descriptors()?)?;
        assert_eq!(actual.st_ino, expected.ino());
        // Simulate a retained directory after a process change without
        // forking a multithreaded test runner.
        pinned.directory.process = 0;
        for result in [
            pinned.path().map(|_| ()),
            pinned.publish(&parent, c"copy"),
            pinned.directory.reopen_regular(&file, false).map(|_| ()),
        ] {
            assert_eq!(result.err().and_then(|e| e.raw_os_error()), Some(libc::ESTALE));
        }
        hics_fm_test_fs::assert_absent!(root.path().join("copy"));
        Ok(())
    }

    #[test]
    fn copy_observation_rejects_foreign_mount_and_recovers_partial_masks() -> io::Result<()> {
        use hics_fm_vfs::StatSync;
        use std::os::unix::fs::MetadataExt;
        let file = tempfile::tempfile()?;
        let mut slot = Some(ProcDirectory::open()?);
        let mut observed = CopyObservation::read(&file, StatSync::Cached)?;
        let Some(identity) = observed.identity.as_mut() else {
            return Err(io::Error::other("missing file identity"));
        };
        identity.mount_id = Some(identity.mount_id.unwrap_or_default() ^ 1);
        assert_eq!(
            observed.reopen(&mut slot, true).err().and_then(|e| e.raw_os_error()),
            Some(libc::ESTALE)
        );
        let mut partial = CopyObservation::read(&file, StatSync::Refresh)?;
        partial.identity = None;
        let (fallback, snapshot) = partial.reopen(&mut slot, true)?;
        assert!(snapshot.is_none(), "reopening without file identity must omit the snapshot");
        assert_eq!(fallback.metadata()?.ino(), file.metadata()?.ino());
        let root = File::open("/")?;
        let dir = CopyObservation::read(&root, StatSync::Cached)?;
        assert_eq!(
            dir.reopen(&mut slot, false).err().map(|e| e.kind()),
            Some(io::ErrorKind::InvalidInput)
        );
        Ok(())
    }

    #[test]
    fn only_local_copy_returns_fresh_reopened_snapshot() -> io::Result<()> {
        use hics_fm_vfs::StatSync;
        let file = tempfile::tempfile()?;
        let mut slot = Some(ProcDirectory::open()?);
        let remote = CopyObservation::read(&file, StatSync::Cached)?;
        assert!(
            remote.reopen(&mut slot, false)?.1.is_none(),
            "remote copies must omit the reopened snapshot"
        );
        let local = CopyObservation::read(&file, StatSync::Cached)?;
        let identity = local.identity();
        file.set_len(4096)?;
        let (handle, snapshot) = local.reopen(&mut slot, true)?;
        assert_eq!(handle.metadata()?.len(), 4096);
        if identity.and_then(|id| id.mount_id).is_some() {
            let fresh = snapshot.ok_or_else(|| io::Error::other("missing refresh"))?;
            assert_eq!(fresh.local_identity, identity);
            assert_eq!(fresh.size, Some(4096));
        } else {
            assert!(snapshot.is_none(), "a local snapshot requires a verified mount ID");
        }
        Ok(())
    }

    #[test]
    fn reopen_rejects_same_inode_with_mismatched_mount() -> io::Result<()> {
        let file = tempfile::tempfile()?;
        let mut identity = PinIdentity::read(&file)?;
        // Change just the mount in the expected receipt. No privileged mount needed.
        identity.mount ^= 1;
        let descriptors = ProcDirectory::open()?;
        let result = descriptors.reopen_checked(&file, true, &identity);
        assert_eq!(result.err().and_then(|e| e.raw_os_error()), Some(libc::ESTALE));
        Ok(())
    }

    #[test]
    fn fallback_rejects_numeric_symlink_outside_procfs() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let fake = File::open(temp.path())?;
        let pin = tempfile::tempfile()?;
        fs::write(temp.path().join("target"), b"foreign")?;
        symlink("target", temp.path().join(rustix::path::DecInt::from_fd(&pin)))?;
        let result = hics_fm_vfs::resolution::descriptor_link(&fake, &pin);
        assert_eq!(result.err().map(|e| e.kind()), Some(io::ErrorKind::InvalidData));
        let mut pinned = ProcPin::new(&pin)?;
        pinned.directory.fd = fake.try_clone()?.into();
        for result in [pinned.path().map(|_| ()), pinned.publish(&fake, c"copy")] {
            assert_eq!(result.err().map(|e| e.kind()), Some(io::ErrorKind::InvalidData));
        }
        hics_fm_test_fs::assert_absent!(temp.path().join("copy"));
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
        let component = rustix::path::DecInt::from_fd(&pin);
        assert!(
            component.as_bytes().iter().all(u8::is_ascii_digit),
            "procfs component must be a decimal fd"
        );
        let descriptors = descriptor.directory.descriptors()?;
        for flags in [ResolveFlags::BENEATH, ResolveFlags::NO_MAGICLINKS] {
            let result = retry_resolution(|| {
                openat2(
                    descriptors,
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
    fn pinned_root_rewalks_replaced_ancestors_and_refuses_symlinks() -> io::Result<()> {
        use std::os::unix::fs::MetadataExt;
        let temp = tempfile::tempdir()?;
        let live = temp.path().join("live");
        let retired = temp.path().join("retired");
        let path = live.join("item");
        fs::create_dir(&live)?;
        fs::write(&path, "original")?;
        let base = LocalRoot::pin()?;
        let pin = || {
            local_entry_at(
                path.as_os_str().as_bytes(),
                libc::O_PATH | libc::O_NOFOLLOW,
                Some(&base),
            )
        };
        let old = pin()?.ok_or(io::ErrorKind::NotFound)?;
        fs::rename(&live, &retired)?;
        symlink(&retired, &live)?;
        assert!(pin()?.is_none(), "must reject even a link to the original parent");
        fs::remove_file(&live)?;
        fs::create_dir(&live)?;
        fs::write(&path, "replacement")?;
        let current = pin()?.ok_or(io::ErrorKind::NotFound)?;
        assert_ne!(old.metadata()?.ino(), current.metadata()?.ino(), "stale ancestor");
        assert_eq!(current.metadata()?.ino(), fs::metadata(path)?.ino(), "wrong leaf");
        Ok(())
    }

    #[test]
    fn root_entry_preserves_raw_absolute_chains_and_creation_flags() -> io::Result<()> {
        use std::{ffi::OsStr, io::Write};
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let base = root.join("base");
        fs::create_dir(&base)?;
        let alias = root.join("alias");
        symlink(&base, &alias)?;
        symlink("../endpoint", base.join("via-parent"))?;
        let raw = OsStr::from_bytes(b"target-\xff");
        symlink(base.join(raw), root.join("endpoint"))?;
        let path = alias.join(raw);
        let create = libc::O_CREAT | libc::O_EXCL | libc::O_WRONLY;
        let mut file = File::from(absolute(path.as_os_str().as_bytes(), create, 0o600)?);
        file.write_all(b"kept")?;
        assert_eq!(fs::read(base.join(raw))?, b"kept");
        let link = alias.join("via-parent");
        let name = link.as_os_str().as_bytes();
        assert_eq!(io::read_to_string(entry(name, libc::O_RDONLY)?)?, "kept");
        assert_eq!(
            absolute(name, create, 0o600).err().and_then(|e| e.raw_os_error()),
            Some(libc::EEXIST)
        );
        assert_eq!(
            entry(name, libc::O_RDONLY | libc::O_NOFOLLOW).err().and_then(|e| e.raw_os_error()),
            Some(libc::ELOOP)
        );
        let pin = entry(name, libc::O_PATH | libc::O_NOFOLLOW)?;
        assert!(pin.metadata()?.is_symlink(), "leaf link was followed");
        assert_eq!(
            entry(&[name, b"/"].concat(), libc::O_RDONLY).err().and_then(|e| e.raw_os_error()),
            Some(libc::ENOTDIR)
        );
        assert!(entry(b"///", libc::O_DIRECTORY | libc::O_PATH)?.metadata()?.is_dir(), "lost root");
        Ok(())
    }

    #[test]
    fn root_entry_rejects_redirected_magic_and_deep_links() -> io::Result<()> {
        use std::os::fd::AsRawFd;
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let file = File::open(root)?;
        let alias = root.join("alias");
        symlink(root, &alias)?;
        symlink(format!("/proc/thread-self/fd/{}", file.as_raw_fd()), root.join("magic"))?;
        symlink(&alias, root.join("recursive"))?;
        symlink(root.join("cycle"), root.join("cycle"))?;
        for path in [alias.join("magic"), root.join("cycle")] {
            assert_eq!(
                entry(path.as_os_str().as_bytes(), libc::O_PATH)
                    .err()
                    .and_then(|e| e.raw_os_error()),
                Some(libc::ELOOP)
            );
        }
        let mut deep = root.to_path_buf();
        for _ in 0..20 {
            deep.push("recursive");
        }
        let flags = libc::O_PATH | libc::O_DIRECTORY;
        assert!(
            entry(deep.as_os_str().as_bytes(), flags)?.metadata()?.is_dir(),
            "40 links refused"
        );
        deep.push("alias");
        assert_eq!(
            entry(deep.as_os_str().as_bytes(), flags).err().and_then(|e| e.raw_os_error()),
            Some(libc::ELOOP)
        );
        Ok(())
    }

    #[test]
    fn navigation_relaxes_only_on_boundary_with_shared_retry_budget() {
        use rustix::{fs::ResolveFlags as R, io::Errno};
        let strict = R::BENEATH | R::NO_MAGICLINKS | R::NO_XDEV;
        for (error, expected_calls) in [(Errno::AGAIN, 4), (Errno::LOOP, 1), (Errno::ACCESS, 1)] {
            let mut attempts = Vec::new();
            let result: rustix::io::Result<()> =
                resolve_observation(Observation::Listing, |mask, redirect| {
                    attempts.push((mask, redirect));
                    Err(error)
                });
            assert_eq!(result, Err(error));
            assert_eq!(attempts, vec![(strict, false); expected_calls]);
        }
        let mut attempts = Vec::new();
        let result: rustix::io::Result<()> =
            resolve_observation(Observation::Listing, |mask, redirect| {
                attempts.push((mask, redirect));
                Err(if attempts.len() == 2 { Errno::XDEV } else { Errno::AGAIN })
            });
        let local = (strict, false);
        let sibling = (strict, true);
        assert_eq!(result, Err(Errno::AGAIN));
        assert_eq!(attempts, [local, local, sibling, sibling, sibling]);
    }

    #[test]
    fn final_retry_cannot_restart_resolution_after_a_boundary() {
        use rustix::{fs::ResolveFlags as R, io::Errno};
        let base = R::BENEATH | R::NO_MAGICLINKS;
        for policy in [Observation::Follow, Observation::Listing, Observation::AnchoredListing] {
            let expected = if policy == Observation::Follow { base } else { base | R::NO_XDEV };
            let anchored = policy == Observation::AnchoredListing;
            for terminal in [Ok(()), Err(Errno::AGAIN), Err(Errno::ACCESS)] {
                let mut calls = 0;
                let result = resolve_observation(policy, |mask, redirect| {
                    calls += 1;
                    assert_eq!(mask, expected);
                    assert!(calls <= 5, "redirect reset the retry budget");
                    assert_eq!(redirect, calls == 5);
                    match calls {
                        1..=3 => Err(Errno::AGAIN),
                        4 => Err(Errno::XDEV),
                        _ => terminal,
                    }
                });
                assert_eq!(calls, if anchored { 4 } else { 5 });
                assert_eq!(result, if anchored { Err(Errno::XDEV) } else { terminal });
            }
        }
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
    fn redirected_navigation_follows_raw_chains_and_refuses_magic_or_stale_parents()
    -> Result<(), Box<dyn std::error::Error>> {
        use rustix::io::Errno;
        use std::{ffi::OsStr, os::unix::fs::MetadataExt};
        let root = tempfile::tempdir()?;
        let base = root.path().join("base");
        fs::create_dir(&base)?;
        let leaf = root.path().join(OsStr::from_bytes(b"leaf-\xff"));
        fs::write(&leaf, b"raw")?;
        symlink(&leaf, base.join("absolute"))?;
        symlink(OsStr::from_bytes(b"leaf-\xff"), root.path().join("neighbor"))?;
        symlink("../neighbor", base.join("link"))?;
        symlink("../neighbor/", base.join("trailing"))?;
        symlink("../base/cycle", base.join("cycle"))?;
        symlink("/proc/self/fd/0", root.path().join("magic"))?;
        symlink("../magic", base.join("indirect"))?;
        let dir = File::open(&base)?;
        for policy in [Observation::Listing, Observation::Follow] {
            let observed = File::from(observe_target(&dir, b"link", policy)?);
            assert_eq!(observed.metadata()?.ino(), fs::metadata(&leaf)?.ino());
            assert_eq!(observe_target(&dir, b"trailing", policy).err(), Some(Errno::NOTDIR));
            assert_eq!(observe_target(&dir, b"cycle", policy).err(), Some(Errno::LOOP));
        }
        let absolute = File::from(observe_target(&dir, b"absolute", Observation::Follow)?);
        assert_eq!(absolute.metadata()?.ino(), fs::metadata(&leaf)?.ino());
        assert_eq!(observe_target(&dir, b"indirect", Observation::Follow).err(), Some(Errno::LOOP));
        // A detached directory must not acquire the new occupant's parent.
        for item in fs::read_dir(&base)? {
            fs::remove_file(item?.path())?;
        }
        fs::remove_dir(&base)?;
        fs::create_dir(&base)?;
        fs::create_dir(root.path().join("base (deleted)"))?;
        assert!(
            observation::ascend(&dir, rustix::fs::ResolveFlags::NO_XDEV).is_err(),
            "stale parent was accepted"
        );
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
