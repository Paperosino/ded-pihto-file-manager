//! Real xattrs/access ACLs are copied before atomic publication, without CLI helpers.
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{CopyFileOptions, OpContext, VfsBackend};
use std::{
    ffi::{CStr, CString, c_void},
    fs::{File, Permissions},
    io,
    os::{
        fd::AsRawFd,
        unix::{
            ffi::OsStrExt,
            fs::{MetadataExt, PermissionsExt},
        },
    },
    path::Path,
    ptr::NonNull,
};
type TestResult = Result<(), Box<dyn std::error::Error>>;
#[link(name = "acl")]
unsafe extern "C" {
    fn acl_from_text(text: *const libc::c_char) -> *mut c_void;
    fn acl_get_fd(fd: libc::c_int) -> *mut c_void;
    fn acl_set_fd(fd: libc::c_int, acl: *mut c_void) -> libc::c_int;
    fn acl_set_file(path: *const libc::c_char, kind: libc::c_uint, acl: *mut c_void)
    -> libc::c_int;
    fn acl_cmp(first: *mut c_void, second: *mut c_void) -> libc::c_int;
    fn acl_free(acl: *mut c_void) -> libc::c_int;
}
struct Acl(NonNull<c_void>);
impl Drop for Acl {
    fn drop(&mut self) {
        unsafe {
            acl_free(self.0.as_ptr());
        }
    }
}
fn acl(file: &File) -> io::Result<Acl> {
    NonNull::new(unsafe { acl_get_fd(file.as_raw_fd()) })
        .map(Acl)
        .ok_or_else(io::Error::last_os_error)
}
fn text_acl(text: &CStr) -> io::Result<Acl> {
    NonNull::new(unsafe { acl_from_text(text.as_ptr()) })
        .map(Acl)
        .ok_or_else(io::Error::last_os_error)
}
fn set_acl(file: &File, text: &CStr) -> io::Result<()> {
    let value = text_acl(text)?;
    if unsafe { acl_set_fd(file.as_raw_fd(), value.0.as_ptr()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
fn set_default(path: &Path, text: &CStr) -> io::Result<()> {
    let value = text_acl(text)?;
    let path = CString::new(path.as_os_str().as_bytes())?;
    // Linux ACL_TYPE_DEFAULT from sys/acl.h. This path API only prepares the fixture directory.
    if unsafe { acl_set_file(path.as_ptr(), 0x4000, value.0.as_ptr()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
fn same_acl(first: &File, second: &File) -> TestResult {
    let (first, second) = (acl(first)?, acl(second)?);
    assert_eq!(unsafe { acl_cmp(first.0.as_ptr(), second.0.as_ptr()) }, 0);
    Ok(())
}
fn attr(file: &File, name: &CStr, value: &[u8]) -> io::Result<()> {
    if unsafe {
        libc::fsetxattr(file.as_raw_fd(), name.as_ptr(), value.as_ptr().cast(), value.len(), 0)
    } != 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
fn value(file: &File, name: &CStr) -> io::Result<Vec<u8>> {
    let mut buffer = vec![0; 64 * 1024];
    let n = unsafe {
        libc::fgetxattr(file.as_raw_fd(), name.as_ptr(), buffer.as_mut_ptr().cast(), buffer.len())
    };
    if n < 0 {
        return Err(io::Error::last_os_error());
    }
    buffer.truncate(usize::try_from(n).map_err(io::Error::other)?);
    Ok(buffer)
}
fn uri(path: &Path) -> Result<Uri, hics_fm_core::UriError> {
    Uri::from_absolute_bytes(path.as_os_str().as_bytes())
}
fn context() -> OpContext {
    OpContext::new(DirGeneration(1))
}
#[tokio::test]
async fn binary_empty_and_raw_name_attributes_survive_with_private_mode() -> TestResult {
    let root = tempfile::tempdir()?;
    let source = root.path().join("source");
    let target = root.path().join("target");
    std::fs::write(&source, b"payload")?;
    let file = File::open(&source)?;
    let raw = CString::new(b"user.\xff".as_slice())?;
    attr(&file, c"user.binary", &[0, 255, 1, 0, 128])?;
    attr(&file, c"user.empty", b"")?;
    attr(&file, &raw, b"raw name")?;
    let mut options = CopyFileOptions::private_data();
    options.preserve_xattrs = true;
    LocalBackend.copy_file(&uri(&source)?, &uri(&target)?, options, context()).await?;
    let copied = File::open(&target)?;
    assert_eq!(value(&copied, c"user.binary")?, [0, 255, 1, 0, 128]);
    assert_eq!(value(&copied, c"user.empty")?, b"");
    assert_eq!(value(&copied, &raw)?, b"raw name");
    assert_eq!(copied.metadata()?.mode() & 0o777, 0o600);
    assert_eq!(std::fs::read(target)?, b"payload");
    Ok(())
}
#[tokio::test]
async fn access_acl_mask_and_attributes_are_preserved_through_libacl() -> TestResult {
    let root = tempfile::tempdir()?;
    let source = root.path().join("source");
    let target = root.path().join("target");
    std::fs::write(&source, b"payload")?;
    let file = File::open(&source)?;
    set_acl(&file, c"u::rw-,u:42042:rwx,g::rwx,m::r--,o::---")?;
    attr(&file, c"user.mark", b"metadata")?;
    let mut options = CopyFileOptions::private_data();
    options.preserve_mode = true;
    options.preserve_acl = true;
    options.preserve_xattrs = true;
    options.preserve_times = true;
    options.strict_durability = true;
    let before = file.metadata()?;
    LocalBackend.copy_file(&uri(&source)?, &uri(&target)?, options, context()).await?;
    let copied = File::open(target)?;
    same_acl(&file, &copied)?;
    assert_eq!(copied.metadata()?.mode() & 0o777, before.mode() & 0o777);
    assert_eq!(value(&copied, c"user.mark")?, b"metadata");
    assert_eq!(
        (copied.metadata()?.mtime(), copied.metadata()?.mtime_nsec()),
        (before.mtime(), before.mtime_nsec())
    );
    Ok(())
}
#[tokio::test]
async fn minimal_source_acl_replaces_inherited_named_access() -> TestResult {
    let root = tempfile::tempdir()?;
    let source = root.path().join("source");
    let destination = root.path().join("destination");
    std::fs::write(&source, b"payload")?;
    std::fs::set_permissions(&source, Permissions::from_mode(0o640))?;
    std::fs::create_dir(&destination)?;
    set_default(&destination, c"u::rwx,u:42042:rwx,g::rwx,m::rwx,o::---")?;
    let target = destination.join("target");
    let mut options = CopyFileOptions::private_data();
    options.preserve_mode = true;
    options.preserve_acl = true;
    LocalBackend.copy_file(&uri(&source)?, &uri(&target)?, options, context()).await?;
    same_acl(&File::open(source)?, &File::open(target)?)?;
    Ok(())
}
#[tokio::test]
async fn acl_and_xattr_preservation_are_independent_options() -> TestResult {
    let root = tempfile::tempdir()?;
    let source = root.path().join("source");
    std::fs::write(&source, b"payload")?;
    let file = File::open(&source)?;
    set_acl(&file, c"u::rw-,u:42042:rwx,g::rwx,m::r--,o::---")?;
    attr(&file, c"user.mark", b"metadata")?;
    let first = root.path().join("acl-only");
    let mut options = CopyFileOptions::private_data();
    options.preserve_mode = true;
    options.preserve_acl = true;
    LocalBackend.copy_file(&uri(&source)?, &uri(&first)?, options, context()).await?;
    let output = File::open(first)?;
    same_acl(&file, &output)?;
    assert_eq!(
        value(&output, c"user.mark").err().and_then(|e| e.raw_os_error()),
        Some(libc::ENODATA)
    );
    let second = root.path().join("xattr-only");
    let mut options = CopyFileOptions::private_data();
    options.preserve_xattrs = true;
    LocalBackend.copy_file(&uri(&source)?, &uri(&second)?, options, context()).await?;
    let output = File::open(second)?;
    assert_eq!(value(&output, c"user.mark")?, b"metadata");
    assert_eq!(output.metadata()?.mode() & 0o777, 0o600);
    let (source_acl, target_acl) = (acl(&file)?, acl(&output)?);
    assert_eq!(unsafe { acl_cmp(source_acl.0.as_ptr(), target_acl.0.as_ptr()) }, 1);
    Ok(())
}
