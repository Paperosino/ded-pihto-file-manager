//! Descriptor-only primitives. Callers retain transfer strategy and publication policy.
use std::{
    ffi::CStr,
    fs::File,
    io,
    os::fd::{AsRawFd, RawFd},
};
pub(crate) fn seek(file: &File, offset: i64, whence: i32) -> io::Result<i64> {
    // SAFETY: owned descriptor; scalar offset and valid whence, no borrowed pointers.
    let result = unsafe { libc::lseek(file.as_raw_fd(), offset, whence) };
    if result < 0 { Err(io::Error::last_os_error()) } else { Ok(result) }
}
pub(crate) fn filesystem(file: &File) -> io::Result<libc::statfs> {
    let mut raw = std::mem::MaybeUninit::uninit();
    // SAFETY: file is live and statfs is read only after successful initialization.
    if unsafe { libc::fstatfs(file.as_raw_fd(), raw.as_mut_ptr()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: successful fstatfs initialized the structure.
    Ok(unsafe { raw.assume_init() })
}
pub(crate) fn clone_data(output: RawFd, source: RawFd) -> i32 {
    // SAFETY: FICLONE takes a source fd as a scalar argument.
    unsafe { libc::ioctl(output, libc::FICLONE, source) }
}
pub(crate) fn times(fd: RawFd, times: &[libc::timespec; 2]) -> i32 {
    // SAFETY: exactly two initialized timespecs.
    unsafe { libc::futimens(fd, times.as_ptr()) }
}
pub(crate) fn owner(file: &File, uid: u32, gid: u32) -> io::Result<()> {
    // SAFETY: owned regular output descriptor; uid/gid are scalar values, no pointers.
    if unsafe { libc::fchown(file.as_raw_fd(), uid, gid) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}
pub(crate) fn link_times(fd: RawFd, times: &[libc::timespec; 2]) -> i32 {
    // SAFETY: empty C string and two initialized timespecs for the pinned link.
    unsafe {
        libc::utimensat(
            fd,
            c"".as_ptr(),
            times.as_ptr(),
            libc::AT_EMPTY_PATH | libc::AT_SYMLINK_NOFOLLOW,
        )
    }
}
pub(crate) fn link(source: &CStr, dir: RawFd, name: &CStr) -> i32 {
    // SAFETY: both C strings remain live through linkat. Only the source link is followed.
    unsafe {
        libc::linkat(libc::AT_FDCWD, source.as_ptr(), dir, name.as_ptr(), libc::AT_SYMLINK_FOLLOW)
    }
}
pub(crate) fn symlink(text: &CStr, dir: RawFd, name: &CStr) -> i32 {
    // SAFETY: both inputs are terminated and live for the syscall.
    unsafe { libc::symlinkat(text.as_ptr(), dir, name.as_ptr()) }
}
pub(crate) fn read_link(file: &File, bytes: &mut [u8]) -> isize {
    // SAFETY: fd is pinned and the buffer length matches the writable slice.
    unsafe {
        libc::readlinkat(file.as_raw_fd(), c"".as_ptr(), bytes.as_mut_ptr().cast(), bytes.len())
    }
}
pub(crate) fn range(source: &File, target: &File, position: i64, count: usize) -> isize {
    let mut input = position;
    let mut output = position;
    // SAFETY: distinct initialized offsets, owned descriptors.
    unsafe {
        libc::copy_file_range(
            source.as_raw_fd(),
            &mut input,
            target.as_raw_fd(),
            &mut output,
            count,
            0,
        )
    }
}
pub(crate) fn send(source: &File, target: &File, mut offset: i64, count: usize) -> isize {
    // SAFETY: offset is initialized and valid throughout sendfile.
    unsafe { libc::sendfile(target.as_raw_fd(), source.as_raw_fd(), &mut offset, count) }
}
