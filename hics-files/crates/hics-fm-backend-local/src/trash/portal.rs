use super::*;

/// Prepare an optional TrashFile request *before* any local claim or move.
/// Use a verified O_PATH pin to avoid opening a replacement device for writing.
pub async fn portal_candidate(
    uri: Uri,
    expected: LocalIdentity,
    context: hics_fm_vfs::OpContext,
) -> Result<Option<File>, VfsError> {
    crate::blocking::run(context, move || {
        let path = Path::new(OsStr::from_bytes(uri.local_bytes()));
        if !location::home_blocked(path) {
            return Ok(None);
        }
        let (base, name) = crate::namespace::split(&uri)?;
        let parent = crate::namespace::open(base, &uri)?;
        let original = recorded_source(&parent, &name, &uri)?;
        if inside_a_trash(&original)? {
            return Err(invalid("already in trash"));
        }
        let err = |e| VfsError::from_io(e, &uri);
        let pin = crate::namespace::opened(&parent, &name, libc::O_PATH | libc::O_NOFOLLOW, 0)
            .map_err(err)?;
        let stat = crate::sys::stat_at(pin.as_raw_fd(), b"", Follow::NoFollow, StatSync::Refresh)
            .map_err(err)?;
        if !stat.local_identity.is_some_and(|id| expected.matches_observation(id)) {
            return Err(VfsError::SourceChanged { uri });
        }
        crate::sys::removal::preflight(stat.attributes, stat.attributes_mask, &uri)?;
        if !pin.metadata().map_err(err)?.is_file() {
            return Err(VfsError::PermissionDenied { uri });
        }
        let file = crate::namespace::reopen_pin(&pin, true).map_err(err)?;
        if !expected.matches_observation(observe_source(&file, b"", &uri)?)
            || !expected.matches_observation(observe_source(&parent, name.as_bytes(), &uri)?)
        {
            return Err(VfsError::SourceChanged { uri });
        }
        Ok(Some(file))
    })
    .await
}
