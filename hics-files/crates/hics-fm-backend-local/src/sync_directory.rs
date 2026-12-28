//! Checked directory durability boundary with a final namespace check.
use hics_fm_core::Uri;
use hics_fm_vfs::{EntryKind, Follow, LocalIdentity, OpContext, StatSync, VfsError};
use std::os::fd::AsRawFd;

pub(crate) fn sync(
    uri: Uri,
    expected: LocalIdentity,
    context: OpContext,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), VfsError>> + Send + Sync>> {
    hics_fm_vfs::boxed_request(crate::mounted_read::directory::dispatch(
        uri, expected, None, context,
    ))
}

pub(crate) fn perform(
    uri: &Uri,
    expected: LocalIdentity,
    pinned: std::fs::File,
    context: &OpContext,
) -> Result<(), VfsError> {
    let verify = |fd| -> Result<(), VfsError> {
        let actual = crate::sys::stat_at(fd, b"", Follow::NoFollow, StatSync::Refresh)
            .map_err(|error| VfsError::from_io(error, uri))?;
        if actual.kind != EntryKind::Directory
            || !actual.local_identity.is_some_and(|id| expected.matches_observation(id))
        {
            return Err(VfsError::DestinationChanged { uri: uri.clone() });
        }
        Ok(())
    };
    verify(pinned.as_raw_fd())?;
    let readable = crate::namespace::opened(
        &pinned,
        c".",
        libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC,
        0,
    )
    .map_err(|error| VfsError::from_io(error, uri))?;
    verify(readable.as_raw_fd())?;
    context.check()?;
    readable.sync_all().map_err(|error| VfsError::from_io(error, uri))?;
    Ok(())
}
