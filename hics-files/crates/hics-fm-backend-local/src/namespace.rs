//! Shared validated single-component paths for namespace mutations.
use hics_fm_core::{EntryName, Uri};
use hics_fm_vfs::VfsError;
use std::{
    ffi::{CStr, CString, OsStr},
    fs::{File, OpenOptions},
    io,
    os::{
        fd::AsRawFd,
        unix::{ffi::OsStrExt, fs::OpenOptionsExt},
    },
};

pub(crate) fn split(uri: &Uri) -> Result<(&[u8], CString), VfsError> {
    let path = uri.local_bytes();
    let split = path.iter().rposition(|&byte| byte == b'/').ok_or_else(|| {
        VfsError::InvalidInput("namespace mutation requires an absolute child path".into())
    })?;
    let name = EntryName::new(path[split + 1..].to_vec())
        .map_err(|error| VfsError::InvalidInput(error.to_string()))?;
    let parent = if split == 0 { b"/".as_slice() } else { &path[..split] };
    let name =
        CString::new(name.as_bytes()).map_err(|error| VfsError::InvalidInput(error.to_string()))?;
    Ok((parent, name))
}

pub(crate) fn open(parent: &[u8], uri: &Uri) -> Result<File, VfsError> {
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_PATH | libc::O_DIRECTORY | libc::O_CLOEXEC)
        .open(OsStr::from_bytes(parent))
        .map_err(|error| VfsError::from_io(error, uri))
}

pub(crate) fn opened(
    parent: &File,
    name: &CStr,
    flags: i32,
    mode: libc::mode_t,
) -> io::Result<File> {
    // The unsafe call lives in `sys`, where every syscall is confined (REQ-ENG-006).
    let owned = crate::sys::open_at(parent.as_raw_fd(), name, flags, mode)?;
    Ok(File::from(owned))
}
