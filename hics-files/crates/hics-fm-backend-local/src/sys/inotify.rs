//! Small Linux inotify syscall boundary for the application user-directory observer.
use std::os::unix::ffi::OsStrExt;
use std::{
    io,
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
    path::Path,
};

// Only a fresh thread with a private fs_struct may change cwd. Never return
// this thread to a runtime pool, even after an error or panic.
pub(crate) struct PrivateCwd(std::marker::PhantomData<std::rc::Rc<()>>);

impl PrivateCwd {
    pub(crate) fn mark(&self, fd: &OwnedFd, dir: &std::fs::File, mask: u32) -> io::Result<i32> {
        // SAFETY: this thread unshared CLONE_FS and borrows a live descriptor.
        if unsafe { libc::fchdir(dir.as_raw_fd()) } != 0 {
            return Err(io::Error::last_os_error());
        }
        add_mask(fd, c".", mask)
    }
}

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
/// Observe an absolute directory, including moves and self-removal.
/// # Errors
/// Rejects magic links and reports failures to isolate or install the watch.
pub fn add(fd: &OwnedFd, path: &Path) -> io::Result<i32> {
    let dir =
        crate::namespace::entry(path.as_os_str().as_bytes(), libc::O_PATH | libc::O_DIRECTORY)?;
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
    add_directory(fd, &dir, mask)
}

pub(crate) fn add_directory(fd: &OwnedFd, dir: &std::fs::File, mask: u32) -> io::Result<i32> {
    isolated(|cwd| {
        cwd.ok_or_else(|| io::Error::from_raw_os_error(libc::EOPNOTSUPP))?.mark(fd, dir, mask)
    })?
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

pub(crate) fn isolated<T: Send>(
    run: impl FnOnce(Option<&PrivateCwd>) -> T + Send,
) -> io::Result<T> {
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .spawn_scoped(scope, move || {
                // SAFETY: no pointer arguments. Failure leaves cwd shared, so the
                // caller only gets the polling path and cannot construct a token.
                let isolated = unsafe { libc::unshare(libc::CLONE_FS) } == 0;
                let cwd = isolated.then_some(PrivateCwd(std::marker::PhantomData));
                run(cwd.as_ref())
            })?
            .join()
            .map_err(|_| io::Error::other("watch worker panicked"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn application_watch_accepts_alias_but_rejects_descriptor_redirect() -> io::Result<()> {
        use std::{fs::File, os::unix::fs::symlink};
        let temp = tempfile::tempdir()?;
        let dir = File::open(temp.path())?;
        let alias = temp.path().join("alias");
        symlink(".", &alias)?;
        let fd = open()?;
        assert_eq!(add(&fd, &alias)?, add(&fd, temp.path())?);
        let redirect = temp.path().join("redirect");
        symlink(format!("/proc/thread-self/fd/{}", dir.as_raw_fd()), &redirect)?;
        assert!(add(&fd, &redirect).is_err(), "watched a kernel magic link");
        Ok(())
    }
}
