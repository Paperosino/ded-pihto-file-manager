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
    hics_fm_vfs::boxed_request(async move {
        crate::mkdir::dispatch(
            uri.clone(),
            mode,
            crate::mkdir::Creation::File(expected_parent),
            context,
        )
        .await?
        .ok_or_else(|| VfsError::Published {
            uri,
            source: std::io::Error::other("missing file identity"),
        })
    })
}

pub(crate) fn publish(
    uri: Uri,
    parent: &std::fs::File,
    name: &std::ffi::CStr,
    mode: u32,
    sync_parent: &std::fs::File,
) -> Result<LocalIdentity, VfsError> {
    // O_EXCL preserves every existing leaf, including dangling symlinks and FIFOs.
    // Retain the created FD: never reopen or unlink a path to infer ownership.
    let child = crate::namespace::opened(
        parent,
        name,
        libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW,
        mode,
    )
    .map_err(|error| crate::name_policy::leaf_error(error, parent, name.to_bytes(), &uri))?;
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
}
