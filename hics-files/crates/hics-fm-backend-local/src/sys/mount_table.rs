//! Native Linux mount enumeration. The caller falls back as a whole on incomplete data.
use linux_raw_sys::general::{mnt_id_req, statmount};
use std::io::{self, Write};

const MAX: usize = 8 * 1024 * 1024;
const REQUIRED: u64 = 0x23b; // SB_BASIC, MNT_BASIC, ROOT, POINT, FS_TYPE, SB_SOURCE
fn request(id: u64, param: u64) -> mnt_id_req {
    mnt_id_req { size: 24, spare: 0, mnt_id: id, param, mnt_ns_id: 0 }
}
fn invalid() -> io::Error {
    io::Error::other("incomplete statmount response")
}
fn escape(out: &mut Vec<u8>, bytes: &[u8]) {
    for &b in bytes {
        match b {
            32 => out.extend(b"\\040"),
            9 => out.extend(b"\\011"),
            10 => out.extend(b"\\012"),
            92 => out.extend(b"\\134"),
            _ => out.push(b),
        }
    }
}
fn append(out: &mut Vec<u8>, id: u64, buf: &mut [u8]) -> io::Result<()> {
    let req = request(id, REQUIRED | 0x100);
    let ptr = buf.as_mut_ptr().cast::<statmount>();
    // SAFETY: v0 request is fully initialized, kernel receives a writable byte slice
    // and its exact length. The output is read unaligned only after a successful call.
    let rc = unsafe {
        libc::syscall(
            libc::c_long::from(linux_raw_sys::general::__NR_statmount),
            &req,
            ptr,
            buf.len(),
            0u32,
        )
    };
    if rc < 0 {
        return Err(io::Error::last_os_error());
    }
    if buf.len() < size_of::<statmount>() {
        return Err(invalid());
    }
    // SAFETY: initialized byte storage of sufficient length; UAPI header has integer fields.
    let row = unsafe { ptr.read_unaligned() };
    if row.mask & REQUIRED != REQUIRED || row.mnt_id != id {
        return Err(invalid());
    }
    let strings = buf
        .get(size_of::<statmount>()..usize::try_from(row.size).map_err(|_| invalid())?)
        .ok_or_else(invalid)?;
    let text = |offset: u32| -> io::Result<&[u8]> {
        let bytes =
            strings.get(usize::try_from(offset).map_err(|_| invalid())?..).ok_or_else(invalid)?;
        let end = bytes.iter().position(|v| *v == 0).ok_or_else(invalid)?;
        bytes.get(..end).ok_or_else(invalid)
    };
    write!(
        out,
        "{} {} {}:{} ",
        row.mnt_id_old, row.mnt_parent_id_old, row.sb_dev_major, row.sb_dev_minor
    )?;
    escape(out, text(row.mnt_root)?);
    out.push(b' ');
    escape(out, text(row.mnt_point)?);
    write!(out, " {} hics-unique:{} - ", if row.mnt_attr & 1 == 1 { "ro" } else { "rw" }, id)?;
    escape(out, text(row.fs_type)?);
    if row.mask & 0x100 != 0 && !text(row.fs_subtype)?.is_empty() {
        out.push(b'.');
        escape(out, text(row.fs_subtype)?);
    }
    out.push(b' ');
    escape(out, text(row.sb_source)?);
    out.extend(b" -\n");
    Ok(())
}
pub(crate) fn enumerate() -> io::Result<Vec<u8>> {
    let mut ids = [0u64; 512];
    let mut last = 0;
    let mut bytes = Vec::new();
    let mut buf = vec![0u8; 65536];
    loop {
        let req = request(u64::MAX, last);
        // SAFETY: v0 request selects this namespace. The output count is in u64 entries.
        let n = unsafe {
            libc::syscall(
                libc::c_long::from(linux_raw_sys::general::__NR_listmount),
                &req,
                ids.as_mut_ptr(),
                ids.len(),
                0u32,
            )
        };
        if n < 0 {
            return Err(io::Error::last_os_error());
        }
        let count = usize::try_from(n).map_err(|_| invalid())?;
        for &id in ids.get(..count).ok_or_else(invalid)? {
            if id <= last {
                return Err(invalid());
            }
            append(&mut bytes, id, &mut buf)?;
            if bytes.len() > MAX {
                return Err(invalid());
            }
            last = id;
        }
        if count < ids.len() {
            break;
        }
    }
    if bytes.is_empty() {
        return Err(invalid());
    }
    Ok(bytes)
}
