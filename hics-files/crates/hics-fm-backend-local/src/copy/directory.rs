//! Directory for copy.
use super::*;

/// Try to reuse a single sync-capable directory handle for one local group.
/// An inaccessible, remote or slow filesystem stays on the ordinary path.
pub async fn batch_directory(target: Uri, context: OpContext) -> Option<std::sync::Arc<File>> {
    crate::batch_access::destination(target, context).await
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
