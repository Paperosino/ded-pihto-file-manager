//! Shared trash location and path-encoding helpers used by trash and its size cache.
use hics_fm_core::Uri;
use hics_fm_vfs::VfsError;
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
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let digits = bytes
                .get(index + 1..index + 3)
                .ok_or_else(|| invalid("truncated percent escape in .trashinfo Path"))?;
            let hex = std::str::from_utf8(digits)
                .map_err(|_| invalid("invalid percent escape in .trashinfo Path"))?;
            let byte = u8::from_str_radix(hex, 16)
                .map_err(|_| invalid("invalid percent escape in .trashinfo Path"))?;
            out.push(byte);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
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
