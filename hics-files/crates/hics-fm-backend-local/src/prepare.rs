//! prepare module for src.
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
    /// Regular executable file without desktop-entry semantics. Double-click may
    /// deliberately launch it according to `view.exec_double_click`.
    pub executable: bool,
    /// Owner UID observed on the pinned descriptor.
    pub owner: u32,
    /// True when the file belongs to a different user than the caller.
    pub foreign_owner: bool,
}

/// Result of resolving a local activation target.
#[derive(Debug)]
pub enum PreparedOpen {
    /// Read-only directory handle: navigate internally or explicitly choose another application.
    Directory(File),
    /// The target is a regular file, suitable for descriptor-based opening.
    File(PreparedFile),
}

#[must_use = "handle the opened resource or propagate the failure"]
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
    let desktop_entry = desktop(uri.local_bytes())
        || desktop(resolved.as_os_str().as_bytes())
        || bytes.windows(b"[Desktop Entry]".len()).any(|part| part == b"[Desktop Entry]");
    let executable = metadata.mode() & 0o111 != 0 && !desktop_entry;
    let chooser_recommended = metadata.mode() & 0o111 != 0
        || desktop_entry
        || bytes.starts_with(b"#!")
        || bytes.starts_with(b"\x7fELF")
        || bytes.starts_with(b"MZ");
    let owner = metadata.uid();
    let foreign_owner = owner != rustix::process::geteuid().as_raw();
    Ok(PreparedOpen::File(PreparedFile {
        file,
        writable,
        chooser_recommended: chooser_recommended || foreign_owner,
        executable,
        owner,
        foreign_owner,
    }))
}

pub(crate) fn pin_copy_source(
    uri: &Uri,
    context: &hics_fm_vfs::OpContext,
) -> Result<File, VfsError> {
    let fail = |e| VfsError::from_io(e, uri);
    if let Some(grants) = &context.portal_sources {
        return grants
            .get(uri)
            .ok_or_else(|| VfsError::SourceChanged { uri: uri.clone() })?
            .try_clone()
            .map_err(fail);
    }
    let (parent, name) = crate::namespace::split(uri)?;
    let directory = crate::namespace::open(parent, uri)?;
    crate::namespace::opened(&directory, &name, libc::O_PATH | libc::O_NOFOLLOW, 0).map_err(fail)
}

impl crate::LocalBackend {
    /// Pin a regular document with O_PATH once and derive its identity from that exact handle.
    pub async fn pin_document(
        &self,
        uri: Uri,
        context: hics_fm_vfs::OpContext,
    ) -> Result<(File, hics_fm_vfs::LocalIdentity), VfsError> {
        crate::blocking::run(context, move || {
            let (parent, name) = crate::namespace::split(&uri)?;
            let dir = crate::namespace::open(parent, &uri)?;
            let grant = crate::namespace::opened(&dir, &name, libc::O_PATH | libc::O_NOFOLLOW, 0)
                .map_err(|e| VfsError::from_io(e, &uri))?;
            if !grant.metadata().map_err(|e| VfsError::from_io(e, &uri))?.is_file() {
                return Err(VfsError::Unsupported { op: "non-regular document", scheme: "file" });
            }
            let identity = crate::sys::stat_at(
                grant.as_raw_fd(),
                b"",
                hics_fm_vfs::Follow::NoFollow,
                hics_fm_vfs::StatSync::Refresh,
            )
            .map_err(|e| VfsError::from_io(e, &uri))?
            .local_identity
            .ok_or_else(|| VfsError::SourceChanged { uri: uri.clone() })?;
            Ok((grant, identity))
        })
        .await
    }
}
