//! Checked directory durability boundary on the shared owned blocking pool.
use hics_fm_core::Uri;
use hics_fm_vfs::{EntryKind, Follow, LocalIdentity, OpContext, StatSync, VfsError};
use std::os::fd::AsRawFd;

pub(crate) fn sync(
    uri: Uri,
    expected: LocalIdentity,
    context: OpContext,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), VfsError>> + Send + Sync>> {
    // Keep the admitted worker owned until fsync returns, including cancellation.
    crate::blocking::run_mutation(context, move |context| {
        let pinned = crate::namespace::open(uri.local_bytes(), &uri)?;
        let verify = |fd| -> Result<(), VfsError> {
            let actual = crate::sys::stat_at(fd, b"", Follow::NoFollow, StatSync::Refresh)
                .map_err(|error| VfsError::from_io(error, &uri))?;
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
        .map_err(|error| VfsError::from_io(error, &uri))?;
        verify(readable.as_raw_fd())?;
        context.check()?;
        readable.sync_all().map_err(|error| VfsError::from_io(error, &uri))?;
        // The path must still designate the expected parent, rather than merely an
        // unlinked/replaced pinned directory that we happened to flush successfully.
        let current = crate::namespace::open(uri.local_bytes(), &uri)?;
        verify(current.as_raw_fd())
    })
}
