use std::{ffi::CString, io, mem::MaybeUninit, os::fd::RawFd};

use hics_fm_vfs::{EntryKind, Follow, LocalIdentity, StatSync, StatxLike, Timestamp, VfsError};

pub(crate) fn read_directory(fd: RawFd, buffer: &mut [u8]) -> io::Result<usize> {
    loop {
        // SAFETY: fd remains owned by the caller for this synchronous syscall; buffer is writable
        // for exactly buffer.len() bytes and its exclusive borrow lasts through the call.
        let count =
            unsafe { libc::syscall(libc::SYS_getdents64, fd, buffer.as_mut_ptr(), buffer.len()) };
        if count >= 0 {
            return usize::try_from(count).map_err(io::Error::other);
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

pub(crate) fn decode_records(mut buffer: &[u8]) -> Result<Vec<(Vec<u8>, u8)>, VfsError> {
    let mut records = Vec::new();
    while !buffer.is_empty() {
        let length_bytes: [u8; 2] = buffer
            .get(16..18)
            .and_then(|bytes| bytes.try_into().ok())
            .ok_or_else(|| VfsError::InvalidInput("truncated getdents64 header".into()))?;
        let length = usize::from(u16::from_ne_bytes(length_bytes));
        if length < 20 || length > buffer.len() {
            return Err(VfsError::InvalidInput("invalid getdents64 record length".into()));
        }
        let record = buffer
            .get(..length)
            .ok_or_else(|| VfsError::InvalidInput("truncated record".into()))?;
        let raw_type =
            *record.get(18).ok_or_else(|| VfsError::InvalidInput("missing entry type".into()))?;
        let name =
            record.get(19..).ok_or_else(|| VfsError::InvalidInput("missing entry name".into()))?;
        let end = name
            .iter()
            .position(|&b| b == 0)
            .ok_or_else(|| VfsError::InvalidInput("unterminated entry name".into()))?;
        records.push((name.get(..end).unwrap_or_default().to_vec(), raw_type));
        buffer = buffer.get(length..).unwrap_or_default();
    }
    Ok(records)
}

pub(crate) fn kind(value: u8) -> EntryKind {
    match value {
        libc::DT_DIR => EntryKind::Directory,
        libc::DT_REG => EntryKind::File,
        libc::DT_LNK => EntryKind::Symlink,
        libc::DT_UNKNOWN => EntryKind::Unknown,
        _ => EntryKind::Special,
    }
}

pub(crate) fn metadata_at(fd: RawFd, bytes: &[u8], sync: StatSync) -> io::Result<StatxLike> {
    // Cached controls freshness, not which persistent identity fields we ask for.
    // Dropping btime/mount here made a newly listed unchanged inode fail a stronger
    // snapshot captured by refresh, destroying selection/scroll after cache eviction.
    stat_at(fd, bytes, Follow::NoFollow, sync)
}

/// A timestamp only when `mask` says it was returned (REQ-META-038).
///
/// Split out so the rule can be tested without a kernel: the mask decides, never whether
/// the value happens to look like zero.
const fn optional_stamp(mask: u32, flag: u32, sec: i64, nsec: u32) -> Option<Timestamp> {
    if mask & flag != 0 { Some(Timestamp { sec, nsec }) } else { None }
}

pub(crate) fn stat_at(
    fd: RawFd,
    bytes: &[u8],
    follow: Follow,
    sync: StatSync,
) -> io::Result<StatxLike> {
    stat_with_mask(
        fd,
        bytes,
        follow,
        sync,
        libc::STATX_BASIC_STATS | libc::STATX_BTIME | libc::STATX_MNT_ID,
    )
}

fn stat_with_mask(
    fd: RawFd,
    bytes: &[u8],
    follow: Follow,
    sync: StatSync,
    mask: u32,
) -> io::Result<StatxLike> {
    let name = CString::new(bytes).map_err(io::Error::other)?;
    let mut result = MaybeUninit::<libc::statx>::uninit();
    // SAFETY: dirfd is held open by the listing owner; name is a terminated relative component.
    // statx writes the complete output on success; the uninitialized output is never read on failure.
    let flags = libc::AT_NO_AUTOMOUNT
        | if bytes.is_empty() { libc::AT_EMPTY_PATH } else { 0 }
        | if follow == Follow::NoFollow { libc::AT_SYMLINK_NOFOLLOW } else { 0 }
        | match sync {
            StatSync::Cached => libc::AT_STATX_DONT_SYNC,
            StatSync::Refresh => libc::AT_STATX_FORCE_SYNC,
        };
    let status = unsafe { libc::statx(fd, name.as_ptr(), flags, mask, result.as_mut_ptr()) };
    if status != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: successful statx initialized the output struct above.
    let value = unsafe { result.assume_init() };
    Ok(decode_metadata(&value))
}

fn decode_metadata(value: &libc::statx) -> StatxLike {
    let file_type = u32::from(value.stx_mode) & libc::S_IFMT;
    let kind = if value.stx_mask & libc::STATX_TYPE == 0 {
        EntryKind::Unknown
    } else {
        match file_type {
            libc::S_IFDIR => EntryKind::Directory,
            libc::S_IFREG => EntryKind::File,
            libc::S_IFLNK => EntryKind::Symlink,
            _ => EntryKind::Special,
        }
    };
    let stamp = |flag, time: libc::statx_timestamp| {
        // REQ-META-038: a field is trusted only when the mask says it was returned. Reading
        // it regardless would turn an unreported field into a zero timestamp — the epoch,
        // rendered as 1970 in the properties dialog.
        optional_stamp(value.stx_mask, flag, time.tv_sec, time.tv_nsec)
    };
    StatxLike {
        mask: value.stx_mask,
        kind,
        mode: (value.stx_mask & (libc::STATX_TYPE | libc::STATX_MODE) != 0).then_some(
            if value.stx_mask & libc::STATX_TYPE != 0 { file_type } else { 0 }
                | if value.stx_mask & libc::STATX_MODE != 0 {
                    u32::from(value.stx_mode) & 0o7777
                } else {
                    0
                },
        ),
        nlink: (value.stx_mask & libc::STATX_NLINK != 0).then_some(value.stx_nlink),
        uid: (value.stx_mask & libc::STATX_UID != 0).then_some(value.stx_uid),
        gid: (value.stx_mask & libc::STATX_GID != 0).then_some(value.stx_gid),
        ino: (value.stx_mask & libc::STATX_INO != 0).then_some(value.stx_ino),
        blocks: (value.stx_mask & libc::STATX_BLOCKS != 0).then_some(value.stx_blocks),
        blksize: value.stx_blksize,
        atime: stamp(libc::STATX_ATIME, value.stx_atime),
        mtime: stamp(libc::STATX_MTIME, value.stx_mtime),
        ctime: stamp(libc::STATX_CTIME, value.stx_ctime),
        btime: stamp(libc::STATX_BTIME, value.stx_btime),
        dev: (value.stx_dev_major, value.stx_dev_minor),
        rdev: (value.stx_rdev_major, value.stx_rdev_minor),
        mnt_id: (value.stx_mask & libc::STATX_MNT_ID != 0).then_some(value.stx_mnt_id),
        attributes: value.stx_attributes,
        attributes_mask: value.stx_attributes_mask,
        size: (value.stx_mask & libc::STATX_SIZE != 0).then_some(value.stx_size),
        local_identity: (value.stx_mask & libc::STATX_INO != 0).then_some(LocalIdentity {
            device_major: value.stx_dev_major,
            device_minor: value.stx_dev_minor,
            inode: value.stx_ino,
            mount_id: (value.stx_mask & libc::STATX_MNT_ID != 0).then_some(value.stx_mnt_id),
            birth: (value.stx_mask & libc::STATX_BTIME != 0)
                .then_some((value.stx_btime.tv_sec, value.stx_btime.tv_nsec)),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metadata_respects_returned_masks_not_requested_fields() {
        // SAFETY: libc::statx consists exclusively of integer fields; all-zero is valid.
        let mut raw: libc::statx = unsafe { std::mem::zeroed() };
        raw.stx_mode = u16::try_from(libc::S_IFREG).unwrap_or_default();
        raw.stx_ino = 99;
        raw.stx_size = 123;
        raw.stx_btime.tv_sec = 42;
        raw.stx_btime.tv_nsec = 700;
        raw.stx_mnt_id = 55;
        let missing = decode_metadata(&raw);
        assert_eq!(missing.kind, EntryKind::Unknown);
        assert_eq!(missing.size, None);
        assert_eq!(missing.local_identity, None);
        assert_eq!(missing.mode, None);
        assert_eq!(missing.uid, None);
        assert_eq!(missing.gid, None);
        assert_eq!(missing.nlink, None);
        assert_eq!(missing.blocks, None);
        assert_eq!(missing.atime, None);
        assert_eq!(missing.mtime, None);
        assert_eq!(missing.ctime, None);
        assert_eq!(missing.btime, None);
        raw.stx_mask = libc::STATX_INO | libc::STATX_TYPE;
        let partial = decode_metadata(&raw);
        assert_eq!(partial.kind, EntryKind::File);
        assert_eq!(partial.mode, Some(libc::S_IFREG));
        assert_eq!(partial.size, None);
        let identity = partial.local_identity;
        assert_eq!(identity.map(|id| id.inode), Some(99));
        assert_eq!(identity.and_then(|id| id.birth), None);
        assert_eq!(identity.and_then(|id| id.mount_id), None);
        raw.stx_mask |= libc::STATX_BTIME | libc::STATX_MNT_ID | libc::STATX_SIZE;
        let complete = decode_metadata(&raw);
        assert_eq!(complete.size, Some(123));
        assert_eq!(complete.local_identity.and_then(|id| id.birth), Some((42, 700)));
        assert_eq!(complete.local_identity.and_then(|id| id.mount_id), Some(55));
    }

    #[test]
    fn malformed_native_records_are_rejected_without_out_of_bounds_access() {
        for size in 1..64 {
            let mut data = vec![0; size];
            if size > 17 {
                data[16] = 255;
                data[17] = 255;
            }
            assert!(decode_records(&data).is_err());
        }
        assert!(decode_records(&[]).is_ok());
    }
}

/// `mkdirat`, confined to this module so the unsafe call has one home.
pub(crate) fn mkdir_at(parent: RawFd, name: &std::ffi::CStr, mode: u32) -> io::Result<()> {
    // SAFETY: `parent` is an open directory descriptor and `name` a NUL-terminated name
    // that the caller keeps alive for the call; `mkdirat` retains neither.
    if unsafe { libc::mkdirat(parent, name.as_ptr(), mode as libc::mode_t) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// `openat`, returning an owned file or the raw error.
pub(crate) fn open_at(
    parent: RawFd,
    name: &std::ffi::CStr,
    flags: i32,
    mode: u32,
) -> io::Result<std::os::fd::OwnedFd> {
    // SAFETY: `parent` and `name` are valid for the call, and `O_CLOEXEC` is added so the
    // descriptor cannot leak into a child process.
    let fd = unsafe { libc::openat(parent, name.as_ptr(), flags | libc::O_CLOEXEC, mode) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `fd` was just returned by openat and is not owned anywhere else.
    Ok(unsafe { <std::os::fd::OwnedFd as std::os::fd::FromRawFd>::from_raw_fd(fd) })
}

/// `fstatvfs`, as the filesystem's allocation facts.
pub(crate) fn statvfs_at(directory: RawFd) -> io::Result<libc::statvfs> {
    let mut native = MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: `directory` is an open descriptor; fstatvfs initializes the whole structure
    // on success.
    if unsafe { libc::fstatvfs(directory, native.as_mut_ptr()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the call above succeeded, so the structure is initialized.
    Ok(unsafe { native.assume_init() })
}

#[cfg(test)]
mod mask_tests {
    use super::*;

    /// REQ-META-038: an unreported field is absent, whatever its value looks like.
    ///
    /// The regression this guards against is reading the field instead of the mask: on a
    /// kernel that does report btime, only a direct test of the rule catches it.
    #[test]
    fn the_mask_decides_never_the_value() {
        // Bit not set: absent, even though the value is non-zero.
        assert_eq!(optional_stamp(0, libc::STATX_BTIME, 1700, 5), None);
        // Bit not set and the value is zero: still absent, not "the epoch".
        assert_eq!(optional_stamp(0, libc::STATX_BTIME, 0, 0), None);
        // Bit set: present, including a genuine zero.
        assert_eq!(
            optional_stamp(libc::STATX_BTIME, libc::STATX_BTIME, 1700, 5),
            Some(Timestamp { sec: 1700, nsec: 5 })
        );
        // A different bit being set says nothing about this one.
        assert_eq!(optional_stamp(libc::STATX_MTIME, libc::STATX_BTIME, 1700, 0), None);
    }
}
