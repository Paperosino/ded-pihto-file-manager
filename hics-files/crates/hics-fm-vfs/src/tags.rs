//! Portable user.xdg.tags shared by metadata and live search.
use crate::resolution;
use rustix::fs::{Mode, OFlags, ResolveFlags, openat2};
use std::{
    fs::{File, Metadata},
    io,
    os::unix::fs::MetadataExt,
    path::Path,
};

/// KFileMetaData stores comma-separated names without escaping.
pub fn names(raw: &str) -> impl Iterator<Item = &str> {
    raw.split(',').map(str::trim).filter(|name| !name.is_empty())
}

/// Read only portable tags under the search root, on the identified inode.
/// # Errors
/// Returns lookup, replacement, unsupported attribute or decoding errors.
pub fn search_tags(root: &File, relative: &Path, expected: &Metadata) -> io::Result<Vec<String>> {
    if !expected.is_dir() && !expected.is_file() {
        return Ok(Vec::new());
    }
    let flags = ResolveFlags::BENEATH
        | ResolveFlags::NO_MAGICLINKS
        | ResolveFlags::NO_SYMLINKS
        | ResolveFlags::NO_XDEV;
    let lookup = || {
        resolution::retry(|| {
            openat2(
                root,
                relative,
                OFlags::PATH | OFlags::CLOEXEC | OFlags::NOFOLLOW,
                Mode::empty(),
                flags,
            )
        })
        .map(File::from)
    };
    let stamp = |m: &Metadata| (m.dev(), m.ino(), m.ctime(), m.ctime_nsec());
    let held = lookup()?;
    if stamp(&held.metadata()?) != stamp(expected) {
        return Err(io::Error::from_raw_os_error(libc::ESTALE));
    }
    let source = if expected.is_dir() {
        File::from(resolution::retry(|| {
            openat2(
                &held,
                c".",
                OFlags::RDONLY | OFlags::CLOEXEC | OFlags::DIRECTORY,
                Mode::empty(),
                flags,
            )
        })?)
    } else {
        resolution::read_pin(&held)?
    };
    let mut buffer = vec![0; 65536];
    let len = match rustix::fs::fgetxattr(&source, "user.xdg.tags", buffer.as_mut_slice()) {
        Err(rustix::io::Errno::NODATA) => 0,
        other => other?,
    };
    if stamp(&lookup()?.metadata()?) != stamp(expected) {
        return Err(io::Error::from_raw_os_error(libc::ESTALE));
    }
    buffer.truncate(len);
    let text = std::str::from_utf8(&buffer).map_err(|_| io::ErrorKind::InvalidData)?;
    Ok(names(text).map(str::to_owned).collect())
}
