//! prepare module for src.
use hics_fm_core::Uri;
use hics_fm_vfs::VfsError;
use std::{
    fs::File,
    os::{
        fd::AsRawFd,
        unix::fs::{FileExt, MetadataExt},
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
#[non_exhaustive]
pub enum PreparedOpen {
    /// Read-only directory handle: navigate internally or explicitly choose another application.
    Directory(File),
    /// The target is a regular file, suitable for descriptor-based opening.
    File(PreparedFile),
}

impl crate::LocalBackend {
    /// Pin a regular document with O_PATH once and derive its identity from that exact handle.
    pub async fn pin_document(
        &self,
        uri: Uri,
        context: hics_fm_vfs::OpContext,
    ) -> Result<(File, hics_fm_vfs::LocalIdentity), VfsError> {
        crate::namespace::split_entry(&uri)?;
        crate::mounted_read::activation::pin(uri, context).await
    }
}

// FAT-like mounts can grant x to every document. Inspect only the pinned
// descriptor. This is eligibility for the launch policy, not a trust verdict.
fn launch_format(bytes: &[u8]) -> bool {
    if let Some(script) = bytes.strip_prefix(b"#!") {
        let line = script.split(|b| *b == b'\n').next().unwrap_or_default();
        let interpreter = line.split(|b| matches!(b, b' ' | b'\t')).find(|s| !s.is_empty());
        return line.len() < 254
            && !line.contains(&0)
            && !line.contains(&b'\r')
            && interpreter.is_some_and(|s| s.starts_with(b"/") && s.len() > 1);
    }
    let [0x7f, b'E', b'L', b'F', class, order, 1, ..] = bytes else { return false };
    let entry = match class {
        1 if bytes.len() >= 52 => bytes.get(24..28),
        2 if bytes.len() >= 64 => bytes.get(24..32),
        _ => return false,
    };
    let kind = matches!((order, bytes.get(16..18)), (1, Some([2 | 3, 0])) | (2, Some([0, 2 | 3])));
    kind && entry.is_some_and(|e| e.iter().any(|b| *b != 0))
}

pub(crate) fn inspect(
    uri: &Uri,
    external_file: bool,
    path: File,
) -> Result<PreparedOpen, VfsError> {
    let fail = |error| VfsError::from_io(error, uri);
    let metadata = path.metadata().map_err(fail)?;
    if metadata.is_dir() && !external_file {
        let directory =
            crate::namespace::opened(&path, c".", libc::O_DIRECTORY | libc::O_NONBLOCK, 0)
                .map_err(fail)?;
        return Ok(PreparedOpen::Directory(directory));
    }
    if !metadata.is_file() {
        return Err(VfsError::Unsupported { op: "open special file", scheme: "file" });
    }
    // Reopen the pinned object, not the original (replaceable) pathname.
    let open_pinned = |write| crate::namespace::reopen_pin(&path, write);
    let (file, writable) = if external_file {
        (open_pinned(false).map_err(fail)?, false)
    } else {
        match open_pinned(true) {
            Ok(file) => (file, true),
            Err(_) => (open_pinned(false).map_err(fail)?, false),
        }
    };
    let resolved =
        crate::namespace::ProcPin::new(&path).and_then(|pin| pin.path()).map_err(fail)?;
    let mut prefix = [0; 4096];
    let size = file.read_at(&mut prefix, 0).map_err(fail)?;
    let bytes = prefix.get(..size).ok_or_else(|| fail(std::io::ErrorKind::InvalidData.into()))?;
    let desktop = |name: &[u8]| name.to_ascii_lowercase().ends_with(b".desktop");
    let desktop_entry = desktop(uri.local_bytes())
        || desktop(resolved.as_os_str().as_encoded_bytes())
        || bytes.windows(b"[Desktop Entry]".len()).any(|part| part == b"[Desktop Entry]");
    let executable = metadata.mode() & 0o111 != 0 && !desktop_entry && launch_format(bytes);
    let chooser_recommended = desktop_entry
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
    let (parent, name) = crate::namespace::split_entry(uri)?;
    let directory = crate::namespace::open(parent, uri)?;
    crate::namespace::beneath(
        &directory,
        name,
        rustix::fs::OFlags::PATH | rustix::fs::OFlags::NOFOLLOW,
        rustix::fs::Mode::empty(),
    )
    .map(File::from)
    .map_err(|error| fail(error.into()))
}

pub(crate) fn document(
    uri: &Uri,
    grant: File,
) -> Result<(File, hics_fm_vfs::LocalIdentity), VfsError> {
    if !grant.metadata().map_err(|e| VfsError::from_io(e, uri))?.is_file() {
        return Err(VfsError::Unsupported { op: "non-regular document", scheme: "file" });
    }
    let identity = crate::sys::stat_at(
        grant.as_raw_fd(),
        b"",
        hics_fm_vfs::Follow::NoFollow,
        hics_fm_vfs::StatSync::Refresh,
    )
    .map_err(|e| VfsError::from_io(e, uri))?
    .local_identity
    .ok_or_else(|| VfsError::SourceChanged { uri: uri.clone() })?;
    Ok((grant, identity))
}

#[test]
fn raw_copy_source_pins_the_entry_without_following_a_replacement_link()
-> Result<(), Box<dyn std::error::Error>> {
    use std::os::unix::{ffi::OsStrExt, fs::symlink};
    let root = tempfile::tempdir()?;
    let path = root.path().join(std::ffi::OsStr::from_bytes(b"%2F-\xff"));
    let uri = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
    let context = hics_fm_vfs::OpContext::new(hics_fm_core::DirGeneration(1));
    std::fs::write(&path, b"source")?;
    let original = pin_copy_source(&uri, &context)?;
    let moved = root.path().join("moved");
    std::fs::rename(&path, &moved)?;
    symlink(&moved, &path)?;
    assert_eq!(original.metadata()?.ino(), std::fs::metadata(&moved)?.ino());
    assert!(
        pin_copy_source(&uri, &context)?.metadata()?.is_symlink(),
        "source pin followed the replacement link"
    );
    Ok(())
}
