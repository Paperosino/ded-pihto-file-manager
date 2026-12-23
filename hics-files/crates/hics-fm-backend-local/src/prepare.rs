use hics_fm_core::Uri;
use hics_fm_vfs::VfsError;
use std::{
    ffi::OsStr,
    fs::{File, OpenOptions},
    os::{
        fd::AsRawFd,
        unix::{
            ffi::OsStrExt,
            fs::{FileExt, MetadataExt, OpenOptionsExt},
        },
    },
};

/// A regular document handle prepared for a desktop portal. No command is parsed or executed.
#[derive(Debug)]
pub struct PreparedFile {
    /// Owned handle to the checked regular file, independent of later pathname replacement.
    pub file: File,
    /// Whether this descriptor was opened read/write (without truncation).
    pub writable: bool,
    /// Known executable/launcher indicators: require an explicit application choice.
    /// This is not a complete MIME database or a trust verdict.
    pub chooser_recommended: bool,
}

/// Result of resolving a local activation target.
#[derive(Debug)]
pub enum PreparedOpen {
    /// Read-only directory handle: navigate internally or explicitly choose another application.
    Directory(File),
    /// The target is a regular file, suitable for descriptor-based opening.
    File(PreparedFile),
}

pub(crate) fn open(uri: &Uri, external_file: bool) -> Result<PreparedOpen, VfsError> {
    let fail = |error| VfsError::from_io(error, uri);
    // O_PATH obtains metadata without opening a FIFO/device for I/O.
    let path = OpenOptions::new()
        .read(true)
        .custom_flags(
            libc::O_PATH | libc::O_CLOEXEC | if external_file { libc::O_NOFOLLOW } else { 0 },
        )
        .open(OsStr::from_bytes(uri.local_bytes()))
        .map_err(fail)?;
    let metadata = path.metadata().map_err(fail)?;
    if metadata.is_dir() && !external_file {
        let descriptor = format!("/proc/self/fd/{}", path.as_raw_fd());
        let directory = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_CLOEXEC | libc::O_NONBLOCK)
            .open(descriptor)
            .map_err(fail)?;
        return Ok(PreparedOpen::Directory(directory));
    }
    if !metadata.is_file() {
        return Err(VfsError::Unsupported { op: "open special file", scheme: "file" });
    }
    // Reopen the pinned object, not the original (replaceable) pathname.
    let descriptor = format!("/proc/self/fd/{}", path.as_raw_fd());
    let open_pinned = |write| {
        OpenOptions::new()
            .read(true)
            .write(write)
            .custom_flags(libc::O_CLOEXEC | libc::O_NONBLOCK)
            .open(&descriptor)
    };
    let (file, writable) = if external_file {
        (open_pinned(false).map_err(fail)?, false)
    } else {
        match open_pinned(true) {
            Ok(file) => (file, true),
            Err(_) => (open_pinned(false).map_err(fail)?, false),
        }
    };
    let resolved = std::fs::read_link(&descriptor).map_err(fail)?;
    let mut prefix = [0; 4096];
    let size = file.read_at(&mut prefix, 0).map_err(fail)?;
    let bytes = &prefix[..size];
    let desktop = |name: &[u8]| name.to_ascii_lowercase().ends_with(b".desktop");
    let chooser_recommended = metadata.mode() & 0o111 != 0
        || desktop(uri.local_bytes())
        || desktop(resolved.as_os_str().as_bytes())
        || bytes.starts_with(b"#!")
        || bytes.starts_with(b"\x7fELF")
        || bytes.starts_with(b"MZ")
        || bytes.windows(b"[Desktop Entry]".len()).any(|part| part == b"[Desktop Entry]");
    Ok(PreparedOpen::File(PreparedFile { file, writable, chooser_recommended }))
}
