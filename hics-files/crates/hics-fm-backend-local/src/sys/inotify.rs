//! Small Linux inotify syscall boundary for the application user-directory observer.
use std::os::unix::ffi::OsStrExt;
use std::{
    ffi::CString,
    io,
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
    path::Path,
};

/// Create a nonblocking observer.
#[must_use = "handle the opened resource or propagate the failure"]
pub fn open() -> io::Result<OwnedFd> {
    // SAFETY: no pointers; successful descriptor is transferred exactly once.
    let fd = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: fd is a unique successful syscall result.
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}
/// Observe directory changes including moves and self-removal.
pub fn add(fd: &OwnedFd, path: &Path) -> io::Result<i32> {
    let path = CString::new(path.as_os_str().as_bytes())?;
    let mask = libc::IN_CREATE
        | libc::IN_DELETE
        | libc::IN_MOVED_FROM
        | libc::IN_MOVED_TO
        | libc::IN_CLOSE_WRITE
        | libc::IN_ATTRIB
        | libc::IN_DELETE_SELF
        | libc::IN_MOVE_SELF
        | libc::IN_EXCL_UNLINK
        | libc::IN_ONLYDIR;
    add_mask(fd, &path, mask)
}
pub(crate) fn add_mask(fd: &OwnedFd, path: &std::ffi::CStr, mask: u32) -> io::Result<i32> {
    // SAFETY: live descriptor and NUL-terminated path, no retained pointer.
    let wd = unsafe { libc::inotify_add_watch(fd.as_raw_fd(), path.as_ptr(), mask) };
    if wd < 0 { Err(io::Error::last_os_error()) } else { Ok(wd) }
}
/// Read pending records into a caller-owned buffer.
pub fn read(fd: &OwnedFd, buffer: &mut [u8]) -> io::Result<usize> {
    // SAFETY: live descriptor and writable buffer of the declared size.
    let result = unsafe { libc::read(fd.as_raw_fd(), buffer.as_mut_ptr().cast(), buffer.len()) };
    if result < 0 {
        Err(io::Error::last_os_error())
    } else {
        usize::try_from(result).map_err(io::Error::other)
    }
}
