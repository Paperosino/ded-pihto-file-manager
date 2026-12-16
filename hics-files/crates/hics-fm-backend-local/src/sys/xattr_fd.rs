//! Descriptor-anchored symlink attributes through trusted procfs magic links.
//! Following this process-owned FD alias selects its held inode, not the source user pathname.
use std::{
    ffi::{CStr, CString},
    fs::File,
    io,
    os::fd::AsRawFd,
};
fn path(file: &File) -> io::Result<CString> {
    CString::new(format!("/proc/self/fd/{}", file.as_raw_fd())).map_err(io::Error::other)
}
fn count(value: libc::ssize_t) -> io::Result<usize> {
    if value < 0 {
        Err(io::Error::last_os_error())
    } else {
        usize::try_from(value).map_err(io::Error::other)
    }
}
pub(crate) fn list(file: &File, buffer: &mut [u8]) -> io::Result<usize> {
    // This helper receives O_PATH symlink descriptors only. Both flistxattr
    // and listxattrat(AT_EMPTY_PATH) reject O_PATH with EBADF. Keep the
    // descriptor pinned across the procfs call; never pass the original name.
    let path = path(file)?;
    // SAFETY: held descriptor via trusted procfs alias; bounded writable list buffer.
    count(unsafe { libc::listxattr(path.as_ptr(), buffer.as_mut_ptr().cast(), buffer.len()) })
}
pub(crate) fn get(file: &File, name: &CStr, buffer: &mut [u8]) -> io::Result<usize> {
    let path = path(file)?;
    let pointer = if buffer.is_empty() { std::ptr::null_mut() } else { buffer.as_mut_ptr().cast() };
    // SAFETY: live FD alias, terminated name, writable bytes (or null/zero length query).
    count(unsafe { libc::getxattr(path.as_ptr(), name.as_ptr(), pointer, buffer.len()) })
}
pub(crate) fn set(file: &File, name: &CStr, buffer: &[u8]) -> io::Result<()> {
    let path = path(file)?;
    // SAFETY: retained descriptor alias, terminated name and readable source bytes.
    if unsafe {
        libc::setxattr(path.as_ptr(), name.as_ptr(), buffer.as_ptr().cast(), buffer.len(), 0)
    } != 0
    {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs::OpenOptions,
        os::{
            fd::AsRawFd,
            unix::{
                ffi::OsStrExt,
                fs::{OpenOptionsExt, symlink},
            },
        },
    };
    #[test]
    fn proc_fd_xattrs_preserve_pinned_file_after_path_replacement()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("source");
        let retained = root.path().join("retained");
        std::fs::write(&path, b"original")?;
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_PATH | libc::O_NOFOLLOW)
            .open(&path)?;
        std::fs::rename(&path, &retained)?;
        std::fs::write(&path, b"victim")?;
        set(&file, c"user.hics-fd-test", b"pinned")?;
        let mut names = vec![0; 64 * 1024];
        let count = list(&file, &mut names)?;
        assert!(
            names[..count].split(|b| *b == 0).any(|n| n == b"user.hics-fd-test"),
            "pinned descriptor lost user.hics-fd-test after replacement, list size {count}"
        );
        assert_eq!(get(&file, c"user.hics-fd-test", &mut [])?, 6);
        let mut value = [0_u8; 16];
        let count = get(&file, c"user.hics-fd-test", &mut value)?;
        assert_eq!(&value[..count], b"pinned");
        let victim = std::fs::File::open(&path)?;
        let count = unsafe {
            libc::fgetxattr(
                victim.as_raw_fd(),
                c"user.hics-fd-test".as_ptr(),
                value.as_mut_ptr().cast(),
                value.len(),
            )
        };
        assert_eq!(count, -1);
        assert_eq!(io::Error::last_os_error().raw_os_error(), Some(libc::ENODATA));
        assert_eq!(std::fs::read(path)?, b"victim");
        eprintln!("procfs pinned-fd xattrs supported and exercised");
        Ok(())
    }
    #[test]
    fn symlink_fd_xattrs_never_operate_on_referent() -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let victim = root.path().join("victim");
        let link = root.path().join("link");
        std::fs::write(&victim, b"keep")?;
        let victim_file = std::fs::File::open(&victim)?;
        if unsafe {
            libc::fsetxattr(
                victim_file.as_raw_fd(),
                c"user.hics-victim".as_ptr(),
                b"keep".as_ptr().cast(),
                4,
                0,
            )
        } != 0
        {
            return Err(io::Error::last_os_error().into());
        }
        symlink(&victim, &link)?;
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_PATH | libc::O_NOFOLLOW)
            .open(&link)?;
        use std::os::unix::fs::MetadataExt;
        let anchor = std::fs::metadata(std::ffi::OsStr::from_bytes(path(&file)?.to_bytes()))?;
        assert!(anchor.file_type().is_symlink(), "fixture did not pin the symlink itself");
        assert_eq!(anchor.ino(), file.metadata()?.ino());
        let mut names = vec![0; 64 * 1024];
        let count = list(&file, &mut names)?;
        assert!(
            !names[..count].split(|b| *b == 0).any(|n| n == b"user.hics-victim"),
            "symlink descriptor listed the referent attribute"
        );
        let mut value = [0_u8; 16];
        assert!(
            get(&file, c"user.hics-victim", &mut value).is_err(),
            "symlink descriptor exposed user.hics-victim"
        );
        assert!(
            set(&file, c"user.hics-victim", b"overwrite").is_err(),
            "symlink descriptor wrote through to user.hics-victim"
        );
        let size = unsafe {
            libc::fgetxattr(
                victim_file.as_raw_fd(),
                c"user.hics-victim".as_ptr(),
                value.as_mut_ptr().cast(),
                value.len(),
            )
        };
        assert_eq!(size, 4);
        assert_eq!(&value[..4], b"keep");
        assert_eq!(std::fs::read_link(link)?.as_os_str().as_bytes(), victim.as_os_str().as_bytes());
        Ok(())
    }
}
