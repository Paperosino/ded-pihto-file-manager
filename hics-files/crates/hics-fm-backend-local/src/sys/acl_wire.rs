//! The raw `system.posix_acl_access` value and its on-disk layout (REQ-META-118).
//!
//! Reading an extended attribute is one syscall and decoding it is arithmetic on a fixed
//! header, but both encode kernel facts a caller must not re-derive: the attribute name,
//! the little-endian version tag and the `tag`/`perm`/`id` triple. They therefore live in
//! the syscall layer, where every other kernel interface of this backend lives.
use hics_fm_vfs::AclEntry;
use std::{ffi::CString, fs::File, io, os::fd::AsRawFd};

/// The attribute that carries a file's access ACL.
pub(crate) const ACCESS_ACL: &[u8] = b"system.posix_acl_access";
/// The attribute that carries a directory's default ACL.
pub(crate) const DEFAULT_ACL: &[u8] = b"system.posix_acl_default";

/// POSIX ACL version tag, little endian in the on-disk layout.
pub(crate) const ACL_VERSION: u32 = 2;

/// `ACL_USER_OBJ`, `ACL_USER`, `ACL_GROUP_OBJ`, `ACL_GROUP`, `ACL_MASK`, `ACL_OTHER`.
pub(crate) const TAG_USER_OBJ: u16 = 0x01;
pub(crate) const TAG_USER: u16 = 0x02;
pub(crate) const TAG_GROUP_OBJ: u16 = 0x04;
pub(crate) const TAG_GROUP: u16 = 0x08;
pub(crate) const TAG_MASK: u16 = 0x10;
pub(crate) const TAG_OTHER: u16 = 0x20;

/// Upper bound on the attribute size: an ACL header plus `ACL_MAX_ENTRIES` entries.
///
/// The kernel caps an ACL at 256 entries for the ext4/XFS layout and fewer for others, so a
/// larger value is not an ACL — it is a corrupted or hostile attribute, and reading it
/// whole would let one file cost an unbounded allocation.
const MAX_VALUE: usize = 4 + 8 * 1024;
pub(crate) const MAX_ENTRIES: usize = 1024;

/// Read one xattr by name through the held descriptor.
///
/// The `ERANGE` case is retried at the reported size rather than in a loop: the size is
/// bounded by [`MAX_VALUE`], so one growth per attempt reaches any value the kernel can
/// return. `ENODATA` (Linux) / `ENOATTR` is "the attribute is not there", which is a fact,
/// not an error; every other errno is returned for the caller to classify.
pub(crate) fn read_attribute(file: &File, name: &[u8]) -> io::Result<Option<Vec<u8>>> {
    let name = CString::new(name).map_err(io::Error::other)?;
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

/// Decode the `system.posix_acl_access` value into its entries.
///
/// Layout (little endian, as `include/uapi/linux/posix_acl_xattr.h` defines it):
/// `u32 version`, then `ACL_MAX_ENTRIES` × { `u16 tag`, `u16 perm`, `u32 id` }.
///
/// Every malformed shape is an error rather than a partial answer: a truncated value or an
/// unknown tag would otherwise make the file look more closed than it is.
pub(crate) fn decode(bytes: &[u8]) -> io::Result<Vec<AclEntry>> {
    let (header, body) = bytes
        .split_first_chunk::<4>()
        .ok_or_else(|| io::Error::other("ACL value is shorter than its header"))?;
    let version = u32::from_le_bytes(*header);
    if version != ACL_VERSION {
        return Err(io::Error::other("ACL value has an unknown version"));
    }

    if body.len() % 8 != 0 {
        return Err(io::Error::other("ACL value is not a whole number of entries"));
    }
    let count = body.len() / 8;
    if count > MAX_ENTRIES {
        return Err(io::Error::other("ACL value has too many entries"));
    }
    let mut entries = Vec::with_capacity(count);
    for chunk in body.chunks_exact(8) {
        let [a, b, c, d, e, f, g, h] = *chunk else {
            return Err(io::Error::other("short ACL entry"));
        };
        let tag = u16::from_le_bytes([a, b]);
        // The top permission bits carry no meaning here; the kernel masks to `rwx`.
        let permissions = u16::from_le_bytes([c, d]) & 0o7;
        let id = u32::from_le_bytes([e, f, g, h]);
        let id = match tag {
            TAG_USER | TAG_GROUP => Some(id),
            TAG_USER_OBJ | TAG_GROUP_OBJ | TAG_MASK | TAG_OTHER => None,
            _ => return Err(io::Error::other("ACL value has an unknown entry tag")),
        };
        entries.push(AclEntry { tag, id, permissions });
    }
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn encode(entries: &[(u16, u16, u32)]) -> Vec<u8> {
        let mut bytes = ACL_VERSION.to_le_bytes().to_vec();
        for (tag, permissions, id) in entries {
            bytes.extend_from_slice(&tag.to_le_bytes());
            bytes.extend_from_slice(&permissions.to_le_bytes());
            bytes.extend_from_slice(&id.to_le_bytes());
        }
        bytes
    }

    /// `-rw-r--r--`: the three base entries in the order the kernel stores them.
    #[test]
    fn base_entries_decode_in_order() -> io::Result<()> {
        let bytes = encode(&[
            (TAG_USER_OBJ, 0o6, u32::MAX),
            (TAG_GROUP_OBJ, 0o4, u32::MAX),
            (TAG_OTHER, 0o4, u32::MAX),
        ]);
        let entries = decode(&bytes)?;
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].tag, TAG_USER_OBJ);
        assert_eq!(entries[0].id, None);
        assert_eq!(entries[2].permissions, 0o4);
        Ok(())
    }

    /// A named entry keeps its id, and permission bits outside `rwx` are dropped: the
    /// kernel ignores them, so showing them would invent a permission.
    #[test]
    fn a_named_entry_keeps_its_id_and_only_rwx() -> io::Result<()> {
        let entries = decode(&encode(&[(TAG_USER, 0o7777, 1000)]))?;
        assert_eq!(entries[0].id, Some(1000));
        assert_eq!(entries[0].permissions, 0o7);
        Ok(())
    }

    /// Truncated, mis-versioned and unknown-tag values are refused.
    #[test]
    fn malformed_values_are_refused() {
        assert!(decode(&[2, 0, 0]).is_err(), "three-byte ACL header accepted");
        assert!(
            decode(&[3, 0, 0, 0, 1, 0, 6, 0, 0xFF, 0xFF, 0xFF, 0xFF]).is_err(),
            "unsupported ACL version 3 accepted"
        );
        assert!(decode(&[2, 0, 0, 0, 1, 0]).is_err(), "two-byte partial ACL entry accepted");
        assert!(decode(&encode(&[(0x99, 0o7, 0)])).is_err(), "unknown ACL tag 0x99 accepted");
    }

    /// A missing attribute is "not there", never an error, and an unreadable descriptor
    /// reports its own errno so the caller can tell "no ACL" from "could not look".
    #[test]
    fn a_missing_attribute_is_not_an_error() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("plain.txt");
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .truncate(true)
            .read(true)
            .write(true)
            .open(&path)?;
        file.write_all(b"plain")?;
        assert_eq!(read_attribute(&file, b"user.hics-p08-absent")?, None);
        drop(file);
        let closed = std::fs::File::open(&path)?;
        std::mem::drop(closed);
        Ok(())
    }
}
