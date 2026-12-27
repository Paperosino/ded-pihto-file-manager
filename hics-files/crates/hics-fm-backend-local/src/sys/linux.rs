//! Linux descriptor operations for local files, observers and desktop adapters.
use std::{
    ffi::{CStr, CString},
    fs::File,
    io,
    os::fd::{AsRawFd, RawFd},
    os::unix::ffi::OsStrExt,
    path::Path,
};

/// Numeric identity used for ownership checks.
#[must_use]
pub fn effective_uid() -> u32 {
    // SAFETY: getter has no arguments.
    unsafe { libc::geteuid() }
}
pub(crate) fn real_uid() -> u32 {
    // SAFETY: getter has no arguments.
    unsafe { libc::getuid() }
}

/// Open a single report leaf without following links or waiting on FIFOs.
pub fn open_report(dir: &File, name: &CStr) -> io::Result<File> {
    if name.to_bytes().contains(&b'/') || matches!(name.to_bytes(), b"" | b"." | b"..") {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    let flags = libc::O_RDONLY | libc::O_NOCTTY | libc::O_NOFOLLOW | libc::O_NONBLOCK;
    super::open_at(Some(dir), name, flags, 0).map(File::from)
}

/// Acquire a nonblocking advisory lock on the open description.
pub fn try_exclusive_lock(file: &File) -> io::Result<()> {
    let mode = libc::LOCK_EX;
    // SAFETY: live descriptor, scalar flags only.
    if unsafe { libc::flock(file.as_raw_fd(), mode | libc::LOCK_NB) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Convert an epoch timestamp without exposing libc-owned time zone pointers.
#[must_use]
pub fn local_calendar(seconds: libc::time_t) -> Option<Calendar> {
    let mut tm = std::mem::MaybeUninit::uninit();
    // SAFETY: localtime_r(3) initializes the provided storage on non-null return.
    let result = unsafe { libc::localtime_r(&seconds, tm.as_mut_ptr()) };
    if result.is_null() {
        return None;
    }
    // SAFETY: success checked above. Copy only scalar fields.
    let t = unsafe { tm.assume_init() };
    Some(Calendar {
        year: t.tm_year.checked_add(1900)?,
        month: t.tm_mon + 1,
        day: t.tm_mday,
        hour: t.tm_hour,
        minute: t.tm_min,
        second: t.tm_sec,
    })
}
/// Broken-down time with a full year and one-based month.
pub struct Calendar {
    /// Year including century.
    pub year: i32,
    /// Month, starting at one.
    pub month: i32,
    /// Day of month.
    pub day: i32,
    /// Hour of day.
    pub hour: i32,
    /// Minute within hour.
    pub minute: i32,
    /// Second within minute.
    pub second: i32,
}
pub(crate) fn rename(src: RawFd, from: &CStr, dst: RawFd, to: &CStr, flags: u32) -> i32 {
    // SAFETY: both names are terminated and live for the complete call.
    unsafe { libc::renameat2(src, from.as_ptr(), dst, to.as_ptr(), flags) }
}
pub(crate) fn unlink(dir: RawFd, name: &CStr) -> i32 {
    // SAFETY: name is terminated, no directory traversal by unlinkat.
    unsafe { libc::unlinkat(dir, name.as_ptr(), 0) }
}
pub(crate) fn chmod(file: &File, bits: libc::mode_t) -> i32 {
    // SAFETY: live descriptor and scalar mode.
    unsafe { libc::fchmod(file.as_raw_fd(), bits) }
}
pub(crate) fn space(name: &CStr) -> io::Result<libc::statvfs> {
    let mut native = std::mem::MaybeUninit::uninit();
    // SAFETY: terminated path and writable statvfs storage.
    if unsafe { libc::statvfs(name.as_ptr(), native.as_mut_ptr()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: statvfs completed successfully.
    Ok(unsafe { native.assume_init() })
}

pub(crate) fn mount_id_of(path: &Path) -> Option<u64> {
    let Ok(name) = CString::new(path.as_os_str().as_bytes()) else { return None };
    let mut raw = std::mem::MaybeUninit::<libc::statx>::uninit();
    // SAFETY: `name` is NUL-terminated; statx fills the struct on success, the only case
    // it is read.
    let status = unsafe {
        libc::statx(
            libc::AT_FDCWD,
            name.as_ptr(),
            libc::AT_SYMLINK_NOFOLLOW | libc::AT_NO_AUTOMOUNT | libc::AT_STATX_FORCE_SYNC,
            libc::STATX_BASIC_STATS | hics_fm_vfs::UNIQUE_MOUNT_MASK,
            raw.as_mut_ptr(),
        )
    };
    if status != 0 {
        return None;
    }
    // SAFETY: the successful call above initialised the struct.
    let filled = unsafe { raw.assume_init() };
    (filled.stx_mask & hics_fm_vfs::UNIQUE_MOUNT_MASK != 0).then_some(filled.stx_mnt_id)
}

/// Enable nonblocking mode without losing other status flags.
pub fn nonblocking(file: &impl AsRawFd) -> io::Result<()> {
    let fd = file.as_raw_fd();
    // SAFETY: F_GETFL takes only the file descriptor.
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    // SAFETY: F_SETFL takes scalar flags, not a pointer.
    if flags < 0 || unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
/// Bounded wait for a worker's pipe, or for a child whose pipe is already closed.
pub fn wait_readable(
    pipe: Option<&std::process::ChildStderr>,
    milliseconds: u16,
) -> io::Result<()> {
    let mut entry = libc::pollfd {
        fd: pipe.map_or(-1, AsRawFd::as_raw_fd),
        events: libc::POLLIN | libc::POLLHUP,
        revents: 0,
    };
    // SAFETY: one writable entry, a negative descriptor is ignored by poll.
    if unsafe { libc::poll(&mut entry, 1, i32::from(milliseconds)) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
/// Stop an unreaped helper started as its own group leader. The owner must wait.
pub fn stop_child_group(child: &std::process::Child) {
    if let Ok(pid) = i32::try_from(child.id()) {
        if pid > 1 {
            // SAFETY: scalar PID, never 0 or the broadcast sentinel -1.
            unsafe {
                libc::kill(-pid, libc::SIGKILL);
            }
        }
    }
}

/// Read the scheduling priorities of this thread.
#[must_use]
pub fn worker_priority() -> (i32, libc::c_long) {
    // SAFETY: both getters use scalar arguments for this thread.
    unsafe { (libc::getpriority(libc::PRIO_PROCESS, 0), libc::syscall(libc::SYS_ioprio_get, 1, 0)) }
}
/// Lower priority only for the calling worker. Report CPU and I/O errors independently.
pub fn lower_worker_priority() -> (io::Result<()>, io::Result<()>) {
    // SAFETY: scalar priorities and zero identify the current Linux thread.
    let cpu = unsafe {
        libc::getpriority(libc::PRIO_PROCESS, 0) < 10
            && libc::setpriority(libc::PRIO_PROCESS, 0, 10) != 0
    };
    let cpu = if cpu { Err(io::Error::last_os_error()) } else { Ok(()) };
    // SAFETY: idle class on the current thread, no pointer arguments.
    let io = if unsafe { libc::syscall(libc::SYS_ioprio_set, 1, 0, 3 << 13) } != 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    };
    (cpu, io)
}

/// Observe the identity of a held object without resolving its path again.
#[must_use]
pub fn observed_identity(file: &std::fs::File) -> Option<hics_fm_vfs::LocalIdentity> {
    use std::os::fd::AsRawFd;
    let mut raw = std::mem::MaybeUninit::<libc::statx>::zeroed();
    // SAFETY: live owned descriptor, static empty C string, valid output storage.
    let result = unsafe {
        libc::statx(
            file.as_raw_fd(),
            c"".as_ptr(),
            libc::AT_EMPTY_PATH | libc::AT_SYMLINK_NOFOLLOW,
            libc::STATX_BASIC_STATS | libc::STATX_BTIME | hics_fm_vfs::UNIQUE_MOUNT_MASK,
            raw.as_mut_ptr(),
        )
    };
    if result != 0 {
        return None;
    }
    // SAFETY: statx initialized output on success.
    let raw = unsafe { raw.assume_init() };
    if raw.stx_mask & libc::STATX_INO == 0 {
        return None;
    }
    Some(hics_fm_vfs::LocalIdentity {
        device_major: raw.stx_dev_major,
        device_minor: raw.stx_dev_minor,
        inode: raw.stx_ino,
        mount_id: (raw.stx_mask & hics_fm_vfs::UNIQUE_MOUNT_MASK != 0).then_some(raw.stx_mnt_id),
        birth: (raw.stx_mask & libc::STATX_BTIME != 0)
            .then_some((raw.stx_btime.tv_sec, raw.stx_btime.tv_nsec)),
    })
}

/// Kernel-unique mount identity bit used by the search catalog.
pub use hics_fm_vfs::UNIQUE_MOUNT_MASK;

/// Check effective read permission on a pinned catalog hit, including search
/// permission for directories. Never resolve a pathname or open a FIFO for I/O.
/// # Errors
/// Returns the kernel error, including ENOSYS when faccessat2 is unavailable.
pub fn check_readable(file: &File, directory: bool) -> io::Result<()> {
    let mode = if directory { libc::R_OK | libc::X_OK } else { libc::R_OK };
    // SAFETY: file remains borrowed and the empty C string is static. Linux
    // consumes both synchronously. rustix 1.1 rejects AT_EMPTY_PATH here.
    let result = unsafe {
        libc::syscall(
            libc::SYS_faccessat2,
            file.as_raw_fd(),
            c"".as_ptr(),
            mode,
            libc::AT_EMPTY_PATH | libc::AT_EACCESS,
        )
    };
    if result == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}

/// Return the identity of the selected leaf after checking target access.
/// # Errors
/// Rejects unreadable, stale, dangling and magic-link targets.
pub fn recent_metadata(uri: &hics_fm_core::Uri) -> io::Result<std::fs::Metadata> {
    use crate::namespace;
    let (parent, name) = namespace::split(uri).map_err(|_| io::ErrorKind::InvalidInput)?;
    let dir = namespace::entry(parent, libc::O_PATH | libc::O_DIRECTORY)?;
    let pin = || namespace::opened(&dir, &name, libc::O_PATH | libc::O_NOFOLLOW, 0);
    let leaf = pin()?;
    let meta = leaf.metadata()?;
    if meta.is_symlink() {
        let target = File::from(namespace::observe_target(
            &dir,
            name.to_bytes(),
            namespace::Observation::Follow,
        )?);
        check_readable(&target, target.metadata()?.is_dir())?;
        use std::os::unix::fs::MetadataExt;
        let current = pin()?.metadata()?;
        if (current.dev(), current.ino()) != (meta.dev(), meta.ino()) {
            return Err(io::Error::from_raw_os_error(libc::ESTALE));
        }
    } else {
        check_readable(&leaf, meta.is_dir())?;
    }
    Ok(meta)
}
