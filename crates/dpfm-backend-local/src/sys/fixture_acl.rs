//! Independent libacl oracle shared by integration tests. Not linked into the product.
use std::{
    ffi::{CStr, CString, c_void},
    fs::File,
    io,
    os::{fd::AsRawFd, unix::ffi::OsStrExt},
    path::Path,
    ptr::NonNull,
};
#[link(name = "acl")]
unsafe extern "C" {
    fn acl_from_text(text: *const libc::c_char) -> *mut c_void;
    fn acl_get_file(path: *const libc::c_char, kind: libc::c_uint) -> *mut c_void;
    fn acl_delete_def_file(path: *const libc::c_char) -> libc::c_int;
    fn acl_get_fd(fd: libc::c_int) -> *mut c_void;
    fn acl_set_fd(fd: libc::c_int, acl: *mut c_void) -> libc::c_int;
    fn acl_set_file(path: *const libc::c_char, kind: libc::c_uint, acl: *mut c_void)
    -> libc::c_int;
    fn acl_cmp(first: *mut c_void, second: *mut c_void) -> libc::c_int;
    fn acl_free(acl: *mut c_void) -> libc::c_int;
}
/// Owned libacl handle for comparisons.
pub struct Acl(NonNull<c_void>);
impl Drop for Acl {
    fn drop(&mut self) {
        // SAFETY: this wrapper owns one non-null ACL allocation.
        unsafe {
            acl_free(self.0.as_ptr());
        }
    }
}
/// Read the access ACL from a held file.
pub fn acl(file: &File) -> io::Result<Acl> {
    // SAFETY: file stays open, libacl returns a newly owned allocation.
    NonNull::new(unsafe { acl_get_fd(file.as_raw_fd()) })
        .map(Acl)
        .ok_or_else(io::Error::last_os_error)
}
fn text_acl(text: &CStr) -> io::Result<Acl> {
    // SAFETY: CStr terminates the input, ownership transfers on success.
    NonNull::new(unsafe { acl_from_text(text.as_ptr()) })
        .map(Acl)
        .ok_or_else(io::Error::last_os_error)
}
/// Set a fixture access ACL from libacl text.
pub fn set_acl(file: &File, text: &CStr) -> io::Result<()> {
    let value = text_acl(text)?;
    // SAFETY: file or terminated path and the borrowed ACL are live.
    if unsafe { acl_set_fd(file.as_raw_fd(), value.0.as_ptr()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
/// Install a default ACL on a fixture directory.
pub fn set_default(path: &Path, text: &CStr) -> io::Result<()> {
    let value = text_acl(text)?;
    let path = CString::new(path.as_os_str().as_bytes())?;
    // Linux ACL_TYPE_DEFAULT from sys/acl.h. This path API only prepares the fixture directory.
    // SAFETY: file or terminated path and the borrowed ACL are live.
    if unsafe { acl_set_file(path.as_ptr(), 0x4000, value.0.as_ptr()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Return libacl comparison status, including negative errors.
pub fn compare(a: &Acl, b: &Acl) -> i32 {
    // SAFETY: both ACLs remain allocated during the read-only comparison.
    unsafe { acl_cmp(a.0.as_ptr(), b.0.as_ptr()) }
}
/// Read the default ACL for a directory.
pub fn acl_default(path: &Path) -> io::Result<Acl> {
    let path = CString::new(path.as_os_str().as_bytes())?;
    // SAFETY: terminated path, Linux ACL_TYPE_DEFAULT. Transfer only on success.
    NonNull::new(unsafe { acl_get_file(path.as_ptr(), 0x4000) })
        .map(Acl)
        .ok_or_else(io::Error::last_os_error)
}
/// Delete the default ACL of a fixture directory.
pub fn delete_default(path: &Path) -> io::Result<()> {
    let path = CString::new(path.as_os_str().as_bytes())?;
    // SAFETY: path is a NUL-terminated test directory name.
    if unsafe { acl_delete_def_file(path.as_ptr()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
