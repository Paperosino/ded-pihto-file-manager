//! Bounded descriptor-only xattr snapshots and mature libacl access-ACL handling.
use hics_fm_core::Uri;
use hics_fm_vfs::{CopyFileOptions, CopyWarnings, OpContext, VfsError};
use std::{
    ffi::{CString, c_void},
    fs::File,
    io,
    os::fd::AsRawFd,
    ptr::NonNull,
};
const MAX_LIST: usize = 64 * 1024;
const MAX_VALUE: usize = 64 * 1024;
const MAX_TOTAL: usize = 4 * 1024 * 1024;
const MAX_ENTRIES: usize = 2048;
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
    fn acl_free(acl: *mut c_void) -> libc::c_int;
}
struct Acl(NonNull<c_void>);
impl Acl {
    fn read(file: &File) -> io::Result<Self> {
        // SAFETY: owned source FD; libacl allocates an opaque working ACL.
        let ptr = unsafe { acl_get_fd(file.as_raw_fd()) };
        let acl = Self(NonNull::new(ptr).ok_or_else(io::Error::last_os_error)?);
        // SAFETY: valid libacl allocation exclusively owned by this value.
        if unsafe { acl_valid(acl.0.as_ptr()) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(acl)
    }
    fn read_default(file: &File) -> io::Result<Self> {
        let path = CString::new(format!("/proc/self/fd/{}", file.as_raw_fd()))
            .map_err(io::Error::other)?;
        // SAFETY: live descriptor path; ACL_TYPE_DEFAULT from installed sys/acl.h.
        let ptr = unsafe { acl_get_file(path.as_ptr(), 0x4000) };
        let acl = Self(NonNull::new(ptr).ok_or_else(io::Error::last_os_error)?);
        let mut entry = std::ptr::null_mut();
        // An empty default ACL is valid and means remove an inherited target default ACL.
        // SAFETY: live owned ACL and writable entry pointer; ACL_FIRST_ENTRY is zero.
        let count = unsafe { acl_get_entry(acl.0.as_ptr(), 0, &mut entry) };
        if count < 0 || (count > 0 && unsafe { acl_valid(acl.0.as_ptr()) } != 0) {
            return Err(io::Error::last_os_error());
        }
        Ok(acl)
    }
    fn apply_default(&self, file: &File) -> io::Result<()> {
        let path = CString::new(format!("/proc/self/fd/{}", file.as_raw_fd()))
            .map_err(io::Error::other)?;
        // SAFETY: owned target fd via trusted procfs; validated or empty default ACL.
        if unsafe { acl_set_file(path.as_ptr(), 0x4000, self.0.as_ptr()) } != 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }
    fn apply(&self, file: &File) -> io::Result<()> {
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
struct Attribute {
    name: CString,
    value: Vec<u8>,
}
pub(crate) struct Snapshot {
    attributes: Vec<Attribute>,
    acl: Option<Acl>,
    default_acl: Option<Acl>,
    allow_warnings: bool,
    warnings: CopyWarnings,
}
fn limit() -> VfsError {
    VfsError::InvalidInput("copy extended metadata exceeds bounded snapshot limits".into())
}
fn metadata_error(error: io::Error, uri: &Uri) -> VfsError {
    if matches!(error.raw_os_error(), Some(libc::EOPNOTSUPP | libc::ENOSYS)) {
        VfsError::Unsupported { op: "copy extended metadata preservation", scheme: "file" }
    } else {
        VfsError::from_io(error, uri)
    }
}
fn count(result: libc::ssize_t) -> io::Result<usize> {
    if result < 0 {
        Err(io::Error::last_os_error())
    } else {
        usize::try_from(result).map_err(io::Error::other)
    }
}
impl Snapshot {
    pub(crate) fn read(
        file: &File,
        uri: &Uri,
        options: CopyFileOptions,
        context: &OpContext,
    ) -> Result<Self, VfsError> {
        Self::read_kind(file, uri, options, context, false)
    }
    pub(crate) fn read_symlink(
        file: &File,
        uri: &Uri,
        mut options: CopyFileOptions,
        context: &OpContext,
    ) -> Result<Self, VfsError> {
        options.preserve_acl = false;
        Self::read_kind(file, uri, options, context, true)
    }
    fn read_kind(
        file: &File,
        uri: &Uri,
        options: CopyFileOptions,
        context: &OpContext,
        symlink: bool,
    ) -> Result<Self, VfsError> {
        let mut snapshot = Self {
            attributes: Vec::new(),
            acl: None,
            default_acl: None,
            allow_warnings: options.allow_metadata_warnings,
            warnings: CopyWarnings::default(),
        };
        let fail = |error| metadata_error(error, uri);
        context.check()?;
        if options.preserve_acl {
            snapshot.acl = Some(Acl::read(file).map_err(fail)?);
            if file.metadata().map_err(fail)?.is_dir() {
                snapshot.default_acl = Some(Acl::read_default(file).map_err(fail)?);
            }
        }
        if !options.preserve_xattrs {
            return Ok(snapshot);
        }
        let mut names = vec![0_u8; MAX_LIST];
        // SAFETY: owned source FD; names points to MAX_LIST writable bytes.
        let listed = if symlink {
            crate::xattr_fd::list(file, &mut names)
        } else {
            // SAFETY: retained descriptor and writable bounded list buffer.
            count(unsafe {
                libc::flistxattr(file.as_raw_fd(), names.as_mut_ptr().cast(), names.len())
            })
        };
        let n = match listed {
            Ok(n) => n,
            Err(error)
                if snapshot.allow_warnings
                    && matches!(error.raw_os_error(), Some(libc::EOPNOTSUPP | libc::ENOSYS)) =>
            {
                snapshot.warnings.xattrs_unsupported = true;
                return Ok(snapshot);
            },
            Err(error) => return Err(fail(error)),
        };
        if n > names.len() {
            return Err(limit());
        }
        names.truncate(n);
        if n != 0 && !names.ends_with(&[0]) {
            return Err(VfsError::InvalidInput("unterminated xattr list".into()));
        }
        let mut total = 0_usize;
        for name in names.split_inclusive(|byte| *byte == 0) {
            context.check()?;
            let bytes = &name[..name.len() - 1];
            if bytes == b"system.posix_acl_access" || bytes == b"system.posix_acl_default" {
                continue;
            }
            // ACL namespaces are handled by their library, never as raw attribute bytes.
            if !bytes.starts_with(b"user.")
                && !bytes.starts_with(b"security.")
                && !bytes.starts_with(b"trusted.")
            {
                return Err(VfsError::Unsupported {
                    op: "copy xattr namespace requires a dedicated metadata API",
                    scheme: "file",
                });
            }
            if snapshot.attributes.len() >= MAX_ENTRIES {
                return Err(limit());
            }
            let name = CString::new(bytes).map_err(|e| VfsError::InvalidInput(e.to_string()))?;
            let value = match read_value(file, &name, context, uri, MAX_TOTAL - total, symlink) {
                Ok(value) => value,
                Err(error)
                    if degrade(&error, &name, snapshot.allow_warnings, &mut snapshot.warnings) =>
                {
                    continue;
                },
                Err(error) => return Err(error),
            };
            total = total.checked_add(value.len()).ok_or_else(limit)?;
            if total > MAX_TOTAL {
                return Err(limit());
            }
            snapshot.attributes.push(Attribute { name, value });
        }
        Ok(snapshot)
    }
    pub(crate) fn apply(
        &self,
        target: &File,
        uri: &Uri,
        context: &OpContext,
    ) -> Result<CopyWarnings, VfsError> {
        self.apply_with(target, uri, context, false, |name, value| {
            set_attribute(target, name, value)
        })
    }
    pub(crate) fn apply_symlink(
        &self,
        target: &File,
        uri: &Uri,
        context: &OpContext,
    ) -> Result<CopyWarnings, VfsError> {
        self.apply_with(target, uri, context, false, |name, value| {
            crate::xattr_fd::set(target, name, value)
        })
    }
    /// Keep a populated private directory restricted until attributes/default ACL are ready.
    pub(crate) fn apply_directory(
        &self,
        target: &File,
        uri: &Uri,
        context: &OpContext,
    ) -> Result<CopyWarnings, VfsError> {
        self.apply_with(target, uri, context, true, |name, value| {
            set_attribute(target, name, value)
        })
    }
    fn apply_acls(&self, target: &File, uri: &Uri, default_first: bool) -> Result<(), VfsError> {
        if default_first {
            if let Some(acl) = &self.default_acl {
                acl.apply_default(target).map_err(|e| metadata_error(e, uri))?;
            }
        }
        if let Some(acl) = &self.acl {
            acl.apply(target).map_err(|e| metadata_error(e, uri))?;
        }
        if !default_first {
            if let Some(acl) = &self.default_acl {
                acl.apply_default(target).map_err(|e| metadata_error(e, uri))?;
            }
        }
        Ok(())
    }

    fn apply_with(
        &self,
        target: &File,
        uri: &Uri,
        context: &OpContext,
        acl_last: bool,
        mut set: impl FnMut(&CString, &[u8]) -> io::Result<()>,
    ) -> Result<CopyWarnings, VfsError> {
        let mut warnings = self.warnings;
        context.check()?;
        // Access ACL loss is never silently converted to xattr loss: inherited named
        // access might survive a failed ACL replacement and grant unexpected rights.
        if !acl_last {
            self.apply_acls(target, uri, false)?;
        }
        for attribute in &self.attributes {
            context.check()?;
            if let Err(error) = set(&attribute.name, &attribute.value) {
                let error = metadata_error(error, uri);
                if !degrade(&error, &attribute.name, self.allow_warnings, &mut warnings) {
                    return Err(error);
                }
            }
        }
        if acl_last {
            context.check()?;
            self.apply_acls(target, uri, true)?;
        }
        Ok(warnings)
    }
}
fn set_attribute(target: &File, name: &CString, value: &[u8]) -> io::Result<()> {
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
fn degrade(error: &VfsError, name: &CString, allowed: bool, warnings: &mut CopyWarnings) -> bool {
    if !allowed {
        return false;
    }
    match error {
        VfsError::Unsupported { .. } => warnings.xattrs_unsupported = true,
        VfsError::PermissionDenied { .. } if name.as_bytes() == b"security.selinux" => {
            warnings.selinux_denied = true
        },
        VfsError::PermissionDenied { .. } if name.as_bytes() == b"security.capability" => {
            warnings.capabilities_denied = true
        },
        _ => return false,
    }
    true
}
fn read_value(
    file: &File,
    name: &CString,
    context: &OpContext,
    uri: &Uri,
    budget: usize,
    symlink: bool,
) -> Result<Vec<u8>, VfsError> {
    let fail = |error: io::Error| {
        if error.raw_os_error() == Some(libc::ENODATA) {
            VfsError::SourceChanged { uri: uri.clone() }
        } else {
            metadata_error(error, uri)
        }
    };
    // Three bounded retries cover list/value races without spinning on a mutating source.
    for _ in 0..3 {
        context.check()?;
        // SAFETY: live FD and terminated name; null buffer with size zero queries length.
        let size = if symlink {
            crate::xattr_fd::get(file, name, &mut [])
        } else {
            // SAFETY: live fd and terminated name; null/zero queries the value length.
            count(unsafe {
                libc::fgetxattr(file.as_raw_fd(), name.as_ptr(), std::ptr::null_mut(), 0)
            })
        }
        .map_err(fail)?;
        if size > MAX_VALUE || size > budget {
            return Err(limit());
        }
        let mut value = vec![0; size.max(1)];
        // SAFETY: allocated writable buffer, owned source FD and terminated name.
        let read = if symlink {
            crate::xattr_fd::get(file, name, &mut value)
        } else {
            // SAFETY: retained descriptor/name and an allocated writable value buffer.
            count(unsafe {
                libc::fgetxattr(
                    file.as_raw_fd(),
                    name.as_ptr(),
                    value.as_mut_ptr().cast(),
                    value.len(),
                )
            })
        };
        match read {
            Ok(n) if n <= value.len() && n <= budget => {
                value.truncate(n);
                return Ok(value);
            },
            Ok(_) => return Err(limit()),
            Err(error) if error.raw_os_error() == Some(libc::ERANGE) => continue,
            Err(error) => return Err(fail(error)),
        }
    }
    Err(VfsError::SourceChanged { uri: uri.clone() })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn value_budget_and_cancellation_are_checked_before_allocation()
    -> Result<(), Box<dyn std::error::Error>> {
        let file = tempfile::tempfile()?;
        let name = CString::new("user.budget")?;
        // SAFETY: owned fixture FD, terminated name, two readable value bytes.
        assert_eq!(
            unsafe {
                libc::fsetxattr(file.as_raw_fd(), name.as_ptr(), b"ab".as_ptr().cast(), 2, 0)
            },
            0
        );
        let context = OpContext::new(hics_fm_core::DirGeneration(1));
        let uri = Uri::from_absolute_bytes(b"/fixture")?;
        assert!(matches!(
            read_value(&file, &name, &context, &uri, 1, false),
            Err(VfsError::InvalidInput(_))
        ));
        context.cancellation.cancel();
        assert!(matches!(
            read_value(&file, &name, &context, &uri, MAX_TOTAL, false),
            Err(VfsError::Cancelled)
        ));
        Ok(())
    }
    fn snapshot(allow_warnings: bool, names: &[&str]) -> Result<Snapshot, std::ffi::NulError> {
        Ok(Snapshot {
            attributes: names
                .iter()
                .map(|name| Ok(Attribute { name: CString::new(*name)?, value: b"value".to_vec() }))
                .collect::<Result<_, std::ffi::NulError>>()?,
            acl: None,
            default_acl: None,
            allow_warnings,
            warnings: CopyWarnings::default(),
        })
    }
    #[test]
    fn allowed_losses_are_deduplicated_and_other_attributes_continue()
    -> Result<(), Box<dyn std::error::Error>> {
        let snapshot = snapshot(
            true,
            &[
                "user.unsupported",
                "security.selinux",
                "security.selinux",
                "security.capability",
                "user.keep",
            ],
        )?;
        let file = tempfile::tempfile()?;
        let uri = Uri::from_absolute_bytes(b"/target")?;
        let context = OpContext::new(hics_fm_core::DirGeneration(1));
        let mut kept = false;
        let warnings =
            snapshot.apply_with(&file, &uri, &context, false, |name, _| match name.as_bytes() {
                b"user.keep" => {
                    kept = true;
                    Ok(())
                },
                b"user.unsupported" => Err(io::Error::from_raw_os_error(libc::EOPNOTSUPP)),
                _ => Err(io::Error::from_raw_os_error(libc::EPERM)),
            })?;
        assert!(kept);
        assert_eq!(
            warnings,
            CopyWarnings {
                xattrs_unsupported: true,
                selinux_denied: true,
                capabilities_denied: true
            }
        );
        Ok(())
    }
    #[test]
    fn strict_policy_data_failures_and_ordinary_denials_never_become_warnings()
    -> Result<(), Box<dyn std::error::Error>> {
        let file = tempfile::tempfile()?;
        let uri = Uri::from_absolute_bytes(b"/target")?;
        let context = OpContext::new(hics_fm_core::DirGeneration(1));
        for (allow, name, errno) in [
            (false, "user.a", libc::EOPNOTSUPP),
            (false, "security.selinux", libc::EPERM),
            (true, "user.a", libc::EPERM),
            (true, "security.other", libc::EPERM),
            (true, "security.selinux", libc::EIO),
            (true, "security.capability", libc::ENOSPC),
            (true, "security.selinux", libc::EINVAL),
        ] {
            let snapshot = snapshot(allow, &[name])?;
            assert!(
                snapshot
                    .apply_with(&file, &uri, &context, false, |_, _| Err(
                        io::Error::from_raw_os_error(errno)
                    ))
                    .is_err()
            );
        }
        let snapshot = snapshot(true, &["user.a"])?;
        context.cancellation.cancel();
        let mut called = false;
        assert!(matches!(
            snapshot.apply_with(&file, &uri, &context, false, |_, _| {
                called = true;
                Ok(())
            }),
            Err(VfsError::Cancelled)
        ));
        assert!(!called);
        Ok(())
    }
    #[test]
    fn directory_attribute_failure_does_not_grant_source_acl_permissions_early()
    -> Result<(), Box<dyn std::error::Error>> {
        use std::os::unix::{
            ffi::OsStrExt,
            fs::{MetadataExt, PermissionsExt},
        };
        let root = tempfile::tempdir()?;
        let source = root.path().join("source");
        let target = root.path().join("target");
        std::fs::create_dir(&source)?;
        std::fs::create_dir(&target)?;
        std::fs::set_permissions(&source, std::fs::Permissions::from_mode(0o750))?;
        std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o700))?;
        let source = File::open(source)?;
        let file = File::open(&target)?;
        let uri = Uri::from_absolute_bytes(target.as_os_str().as_bytes())?;
        let context = OpContext::new(hics_fm_core::DirGeneration(1));
        let mut snapshot = snapshot(false, &["user.denied"])?;
        snapshot.acl = Some(Acl::read(&source)?);
        snapshot.default_acl = Some(Acl::read_default(&source)?);
        let result = snapshot.apply_with(&file, &uri, &context, true, |_, _| {
            assert_eq!(file.metadata()?.mode() & 0o777, 0o700);
            Err(io::Error::from_raw_os_error(libc::EIO))
        });
        assert!(result.is_err());
        assert_eq!(file.metadata()?.mode() & 0o777, 0o700);
        Ok(())
    }
}
