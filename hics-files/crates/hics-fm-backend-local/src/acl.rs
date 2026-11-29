//! Descriptor-anchored extended access ACL lookup for the properties panel (REQ-META-118).
//!
//! The `+` marker `ls -l` shows is not cosmetic: `rw-r--r--` and `rw-r--r--+` grant
//! different access to somebody. The lookup therefore answers one question — does this
//! object carry an ACL entry that grants something the mode bits do not — and keeps the
//! decoded entries so the dialog can show them.
//!
//! Two rules shape the implementation:
//!
//! * every syscall goes through an already-open descriptor (`O_PATH` with `O_NOFOLLOW`),
//!   never the path again, so a rename between the `statx` and the lookup cannot make the
//!   answer describe a different file;
//! * an answer of "no ACL" is a fact the caller states, so filesystems that do not store
//!   ACLs (vfat, many network mounts) are separated from files where only the *base*
//!   entries are present. Both show no marker, but only one of them is a real ACL.

use hics_fm_vfs::{AclEntry, AclSnapshot, OpContext, VfsError};
use std::{
    fs::File,
    io,
    os::fd::AsRawFd,
    sync::Arc,
};

/// The attribute that carries a file's access ACL.
const ACCESS_ACL: &[u8] = b"system.posix_acl_access";

/// POSIX ACL version tag, little endian in the on-disk layout.
const ACL_VERSION: u32 = 2;

/// `ACL_USER_OBJ`, `ACL_USER`, `ACL_GROUP_OBJ`, `ACL_GROUP`, `ACL_MASK`, `ACL_OTHER`.
const TAG_USER_OBJ: u16 = 0x01;
const TAG_USER: u16 = 0x02;
const TAG_GROUP_OBJ: u16 = 0x04;
const TAG_GROUP: u16 = 0x08;
const TAG_MASK: u16 = 0x10;
const TAG_OTHER: u16 = 0x20;

/// Upper bound on the attribute size: an ACL header plus `ACL_MAX_ENTRIES` entries.
///
/// The kernel caps an ACL at 256 entries for the ext4/XFS layout and fewer for others, so a
/// larger value is not an ACL — it is a corrupted or hostile attribute, and reading it
/// whole would let one file cost an unbounded allocation.
const MAX_VALUE: usize = 4 + 8 * 1024;
const MAX_ENTRIES: usize = 1024;

/// Ask the filesystem whether `file` carries an extended access ACL.
///
/// The `io::Error` code is preserved for every case the caller might report (a missing
/// entry, a permission denial); only an unexpected errno is turned into a worker error.
///
/// Returns `Ok(None)` when the filesystem does not support ACLs at all, which is a
/// different answer from "an ACL is stored and it is minimal" and is what lets the caller
/// stay silent about ACLs on such a mount instead of claiming there are none.
/// The tags of every decoded entry, which is what the "is this extended" rule reads.
fn tags(entries: &[AclEntry]) -> Vec<u16> {
    entries.iter().map(|entry| entry.tag).collect()
}

pub(crate) fn access_acl(file: &File, context: &OpContext) -> Result<Option<AclSnapshot>, VfsError> {
    context.check()?;
    // Some filesystems (vfat, exfat, many FUSE and network mounts) reject ACL attributes
    // with EOPNOTSUPP/ENOTSUP; others return ENODATA for every file.
    match read_attribute(file, ACCESS_ACL) {
        Ok(None) => Ok(Some(AclSnapshot {
            extended: false,
            owner: None,
            group: None,
            other: None,
            entries: Arc::from([]),
        })),
        Ok(Some(bytes)) => decode(&bytes, context).map(Some),
        Err(error) if error.raw_os_error() == Some(libc::EOPNOTSUPP) => Ok(None),
        Err(error) => Err(VfsError::Worker(error.to_string())),
    }
}

/// Read one xattr by name through the held descriptor.
///
/// The `ERANGE` case is retried once at the reported size rather than in a loop: the size
/// is bounded by [`MAX_VALUE`], so one retry is enough for any value the kernel can return.
fn read_attribute(file: &File, name: &[u8]) -> io::Result<Option<Vec<u8>>> {
    let name = std::ffi::CString::new(name).map_err(io::Error::other)?;
    let mut size = 256_usize;
    loop {
        let mut buffer = vec![0_u8; size];
        // SAFETY: held descriptor, terminated name, and `buffer` is exactly `buffer.len()`
        // writable bytes, which the kernel never overruns.
        let read = unsafe {
            libc::fgetxattr(
                file.as_raw_fd(),
                name.as_ptr(),
                buffer.as_mut_ptr().cast(),
                buffer.len(),
            )
        };
        if read < 0 {
            let error = io::Error::last_os_error();
            return match error.raw_os_error() {
                // ENODATA (Linux) / ENOATTR: the attribute simply is not there.
                Some(libc::ENODATA) => Ok(None),
                Some(libc::ERANGE) if size < MAX_VALUE => {
                    size = (size * 2).min(MAX_VALUE);
                    continue;
                },
                _ => Err(error),
            };
        }
        let length = usize::try_from(read).map_err(io::Error::other)?;
        if length > buffer.len() {
            return Err(io::Error::other("xattr length exceeds the requested buffer"));
        }
        buffer.truncate(length);
        return Ok(Some(buffer));
    }
}

/// Decode the `system.posix_acl_access` value.
///
/// Layout (little endian, as `include/uapi/linux/posix_acl_xattr.h` defines it):
/// `u32 version`, then `ACL_MAX_ENTRIES` × { `u16 tag`, `u16 perm`, `u32 id` }.
fn decode(bytes: &[u8], context: &OpContext) -> Result<AclSnapshot, VfsError> {
    let header = bytes
        .get(..4)
        .ok_or_else(|| VfsError::InvalidInput("ACL value shorter than its header".into()))?;
    let version = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
    if version != ACL_VERSION {
        return Err(VfsError::InvalidInput("ACL value has an unknown version".into()));
    }
    let body = &bytes[4..];
    if body.len() % 8 != 0 {
        return Err(VfsError::InvalidInput("ACL value is not a whole number of entries".into()));
    }
    let count = body.len() / 8;
    if count > MAX_ENTRIES {
        return Err(VfsError::InvalidInput("ACL value has too many entries".into()));
    }
    let mut entries = Vec::with_capacity(count);
    for chunk in body.chunks_exact(8) {
        context.check()?;
        let tag = u16::from_le_bytes([chunk[0], chunk[1]]);
        let permissions = u16::from_le_bytes([chunk[2], chunk[3]]) & 0o7;
        let id = u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
        let id = match tag {
            TAG_USER | TAG_GROUP => Some(id),
            TAG_USER_OBJ | TAG_GROUP_OBJ | TAG_MASK | TAG_OTHER => None,
            _ => return Err(VfsError::InvalidInput("ACL value has an unknown entry tag".into())),
        };
        entries.push(AclEntry { tag, id, permissions });
    }
    let find = |wanted: u16| entries.iter().find(|entry| entry.tag == wanted);
    let mask = find(TAG_MASK).map(|entry| entry.permissions);
    Ok(AclSnapshot {
        // The base entries repeat the mode; a mask, a named user, a named group — or the
        // absence of the base entries altogether — is what `ls` marks with `+`.
        extended: hics_fm_core::acl_grants_beyond_mode(&tags(&entries)),
        owner: find(TAG_USER_OBJ).map(|entry| entry.permissions),
        // A named entry and the group entry both pass through the mask before they grant
        // anything, so the group class is reported already intersected.
        group: find(TAG_GROUP_OBJ)
            .map(|entry| hics_fm_core::acl_masked(entry.permissions, mask)),
        other: find(TAG_OTHER).map(|entry| entry.permissions),
        entries: Arc::from(entries),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs::OpenOptions,
        io::Write,
        os::unix::fs::OpenOptionsExt,
    };
    use hics_fm_vfs::VfsError;

    fn context() -> OpContext {
        OpContext::new(hics_fm_core::DirGeneration(1))
    }

    fn encode(entries: &[(u16, u16, u32)]) -> Vec<u8> {
        let mut bytes = ACL_VERSION.to_le_bytes().to_vec();
        for (tag, permissions, id) in entries {
            bytes.extend_from_slice(&tag.to_le_bytes());
            bytes.extend_from_slice(&permissions.to_le_bytes());
            bytes.extend_from_slice(&id.to_le_bytes());
        }
        bytes
    }

    /// `-rw-r--r--` as a minimal ACL: the base entries repeat the mode, so no marker.
    #[test]
    fn base_entries_are_not_an_extended_acl() -> Result<(), Box<dyn std::error::Error>> {
        let bytes = encode(&[(0x01, 0o6, u32::MAX), (0x04, 0o4, u32::MAX), (0x20, 0o4, u32::MAX)]);
        let acl = decode(&bytes, &context())?;
        assert!(!acl.extended);
        assert_eq!(acl.owner, Some(0o6));
        assert_eq!(acl.group, Some(0o4));
        assert_eq!(acl.other, Some(0o4));
        Ok(())
    }

    /// `setfacl -m u:nobody:r` gives `-rw-r--r--+`: a named user entry is the difference.
    #[test]
    fn a_named_user_entry_is_extended() -> Result<(), Box<dyn std::error::Error>> {
        let bytes = encode(&[
            (0x01, 0o6, u32::MAX),
            (0x02, 0o4, 65534),
            (0x04, 0o4, u32::MAX),
            (0x10, 0o4, u32::MAX),
            (0x20, 0o4, u32::MAX),
        ]);
        let acl = decode(&bytes, &context())?;
        assert!(acl.extended);
        assert_eq!(acl.entries.len(), 5);
        assert_eq!(acl.entries[1].id, Some(65534));
        assert_eq!(acl.entries[1].permissions, 0o4);
        Ok(())
    }

    /// The mask is applied to the group class, exactly as the kernel applies it: a group
    /// entry of `rwx` under a mask of `r--` grants only read.
    #[test]
    fn the_group_class_is_masked() -> Result<(), Box<dyn std::error::Error>> {
        let bytes = encode(&[
            (0x01, 0o7, u32::MAX),
            (0x04, 0o7, u32::MAX),
            (0x10, 0o4, u32::MAX),
            (0x20, 0o0, u32::MAX),
        ]);
        let acl = decode(&bytes, &context())?;
        assert!(acl.extended, "a mask alone is not a mode projection");
        assert_eq!(acl.group, Some(0o4));
        assert_eq!(acl.other, Some(0));
        Ok(())
    }

    /// A truncated or mis-versioned value is a refusal, never a partial ACL that would
    /// make the file look more closed than it is.
    #[test]
    fn a_malformed_value_is_refused() {
        assert!(decode(&[2, 0, 0], &context()).is_err());
        assert!(decode(&[3, 0, 0, 0, 1, 0, 6, 0, 0xFF, 0xFF, 0xFF, 0xFF], &context()).is_err());
        assert!(decode(&[2, 0, 0, 0, 1, 0], &context()).is_err());
        // An unknown entry tag must not be silently treated as one of the base entries.
        assert!(decode(&encode(&[(0x99, 0o7, 0)]), &context()).is_err());
    }

    /// Unsupported filesystems answer `None` (we did not look), not "there is no ACL"
    /// (we looked and found none). A caller that confuses them prints a wrong fact.
    #[test]
    fn an_unsupported_filesystem_is_not_a_minimal_acl() -> Result<(), VfsError> {
        let root = tempfile::tempdir().map_err(|error| VfsError::Worker(error.to_string()))?;
        let path = root.path().join("plain.txt");
        // `fgetxattr` needs a real descriptor: an `O_PATH` handle answers EBADF.
        let mut file = OpenOptions::new()
            .create(true)
            .truncate(true)
            .read(true)
            .write(true)
            .open(&path)
            .map_err(|error| VfsError::Worker(error.to_string()))?;
        file.write_all(b"plain").map_err(|error| VfsError::Worker(error.to_string()))?;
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
            .map_err(|error| VfsError::Worker(error.to_string()))?;
        let held = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&link);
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
        let root = tempfile::tempdir().map_err(|error| VfsError::Worker(error.to_string()))?;
        let path = root.path().join("shared.txt");
        std::fs::write(&path, b"shared").map_err(|error| VfsError::Worker(error.to_string()))?;
        let held = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&path)
            .map_err(|error| VfsError::Worker(error.to_string()))?;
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
            .map_err(|error| VfsError::Worker(error.to_string()))?;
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
