//! Descriptor-anchored symlink attributes through trusted procfs magic links.
//!
//! REQ-META-060 exception: only a symlink pinned with O_PATH | O_NOFOLLOW may
//! use the verified process descriptor table. Regular files and directories must use
//! `flistxattr`; this module rejects any descriptor that is not a pinned
//! symlink. The held descriptor is never replaced by the source user path,
//! and a missing procfs is surfaced as an error rather than retried by path.
use std::{ffi::CStr, fs::File, io, os::fd::AsRawFd};

fn pinned_symlink(file: &File) -> io::Result<()> {
    let metadata = file.metadata()?;
    if !metadata.file_type().is_symlink() {
        return Err(io::Error::from_raw_os_error(libc::EINVAL));
    }
    // SAFETY: fcntl(F_GETFL) only reads the status flags of the live descriptor.
    let flags = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETFL) };
    if flags < 0 {
        return Err(io::Error::last_os_error());
    }
    // O_PATH + a symlink object is the effect of O_PATH | O_NOFOLLOW: without
    // O_NOFOLLOW an O_PATH open of a symlink resolves to its target instead.
    if flags & libc::O_PATH == 0 {
        return Err(io::Error::from_raw_os_error(libc::EINVAL));
    }
    Ok(())
}

// Empty-path xattr calls reject O_PATH with EBADF. Resolve only the decimal
// alias of this live symlink pin, never a path supplied by its caller.
fn relative(
    file: &File,
    operation: impl FnOnce(libc::c_int, &CStr) -> libc::c_long,
) -> io::Result<usize> {
    pinned_symlink(file)?;
    crate::namespace::ProcPin::with_xattr_descriptor(file, |dir, leaf| {
        let value = operation(dir.as_raw_fd(), leaf);
        if value < 0 {
            Err(io::Error::last_os_error())
        } else {
            usize::try_from(value).map_err(io::Error::other)
        }
    })
}

fn args(pointer: *const u8, len: usize) -> io::Result<linux_raw_sys::general::xattr_args> {
    Ok(linux_raw_sys::general::xattr_args {
        value: u64::try_from(pointer.addr()).map_err(io::Error::other)?,
        size: u32::try_from(len).map_err(|_| io::ErrorKind::InvalidInput)?,
        flags: 0,
    })
}

pub(crate) fn list(file: &File, buffer: &mut [u8]) -> io::Result<usize> {
    relative(file, |dir, leaf| {
        // SAFETY: verified live table and terminated decimal name, writable slice.
        unsafe {
            libc::syscall(
                libc::c_long::from(linux_raw_sys::general::__NR_listxattrat),
                dir,
                leaf.as_ptr(),
                0,
                buffer.as_mut_ptr(),
                buffer.len(),
            )
        }
    })
}
pub(crate) fn get(file: &File, name: &CStr, buffer: &mut [u8]) -> io::Result<usize> {
    let request = args(buffer.as_mut_ptr(), buffer.len())?;
    relative(file, |dir, leaf| {
        // SAFETY: both names are terminated and request points into the live
        // exclusively borrowed buffer. A zero size requests only the length.
        unsafe {
            libc::syscall(
                libc::c_long::from(linux_raw_sys::general::__NR_getxattrat),
                dir,
                leaf.as_ptr(),
                0,
                name.as_ptr(),
                &raw const request,
                std::mem::size_of_val(&request),
            )
        }
    })
}
pub(crate) fn set(file: &File, name: &CStr, buffer: &[u8]) -> io::Result<()> {
    let request = args(buffer.as_ptr(), buffer.len())?;
    relative(file, |dir, leaf| {
        // SAFETY: live table, terminated names and readable bytes for the call.
        unsafe {
            libc::syscall(
                libc::c_long::from(linux_raw_sys::general::__NR_setxattrat),
                dir,
                leaf.as_ptr(),
                0,
                name.as_ptr(),
                &raw const request,
                std::mem::size_of_val(&request),
            )
        }
    })
    .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs::{self, OpenOptions},
        os::{
            fd::AsRawFd,
            unix::{
                ffi::OsStrExt,
                fs::{MetadataExt, OpenOptionsExt, symlink},
            },
        },
        path::Path,
    };

    fn pin(path: &Path) -> io::Result<File> {
        OpenOptions::new().read(true).custom_flags(libc::O_PATH | libc::O_NOFOLLOW).open(path)
    }
    fn set_user(file: &File, name: &CStr, value: &[u8]) -> io::Result<()> {
        // SAFETY: test descriptor, terminated name and readable value bytes.
        if unsafe {
            libc::fsetxattr(file.as_raw_fd(), name.as_ptr(), value.as_ptr().cast(), value.len(), 0)
        } != 0
        {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }
    // Independent kernel oracle for inode comparisons only.
    fn path(file: &File) -> io::Result<std::ffi::CString> {
        std::ffi::CString::new(format!("/proc/self/fd/{}", file.as_raw_fd()))
            .map_err(io::Error::other)
    }
    fn alias_path(file: &File) -> Result<std::path::PathBuf, Box<dyn std::error::Error>> {
        Ok(std::path::PathBuf::from(std::ffi::OsStr::from_bytes(path(file)?.to_bytes())))
    }
    fn names_contain(buffer: &[u8], name: &[u8]) -> bool {
        buffer.split(|byte| *byte == 0).any(|entry| entry == name)
    }
    fn expect_error<T: std::fmt::Debug>(
        result: io::Result<T>,
        context: &str,
    ) -> Result<io::Error, Box<dyn std::error::Error>> {
        match result {
            Ok(value) => Err(format!("{context}: unexpected success {value:?}").into()),
            Err(error) => Ok(error),
        }
    }

    #[test]
    fn procfs_alias_is_trusted_procfs_only() -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let victim = root.path().join("victim");
        let link = root.path().join("link");
        fs::write(&victim, b"target")?;
        symlink(&victim, &link)?;
        let file = pin(&link)?;
        crate::namespace::ProcPin::with_xattr_descriptor(&file, |dir, number| {
            assert_eq!(number.to_bytes(), file.as_raw_fd().to_string().as_bytes());
            let stat = rustix::fs::statat(dir, number, rustix::fs::AtFlags::empty())?;
            assert_eq!(stat.st_ino, file.metadata()?.ino());
            Ok(())
        })?;
        let alias = path(&file)?;
        let bytes = alias.to_bytes();
        assert!(
            bytes.starts_with(b"/proc/self/fd/"),
            "alias is not the trusted procfs path: {:?}",
            String::from_utf8_lossy(bytes)
        );
        assert_eq!(bytes, format!("/proc/self/fd/{}", file.as_raw_fd()).as_bytes());
        Ok(())
    }

    #[test]
    fn regular_descriptor_never_uses_symlink_procfs_exception()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("regular");
        fs::write(&path, b"regular")?;
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_PATH | libc::O_NOFOLLOW)
            .open(&path)?;
        assert!(
            !file.metadata()?.file_type().is_symlink(),
            "fixture descriptor unexpectedly is a symlink"
        );
        let mut names = vec![0; 64 * 1024];
        assert_eq!(
            expect_error(list(&file, &mut names), "regular list")?.raw_os_error(),
            Some(libc::EINVAL)
        );
        let mut value = [0_u8; 16];
        assert_eq!(
            expect_error(get(&file, c"user.hics-victim", &mut value), "regular get")?
                .raw_os_error(),
            Some(libc::EINVAL)
        );
        assert_eq!(
            expect_error(set(&file, c"user.hics-victim", b"nope"), "regular set")?.raw_os_error(),
            Some(libc::EINVAL)
        );
        Ok(())
    }

    #[test]
    fn pinned_symlink_alias_survives_path_substitution() -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let first = root.path().join("victim-a");
        let second = root.path().join("victim-b");
        let link = root.path().join("link");
        let moved = root.path().join("moved");
        fs::write(&first, b"a")?;
        fs::write(&second, b"b")?;
        set_user(&fs::File::open(&first)?, c"user.hics-victim", b"from-a")?;
        set_user(&fs::File::open(&second)?, c"user.hics-victim", b"from-b")?;
        symlink(&first, &link)?;
        let file = pin(&link)?;
        let old_ino = file.metadata()?.ino();
        let alias = alias_path(&file)?;
        fs::rename(&link, &moved)?;
        symlink(&second, &link)?;
        let new_ino = fs::symlink_metadata(&link)?.ino();
        assert_ne!(new_ino, old_ino, "fixture path substitution did not change the symlink");
        assert_eq!(fs::metadata(&alias)?.ino(), old_ino, "alias moved away from pinned inode");
        let mut names = vec![0; 64 * 1024];
        let count = list(&file, &mut names)?;
        assert!(
            !names_contain(&names[..count], b"user.hics-victim"),
            "pinned symlink listed target xattr"
        );
        let mut value = [0_u8; 16];
        let error = expect_error(get(&file, c"user.hics-victim", &mut value), "symlink get")?;
        assert_eq!(
            error.raw_os_error(),
            Some(libc::ENODATA),
            "path substitution exposed a target attribute"
        );
        let error = expect_error(set(&file, c"user.hics-victim", b"overwrite"), "symlink set")?;
        assert!(
            matches!(error.raw_os_error(), Some(libc::EPERM | libc::EOPNOTSUPP)),
            "unexpected symlink set error: {error:?}"
        );
        Ok(())
    }

    #[test]
    fn removed_symlink_keeps_pinned_procfs_alias() -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let victim = root.path().join("victim");
        let link = root.path().join("link");
        fs::write(&victim, b"target")?;
        symlink(&victim, &link)?;
        let file = pin(&link)?;
        let ino = file.metadata()?.ino();
        fs::remove_file(&link)?;
        hics_fm_test_fs::assert_absent!(&link, "fixture link still present after unlink");
        assert_eq!(fs::metadata(&alias_path(&file)?)?.ino(), ino);
        let mut names = vec![0; 64 * 1024];
        let count = list(&file, &mut names)?;
        assert_eq!(count, 0, "unexpected attribute on removed pinned symlink");
        let mut value = [0_u8; 16];
        let error = expect_error(get(&file, c"user.hics-victim", &mut value), "symlink get")?;
        assert_eq!(error.raw_os_error(), Some(libc::ENODATA));
        Ok(())
    }

    #[test]
    fn dangling_symlink_never_touches_target() -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let victim = root.path().join("victim");
        let link = root.path().join("link");
        fs::write(&victim, b"target")?;
        set_user(&fs::File::open(&victim)?, c"user.hics-victim", b"keep")?;
        symlink(&victim, &link)?;
        let file = pin(&link)?;
        fs::remove_file(&victim)?;
        hics_fm_test_fs::assert_absent!(&victim, "fixture target still present after deletion");
        assert!(
            fs::symlink_metadata(&link)?.file_type().is_symlink(),
            "fixture link became a non-symlink"
        );
        let mut names = vec![0; 64 * 1024];
        let count = list(&file, &mut names)?;
        assert!(
            !names_contain(&names[..count], b"user.hics-victim"),
            "dangling symlink listed target xattr"
        );
        let mut value = [0_u8; 16];
        let error = expect_error(get(&file, c"user.hics-victim", &mut value), "symlink get")?;
        assert_eq!(error.raw_os_error(), Some(libc::ENODATA));
        let error = expect_error(set(&file, c"user.hics-victim", b"overwrite"), "symlink set")?;
        assert!(
            matches!(error.raw_os_error(), Some(libc::EPERM | libc::EOPNOTSUPP)),
            "unexpected dangling symlink set error: {error:?}"
        );
        hics_fm_test_fs::assert_absent!(&victim, "xattr operation created the removed target");
        Ok(())
    }

    #[test]
    fn symlink_fd_xattrs_never_operate_on_referent() -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let victim = root.path().join("victim");
        let link = root.path().join("link");
        fs::write(&victim, b"keep")?;
        let victim_file = fs::File::open(&victim)?;
        set_user(&victim_file, c"user.hics-victim", b"keep")?;
        symlink(&victim, &link)?;
        let file = pin(&link)?;
        let anchor = fs::metadata(alias_path(&file)?)?;
        assert!(anchor.file_type().is_symlink(), "fixture did not pin the symlink itself");
        assert_eq!(anchor.ino(), file.metadata()?.ino());
        let mut names = vec![0; 64 * 1024];
        let count = list(&file, &mut names)?;
        assert!(
            !names_contain(&names[..count], b"user.hics-victim"),
            "symlink descriptor listed the referent attribute"
        );
        let mut value = [0_u8; 16];
        assert!(
            get(&file, c"user.hics-victim", &mut value).is_err(),
            "symlink descriptor exposed referent"
        );
        assert!(
            set(&file, c"user.hics-victim", b"overwrite").is_err(),
            "symlink descriptor wrote referent"
        );
        let count = crate::sys::access::value(&victim_file, c"user.hics-victim", &mut value)?;
        assert_eq!(&value[..count], b"keep");
        assert_eq!(fs::read_link(&link)?.as_os_str().as_bytes(), victim.as_os_str().as_bytes());
        Ok(())
    }
}
