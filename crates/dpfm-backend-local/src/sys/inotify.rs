//! Linux inotify boundary for pinned directories and mount notifications.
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
    fn enter(&self, dir: &std::fs::File) -> io::Result<()> {
        Ok(rustix::process::fchdir(dir)?)
    }

    pub(crate) fn mark(&self, fd: &OwnedFd, dir: &std::fs::File, mask: u32) -> io::Result<i32> {
        self.enter(dir)?;
        add_mask(fd, c".", mask)
    }
}

/// The task directory belongs to the calling snapshot, not this worker.
pub(crate) fn mountinfo(task: &std::fs::File) -> io::Result<OwnedFd> {
    isolated(|cwd| {
        let cwd = cwd.ok_or_else(|| io::Error::from_raw_os_error(libc::EOPNOTSUPP))?;
        cwd.enter(task)?;
        let fd = open()?;
        add_mask(&fd, c"mountinfo", libc::IN_MODIFY | libc::IN_ATTRIB | libc::IN_DONT_FOLLOW)?;
        Ok(fd)
    })?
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
    fn mountinfo_events_stay_with_the_pinned_task() -> io::Result<()> {
        use std::{fs, io::Write, os::unix::fs::PermissionsExt};
        let temp = tempfile::tempdir()?;
        let task = temp.path().join("task");
        let retained = temp.path().join("retained");
        fs::create_dir(&task)?;
        fs::write(task.join("mountinfo"), b"old")?;
        let pin =
            crate::namespace::entry(task.as_os_str().as_bytes(), libc::O_DIRECTORY | libc::O_PATH)?;
        fs::rename(&task, &retained)?;
        fs::create_dir(&task)?;
        fs::write(task.join("mountinfo"), b"foreign")?;
        // Compare the calling thread's directory identity without resolving its path.
        let cwd_identity = || -> io::Result<_> {
            use std::os::unix::fs::MetadataExt;
            let dir = fs::metadata(".")?;
            Ok((dir.dev(), dir.ino()))
        };
        let before = cwd_identity()?;
        let watch = mountinfo(&pin)?;
        assert_eq!(cwd_identity()?, before);
        drop(pin);
        fs::write(task.join("mountinfo"), b"replacement")?;
        let mut bytes = [0; 4096];
        assert_eq!(
            read(&watch, &mut bytes).err().map(|e| e.kind()),
            Some(io::ErrorKind::WouldBlock)
        );

        let file = retained.join("mountinfo");
        let mut buffer = [std::mem::MaybeUninit::uninit(); 4096];
        let mut events = rustix::fs::inotify::Reader::new(watch, &mut buffer);
        fs::OpenOptions::new().append(true).open(&file)?.write_all(b"changed")?;
        assert_ne!(events.next()?.events().bits() & libc::IN_MODIFY, 0);
        fs::set_permissions(&file, fs::Permissions::from_mode(0o400))?;
        assert_ne!(events.next()?.events().bits() & libc::IN_ATTRIB, 0);
        Ok(())
    }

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
