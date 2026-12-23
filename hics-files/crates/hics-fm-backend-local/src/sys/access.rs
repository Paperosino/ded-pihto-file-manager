//! libacl ownership and descriptor-only extended attribute calls.
use std::{
    ffi::{CString, c_void},
    fs::File,
    io,
    os::fd::AsRawFd,
    ptr::NonNull,
};
#[link(name = "acl")]
unsafe extern "C" {
    fn acl_get_fd(fd: libc::c_int) -> *mut c_void;
    fn acl_get_file(path: *const libc::c_char, kind: libc::c_uint) -> *mut c_void;
    fn acl_set_file(path: *const libc::c_char, kind: libc::c_uint, acl: *mut c_void)
    -> libc::c_int;
    fn acl_get_entry(acl: *mut c_void, entry: libc::c_int, result: *mut *mut c_void)
    -> libc::c_int;
    fn acl_set_fd(fd: libc::c_int, acl: *mut c_void) -> libc::c_int;
    fn acl_valid(acl: *mut c_void) -> libc::c_int;
    fn acl_equiv_mode(acl: *mut c_void, mode: *mut libc::mode_t) -> libc::c_int;
    fn acl_free(acl: *mut c_void) -> libc::c_int;
}
pub(crate) struct Acl(NonNull<c_void>);
impl Acl {
    pub(crate) fn read(file: &File) -> io::Result<Self> {
        // SAFETY: owned source FD; libacl allocates an opaque working ACL.
        let ptr = unsafe { acl_get_fd(file.as_raw_fd()) };
        let acl = Self(NonNull::new(ptr).ok_or_else(io::Error::last_os_error)?);
        // SAFETY: valid libacl allocation exclusively owned by this value.
        if unsafe { acl_valid(acl.0.as_ptr()) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(acl)
    }
    /// True when the ACL grants anything beyond the mode bits. A trivial ACL
    /// synthesized from mode must not be pushed to a filesystem that rejects ACL
    /// attributes with ENODATA/EOPNOTSUPP.
    pub(crate) fn is_extended(&self) -> io::Result<bool> {
        let mut mode: libc::mode_t = 0;
        // SAFETY: live immutable ACL allocation; mode is a writable local out-parameter.
        let result = unsafe { acl_equiv_mode(self.0.as_ptr(), &mut mode) };
        if result < 0 { Err(io::Error::last_os_error()) } else { Ok(result != 0) }
    }
    pub(crate) fn is_empty(&self) -> io::Result<bool> {
        let mut entry = std::ptr::null_mut();
        // SAFETY: live immutable ACL allocation; entry is a writable out-parameter.
        let count = unsafe { acl_get_entry(self.0.as_ptr(), 0, &mut entry) };
        if count < 0 { Err(io::Error::last_os_error()) } else { Ok(count == 0) }
    }
    pub(crate) fn read_default(file: &File) -> io::Result<Self> {
        let path = CString::new(format!("/proc/self/fd/{}", file.as_raw_fd()))
            .map_err(io::Error::other)?;
        // SAFETY: live descriptor path; ACL_TYPE_DEFAULT from installed sys/acl.h.
        let ptr = unsafe { acl_get_file(path.as_ptr(), 0x4000) };
        let acl = Self(NonNull::new(ptr).ok_or_else(io::Error::last_os_error)?);
        let mut entry = std::ptr::null_mut();
        // An empty default ACL is valid and means remove an inherited target default ACL.
        // SAFETY: live owned ACL and writable entry pointer; ACL_FIRST_ENTRY is zero.
        let count = unsafe { acl_get_entry(acl.0.as_ptr(), 0, &mut entry) };
        // SAFETY: acl_valid(3) borrows the live, nonempty ACL returned by acl_get_file(3).
        // POSIX default ACL validation is not available through std::fs permissions.
        if count < 0 || (count > 0 && unsafe { acl_valid(acl.0.as_ptr()) } != 0) {
            return Err(io::Error::last_os_error());
        }
        Ok(acl)
    }
    pub(crate) fn apply_default(&self, file: &File) -> io::Result<()> {
        let path = CString::new(format!("/proc/self/fd/{}", file.as_raw_fd()))
            .map_err(io::Error::other)?;
        // SAFETY: owned target fd via trusted procfs; validated or empty default ACL.
        if unsafe { acl_set_file(path.as_ptr(), 0x4000, self.0.as_ptr()) } != 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }
    pub(crate) fn apply(&self, file: &File) -> io::Result<()> {
        // SAFETY: live owned target FD and validated immutable libacl allocation.
        if unsafe { acl_set_fd(file.as_raw_fd(), self.0.as_ptr()) } != 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }
}
impl Drop for Acl {
    fn drop(&mut self) {
        // SAFETY: allocation came from libacl, has exactly one Rust owner, and is no longer used.
        unsafe {
            acl_free(self.0.as_ptr());
        }
    }
}
fn count(result: libc::ssize_t) -> io::Result<usize> {
    if result < 0 {
        Err(io::Error::last_os_error())
    } else {
        usize::try_from(result).map_err(io::Error::other)
    }
}
pub(crate) fn remove_attribute(target: &File, name: &CString) -> io::Result<()> {
    // SAFETY: owned descriptor and a terminated attribute name.
    if unsafe { libc::fremovexattr(target.as_raw_fd(), name.as_ptr()) } != 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}
pub(crate) fn set_attribute(target: &File, name: &CString, value: &[u8]) -> io::Result<()> {
    // SAFETY: owned descriptor, terminated name and readable bytes of the supplied length.
    if unsafe {
        libc::fsetxattr(target.as_raw_fd(), name.as_ptr(), value.as_ptr().cast(), value.len(), 0)
    } != 0
    {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}
pub(crate) fn list(file: &File, names: &mut [u8]) -> io::Result<usize> {
    // SAFETY: the live file and writable slice cover the entire call.
    count(unsafe { libc::flistxattr(file.as_raw_fd(), names.as_mut_ptr().cast(), names.len()) })
}
pub(crate) fn value(file: &File, name: &std::ffi::CStr, buffer: &mut [u8]) -> io::Result<usize> {
    let out = if buffer.is_empty() { std::ptr::null_mut() } else { buffer.as_mut_ptr().cast() };
    // SAFETY: terminated name, live descriptor, either a size query or the actual writable extent.
    count(unsafe { libc::fgetxattr(file.as_raw_fd(), name.as_ptr(), out, buffer.len()) })
}

/// Linux project number from the filesystem's extended inode attributes.
pub(crate) fn project_id(file: &File) -> io::Result<u32> {
    let mut attr = std::mem::MaybeUninit::<linux_raw_sys::general::fsxattr>::zeroed();
    // SAFETY: Linux UAPI request and structure from the same target bindings.
    // The fd remains owned throughout, and the output spans the full structure.
    let rc = unsafe {
        libc::ioctl(
            file.as_raw_fd(),
            linux_raw_sys::ioctl::FS_IOC_FSGETXATTR as _,
            attr.as_mut_ptr(),
        )
    };
    if rc == -1 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: successful read ioctl into zeroed integer and byte fields.
    Ok(unsafe { attr.assume_init() }.fsx_projid)
}
