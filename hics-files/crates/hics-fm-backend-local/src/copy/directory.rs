//! Directory for copy.
use super::*;

/// Try to reuse a single sync-capable directory handle for one local group.
/// An inaccessible, remote or slow filesystem stays on the ordinary path.
pub async fn batch_directory(target: Uri, context: OpContext) -> Option<std::sync::Arc<File>> {
    crate::blocking::run(context, move || {
        use rustix::fs::{Mode, OFlags};
        let root = crate::namespace::open(b"/", &target)?;
        let relative = target
            .local_bytes()
            .strip_prefix(b"/")
            .ok_or_else(|| VfsError::InvalidInput("absolute batch destination required".into()))?;
        let name = if relative.is_empty() { b".".as_slice() } else { relative };
        let directory = crate::namespace::beneath(
            &root,
            name,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW,
            Mode::empty(),
        )
        .map(File::from)
        .map_err(|e| VfsError::from_io(e.into(), &target))?;
        Ok(crate::sys::batch_filesystem(directory.as_raw_fd())
            .then(|| std::sync::Arc::new(directory)))
    })
    .await
    .ok()
    .flatten()
}

pub(crate) fn check_directory(
    path: &[u8],
    expected: hics_fm_vfs::LocalIdentity,
    to: &Uri,
) -> Result<(), VfsError> {
    let actual = crate::sys::stat_at(libc::AT_FDCWD, path, Follow::NoFollow, StatSync::Refresh)
        .map_err(|_| VfsError::DestinationChanged { uri: to.clone() })?
        .local_identity;
    if actual != Some(expected) {
        return Err(VfsError::DestinationChanged { uri: to.clone() });
    }
    Ok(())
}
