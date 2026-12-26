//! Release benchmark instrumentation, excluded from normal builds.
use super::{Driver, IoUring, StatSync, native};
use std::{fs::File, io, os::fd::AsRawFd};

/// Warm descriptor-relative stat through the local backend.
/// # Errors
/// Returns any lookup failure.
pub fn single(directory: &File) -> io::Result<Option<u64>> {
    Ok(native::stat_at(
        directory.as_raw_fd(),
        b"0",
        hics_fm_vfs::Follow::NoFollow,
        StatSync::Cached,
    )?
    .size)
}

/// Use production submission and decoding at the benchmark depth.
/// No cancellation SQE or fallback is allowed on the ring path.
/// # Errors
/// Fails on ring setup, submission, incomplete or incorrect metadata.
pub fn statx(directory: &File, names: &[&[u8]], ring: bool) -> io::Result<()> {
    let disabled = std::env::var_os("HICS_FM_DISABLE_IO_URING").is_some_and(|s| s == "1");
    if disabled == ring || names.len() != 100_000 {
        return Err(io::Error::other("unexpected statx mode or count"));
    }
    let fd = directory.as_raw_fd();
    let mut driver = if ring {
        let lease = super::Lease::reserve(&super::IN_USE, 256)
            .ok_or_else(|| io::Error::other("ring slots unavailable"))?;
        Some(Driver { ring: IoUring::new(512)?, lease: Some(lease), pending: None })
    } else {
        None
    };
    for chunk in names.chunks(256) {
        let rows = if let Some(d) = &mut driver {
            d.run::<256>(fd, chunk, StatSync::Cached, native::LISTING_MASK, || false)?
        } else {
            chunk.iter().map(|name| native::stat_listing_at(fd, name, StatSync::Cached)).collect()
        };
        if rows.len() != chunk.len() {
            return Err(io::Error::other("missing statx result"));
        }
        for row in rows {
            if row?.size != Some(0) {
                return Err(io::Error::other("expected empty file"));
            }
        }
    }
    Ok(())
}

#[link(name = "jemalloc")]
unsafe extern "C" {
    fn mallctl(
        name: *const libc::c_char,
        old: *mut libc::c_void,
        len: *mut usize,
        new: *mut libc::c_void,
        size: usize,
    ) -> libc::c_int;
}

/// Refresh jemalloc statistics before sampling the current allocated byte count.
/// # Errors
/// Rejects unavailable statistics or incompatible field sizes.
pub fn allocated() -> io::Result<usize> {
    let mut epoch = 1_u64;
    let mut value = 0_usize;
    let mut size = size_of::<usize>();
    // SAFETY: NUL-terminated keys, synchronous access to live, correctly
    // sized epoch (uint64_t) and stats.allocated (size_t) storage.
    unsafe {
        if mallctl(
            c"epoch".as_ptr(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            (&raw mut epoch).cast(),
            size_of::<u64>(),
        ) != 0
            || mallctl(
                c"stats.allocated".as_ptr(),
                (&raw mut value).cast(),
                &mut size,
                std::ptr::null_mut(),
                0,
            ) != 0
            || size != size_of::<usize>()
        {
            return Err(io::Error::other("jemalloc statistics unavailable"));
        }
    }
    Ok(value)
}
