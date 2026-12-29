//! native module for sys.
use std::{ffi::CString, io, mem::MaybeUninit, os::fd::RawFd};

use hics_fm_vfs::{EntryKind, Follow, LocalIdentity, StatSync, StatxLike, Timestamp, VfsError};

/// The fields a listing row needs: exactly `STATX_BASIC_STATS` (REQ-META-036).
///
/// A row shows type, mode, owner, size, blocks and modification time, and uses the inode
/// to tell entries apart; nothing it displays comes from `btime`, `mnt_id` or
/// `stx_attributes`. Asking for those on every entry of a large folder is a request for
/// work the row cannot use.
pub(crate) const LISTING_MASK: u32 = libc::STATX_BASIC_STATS;

/// The lazy path's mask: the listing fields plus birth time and mount id (REQ-META-036).
///
/// Properties, headers and identity re-validation compare birth time and mount id; they
/// run for one entry, not for a folder, so the extra fields are affordable there.
pub(crate) const LAZY_MASK: u32 =
    libc::STATX_BASIC_STATS | libc::STATX_BTIME | hics_fm_vfs::UNIQUE_MOUNT_MASK;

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

/// A timestamp only when `mask` says it was returned (REQ-META-038).
///
/// Split out so the rule can be tested without a kernel: the mask decides, never whether
/// the value happens to look like zero.
const fn optional_stamp(mask: u32, flag: u32, sec: i64, nsec: u32) -> Option<Timestamp> {
    if mask & flag != 0 { Some(Timestamp { sec, nsec }) } else { None }
}

/// A deliberately exhaustive observation of one named entry (REQ-META-036 lazy path).
pub(crate) fn stat_at(
    fd: RawFd,
    bytes: &[u8],
    follow: Follow,
    sync: StatSync,
) -> io::Result<StatxLike> {
    stat_with_mask(fd, bytes, follow, sync, LAZY_MASK)
}

/// An observation restricted to the listing fields (REQ-META-036 listing path).
pub(crate) fn stat_listing_at(fd: RawFd, bytes: &[u8], sync: StatSync) -> io::Result<StatxLike> {
    stat_with_mask(fd, bytes, Follow::NoFollow, sync, LISTING_MASK)
}

fn stat_with_mask(
    fd: RawFd,
    bytes: &[u8],
    follow: Follow,
    sync: StatSync,
    mask: u32,
) -> io::Result<StatxLike> {
    // AT_EMPTY_PATH observations dominate descriptor validation during
    // copy. Reuse a static terminator instead of allocating per observation.
    let owned;
    let mut local;
    let name = if bytes.is_empty() {
        c""
    } else if bytes.len() < 256 {
        // Synchronous statx consumes the path before returning. Do not use
        // this scratch space for requests queued to io_uring.
        local = [0_u8; 256];
        let (prefix, _) = local.split_at_mut(bytes.len());
        prefix.copy_from_slice(bytes);
        let (terminated, _) = local.split_at(bytes.len() + 1);
        std::ffi::CStr::from_bytes_with_nul(terminated).map_err(io::Error::other)?
    } else {
        owned = CString::new(bytes).map_err(io::Error::other)?;
        owned.as_c_str()
    };
    let mut result = MaybeUninit::<libc::statx>::uninit();
    let flags = libc::AT_NO_AUTOMOUNT
        | if bytes.is_empty() { libc::AT_EMPTY_PATH } else { 0 }
        | if follow == Follow::NoFollow { libc::AT_SYMLINK_NOFOLLOW } else { 0 }
        | match sync {
            StatSync::Cached => libc::AT_STATX_DONT_SYNC,
            StatSync::Refresh => libc::AT_STATX_FORCE_SYNC,
            _ => libc::AT_STATX_SYNC_AS_STAT,
        };
    // SAFETY: dirfd is held open by the listing owner; name is a terminated relative component.
    // statx writes the complete output on success; the uninitialized output is never read on failure.
    // statx(2) is needed for sync and mount flags not exposed by std::fs::Metadata.
    let status = unsafe { libc::statx(fd, name.as_ptr(), flags, mask, result.as_mut_ptr()) };
    if status != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: successful statx initialized the output struct above.
    let value = unsafe { result.assume_init() };
    #[cfg(test)]
    let value = crate::sys::test_flags::with_flags(value);
    Ok(decode_metadata(&value))
}

pub(super) fn decode_metadata(value: &libc::statx) -> StatxLike {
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
        // STATX_TYPE describes kind only. Absent permission bits are not mode 0000.
        mode: (value.stx_mask & libc::STATX_MODE != 0).then_some(
            (if value.stx_mask & libc::STATX_TYPE != 0 { file_type } else { 0 })
                | (u32::from(value.stx_mode) & 0o7777),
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
        mnt_id: (value.stx_mask & hics_fm_vfs::UNIQUE_MOUNT_MASK != 0).then_some(value.stx_mnt_id),
        attributes: value.stx_attributes,
        attributes_mask: value.stx_attributes_mask,
        size: (value.stx_mask & libc::STATX_SIZE != 0).then_some(value.stx_size),
        local_identity: (value.stx_mask & libc::STATX_INO != 0).then_some(LocalIdentity {
            device_major: value.stx_dev_major,
            device_minor: value.stx_dev_minor,
            inode: value.stx_ino,
            mount_id: (value.stx_mask & hics_fm_vfs::UNIQUE_MOUNT_MASK != 0)
                .then_some(value.stx_mnt_id),
            birth: (value.stx_mask & libc::STATX_BTIME != 0)
                .then_some((value.stx_btime.tv_sec, value.stx_btime.tv_nsec)),
        }),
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

/// Open a child through the common constrained resolver. Only absolute roots may
/// omit the parent, including the first node of a recursive watch.
pub(crate) fn open_at(
    parent: Option<&std::fs::File>,
    name: &std::ffi::CStr,
    flags: i32,
    mode: u32,
) -> io::Result<std::os::fd::OwnedFd> {
    if let Some(dir) = parent {
        return crate::namespace::opened(dir, name, flags, mode).map(Into::into);
    }
    crate::namespace::absolute(name.to_bytes(), flags, mode)
}

/// POSIX permits an indeterminate result. Never reinterpret -1 as a length.
pub(crate) fn name_limit(directory: RawFd) -> Option<u64> {
    // SAFETY: fpathconf borrows a live descriptor for the duration of the call.
    let size = unsafe { libc::fpathconf(directory, libc::_PC_NAME_MAX) };
    u64::try_from(size).ok().filter(|v| *v > 0)
}

/// Filesystem allocation facts from an open descriptor.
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

/// Cached eligibility is conservative. Per-file capability failures still fall back.
pub(crate) fn batch_filesystem(fd: RawFd) -> bool {
    let start = std::time::Instant::now();
    let mut fs = MaybeUninit::<libc::statfs>::uninit();
    // SAFETY: fstatfs writes one complete statfs on success.
    if unsafe { libc::fstatfs(fd, fs.as_mut_ptr()) } != 0 {
        return false;
    }
    // SAFETY: the call above succeeded.
    let fs = unsafe { fs.assume_init() };
    start.elapsed() < std::time::Duration::from_millis(5)
        && matches!(
            fs.f_type,
            libc::BTRFS_SUPER_MAGIC | libc::EXT4_SUPER_MAGIC | libc::XFS_SUPER_MAGIC
        )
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
        assert_eq!(partial.mode, None);
        raw.stx_mask = libc::STATX_MODE;
        let zero = decode_metadata(&raw);
        assert_eq!(zero.mode, Some(0));
        assert_eq!(zero.kind, EntryKind::Unknown);
        raw.stx_mask |= libc::STATX_TYPE | libc::STATX_INO;
        raw.stx_mode |= 0o4751;
        assert_eq!(decode_metadata(&raw).mode, Some(libc::S_IFREG | 0o4751));
        assert_eq!(partial.size, None);
        let identity = partial.local_identity;
        assert_eq!(identity.map(|id| id.inode), Some(99));
        assert_eq!(identity.and_then(|id| id.birth), None);
        assert_eq!(identity.and_then(|id| id.mount_id), None);
        raw.stx_mask |= libc::STATX_BTIME | hics_fm_vfs::UNIQUE_MOUNT_MASK | libc::STATX_SIZE;
        let complete = decode_metadata(&raw);
        assert_eq!(complete.size, Some(123));
        assert_eq!(complete.local_identity.and_then(|id| id.birth), Some((42, 700)));
        assert_eq!(complete.local_identity.and_then(|id| id.mount_id), Some(55));
    }

    #[test]
    fn stat_paths_preserve_bytes_across_stack_cutoff() -> io::Result<()> {
        use std::os::{fd::AsRawFd, unix::ffi::OsStrExt};
        let root = tempfile::tempdir()?;
        let dir = std::fs::File::open(root.path())?;
        let probe = |path: &[u8]| stat_listing_at(dir.as_raw_fd(), path, StatSync::Cached);
        assert_eq!(probe(b"")?.kind, EntryKind::Directory);
        std::fs::create_dir(root.path().join("d"))?;
        for length in [254, 255, 256, 257] {
            let mut path = vec![0xff; length];
            path[..2].copy_from_slice(b"d/");
            std::fs::write(root.path().join(std::ffi::OsStr::from_bytes(&path)), b"x")?;
            assert_eq!(probe(&path)?.size, Some(1));
            path[1] = 0;
            assert_eq!(probe(&path).err().map(|error| error.kind()), Some(io::ErrorKind::Other));
        }
        Ok(())
    }

    #[test]
    fn malformed_native_records_are_rejected_without_out_of_bounds_access() {
        for size in 1..64 {
            let mut data = vec![0; size];
            if size > 17 {
                data[16] = 255;
                data[17] = 255;
            }
            assert!(
                decode_records(&data).is_err(),
                "malformed directory record accepted for size {size}, bytes {data:?}"
            );
        }
        assert!(decode_records(&[]).is_ok(), "empty directory buffer was rejected");
    }
    mod mask {
        use super::super::*;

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

        #[test]
        fn compare_listing_masks_on_ten_thousand_entries() -> Result<(), Box<dyn std::error::Error>>
        {
            use std::{fs::File, os::fd::AsRawFd, time::Instant};
            let root = tempfile::tempdir()?;
            for n in 0..10_000 {
                File::create(root.path().join(format!("row-{n}")))?;
            }
            let measure = |full: bool| -> Result<u128, Box<dyn std::error::Error>> {
                let dir = File::open(root.path())?;
                let fd = dir.as_raw_fd();
                let mut buffer = vec![0; 65536];
                let mut count = 0;
                let start = Instant::now();
                loop {
                    let n = read_directory(fd, &mut buffer)?;
                    if n == 0 {
                        break;
                    }
                    for (name, _) in decode_records(&buffer[..n])? {
                        if name == b"." || name == b".." {
                            continue;
                        }
                        let meta = if full {
                            stat_at(fd, &name, Follow::NoFollow, StatSync::Cached)?
                        } else {
                            stat_listing_at(fd, &name, StatSync::Cached)?
                        };
                        assert_eq!(meta.kind, EntryKind::File);
                        count += 1;
                    }
                }
                assert_eq!(count, 10000);
                Ok(start.elapsed().as_micros())
            };
            // Warm both paths, then alternate which mask runs first.
            measure(false)?;
            measure(true)?;
            let mut samples = [[0u128; 8]; 2];
            let [basic, extended] = &mut samples;
            for (i, (short, full)) in basic.iter_mut().zip(extended).enumerate() {
                if i % 2 == 0 {
                    *short = measure(false)?;
                    *full = measure(true)?;
                } else {
                    *full = measure(true)?;
                    *short = measure(false)?;
                }
            }
            for (path, mut timings) in ["basic", "basic+birth+mount"].into_iter().zip(samples) {
                timings.sort_unstable();
                println!(
                    "statx 10000 {path} median_us={} sorted_us={timings:?}",
                    timings[3].midpoint(timings[4])
                );
            }
            Ok(())
        }

        /// REQ-META-036: the listing asks for the basic statistics and nothing more.
        ///
        /// The requirement is a property of the request, so it is asserted on the constants
        /// the two paths pass to `statx`: a later "just add MNT_ID here too" edit fails this
        /// test instead of silently making every listed row cost a mount-id lookup.
        #[test]
        fn a_listing_row_requests_only_the_basic_statistics() {
            assert_eq!(LISTING_MASK, libc::STATX_BASIC_STATS);
            assert_eq!(LISTING_MASK & (libc::STATX_BTIME | hics_fm_vfs::UNIQUE_MOUNT_MASK), 0);
            // Everything a row displays is inside the listing mask.
            for shown in [
                libc::STATX_TYPE,
                libc::STATX_MODE,
                libc::STATX_NLINK,
                libc::STATX_UID,
                libc::STATX_GID,
                libc::STATX_INO,
                libc::STATX_SIZE,
                libc::STATX_BLOCKS,
                libc::STATX_MTIME,
            ] {
                assert_ne!(LISTING_MASK & shown, 0, "{shown:#x} missing from the listing mask");
            }
            // The lazy path adds exactly birth time and mount id to the listing fields.
            assert_eq!(
                LAZY_MASK,
                LISTING_MASK | libc::STATX_BTIME | hics_fm_vfs::UNIQUE_MOUNT_MASK
            );
        }
    }
}
