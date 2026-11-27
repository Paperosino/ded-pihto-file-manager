//! Real post-order directory mode/times/xattr/access/default ACL preservation.
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{
    CopyFileOptions, CopyPause, DirectoryMetadataOptions, Follow, OpContext, PauseStatus, StatSync,
    StatxLike, VfsBackend, VfsError,
};
use std::{
    ffi::{CStr, CString, c_void},
    fs::File,
    io,
    os::{
        fd::AsRawFd,
        unix::{
            ffi::OsStrExt,
            fs::{PermissionsExt, symlink},
        },
    },
    path::Path,
    ptr::NonNull,
    sync::Arc,
};
#[link(name = "acl")]
unsafe extern "C" {
    fn acl_from_text(text: *const libc::c_char) -> *mut c_void;
    fn acl_get_fd(fd: libc::c_int) -> *mut c_void;
    fn acl_get_file(path: *const libc::c_char, kind: libc::c_uint) -> *mut c_void;
    fn acl_set_file(path: *const libc::c_char, kind: libc::c_uint, acl: *mut c_void)
    -> libc::c_int;
    fn acl_set_fd(fd: libc::c_int, acl: *mut c_void) -> libc::c_int;
    fn acl_cmp(first: *mut c_void, second: *mut c_void) -> libc::c_int;
    fn acl_free(acl: *mut c_void) -> libc::c_int;
    fn acl_delete_def_file(path: *const libc::c_char) -> libc::c_int;
}
struct Acl(NonNull<c_void>);
impl Drop for Acl {
    fn drop(&mut self) {
        unsafe {
            acl_free(self.0.as_ptr());
        }
    }
}
fn acl_ptr(ptr: *mut c_void) -> io::Result<Acl> {
    NonNull::new(ptr).map(Acl).ok_or_else(io::Error::last_os_error)
}
fn cpath(path: &Path) -> Result<CString, std::ffi::NulError> {
    CString::new(path.as_os_str().as_bytes())
}
fn acl_default(path: &Path) -> Result<Acl, Box<dyn std::error::Error>> {
    Ok(acl_ptr(unsafe { acl_get_file(cpath(path)?.as_ptr(), 0x4000) })?)
}
fn set_default(path: &Path, text: &CStr) -> Result<(), Box<dyn std::error::Error>> {
    let acl = acl_ptr(unsafe { acl_from_text(text.as_ptr()) })?;
    if unsafe { acl_set_file(cpath(path)?.as_ptr(), 0x4000, acl.0.as_ptr()) } != 0 {
        return Err(io::Error::last_os_error().into());
    }
    Ok(())
}
fn uri(path: &Path) -> Result<Uri, hics_fm_core::UriError> {
    Uri::from_absolute_bytes(path.as_os_str().as_bytes())
}
fn context() -> OpContext {
    OpContext::new(DirGeneration(1))
}
async fn stat(path: &Path) -> Result<StatxLike, VfsError> {
    LocalBackend
        .stat(
            &uri(path).map_err(|e| VfsError::InvalidInput(e.to_string()))?,
            Follow::NoFollow,
            StatSync::Refresh,
            context(),
        )
        .await
}
fn policy() -> CopyFileOptions {
    let mut options = CopyFileOptions::private_data();
    options.preserve_mode = true;
    options.preserve_times = true;
    options.preserve_acl = true;
    options.preserve_xattrs = true;
    options.allow_metadata_warnings = true;
    options.strict_durability = true;
    options
}
#[tokio::test]
async fn directory_finalization_preserves_initial_times_attributes_and_both_acls_then_clears_inherited_default()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let source = root.path().join("source");
    let target = root.path().join("target");
    std::fs::create_dir(&source)?;
    std::fs::create_dir(&target)?;
    let file = File::open(&source)?;
    let acl =
        acl_ptr(unsafe { acl_from_text(c"u::rwx,u:12345:r-x,g::r-x,m::r-x,o::---".as_ptr()) })?;
    if unsafe { acl_set_fd(file.as_raw_fd(), acl.0.as_ptr()) } != 0 {
        return Err(io::Error::last_os_error().into());
    }
    set_default(&source, c"u::rwx,u:12345:r-x,g::r-x,m::r-x,o::---")?;
    set_default(&target, c"u::rwx,u:23456:rwx,g::---,m::rwx,o::---")?;
    if unsafe {
        libc::fsetxattr(
            file.as_raw_fd(),
            c"user.hics-directory".as_ptr(),
            b"metadata".as_ptr().cast(),
            8,
            0,
        )
    } != 0
    {
        return Err(io::Error::last_os_error().into());
    }
    let times = [
        libc::timespec { tv_sec: 1000, tv_nsec: 123456789 },
        libc::timespec { tv_sec: 2000, tv_nsec: 987654321 },
    ];
    if unsafe { libc::futimens(file.as_raw_fd(), times.as_ptr()) } != 0 {
        return Err(io::Error::last_os_error().into());
    }
    let captured = stat(&source).await?;
    let expected_target = stat(&target).await?.local_identity.ok_or("target")?;
    let options = DirectoryMetadataOptions::from_source(&captured, expected_target, policy())?;
    // Enumeration may update source atime, without changing its ctime or requested initial atime.
    let _ = std::fs::read_dir(&source)?.collect::<Result<Vec<_>, _>>()?;
    assert_eq!(stat(&source).await?.ctime, captured.ctime);
    std::fs::write(target.join("populated"), b"data")?;
    let existing_child = File::open(target.join("populated"))?;
    let child_acl_before = acl_ptr(unsafe { acl_get_fd(existing_child.as_raw_fd()) })?;

    let receipt = LocalBackend
        .set_directory_metadata(&uri(&source)?, &uri(&target)?, options, context())
        .await?;
    assert!(expected_target.matches_observation(receipt.identity));
    let actual = stat(&target).await?;
    assert_eq!(actual.mode.map(|m| m & 0o7777), captured.mode.map(|m| m & 0o7777));
    assert_eq!(actual.atime, captured.atime);
    assert_eq!(actual.mtime, captured.mtime);
    let child_acl_after = acl_ptr(unsafe { acl_get_fd(existing_child.as_raw_fd()) })?;
    assert_eq!(unsafe { acl_cmp(child_acl_before.0.as_ptr(), child_acl_after.0.as_ptr()) }, 0);
    let target_file = File::open(&target)?;
    let source_acl = acl_ptr(unsafe { acl_get_fd(file.as_raw_fd()) })?;
    let target_acl = acl_ptr(unsafe { acl_get_fd(target_file.as_raw_fd()) })?;
    assert_eq!(unsafe { acl_cmp(source_acl.0.as_ptr(), target_acl.0.as_ptr()) }, 0);
    assert_eq!(
        unsafe { acl_cmp(acl_default(&source)?.0.as_ptr(), acl_default(&target)?.0.as_ptr()) },
        0
    );
    let mut value = [0_u8; 32];
    let count = unsafe {
        libc::fgetxattr(
            target_file.as_raw_fd(),
            c"user.hics-directory".as_ptr(),
            value.as_mut_ptr().cast(),
            value.len(),
        )
    };
    assert_eq!(count, 8);
    assert_eq!(&value[..8], b"metadata");
    if unsafe { acl_delete_def_file(cpath(&source)?.as_ptr()) } != 0 {
        return Err(io::Error::last_os_error().into());
    }
    let mut acl_only = policy();
    acl_only.preserve_xattrs = false;
    let options =
        DirectoryMetadataOptions::from_source(&stat(&source).await?, expected_target, acl_only)?;
    LocalBackend.set_directory_metadata(&uri(&source)?, &uri(&target)?, options, context()).await?;
    assert_eq!(
        unsafe { acl_cmp(acl_default(&source)?.0.as_ptr(), acl_default(&target)?.0.as_ptr()) },
        0
    );
    assert_eq!(std::fs::read(target.join("populated"))?, b"data");
    Ok(())
}
#[tokio::test]
async fn source_changes_target_replacement_symlinks_and_invalid_options_leave_victim_untouched()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let source = root.path().join("source");
    let target = root.path().join("target");
    std::fs::create_dir(&source)?;
    std::fs::create_dir(&target)?;
    std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o700))?;
    let expected = stat(&target).await?.local_identity.ok_or("target")?;
    let mut flags = CopyFileOptions::private_data();
    flags.preserve_mode = true;
    let options = DirectoryMetadataOptions::from_source(&stat(&source).await?, expected, flags)?;
    std::fs::set_permissions(&source, std::fs::Permissions::from_mode(0o710))?;
    assert!(matches!(
        LocalBackend
            .set_directory_metadata(&uri(&source)?, &uri(&target)?, options, context())
            .await,
        Err(VfsError::SourceChanged { .. })
    ));
    let options = DirectoryMetadataOptions::from_source(&stat(&source).await?, expected, flags)?;
    let mut invalid = options;
    invalid.mode = Some(0o10000);
    assert!(matches!(
        LocalBackend
            .set_directory_metadata(&uri(&source)?, &uri(&target)?, invalid, context())
            .await,
        Err(VfsError::InvalidInput(_))
    ));
    let mut invalid_identity = options;
    invalid_identity.expected_target.birth = Some((0, 1_000_000_000));
    assert!(matches!(
        LocalBackend
            .set_directory_metadata(&uri(&source)?, &uri(&target)?, invalid_identity, context())
            .await,
        Err(VfsError::InvalidInput(_))
    ));
    let cancelled = context();
    cancelled.cancellation.cancel();
    assert!(matches!(
        LocalBackend
            .set_directory_metadata(&uri(&source)?, &uri(&target)?, options, cancelled)
            .await,
        Err(VfsError::Cancelled)
    ));
    std::fs::rename(&target, root.path().join("original"))?;
    std::fs::create_dir(&target)?;
    std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o700))?;
    assert!(matches!(
        LocalBackend
            .set_directory_metadata(&uri(&source)?, &uri(&target)?, options, context())
            .await,
        Err(VfsError::DestinationChanged { .. })
    ));
    std::fs::remove_dir(&target)?;
    symlink("original", &target)?;
    assert!(
        LocalBackend
            .set_directory_metadata(&uri(&source)?, &uri(&target)?, options, context())
            .await
            .is_err()
    );
    assert_eq!(stat(&root.path().join("original")).await?.mode.map(|m| m & 0o777), Some(0o700));
    Ok(())
}
#[tokio::test]
async fn paused_metadata_resume_cancel_and_changed_source_are_distinct()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let source = root.path().join("source");
    let target = root.path().join("target");
    std::fs::create_dir(&source)?;
    std::fs::create_dir(&target)?;
    for scenario in 0..3 {
        std::fs::set_permissions(&source, std::fs::Permissions::from_mode(0o750))?;
        std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o700))?;
        let expected = stat(&target).await?.local_identity.ok_or("target")?;
        let mut flags = CopyFileOptions::private_data();
        flags.preserve_mode = true;
        let options =
            DirectoryMetadataOptions::from_source(&stat(&source).await?, expected, flags)?;
        let pause = Arc::new(CopyPause::default());
        pause.request(true);
        let mut changes = pause.subscribe();
        let mut request = context();
        request.copy_pause = Some(pause.clone());
        let from = uri(&source)?;
        let to = uri(&target)?;
        let scope = request.clone();
        let work = tokio::spawn(async move {
            LocalBackend.set_directory_metadata(&from, &to, options, scope).await
        });
        while changes.borrow_and_update().status() != PauseStatus::Paused {
            tokio::time::timeout(std::time::Duration::from_secs(5), changes.changed()).await??;
        }
        assert_eq!(stat(&target).await?.mode.map(|m| m & 0o777), Some(0o700));
        if scenario == 1 {
            request.cancellation.cancel();
        } else {
            if scenario == 2 {
                std::fs::set_permissions(&source, std::fs::Permissions::from_mode(0o710))?;
            }
            pause.request(false);
        }
        let result = tokio::time::timeout(std::time::Duration::from_secs(5), work).await??;
        match scenario {
            0 => {
                result?;
                assert_eq!(stat(&target).await?.mode.map(|m| m & 0o777), Some(0o750));
            },
            1 => assert!(matches!(result, Err(VfsError::Cancelled))),
            _ => assert!(matches!(result, Err(VfsError::SourceChanged { .. }))),
        }
    }
    Ok(())
}
