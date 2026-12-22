//! Descriptor-relative permanent deletion. Never follows the final symlink.
use crate::namespace;
use hics_fm_core::Uri;
use hics_fm_vfs::{EntryKind, Follow, LocalIdentity, StatSync, VfsError};
use std::{fs::File, io, os::fd::AsRawFd};

pub(crate) fn denied(error: io::Error, pin: &File, uri: &Uri) -> VfsError {
    if error.raw_os_error() == Some(libc::EPERM) {
        if let Ok(s) = super::stat_at(pin.as_raw_fd(), b"", Follow::NoFollow, StatSync::Refresh) {
            if let Err(protected) = preflight(s.attributes, s.attributes_mask, uri) {
                return protected;
            }
        }
    }
    VfsError::from_io(error, uri)
}

pub(crate) fn preflight(attributes: u64, mask: u64, uri: &Uri) -> Result<(), VfsError> {
    if immutable(attributes, mask) {
        return Err(VfsError::Immutable { uri: uri.clone() });
    }
    if attributes & mask & libc::STATX_ATTR_APPEND as u64 != 0 {
        return Err(VfsError::AppendOnly { uri: uri.clone() });
    }
    Ok(())
}

fn immutable(attributes: u64, mask: u64) -> bool {
    attributes & mask & libc::STATX_ATTR_IMMUTABLE as u64 != 0
}

/// Remove a single non-directory whose identity was observed by the listing.
/// Call on a blocking worker. Linux provides no atomic compare-and-unlink:
/// replacement between the final name observation and unlinkat remains possible.
pub fn remove_checked(
    uri: &Uri,
    expected: LocalIdentity,
    context: &hics_fm_vfs::OpContext,
) -> Result<(), VfsError> {
    remove_one(uri, expected, context, false, |_| {})
}

pub(crate) fn remove_empty(
    uri: &Uri,
    expected: LocalIdentity,
    context: &hics_fm_vfs::OpContext,
) -> Result<(), VfsError> {
    remove_one(uri, expected, context, true, |_| {})
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Step {
    Admission,
    Parent,
    Pinned,
    Descriptor,
    DescriptorIdentity,
    DescriptorFlags,
    DescriptorType,
    Name,
    NameIdentity,
    NameFlags,
    NameType,
    Committed,
}

pub(crate) fn remove_one(
    uri: &Uri,
    expected: LocalIdentity,
    context: &hics_fm_vfs::OpContext,
    directory: bool,
    mut observe: impl FnMut(Step),
) -> Result<(), VfsError> {
    observe(Step::Admission);
    context.check()?;
    let (parent, name) = namespace::split(uri)?;
    let dir = namespace::open(parent, uri)?;
    observe(Step::Parent);
    context.check()?;
    let pin = namespace::opened(&dir, &name, libc::O_PATH | libc::O_NOFOLLOW, 0)
        .map_err(|e| VfsError::from_io(e, uri))?;
    observe(Step::Pinned);
    context.check()?;
    // Listings may omit birth time and mount ID. Once pinned, require all fields
    // returned by the descriptor observation on the final name lookup as well.
    let mut required = expected;
    for (file, component) in [(&pin, b"".as_slice()), (&dir, name.as_bytes())] {
        let current =
            super::stat_at(file.as_raw_fd(), component, Follow::NoFollow, StatSync::Refresh)
                .map_err(|e| VfsError::from_io(e, uri))?;
        let pinned = component.is_empty();
        observe(if pinned { Step::Descriptor } else { Step::Name });
        context.check()?;
        let Some(actual) = current.local_identity else {
            return Err(VfsError::SourceChanged { uri: uri.clone() });
        };
        if !required.matches_observation(actual) || current.kind == EntryKind::Unknown {
            return Err(VfsError::SourceChanged { uri: uri.clone() });
        }
        observe(if pinned { Step::DescriptorIdentity } else { Step::NameIdentity });
        preflight(current.attributes, current.attributes_mask, uri)?;
        observe(if pinned { Step::DescriptorFlags } else { Step::NameFlags });
        required = actual;
        if (current.kind == EntryKind::Directory) != directory {
            return Err(VfsError::from_io(
                io::Error::from_raw_os_error(if directory { libc::ENOTDIR } else { libc::EISDIR }),
                uri,
            ));
        }
        observe(if pinned { Step::DescriptorType } else { Step::NameType });
        context.check()?;
    }
    let flags = if directory { libc::AT_REMOVEDIR } else { 0 };
    // SAFETY: live parent descriptor and a validated single component. The
    // kernel rejects nonempty directories including late arrivals.
    if unsafe { libc::unlinkat(dir.as_raw_fd(), name.as_ptr(), flags) } != 0 {
        return Err(denied(io::Error::last_os_error(), &pin, uri));
    }
    observe(Step::Committed);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::symlink};
    #[test]
    fn replacement_refused_and_link_removal_preserves_target()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("item");
        let old = root.path().join("original");
        let uri = Uri::from_absolute_bytes(path.as_os_str().as_encoded_bytes())?;
        let identity = || -> io::Result<LocalIdentity> {
            super::super::stat_at(
                libc::AT_FDCWD,
                uri.local_bytes(),
                Follow::NoFollow,
                StatSync::Refresh,
            )?
            .local_identity
            .ok_or_else(|| io::Error::other("missing local identity"))
        };
        fs::write(&path, b"original")?;
        let context = hics_fm_vfs::OpContext::new(hics_fm_core::DirGeneration(0));
        let first = identity()?;
        fs::rename(&path, &old)?;
        symlink(&old, &path)?;
        assert!(
            matches!(remove_checked(&uri, first, &context), Err(VfsError::SourceChanged { .. })),
            "replacement was not rejected by identity check at {path:?}"
        );
        let listing = LocalIdentity { birth: None, mount_id: None, ..identity()? };
        remove_checked(&uri, listing, &context)?;
        hics_fm_test_fs::assert_absent!(path, "removed link still present");
        assert_eq!(fs::read(old)?, b"original");
        fs::create_dir(&path)?;
        assert!(
            remove_checked(&uri, identity()?, &context).is_err(),
            "leaf removal accepted a directory at {path:?}"
        );
        assert!(path.is_dir(), "refused directory removed at {path:?}");
        Ok(())
    }
    #[test]
    fn immutable_requires_both_support_and_attribute() {
        let flag = libc::STATX_ATTR_IMMUTABLE as u64;
        assert!(immutable(flag, flag), "supported and set immutable bit ignored");
        assert!(!immutable(flag, 0), "clear immutable bit treated as set");
        assert!(!immutable(0, flag), "unsupported immutable bit treated as authoritative");
    }
}
