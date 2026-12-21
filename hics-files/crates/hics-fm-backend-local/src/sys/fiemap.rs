//! Linux uapi/linux/fiemap.h. Only report positive sharing evidence.
use linux_raw_sys::ioctl::{FIEMAP_EXTENT_LAST, FIEMAP_EXTENT_SHARED, FS_IOC_FIEMAP};
use std::{fs::File, os::fd::AsRawFd};

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Extent {
    logical: u64,
    physical: u64,
    length: u64,
    reserved: [u64; 2],
    flags: u32,
    padding: [u32; 3],
}
#[repr(C)]
struct Map {
    start: u64,
    length: u64,
    flags: u32,
    mapped: u32,
    count: u32,
    reserved: u32,
    extents: [Extent; 64],
}
const _: () = assert!(size_of::<Extent>() == 56 && std::mem::offset_of!(Map, extents) == 32);

pub(crate) fn shared(file: &File, cx: &hics_fm_vfs::OpContext) -> bool {
    let mut start = 0;
    for _ in 0..64 {
        if cx.check().is_err() {
            break;
        }
        let mut map = Map {
            start,
            length: u64::MAX - start,
            flags: 0,
            mapped: 0,
            count: 64,
            reserved: 0,
            extents: [Extent::default(); 64],
        };
        // SAFETY: a live descriptor and initialized UAPI header followed by
        // count writable extents. No pointers survive the synchronous ioctl.
        if unsafe { libc::ioctl(file.as_raw_fd(), FS_IOC_FIEMAP as _, &mut map) } != 0 {
            break;
        }
        let Some(items) = map.extents.get(..map.mapped as usize) else { break };
        if items.iter().any(|e| e.flags & FIEMAP_EXTENT_SHARED != 0) {
            return true;
        }
        let Some(last) = items.last() else { break };
        let Some(next) = last.logical.checked_add(last.length) else { break };
        if last.flags & FIEMAP_EXTENT_LAST != 0 || next <= start || next == u64::MAX {
            break;
        }
        start = next;
    }
    false
}
