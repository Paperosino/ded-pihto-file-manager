//! Shared trash location and path-encoding helpers used by trash and its size cache.
use crate::namespace::opened;
use hics_fm_core::Uri;
use hics_fm_vfs::VfsError;
use std::{ffi::CStr, fs::File, os::unix::fs::MetadataExt};
use std::{
    io,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
};

/// A trash directory pair (`files/` and `info/`) plus where it was found.
#[derive(Debug, Clone)]
pub struct TrashLocation {
    /// Directory that contains `files/` and `info/`.
    pub root: PathBuf,
    /// True for the per-mount trash directories.
    pub mount_scoped: bool,
}

pub(crate) fn percent_encode(path: &Path) -> String {
    let mut out = String::with_capacity(path.as_os_str().len());
    for &byte in path.as_os_str().as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => {
                out.push(char::from(byte));
            },
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Percent-decode a `Path=` value into the exact bytes the filesystem produced.
///
/// Spec: “The value type for this key is “string”; it SHOULD store the file name as the
/// sequence of bytes produced by the file system, with characters escaped as in URLs (as
/// defined by RFC 2396, section 2).” Decoding therefore yields bytes, not a `String`: a
/// name that is not valid UTF-8 survives the round trip.
pub(crate) fn percent_decode(value: &str) -> Result<Vec<u8>, VfsError> {
    let mut bytes = value.bytes();
    let mut out = Vec::with_capacity(value.len());
    while let Some(byte) = bytes.next() {
        if byte != b'%' {
            out.push(byte);
            continue;
        }
        let (Some(high), Some(low)) = (bytes.next(), bytes.next()) else {
            return Err(invalid("truncated percent escape in .trashinfo Path"));
        };
        let digit = |b: u8| {
            char::from(b)
                .to_digit(16)
                .ok_or_else(|| invalid("invalid percent escape in .trashinfo Path"))
        };
        let decoded = (digit(high)? << 4) | digit(low)?;
        out.push(u8::try_from(decoded).map_err(|_| invalid("invalid byte in .trashinfo Path"))?);
    }
    Ok(out)
}

pub(crate) fn invalid(message: impl Into<String>) -> VfsError {
    VfsError::InvalidInput(message.into())
}

pub(crate) fn io_error(error: io::Error, path: &Path) -> VfsError {
    // The URI is only context for the message; a path the URI type rejects (for
    // example a one-line limit) must not hide the original io error.
    match Uri::from_absolute_bytes(path.as_os_str().as_bytes()) {
        Ok(uri) => VfsError::from_io(error, &uri),
        Err(_) => VfsError::Io { source: error, uri: None },
    }
}

pub(crate) fn children(dir: &File, path: &Path) -> Result<rustix::fs::Dir, VfsError> {
    use rustix::fs::{Dir, Mode, OFlags};
    crate::namespace::beneath(dir, ".", OFlags::DIRECTORY | OFlags::RDONLY, Mode::empty())
        .and_then(Dir::new)
        .map_err(|error| io_error(error.into(), path))
}

pub(crate) fn visit(
    dir: &File,
    hint: &Path,
    mut child: impl FnMut(&CStr, File) -> Result<(), VfsError>,
) -> Result<(), VfsError> {
    for row in children(dir, hint)? {
        let row = row.map_err(|e| io_error(e.into(), hint))?;
        let name = row.file_name();
        if matches!(name.to_bytes(), b"." | b"..") {
            continue;
        }
        let pin = pin_child(dir, name, hint)?;
        child(name, pin)?;
    }
    Ok(())
}

pub(crate) fn pin_child(dir: &File, name: &CStr, hint: &Path) -> Result<File, VfsError> {
    opened(dir, name, libc::O_PATH | libc::O_NOFOLLOW, 0).map_err(|e| io_error(e, hint))
}

pub(crate) fn usage(pin: &File, hint: &Path, depth: u16) -> Result<u64, VfsError> {
    let meta = pin.metadata().map_err(|e| io_error(e, hint))?;
    let mut total = meta.blocks().saturating_mul(512);
    if meta.is_dir() {
        let next = depth.checked_sub(1).ok_or_else(|| invalid("trash directory depth limit"))?;
        visit(pin, hint, |_, child| {
            total = total.saturating_add(usage(&child, hint, next)?);
            Ok(())
        })?;
    }
    Ok(total)
}
