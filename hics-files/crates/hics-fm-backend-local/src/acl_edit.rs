//! Structured POSIX ACL edits, validated before an attribute syscall.
//!
//! The UI sends entries, never raw xattr bytes. `PosixAcl::encode` is the single validator
//! of tag order, id kind, duplicate ids and the required mask; the backend also re-reads
//! the current ACL and compares it with the captured previous value before writing.
use crate::mounted_read::access::{self, Target};
use crate::sys::acl_wire::{
    ACCESS_ACL, DEFAULT_ACL, TAG_GROUP, TAG_GROUP_OBJ, TAG_MASK, TAG_OTHER, TAG_USER, TAG_USER_OBJ,
};
use hics_fm_vfs::{AclEntry, AclKind, AclSnapshot, LocalIdentity, OpContext, VfsError};
use std::{collections::HashSet, fs::File, io, os::unix::fs::MetadataExt};

/// Validated editable POSIX ACL. Entry order is preserved; mask is never discarded.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosixAcl {
    entries: Vec<AclEntry>,
}

impl PosixAcl {
    /// Wrap entries for validation or encoding.
    #[must_use]
    pub fn new(entries: Vec<AclEntry>) -> Self {
        Self { entries }
    }

    /// Decode a raw attribute value and validate its ordering.
    pub fn parse(bytes: &[u8]) -> io::Result<Self> {
        let value = Self::new(crate::sys::acl_wire::decode(bytes)?);
        value.validate()?;
        Ok(value)
    }

    /// Validate tag order, ids, permissions and the required mask.
    pub fn validate(&self) -> io::Result<()> {
        if self.entries.len() > 1024 {
            return Err(io::Error::other("ACL has too many entries"));
        }
        let mut state = 0u8;
        let mut users = HashSet::new();
        let mut groups = HashSet::new();
        let (mut user_obj, mut group_obj, mut other, mut mask) = (0u8, 0u8, 0u8, 0u8);
        for entry in &self.entries {
            if entry.permissions > 7 {
                return Err(io::Error::other("ACL permission is outside rwx"));
            }
            match entry.tag {
                TAG_USER_OBJ => {
                    if state != 0 || entry.id.is_some() {
                        return Err(io::Error::other("user_obj must be the first idless entry"));
                    }
                    user_obj += 1;
                    state = 1;
                },
                TAG_USER => {
                    let id = entry.id.ok_or_else(|| io::Error::other("named user needs an id"))?;
                    if !(1..=2).contains(&state) || !users.insert(id) {
                        return Err(io::Error::other("named users are out of order or duplicated"));
                    }
                    state = 2;
                },
                TAG_GROUP_OBJ => {
                    if !(1..=2).contains(&state) || entry.id.is_some() {
                        return Err(io::Error::other("group_obj is out of order"));
                    }
                    group_obj += 1;
                    state = 3;
                },
                TAG_GROUP => {
                    let id = entry.id.ok_or_else(|| io::Error::other("named group needs an id"))?;
                    if !(3..=4).contains(&state) || !groups.insert(id) {
                        return Err(io::Error::other(
                            "named groups are out of order or duplicated",
                        ));
                    }
                    state = 4;
                },
                TAG_MASK => {
                    if !(3..=4).contains(&state) || entry.id.is_some() {
                        return Err(io::Error::other("mask is out of order"));
                    }
                    mask += 1;
                    state = 5;
                },
                TAG_OTHER => {
                    if !(1..=5).contains(&state) || entry.id.is_some() {
                        return Err(io::Error::other("other is out of order"));
                    }
                    other += 1;
                    state = 6;
                },
                _ => return Err(io::Error::other("unknown ACL tag")),
            }
        }
        if user_obj != 1 || group_obj != 1 || other != 1 || mask > 1 {
            return Err(io::Error::other("ACL needs exactly one base entry and at most one mask"));
        }
        if (!users.is_empty() || !groups.is_empty()) && mask == 0 {
            return Err(io::Error::other("named ACL entries require a mask"));
        }
        Ok(())
    }

    /// Encode a validated ACL as a little-endian xattr value.
    ///
    /// The entry sequence is preserved exactly, including a mask even when it only carries
    /// the base permissions. `validate` has already rejected every shape the kernel would
    /// reject, so a failed syscall here is not a silent normalization.
    pub fn encode(&self) -> io::Result<Vec<u8>> {
        self.validate()?;
        let mut bytes = 2u32.to_le_bytes().to_vec();
        for entry in &self.entries {
            bytes.extend_from_slice(&entry.tag.to_le_bytes());
            bytes.extend_from_slice(&entry.permissions.to_le_bytes());
            bytes.extend_from_slice(&entry.id.unwrap_or(u32::MAX).to_le_bytes());
        }
        Ok(bytes)
    }
}

fn base_entries(mode: u32) -> Vec<AclEntry> {
    let permission = |shift: u32| u16::try_from((mode >> shift) & 0o7).unwrap_or_default();
    vec![
        AclEntry { tag: TAG_USER_OBJ, id: None, permissions: permission(6) },
        AclEntry { tag: TAG_GROUP_OBJ, id: None, permissions: permission(3) },
        AclEntry { tag: TAG_OTHER, id: None, permissions: permission(0) },
    ]
}

pub(crate) fn access_entries(
    file: &File,
    uri: &hics_fm_core::Uri,
    context: &OpContext,
) -> Result<Option<Vec<AclEntry>>, VfsError> {
    context.check()?;
    match crate::sys::acl_wire::read_attribute(file, ACCESS_ACL) {
        Ok(Some(bytes)) => PosixAcl::parse(&bytes).map(|acl| Some(acl.entries)).map_err(|error| {
            VfsError::InvalidInput(format!("stored access ACL is invalid: {error}"))
        }),
        Ok(None) => {
            let mode = file.metadata().map_err(|e| VfsError::from_io(e, uri))?;
            Ok(Some(base_entries(mode.mode())))
        },
        Err(error) if error.raw_os_error() == Some(libc::EOPNOTSUPP) => Ok(None),
        Err(error) => Err(VfsError::from_io(error, uri)),
    }
}

pub(crate) fn default_entries(
    file: &File,
    uri: &hics_fm_core::Uri,
    context: &OpContext,
) -> Result<Option<Vec<AclEntry>>, VfsError> {
    context.check()?;
    if !file.metadata().map_err(|e| VfsError::from_io(e, uri))?.is_dir() {
        return Ok(Some(Vec::new()));
    }
    match crate::sys::acl_wire::read_attribute(file, DEFAULT_ACL) {
        Ok(Some(bytes)) => PosixAcl::parse(&bytes).map(|acl| Some(acl.entries)).map_err(|error| {
            VfsError::InvalidInput(format!("stored default ACL is invalid: {error}"))
        }),
        Ok(None) => Ok(Some(Vec::new())),
        Err(error) if error.raw_os_error() == Some(libc::EOPNOTSUPP) => Ok(None),
        Err(error) => Err(VfsError::from_io(error, uri)),
    }
}

fn acl_error(error: io::Error, uri: &hics_fm_core::Uri, is_nfs: impl FnOnce() -> bool) -> VfsError {
    match error.raw_os_error() {
        Some(libc::EOPNOTSUPP | libc::ENOSYS) => {
            VfsError::Unsupported { op: "set_acl", scheme: "file" }
        },
        Some(libc::EPERM | libc::EACCES) => crate::copy_metadata::write_error(error, uri, is_nfs),
        Some(libc::EINVAL) => VfsError::InvalidInput("invalid POSIX ACL".into()),
        Some(libc::ENOENT | libc::ESTALE) => VfsError::SourceChanged { uri: uri.clone() },
        _ => VfsError::from_io(error, uri),
    }
}

fn same_identity(file: &File, expected: LocalIdentity) -> bool {
    crate::linux::observed_identity(file).is_some_and(|actual| expected.matches_observation(actual))
}

#[cfg(test)]
fn set_checked(
    uri: &hics_fm_core::Uri,
    expected: LocalIdentity,
    kind: AclKind,
    previous: Vec<AclEntry>,
    entries: Vec<AclEntry>,
    context: &OpContext,
) -> Result<AclSnapshot, VfsError> {
    let path = Target::direct(uri).map_err(|e| VfsError::from_io(e, uri))?;
    perform(uri, expected, kind, previous, entries, context, path)
}

pub(crate) fn perform(
    uri: &hics_fm_core::Uri,
    expected: LocalIdentity,
    kind: AclKind,
    previous: Vec<AclEntry>,
    entries: Vec<AclEntry>,
    context: &OpContext,
    path: Target,
) -> Result<AclSnapshot, VfsError> {
    context.check()?;
    let observed = path.observe().map_err(|e| VfsError::from_io(e, uri))?;
    if !observed.local_identity.is_some_and(|id| expected.matches_observation(id)) {
        return Err(VfsError::SourceChanged { uri: uri.clone() });
    }
    if !matches!(observed.kind, hics_fm_vfs::EntryKind::File | hics_fm_vfs::EntryKind::Directory) {
        return Err(VfsError::Unsupported { op: "set_acl", scheme: "file" });
    }
    if kind == AclKind::Default && observed.kind != hics_fm_vfs::EntryKind::Directory {
        return Err(VfsError::InvalidInput("a default ACL requires a directory".into()));
    }
    crate::sys::removal::preflight(observed.attributes, observed.attributes_mask, uri)?;
    path.authorize()?;
    let file = path.open_held(uri, expected).map_err(|e| {
        if e.raw_os_error() == Some(libc::ESTALE) {
            VfsError::SourceChanged { uri: uri.clone() }
        } else {
            VfsError::from_io(e, uri)
        }
    })?;
    if !same_identity(&file, expected) {
        return Err(VfsError::SourceChanged { uri: uri.clone() });
    }
    let held = crate::sys::stat_at(
        std::os::fd::AsRawFd::as_raw_fd(&file),
        b"",
        hics_fm_vfs::Follow::NoFollow,
        hics_fm_vfs::StatSync::Refresh,
    )
    .map_err(|e| VfsError::from_io(e, uri))?;
    if held.kind != observed.kind || held.uid != observed.uid || held.gid != observed.gid {
        return Err(VfsError::SourceChanged { uri: uri.clone() });
    }
    crate::sys::removal::preflight(held.attributes, held.attributes_mask, uri)?;
    let current = match kind {
        AclKind::Access => access_entries(&file, uri, context)?
            .ok_or(VfsError::Unsupported { op: "acl", scheme: "file" })?,
        AclKind::Default => default_entries(&file, uri, context)?
            .ok_or(VfsError::Unsupported { op: "acl", scheme: "file" })?,
        _ => return Err(VfsError::Unsupported { op: "acl", scheme: "file" }),
    };
    if current != previous {
        return Err(VfsError::SourceChanged { uri: uri.clone() });
    }
    let name = std::ffi::CString::new(match kind {
        AclKind::Access => ACCESS_ACL,
        AclKind::Default => DEFAULT_ACL,
        _ => return Err(VfsError::Unsupported { op: "acl", scheme: "file" }),
    })
    .map_err(io::Error::other)
    .map_err(|e| acl_error(e, uri, || false))?;
    let remove_default = kind == AclKind::Default && entries.is_empty();
    let encoded = if remove_default {
        None
    } else {
        Some(
            PosixAcl::new(entries)
                .encode()
                .map_err(|e| VfsError::InvalidInput(format!("invalid POSIX ACL: {e}")))?,
        )
    };
    commit_acl(&file, uri, kind, context, || match encoded {
        Some(bytes) => crate::sys::access::set_attribute(&file, &name, &bytes),
        None => crate::sys::access::remove_attribute(&file, &name),
    })
}

fn commit_acl(
    file: &File,
    uri: &hics_fm_core::Uri,
    kind: AclKind,
    context: &OpContext,
    write: impl FnOnce() -> io::Result<()>,
) -> Result<AclSnapshot, VfsError> {
    context.check()?;
    write().map_err(|e| acl_error(e, uri, || crate::copy_metadata::nfs_target(file)))?;
    // The syscall committed. A late stop must not suppress the observed ACL
    // or prevent the engine from recording the mutation in its journal.
    let observation = OpContext::new(context.generation);
    let read_back = || -> Result<AclSnapshot, VfsError> {
        let result = match kind {
            AclKind::Access => access_entries(file, uri, &observation)?,
            AclKind::Default => default_entries(file, uri, &observation)?,
            _ => return Err(VfsError::Unsupported { op: "acl", scheme: "file" }),
        }
        .ok_or(VfsError::Unsupported { op: "acl", scheme: "file" })?;
        Ok(crate::acl::snapshot(&result))
    };
    read_back().map_err(|e| VfsError::Published { uri: uri.clone(), source: io::Error::other(e) })
}

/// Replace one ACL through a held descriptor, re-reading the accepted value afterwards.
pub(crate) fn set_acl_checked(
    uri: hics_fm_core::Uri,
    expected: LocalIdentity,
    kind: AclKind,
    previous: Vec<AclEntry>,
    entries: Vec<AclEntry>,
    context: OpContext,
) -> hics_fm_vfs::AclRequest {
    hics_fm_vfs::boxed_request(access::acl(uri, expected, kind, previous, entries, context))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn acl_write_refusal_preserves_server_and_errno() -> Result<(), Box<dyn std::error::Error>> {
        let uri = hics_fm_core::Uri::from_absolute_bytes(b"/acl-target")?;
        for errno in [libc::EPERM, libc::EACCES] {
            let fail = |nfs| acl_error(io::Error::from_raw_os_error(errno), &uri, || nfs);
            assert!(
                matches!(fail(true), VfsError::NfsMetadataDenied { uri: target, source }
                if target == uri && source.raw_os_error() == Some(errno)),
                "NFS ACL lost the target or errno {errno}"
            );
            assert!(
                matches!(fail(false), VfsError::PermissionDenied { .. }),
                "local ACL errno {errno} must remain a permission error"
            );
        }
        let unsupported = acl_error(io::Error::from_raw_os_error(libc::EOPNOTSUPP), &uri, || true);
        assert!(
            matches!(unsupported, VfsError::Unsupported { .. }),
            "unsupported ACL is not a server denial"
        );
        Ok(())
    }

    #[test]
    fn cancellation_respects_acl_commit_boundary() -> Result<(), Box<dyn std::error::Error>> {
        use hics_fm_core::{DirGeneration, Uri};
        use std::os::unix::fs::PermissionsExt;

        let file = tempfile::tempfile()?;
        let uri = Uri::from_absolute_bytes(b"/acl-boundary")?;
        let context = OpContext::new(DirGeneration(1));
        let result = commit_acl(&file, &uri, AclKind::Access, &context, || {
            file.set_permissions(std::fs::Permissions::from_mode(0o700))?;
            context.cancellation.cancel();
            Ok(())
        })?;
        assert_eq!(result.entries.as_ref(), base_entries(0o700), "read back committed mode");
        for kind in [AclKind::Access, AclKind::Default] {
            let outcome = commit_acl(&file, &uri, kind, &context, || {
                file.set_permissions(std::fs::Permissions::from_mode(0o600))
            });
            assert!(matches!(outcome, Err(VfsError::Cancelled)), "early stop: {outcome:?}");
            assert_eq!(file.metadata()?.mode() & 0o777, 0o700, "cancelled write ran");
        }
        Ok(())
    }

    #[test]
    fn readback_failure_after_write_is_published() -> Result<(), Box<dyn std::error::Error>> {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("target");
        use std::os::unix::fs::OpenOptionsExt;
        File::create(&path)?;
        let file = std::fs::OpenOptions::new().custom_flags(libc::O_PATH).read(true).open(&path);
        let uri = hics_fm_core::Uri::from_absolute_bytes(b"/target")?;
        let context = OpContext::new(hics_fm_core::DirGeneration(1));
        let result = commit_acl(&file?, &uri, AclKind::Access, &context, || {
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o640))
        });
        assert_eq!(path.metadata()?.mode() & 0o777, 0o640, "write must have run");
        assert!(matches!(result, Err(VfsError::Published { .. })), "readback failed: {result:?}");
        Ok(())
    }

    #[test]
    fn protected_acl() -> crate::tests::protected::Test {
        for kind in [AclKind::Access, AclKind::Default] {
            crate::tests::protected::fixture(kind == AclKind::Default, |path, uri, id, cx| {
                crate::tests::protected::refused(path, || {
                    set_checked(uri, id, kind, Vec::new(), base_entries(0o700), cx)
                })
            })?;
        }
        Ok(())
    }
}
