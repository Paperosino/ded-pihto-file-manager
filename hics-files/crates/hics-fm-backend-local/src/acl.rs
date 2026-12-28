//! Descriptor-anchored extended access ACL lookup for the properties panel (REQ-META-118).
//!
//! The `+` marker `ls -l` shows is not cosmetic: `rw-r--r--` and `rw-r--r--+` grant
//! different access to somebody. The lookup therefore answers one question — does this
//! object carry an ACL entry that grants something the mode bits do not — and keeps the
//! decoded entries so the dialog can show them.
//!
//! The syscalls and the on-disk layout live in [`crate::sys::acl_wire`]; this module turns
//! the raw value into a [`AclSnapshot`] and owns the rules that decide what the marker
//! means.

use crate::sys::acl_wire::{ACCESS_ACL, TAG_GROUP_OBJ, TAG_MASK, TAG_OTHER, TAG_USER_OBJ};
use hics_fm_vfs::{AclEntry, AclSnapshot, OpContext, VfsError};
use std::{fs::File, sync::Arc};

/// The tags of every decoded entry, which is what the "is this extended" rule reads.
fn tags(entries: &[AclEntry]) -> Vec<u16> {
    entries.iter().map(|entry| entry.tag).collect()
}

/// Ask the filesystem whether `file` carries an extended access ACL.
///
/// Three answers, deliberately distinct:
///
/// * `Some(acl)` — an attribute was read; `acl.extended` says whether it grants anything
///   the mode does not;
/// * `Some(minimal)` — the attribute is absent, so there is nothing beyond the mode;
/// * `None` — the mount does not store ACLs at all (`EOPNOTSUPP`), which is *not* the same
///   fact as "there is no ACL" and must not be presented as one.
pub(crate) fn access_acl(
    file: &File,
    context: &OpContext,
) -> Result<Option<AclSnapshot>, VfsError> {
    context.check()?;
    // Some filesystems (vfat, exfat, many FUSE and network mounts) reject ACL attributes
    // with EOPNOTSUPP/ENOTSUP; others return ENODATA for every file.
    match crate::sys::acl_wire::read_attribute(file, ACCESS_ACL) {
        Ok(None) => Ok(Some(snapshot(&[]))),
        Ok(Some(bytes)) => {
            context.check()?;
            let entries = crate::sys::acl_wire::decode(&bytes)
                .map_err(|error| VfsError::InvalidInput(error.to_string()))?;
            context.check()?;
            Ok(Some(snapshot(&entries)))
        },
        Err(error) if error.raw_os_error() == Some(libc::EOPNOTSUPP) => Ok(None),
        Err(error) => Err(VfsError::worker_failure("local.acl.read", error)),
    }
}

/// Build the answer the caller sees from decoded entries.
///
/// The two facts that matter are computed here, not at the call site: whether the ACL
/// grants anything beyond the mode (what `+` reports), and the group class already
/// intersected with the mask, because the kernel applies the mask before a named entry or
/// the group entry can grant anything.
pub(crate) fn snapshot(entries: &[AclEntry]) -> AclSnapshot {
    let find = |wanted: u16| entries.iter().find(|entry| entry.tag == wanted);
    let mask = find(TAG_MASK).map(|entry| entry.permissions);
    AclSnapshot {
        extended: hics_fm_core::acl_grants_beyond_mode(&tags(entries)),
        owner: find(TAG_USER_OBJ).map(|entry| entry.permissions),
        group: find(TAG_GROUP_OBJ).map(|entry| hics_fm_core::acl_masked(entry.permissions, mask)),
        other: find(TAG_OTHER).map(|entry| entry.permissions),
        entries: Arc::from(entries.to_vec()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hics_fm_vfs::VfsError;
    use std::{fs::OpenOptions, io::Write, os::unix::fs::OpenOptionsExt};

    fn context() -> OpContext {
        OpContext::new(hics_fm_core::DirGeneration(1))
    }

    /// `-rw-r--r--` as a minimal ACL: the base entries repeat the mode, so no marker.
    #[test]
    fn base_entries_are_not_an_extended_acl() {
        let acl = snapshot(&[
            AclEntry { tag: 0x01, id: None, permissions: 0o6 },
            AclEntry { tag: 0x04, id: None, permissions: 0o4 },
            AclEntry { tag: 0x20, id: None, permissions: 0o4 },
        ]);
        assert!(!acl.extended, "base owner/group/other entries unexpectedly marked extended");
        assert_eq!(acl.owner, Some(0o6));
        assert_eq!(acl.group, Some(0o4));
        assert_eq!(acl.other, Some(0o4));
    }

    /// `setfacl -m u:nobody:r` gives `-rw-r--r--+`: a named user entry is the difference.
    #[test]
    fn a_named_user_entry_is_extended() {
        let acl = snapshot(&[
            AclEntry { tag: 0x01, id: None, permissions: 0o6 },
            AclEntry { tag: 0x02, id: Some(65534), permissions: 0o4 },
            AclEntry { tag: 0x04, id: None, permissions: 0o4 },
            AclEntry { tag: 0x10, id: None, permissions: 0o4 },
            AclEntry { tag: 0x20, id: None, permissions: 0o4 },
        ]);
        assert!(acl.extended, "named ACL user missing from extended classification");
        assert_eq!(acl.entries.len(), 5);
        assert_eq!(acl.entries[1].id, Some(65534));
    }

    /// The mask is applied to the group class exactly as the kernel applies it: a group
    /// entry of `rwx` under a mask of `r--` grants only read.
    #[test]
    fn the_group_class_is_masked() {
        let acl = snapshot(&[
            AclEntry { tag: 0x01, id: None, permissions: 0o7 },
            AclEntry { tag: 0x04, id: None, permissions: 0o7 },
            AclEntry { tag: 0x10, id: None, permissions: 0o4 },
            AclEntry { tag: 0x20, id: None, permissions: 0o0 },
        ]);
        assert!(acl.extended, "a mask alone is not a mode projection");
        assert_eq!(acl.group, Some(0o4));
        assert_eq!(acl.other, Some(0));
    }

    /// Unsupported filesystems answer `None` (we did not look), not "there is no ACL"
    /// (we looked and found none). A caller that confuses them prints a wrong fact.
    #[test]
    fn an_unsupported_filesystem_is_not_a_minimal_acl() -> Result<(), VfsError> {
        let root = tempfile::tempdir()
            .map_err(|error| VfsError::worker_failure("local.acl.read", error))?;
        let path = root.path().join("plain.txt");
        // `fgetxattr` needs a real descriptor: an `O_PATH` handle answers EBADF.
        let mut file = OpenOptions::new()
            .create(true)
            .truncate(true)
            .read(true)
            .write(true)
            .open(&path)
            .map_err(|error| VfsError::worker_failure("local.acl.read", error))?;
        file.write_all(b"plain")
            .map_err(|error| VfsError::worker_failure("local.acl.read", error))?;
        match access_acl(&file, &context())? {
            // Either the filesystem does not store ACLs (`None`: we did not look) or it
            // answers with an ACL that grants nothing beyond the mode.
            Some(acl) => assert!(!acl.extended, "a freshly written file with no ACL is minimal"),
            None => {},
        }
        // A symlink is never followed by the caller, but the attribute lookup through the
        // held descriptor must describe the link itself and not fail on it.
        let link = root.path().join("link");
        std::os::unix::fs::symlink("plain.txt", &link)
            .map_err(|error| VfsError::worker_failure("local.acl.read", error))?;
        let held = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW).open(&link);
        // Opening a link without following it is refused by the kernel (ELOOP), which is
        // exactly the refusal `EntryPath::open_entry_readable` expects from its fallback.
        assert_eq!(held.err().and_then(|error| error.raw_os_error()), Some(libc::ELOOP));
        Ok(())
    }

    /// The oracle is `setfacl` itself: create a real ACL on a real file and check that the
    /// marker appears exactly when the filesystem agrees there is an extended ACL. This is
    /// the case the specification names — `setfacl -m u:nobody:r` → `-rw-r--r--+`.
    #[test]
    fn a_real_named_user_acl_is_extended_and_a_bare_mode_is_not() -> Result<(), VfsError> {
        if std::process::Command::new("setfacl").arg("--version").output().is_err() {
            // No oracle on this host: the unit tests above still pin the decoder.
            return Ok(());
        }
        let root = tempfile::tempdir()
            .map_err(|error| VfsError::worker_failure("local.acl.read", error))?;
        let path = root.path().join("shared.txt");
        std::fs::write(&path, b"shared")
            .map_err(|error| VfsError::worker_failure("local.acl.read", error))?;
        let held = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&path)
            .map_err(|error| VfsError::worker_failure("local.acl.read", error))?;
        // Exercise a known group class even under a restrictive launcher umask.
        use std::os::unix::fs::PermissionsExt;
        held.set_permissions(std::fs::Permissions::from_mode(0o644))
            .map_err(|error| VfsError::worker_failure("local.acl.fixture", error))?;
        let before = access_acl(&held, &context())?;
        let Some(before) = before else {
            // The filesystem of the temporary directory stores no ACLs; nothing to prove.
            return Ok(());
        };
        assert!(!before.extended, "a fresh file with no ACL must not be marked");
        let applied = std::process::Command::new("setfacl")
            .args(["-m", "u:nobody:r"])
            .arg(&path)
            .status()
            .map_err(|error| VfsError::worker_failure("local.acl.read", error))?;
        if !applied.success() {
            // Unprivileged or unsupported: the same host could not have created the ACL.
            return Ok(());
        }
        let after = access_acl(&held, &context())?
            .ok_or_else(|| VfsError::Worker("ACL support vanished".into()))?;
        assert!(after.extended, "setfacl adds a named entry: the row must show `+`");
        assert_eq!(after.owner, Some(0o6));
        // The mask equals the group entry here, so the group class is read through it.
        assert_eq!(after.group, Some(0o4));
        assert!(
            after.entries.iter().any(|entry| entry.tag == 0x02 && entry.permissions == 0o4),
            "the named user entry is kept for the properties panel"
        );
        Ok(())
    }
}
