//! Exclusive empty-file creation relative to a pinned, identity-checked parent.
use hics_fm_core::Uri;
use hics_fm_vfs::{EntryKind, Follow, LocalIdentity, OpContext, StatSync, VfsError};
use std::os::fd::AsRawFd;

pub(crate) fn create(
    uri: Uri,
    mode: u32,
    expected_parent: LocalIdentity,
    context: OpContext,
) -> std::pin::Pin<
    Box<dyn std::future::Future<Output = Result<LocalIdentity, VfsError>> + Send + Sync>,
> {
    crate::blocking::run_mutation(context, move |context| {
        if mode & !0o777 != 0 {
            return Err(VfsError::InvalidInput(
                "file mode must contain only rwx permission bits".into(),
            ));
        }
        let (path, name) = crate::namespace::split(&uri)?;
        let parent = crate::namespace::open(path, &uri)?;
        crate::name_policy::check(&parent, name.as_bytes(), &uri)?;
        let actual =
            crate::sys::stat_at(parent.as_raw_fd(), b"", Follow::NoFollow, StatSync::Refresh)
                .map_err(|error| VfsError::from_io(error, &uri))?;
        if actual.kind != EntryKind::Directory
            || !actual.local_identity.is_some_and(|id| expected_parent.matches_observation(id))
        {
            return Err(VfsError::DestinationChanged { uri });
        }
        let sync_parent =
            crate::namespace::opened(&parent, c".", libc::O_RDONLY | libc::O_DIRECTORY, 0)
                .map_err(|error| VfsError::from_io(error, &uri))?;
        context.blocking_copy_step()?;
        // O_EXCL preserves every existing leaf, including dangling symlinks and FIFOs.
        // Retain the created FD: never reopen or unlink a path to infer ownership.
        let child = crate::namespace::opened(
            &parent,
            &name,
            libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW,
            mode,
        )
        .map_err(|error| crate::name_policy::leaf_error(error, &parent, name.as_bytes(), &uri))?;
        // Publication has happened; cancellation must not turn success into an abort.
        let finish = || -> std::io::Result<LocalIdentity> {
            let observed =
                crate::sys::stat_at(child.as_raw_fd(), b"", Follow::NoFollow, StatSync::Refresh)?;
            if observed.kind != EntryKind::File || observed.size != Some(0) {
                return Err(std::io::Error::other("created file type or size changed"));
            }
            let identity = observed
                .local_identity
                .ok_or_else(|| std::io::Error::other("created file identity unavailable"))?;
            child.sync_all()?;
            sync_parent.sync_all()?;
            Ok(identity)
        };
        finish().map_err(|source| VfsError::Published { uri, source })
    })
}
