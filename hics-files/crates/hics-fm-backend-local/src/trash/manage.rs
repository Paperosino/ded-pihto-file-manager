use super::*;

/// Read the original path recorded for a trashed object.
pub fn original_path_of(entry: &TrashEntry) -> Result<PathBuf, VfsError> {
    validated_record(entry).map(|(_, record)| record.original)
}

/// Resolve the Undo receipt and the listed record against a single pinned file.
/// Never resolve the absolute name again to obtain an inode or birth time.
pub(crate) fn matches_receipt(
    entry: &TrashEntry,
    expected: LocalIdentity,
    payload: &Uri,
) -> Result<bool, VfsError> {
    let (file, _) = validated_record(entry)?;
    Ok(expected.matches_observation(observe_source(&file, b"", payload)?))
}

fn validated_record(entry: &TrashEntry) -> Result<(File, Record), VfsError> {
    let parent = entry.info_path.parent().ok_or_else(|| invalid("missing info parent"))?;
    let base = parent.parent().and_then(relative_base);
    let file = open_info(&trash_directory(parent)?, &entry.info_path)?;
    let record = read_record(&file, &entry.info_path, base.as_deref())?;
    if record.identity != entry.info_identity
        || record.original != entry.original
        || record.date != entry.deletion_date
    {
        return Err(invalid("trashinfo replaced or changed since listing"));
    }
    Ok((file, record))
}

/// Remove a `.trashinfo` after its object left the trash (restore or permanent delete).
pub fn remove_info(entry: &TrashEntry) -> Result<(), VfsError> {
    let (info_dir, name) = removable_info(entry)?;
    let error = |error: io::Error| io_error(error, &entry.info_path);
    // SAFETY: live directory FD and a NUL-terminated single-component name.
    let status = crate::linux::unlink(info_dir.as_raw_fd(), &name);
    if status != 0 {
        return Err(error(io::Error::last_os_error()));
    }
    Ok(())
}

/// Path used by restore: the recorded original, or `original_alt` when the caller has
/// confirmed an alternative because the original location is occupied.
#[must_use]
pub fn restore_target(entry: &TrashEntry, alternative: Option<&Path>) -> PathBuf {
    alternative.map_or_else(|| entry.original.clone(), Path::to_path_buf)
}

/// Move a trashed object back. The caller decides the destination: the recorded original
/// path, or an alternative the user picked because the original is occupied. The
/// `.trashinfo` is removed only after the object has actually moved.
pub fn restore(entry: &TrashEntry, destination: &Path) -> Result<(), VfsError> {
    restore_observed(entry, destination, None)
}

pub(crate) fn restore_observed(
    entry: &TrashEntry,
    destination: &Path,
    check: Option<(LocalIdentity, &hics_fm_vfs::OpContext)>,
) -> Result<(), VfsError> {
    restore_observed_authorized(entry, destination, check, || Ok(()))
}

pub(crate) fn restore_observed_authorized(
    entry: &TrashEntry,
    destination: &Path,
    check: Option<(LocalIdentity, &hics_fm_vfs::OpContext)>,
    authorize: impl FnOnce() -> Result<(), VfsError>,
) -> Result<(), VfsError> {
    let context = check.map(|(_, cx)| cx);
    checkpoint(context)?;
    if !destination.is_absolute() {
        return Err(invalid("restore destination must be absolute"));
    }
    let Some(destination_parent) = destination.parent() else {
        return Err(invalid("restore destination must name an object"));
    };
    let Some(destination_name) = destination.file_name() else {
        return Err(invalid(format!(
            "restore destination names no object: {}",
            destination.display()
        )));
    };
    // The entry's own name must be a single component too: `restore` renames it out of the
    // pinned `files/` directory, so a constructed entry named `..` would move the whole
    // trash root to the user's path.
    // Validate the raw name (no `..`, `.`, `/` or NUL); the rename takes `&OsStr`.
    check_object_name(&entry.name, entry.name.as_bytes())?;
    let entry_name = entry.name.as_os_str();
    // Hold the destination directory and the trash's `files/` open, so the move is decided
    // on the directories themselves rather than on paths that can be re-pointed.
    let destination_dir = match open_directory(destination_parent) {
        Ok(dir) => dir,
        Err(VfsError::NotFound { .. }) => {
            return Err(invalid(format!(
                "restore parent does not exist: {}",
                destination_parent.display()
            )));
        },
        Err(error) => return Err(error),
    };
    let files_dir = entry
        .object_path
        .parent()
        .ok_or_else(|| invalid("a trashed object must live inside a files/ directory"))?;
    checkpoint(context)?;
    if let Some((uri, expected)) = context.and_then(|cx| cx.destination_guard.as_ref()) {
        let actual = observe_source(&destination_dir, b"", uri)?;
        if !expected.matches_observation(actual) {
            return Err(VfsError::DestinationChanged { uri: uri.clone() });
        }
    }
    verify_pair(entry, files_dir, check.is_some(), context)?;
    checkpoint(context)?;
    let files_dir = trash_directory(files_dir)?;
    checkpoint(context)?;
    // Permission may wait for a paused caller. Inspect the leaf after that wait.
    authorize()?;
    let actual = crate::sys::stat_at(
        files_dir.as_raw_fd(),
        entry_name.as_bytes(),
        Follow::NoFollow,
        StatSync::Refresh,
    )
    .map_err(|e| io_error(e, &entry.object_path))?;
    let object_uri = Uri::from_absolute_bytes(entry.object_path.as_os_str().as_bytes())
        .map_err(|e| invalid(e.to_string()))?;
    if let Some((expected, cx)) = check {
        if !actual.local_identity.is_some_and(|id| expected.matches_observation(id)) {
            return Err(VfsError::SourceChanged {
                uri: Uri::from_absolute_bytes(entry.object_path.as_os_str().as_bytes())
                    .map_err(|e| invalid(e.to_string()))?,
            });
        }
        cx.check()?;
    }
    crate::sys::removal::preflight(actual.attributes, actual.attributes_mask, &object_uri)?;
    checkpoint(context)?;
    // The occupied case is the kernel's decision, not a pre-check: a newcomer that appears
    // between a check and the move must never be replaced (REQ-OPS-065).
    match rename_noreplace(&files_dir, entry_name, &destination_dir, destination_name) {
        Ok(()) => {},
        Err(error) if error.raw_os_error() == Some(libc::EEXIST) => {
            return Err(invalid(format!(
                "restore destination is occupied: {}",
                destination.display()
            )));
        },
        // A missing trashed object: nothing moved and nothing was lost.
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err(io_error(error, &entry.object_path));
        },
        Err(error) => return Err(io_error(error, destination)),
    }
    // The namespace change succeeded. The info is removed by identity, so a concurrent
    // re-trash under the same name keeps its own description; a stale info left behind
    // instead would make the entry reappear, so a failure here is reported, not ignored.
    remove_info(entry).map_err(|error| {
        if let (Some(_), Ok(uri)) =
            (check, Uri::from_absolute_bytes(destination.as_os_str().as_bytes()))
        {
            return VfsError::Published { uri, source: io::Error::other(error) };
        }
        error
    })
}

fn verify_pair(
    entry: &TrashEntry,
    files_dir: &Path,
    require_owned: bool,
    context: Option<&hics_fm_vfs::OpContext>,
) -> Result<(), VfsError> {
    checkpoint(context)?;
    let root = files_dir.parent().ok_or_else(|| invalid("missing trash root"))?;
    if require_owned && !usable_existing_trash(root, current_uid()) {
        return Err(invalid("invalid trash root"));
    }
    let mut info = entry.name.clone();
    info.push(".trashinfo");
    if files_dir != root.join("files")
        || entry.object_path != files_dir.join(&entry.name)
        || entry.info_path != root.join("info").join(info)
    {
        return Err(invalid("inconsistent trash pair"));
    }
    checkpoint(context)?;
    let original = original_path_of(entry);
    checkpoint(context)?;
    original?;
    removable_info(entry)?;
    Ok(())
}

/// Permanently delete a trashed object and its `.trashinfo`.
///
/// This is the explicit "empty trash" path (REQ-OPS-064): callers must confirm it and
/// must never bind it to the plain Delete key.
pub fn purge(entry: &TrashEntry) -> Result<(), VfsError> {
    purge_checked(entry, None, None)
}

/// Confirm both names before touching the payload. A stale record must not
/// remove a later object that reused its basename.
pub(crate) fn purge_checked(
    entry: &TrashEntry,
    expected: Option<LocalIdentity>,
    context: Option<&hics_fm_vfs::OpContext>,
) -> Result<(), VfsError> {
    purge_checked_authorized(entry, expected, context, || Ok(()))
}

pub(crate) fn purge_checked_authorized(
    entry: &TrashEntry,
    expected: Option<LocalIdentity>,
    context: Option<&hics_fm_vfs::OpContext>,
    authorize: impl FnOnce() -> Result<(), VfsError>,
) -> Result<(), VfsError> {
    // The object is addressed by the opened `files/` directory plus the entry's own name,
    // never by `entry.object_path` alone: a constructed or stale entry whose name is `..`
    // or contains `/` would otherwise resolve to the trash root and delete its neighbours
    // (the object is the *only* thing this function may remove).
    let name = valid_object_name(&entry.name)?;
    let files_dir = entry
        .object_path
        .parent()
        .ok_or_else(|| invalid("a trashed object must live inside a files/ directory"))?;
    verify_pair(entry, files_dir, expected.is_some(), context)?;
    checkpoint(context)?;
    // Hold `files/` open for the whole operation: classification and removal then use the
    // same directory, so re-pointing a parent path cannot redirect either step.
    let files_dir = trash_directory(files_dir)?;
    let selected = crate::namespace::opened(&files_dir, &name, libc::O_PATH | libc::O_NOFOLLOW, 0)
        .map_err(|e| io_error(e, &entry.object_path))?;
    let observed =
        crate::sys::stat_at(selected.as_raw_fd(), b"", Follow::NoFollow, StatSync::Refresh)
            .map_err(|e| io_error(e, &entry.object_path))?;
    let uri = Uri::from_absolute_bytes(entry.object_path.as_os_str().as_bytes())
        .map_err(|e| invalid(e.to_string()))?;
    if expected.is_some_and(|id| {
        !observed.local_identity.is_some_and(|actual| id.matches_observation(actual))
    }) {
        return Err(VfsError::SourceChanged { uri });
    }
    crate::sys::removal::preflight(observed.attributes, observed.attributes_mask, &uri)?;
    // A recursive purge can already have removed children once it starts.
    // Finish this entry and its info file as a unit after this checkpoint.
    checkpoint(context)?;
    if observed.kind == EntryKind::Directory {
        authorize()?;
        crate::sys::removal::purge_directory(&files_dir, &name, &selected)
            .map_err(|source| VfsError::Published { uri: uri.clone(), source })?;
    } else {
        authorize()?;
        crate::sys::removal::verify_purge_target(&files_dir, &name, &selected)
            .map_err(|error| io_error(error, &entry.object_path))?;
        checkpoint(context)?;
        unlink_at(&files_dir, &name, &entry.object_path)?;
    }
    remove_info(entry).map_err(|error| VfsError::Published { uri, source: io::Error::other(error) })
}
