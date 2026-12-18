//! Unsafe syscalls confined behind owned-descriptor retirement helpers.
use std::{ffi::CStr, fs::File, io, os::fd::AsRawFd};
pub(super) fn rename(from: &File, name: &CStr, to: &File, target: &CStr) -> io::Result<()> {
    // SAFETY: live owned directory FDs and validated single-component C strings.
    if unsafe {
        libc::renameat2(
            from.as_raw_fd(),
            name.as_ptr(),
            to.as_raw_fd(),
            target.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    } == 0
    {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}
pub(super) fn read_link(file: &File) -> Result<Vec<u8>, hics_fm_vfs::VfsError> {
    let mut buffer = vec![0u8; 64 * 1024];
    // SAFETY: O_PATH|O_NOFOLLOW symlink FD, empty static pathname, writable initialized buffer.
    let count = unsafe {
        libc::readlinkat(file.as_raw_fd(), c"".as_ptr(), buffer.as_mut_ptr().cast(), buffer.len())
    };
    if count < 0 {
        return Err(hics_fm_vfs::VfsError::InvalidInput(format!(
            "retirement readlink: {}",
            io::Error::last_os_error()
        )));
    }
    let count = usize::try_from(count)
        .map_err(|error| hics_fm_vfs::VfsError::InvalidInput(error.to_string()))?;
    if count == buffer.len() {
        return Err(hics_fm_vfs::VfsError::InvalidInput(
            "retirement symlink limit exceeded".into(),
        ));
    }
    buffer.truncate(count);
    Ok(buffer)
}

/// Effective identity for owner-only quarantine validation.
pub(super) fn uid() -> u32 {
    // SAFETY: geteuid takes no arguments and has no failure mode.
    unsafe { libc::geteuid() }
}

/// Remove one already-validated child from a pinned private directory.
pub(super) fn unlink(dir: &File, name: &CStr) -> io::Result<()> {
    // SAFETY: live owned directory descriptor and a NUL-terminated single component.
    if unsafe { libc::unlinkat(dir.as_raw_fd(), name.as_ptr(), 0) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}
