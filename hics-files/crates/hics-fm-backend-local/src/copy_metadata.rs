//! Bounded descriptor-only xattr snapshots and mature libacl access-ACL handling.
use crate::sys::access::{Acl, remove_attribute, set_attribute};
use crate::sys::acl_wire::{DEFAULT_ACL, read_attribute};

use hics_fm_core::Uri;
use hics_fm_vfs::{CopyFileOptions, CopyWarnings, OpContext, VfsError};
use std::{ffi::CString, fs::File, io};
const MAX_LIST: usize = 64 * 1024;
const MAX_VALUE: usize = 64 * 1024;
const MAX_TOTAL: usize = 4 * 1024 * 1024;
const MAX_ENTRIES: usize = 2048;
struct Attribute {
    name: CString,
    value: Vec<u8>,
}
/// libacl only offers path-based default ACL calls. On Linux the xattr
/// wire format allows both ends to use the original directory descriptors.
/// An absent default still requests removal of an inherited destination ACL.
enum DefaultAcl {
    Clear,
    Install(Vec<u8>),
}

pub(crate) struct Snapshot {
    attributes: Vec<Attribute>,
    acl: Option<Acl>,
    default_acl: Option<DefaultAcl>,
    allow_warnings: bool,
    warnings: CopyWarnings,
}

impl DefaultAcl {
    fn read(file: &File) -> io::Result<Self> {
        match read_attribute(file, DEFAULT_ACL)? {
            Some(bytes) => Self::validated(bytes),
            None => Ok(Self::Clear),
        }
    }

    fn validated(bytes: Vec<u8>) -> io::Result<Self> {
        // Decoding for display masks unknown permission bits. For copying
        // reject lossy representations instead of silently normalizing them.
        if crate::PosixAcl::parse(&bytes)?.encode()? != bytes {
            return Err(io::Error::other("noncanonical default ACL"));
        }
        Ok(Self::Install(bytes))
    }

    fn apply(&self, target: &File) -> io::Result<()> {
        let name = CString::new(DEFAULT_ACL).map_err(io::Error::other)?;
        match self {
            Self::Install(bytes) => set_attribute(target, &name, bytes),
            Self::Clear => match remove_attribute(target, &name) {
                // A filesystem without default ACLs has nothing to clear.
                Err(e)
                    if matches!(
                        e.raw_os_error(),
                        Some(libc::ENODATA | libc::EOPNOTSUPP | libc::ENOSYS)
                    ) =>
                {
                    Ok(())
                },
                result => result,
            },
        }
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
            snapshot.acl = read_optional_acl(|| Acl::read(file)).map_err(fail)?;
            if file.metadata().map_err(fail)?.is_dir() {
                snapshot.default_acl = Some(DefaultAcl::read(file).map_err(fail)?);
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
            crate::sys::access::list(file, &mut names)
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
            let bytes = name
                .strip_suffix(&[0])
                .ok_or_else(|| VfsError::InvalidInput("unterminated xattr".into()))?;
            // The destination policy owns its SELinux label. ACLs use libacl.
            if !copy_raw_attribute(bytes) {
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
                Ok(Some(value)) => value,
                Ok(None) => continue,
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
                acl.apply(target).map_err(|e| write_error(e, uri, || nfs_target(target)))?;
            }
        }
        if let Some(acl) = &self.acl {
            let source_extended = acl.is_extended().map_err(|e| metadata_error(e, uri))?;
            let target_extended = match Acl::read(target) {
                Ok(target_acl) => target_acl.is_extended().map_err(|e| metadata_error(e, uri))?,
                Err(error)
                    if matches!(
                        error.raw_os_error(),
                        Some(libc::ENODATA | libc::EOPNOTSUPP | libc::ENOSYS)
                    ) =>
                {
                    false
                },
                Err(error) => return Err(metadata_error(error, uri)),
            };
            // A trivial source ACL only needs to be pushed when the target has
            // inherited named access entries that must be removed. A mode-only
            // target without ACL support would otherwise fail with ENODATA on a
            // no-op, and an extended source ACL still always applies.
            if source_extended || target_extended {
                acl.apply(target).map_err(|e| write_error(e, uri, || nfs_target(target)))?;
            }
        }
        if !default_first {
            if let Some(acl) = &self.default_acl {
                acl.apply(target).map_err(|e| write_error(e, uri, || nfs_target(target)))?;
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
                let error = write_error(error, uri, || nfs_target(target));
                if !degrade(&error, &attribute.name, self.allow_warnings, &mut warnings) {
                    return Err(error);
                }
                warnings.nfs_server_denied |= matches!(error, VfsError::NfsMetadataDenied { .. });
            }
        }
        if acl_last {
            context.check()?;
            self.apply_acls(target, uri, true)?;
        }
        Ok(warnings)
    }
}

fn read_optional_acl(read: impl FnOnce() -> std::io::Result<Acl>) -> std::io::Result<Option<Acl>> {
    match read() {
        Ok(acl) => Ok(Some(acl)),
        // ENODATA means the attribute is absent, not a failed read. Keep it distinct
        // from EOPNOTSUPP/other I/O errors, which must still fail the copy.
        Err(error) if error.raw_os_error() == Some(libc::ENODATA) => Ok(None),
        Err(error) => Err(error),
    }
}
fn copy_raw_attribute(name: &[u8]) -> bool {
    !matches!(name, b"security.selinux" | b"system.posix_acl_access" | b"system.posix_acl_default")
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
pub(crate) fn write_error(error: io::Error, uri: &Uri, is_nfs: impl FnOnce() -> bool) -> VfsError {
    if matches!(error.raw_os_error(), Some(libc::EPERM | libc::EACCES)) && is_nfs() {
        VfsError::NfsMetadataDenied { uri: uri.clone(), source: error }
    } else {
        metadata_error(error, uri)
    }
}

/// Query only a denied write's actual target, never a pathname or the source.
/// A client cannot infer the server's export configuration from EPERM alone.
pub(crate) fn nfs_target(target: &File) -> bool {
    rustix::fs::fstatfs(target).is_ok_and(|stat| stat.f_type == 0x6969)
}

fn degrade(error: &VfsError, name: &CString, allowed: bool, warnings: &mut CopyWarnings) -> bool {
    if !allowed {
        return false;
    }
    match error {
        VfsError::Unsupported { .. } => warnings.xattrs_unsupported = true,
        VfsError::PermissionDenied { .. } | VfsError::NfsMetadataDenied { .. }
            if name.as_bytes() == b"security.selinux" =>
        {
            warnings.selinux_denied = true
        },
        VfsError::PermissionDenied { .. } | VfsError::NfsMetadataDenied { .. }
            if name.as_bytes() == b"security.capability" =>
        {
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
) -> Result<Option<Vec<u8>>, VfsError> {
    bounded_value(context, uri, budget, |buf| {
        if symlink {
            crate::xattr_fd::get(file, name, buf)
        } else {
            crate::sys::access::value(file, name, buf)
        }
    })
}

fn bounded_value(
    context: &OpContext,
    uri: &Uri,
    budget: usize,
    mut get: impl FnMut(&mut [u8]) -> io::Result<usize>,
) -> Result<Option<Vec<u8>>, VfsError> {
    // ENODATA is different from a present attribute whose value is empty.
    // The caller independently validates source identity and ctime before publication.
    for _ in 0..8 {
        context.check()?;
        let size = match get(&mut []) {
            Ok(n) => n,
            Err(e) if e.raw_os_error() == Some(libc::ENODATA) => return Ok(None),
            Err(e) if e.raw_os_error() == Some(libc::ERANGE) => continue,
            Err(e) => return Err(metadata_error(e, uri)),
        };
        if size > MAX_VALUE || size > budget {
            return Err(limit());
        }
        let mut value = vec![0; size.max(1)];
        context.check()?;
        match get(&mut value) {
            Ok(n) if n <= value.len() && n <= budget => {
                value.truncate(n);
                return Ok(Some(value));
            },
            Ok(_) => return Err(limit()),
            Err(e) if e.raw_os_error() == Some(libc::ENODATA) => return Ok(None),
            Err(e) if e.raw_os_error() == Some(libc::ERANGE) => continue,
            Err(e) => return Err(metadata_error(e, uri)),
        }
    }
    Err(VfsError::SourceChanged { uri: uri.clone() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn label_policy_and_disappearing_values() -> Result<(), Box<dyn std::error::Error>> {
        assert!(!copy_raw_attribute(b"security.selinux"), "destination policy supplies the label");
        assert!(copy_raw_attribute(b"user.security.selinux"), "user namespace must survive");
        let ctx = OpContext::new(hics_fm_core::DirGeneration(1));
        let uri = Uri::from_absolute_bytes(b"/fixture")?;
        let file = tempfile::tempfile()?;
        let name = CString::new("user.absent")?;
        assert_eq!(
            read_value(&file, &name, &ctx, &uri, 16, false)?,
            None,
            "absent attribute on disk"
        );
        set_attribute(&file, &name, b"")?;
        assert_eq!(
            read_value(&file, &name, &ctx, &uri, 16, false)?,
            Some(vec![]),
            "present empty value"
        );
        let lost = bounded_value(&ctx, &uri, 16, |buf| {
            if buf.is_empty() { Ok(4) } else { Err(io::Error::from_raw_os_error(libc::ENODATA)) }
        })?;
        assert_eq!(lost, None, "attribute vanished after length probe");
        let mut attempts = 0;
        let unstable = bounded_value(&ctx, &uri, 16, |buf| {
            if buf.is_empty() {
                attempts += 1;
                Ok(1)
            } else {
                Err(io::Error::from_raw_os_error(libc::ERANGE))
            }
        });
        assert_eq!(attempts, 8, "volatile xattr must have bounded retries");
        assert!(
            matches!(unstable, Err(VfsError::SourceChanged { .. })),
            "unstable attribute result {unstable:?}"
        );
        Ok(())
    }

    #[test]
    fn value_budget_and_cancellation_are_checked_before_allocation()
    -> Result<(), Box<dyn std::error::Error>> {
        let file = tempfile::tempfile()?;
        let name = CString::new("user.budget")?;
        // SAFETY: owned fixture FD, terminated name, two readable value bytes.
        set_attribute(&file, &name, b"ab")?;
        let context = OpContext::new(hics_fm_core::DirGeneration(1));
        let uri = Uri::from_absolute_bytes(b"/fixture")?;
        assert!(
            matches!(
                read_value(&file, &name, &context, &uri, 1, false),
                Err(VfsError::InvalidInput(_))
            ),
            "one-byte budget did not reject oversized metadata"
        );
        context.cancellation.cancel();
        assert!(
            matches!(
                read_value(&file, &name, &context, &uri, MAX_TOTAL, false),
                Err(VfsError::Cancelled)
            ),
            "cancelled attribute read at {uri:?} did not report Cancelled"
        );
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
    fn nfs_metadata_classifies_only_denied_writes() -> Result<(), Box<dyn std::error::Error>> {
        let uri = Uri::parse("file:///target")?;
        for errno in [libc::EPERM, libc::EACCES] {
            let refusal = || io::Error::from_raw_os_error(errno);
            assert!(
                matches!(metadata_error(refusal(), &uri), VfsError::PermissionDenied { .. }),
                "read denial attributed to NFS"
            );
            assert!(
                matches!(write_error(refusal(), &uri, || false), VfsError::PermissionDenied { .. }),
                "local denial attributed to NFS"
            );
            let failure = write_error(refusal(), &uri, || true);
            assert!(
                matches!(&failure, VfsError::NfsMetadataDenied { uri: target, source } if target==&uri && source.raw_os_error()==Some(errno)),
                "{failure}"
            );
            let mut warnings = CopyWarnings::default();
            for name in [
                "user.xdg.tags",
                "user.hics.comment",
                "system.posix_acl_access",
                "system.posix_acl_default",
            ] {
                assert!(
                    !degrade(&failure, &CString::new(name)?, true, &mut warnings),
                    "lost required {name}"
                );
            }
            let caps = CString::new("security.capability")?;
            assert!(!degrade(&failure, &caps, false, &mut warnings), "lost strict capability");
            assert_eq!(warnings, CopyWarnings::default());
            assert!(
                degrade(&failure, &caps, true, &mut warnings),
                "expected optional capability loss"
            );
            assert!(warnings.capabilities_denied, "lost capability warning");
        }
        let mut queried = false;
        for errno in [libc::EIO, libc::EROFS, libc::EOPNOTSUPP] {
            let failure = write_error(io::Error::from_raw_os_error(errno), &uri, || {
                queried = true;
                true
            });
            assert!(!matches!(failure, VfsError::NfsMetadataDenied { .. }), "{failure}");
        }
        assert!(!queried, "unrelated errors must not query mount type");
        Ok(())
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
        assert!(kept, "permitted attribute loss suppressed a later valid attribute");
        assert_eq!(
            warnings,
            CopyWarnings {
                xattrs_unsupported: true,
                selinux_denied: true,
                capabilities_denied: true,
                owner_denied: false,
                nfs_server_denied: false,
                special_bits_cleared: false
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
                    .is_err(),
                "unexpected best-effort downgrade: errno={errno}, allow={allow}"
            );
        }
        let snapshot = snapshot(true, &["user.a"])?;
        context.cancellation.cancel();
        let mut called = false;
        assert!(
            matches!(
                snapshot.apply_with(&file, &uri, &context, false, |_, _| {
                    called = true;
                    Ok(())
                }),
                Err(VfsError::Cancelled)
            ),
            "cancelled metadata apply did not return Cancelled for {uri:?}"
        );
        assert!(!called, "cancelled apply reached the setter");
        Ok(())
    }
    #[test]
    fn default_acl_rejects_lossy_or_incomplete_attributes() -> io::Result<()> {
        use crate::sys::acl_wire::{ACL_VERSION, TAG_GROUP_OBJ, TAG_OTHER, TAG_USER_OBJ};
        let mut bytes = ACL_VERSION.to_le_bytes().to_vec();
        for tag in [TAG_USER_OBJ, TAG_GROUP_OBJ, TAG_OTHER] {
            bytes.extend_from_slice(&tag.to_le_bytes());
            bytes.extend_from_slice(&5_u16.to_le_bytes());
            bytes.extend_from_slice(&u32::MAX.to_le_bytes());
        }
        assert!(
            matches!(DefaultAcl::validated(bytes.clone())?, DefaultAcl::Install(_)),
            "valid default ACL was discarded"
        );
        for cut in 0..bytes.len() {
            assert!(
                DefaultAcl::validated(bytes.get(..cut).unwrap_or_default().to_vec()).is_err(),
                "accepted truncated default ACL at {cut}"
            );
        }
        *bytes.get_mut(6).ok_or_else(|| io::Error::other("fixture"))? = 0xff;
        assert!(DefaultAcl::validated(bytes).is_err(), "discarded invalid permission bits");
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
        snapshot.default_acl = Some(DefaultAcl::read(&source)?);
        let result = snapshot.apply_with(&file, &uri, &context, true, |_, _| {
            assert_eq!(file.metadata()?.mode() & 0o777, 0o700);
            Err(io::Error::from_raw_os_error(libc::EIO))
        });
        assert!(
            result.is_err(),
            "directory metadata failure unexpectedly granted source permissions"
        );
        assert_eq!(file.metadata()?.mode() & 0o777, 0o700);
        Ok(())
    }
}
