use super::*;

/// List a trash directory. Unreadable or malformed entries are reported, not skipped:
/// a silent skip would hide files the user cannot restore.
///
/// Names are [`OsString`]s holding the exact bytes of `info/<name>.trashinfo` minus the
/// suffix. A name that is not valid UTF-8 is listed like any other, because the spec
/// stores “the sequence of bytes produced by the file system” and nothing here converts a
/// name to text. The result order is stable (newest first, then by raw name), so a caller
/// that re-lists gets the same positions for the same entries.
pub fn list(location: &TrashLocation) -> Result<(Vec<TrashEntry>, Vec<String>), VfsError> {
    list_checked(location, None)
}

/// Stop between directory entries and discard partial results on cancellation.
pub fn list_with_context(
    location: &TrashLocation,
    cx: &hics_fm_vfs::OpContext,
) -> Result<(Vec<TrashEntry>, Vec<String>), VfsError> {
    cx.check()?;
    let result = list_checked(location, Some(cx));
    cx.check()?;
    result
}

fn list_checked(
    location: &TrashLocation,
    context: Option<&hics_fm_vfs::OpContext>,
) -> Result<(Vec<TrashEntry>, Vec<String>), VfsError> {
    let base = relative_base(&location.root);
    let info_dir = location.root.join("info");
    let files_dir = location.root.join("files");
    let mut entries = Vec::new();
    let mut problems = Vec::new();
    let root = match location::checked_root(&location.root, current_uid()) {
        Ok(root) => root,
        Err(VfsError::NotFound { .. }) => return Ok((entries, problems)),
        Err(error) => return Err(error),
    };
    let optional = |name: &CStr, hint: &Path| match child_directory(&root, name, hint) {
        Ok(dir) => Ok(Some(dir)),
        Err(VfsError::NotFound { .. }) => Ok(None),
        Err(error) => Err(error),
    };
    checkpoint(context)?;
    let files = optional(c"files", &files_dir)?;
    checkpoint(context)?;
    let info = optional(c"info", &info_dir)?;
    if let Some(dir) = files.as_ref() {
        report_orphaned_objects(dir, &files_dir, info.as_ref(), &mut problems, context)?;
    }
    checkpoint(context)?;
    let Some(parent) = info else { return Ok((entries, problems)) };
    for item in children(&parent, &info_dir)? {
        checkpoint(context)?;
        let item = item.map_err(|error| io_error(error.into(), &info_dir))?;
        let info_name = OsStr::from_bytes(item.file_name().to_bytes());
        let info_path = info_dir.join(info_name);
        // Exact bytes, never `to_str`: an invalid UTF-8 name must still be restorable.
        let Some(object_name) = info_name.as_bytes().strip_suffix(INFO_SUFFIX) else { continue };
        if object_name.is_empty() {
            problems.push(format!("{info_path:?}: empty object name"));
            continue;
        }
        if object_name == b"." || object_name == b".." {
            problems.push(format!("{info_path:?}: '.' and '..' are not object names"));
            continue;
        }
        if object_name.contains(&b'/') {
            problems.push(format!("{info_path:?}: object name contains '/'"));
            continue;
        }
        let Record { original, date: deletion_date, identity: info_identity } =
            match open_info(&parent, &info_path)
                .and_then(|file| read_record(&file, &info_path, base.as_deref()))
            {
                Ok(parsed) => parsed,
                Err(error) => {
                    problems.push(format!("{info_path:?}: {error}"));
                    continue;
                },
            };
        checkpoint(context)?;
        let name = OsString::from_vec(object_name.to_vec());
        let object_path = files_dir.join(&name);

        // See module documentation on unmatched objects and info files.
        match files
            .as_ref()
            .ok_or(rustix::io::Errno::NOENT)
            .and_then(|dir| rustix::fs::statat(dir, &name, rustix::fs::AtFlags::SYMLINK_NOFOLLOW))
            .map_err(io::Error::from)
        {
            Ok(_) => {},
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                problems.push(format!(
                    "{info_path:?}: incomplete trash entry, the object is missing from files/ \
                     (a trash operation was interrupted; nothing can be restored from it)"
                ));
                continue;
            },
            Err(error) => {
                problems.push(format!("{info_path:?}: the object cannot be inspected: {error}"));
                continue;
            },
        }
        entries.push(TrashEntry {
            name,
            original,
            deletion_date,
            info_path,
            object_path,
            info_identity,
        });
    }

    checkpoint(context)?;
    entries.sort_by(|a, b| {
        b.deletion_date.cmp(&a.deletion_date).then_with(|| a.name.as_bytes().cmp(b.name.as_bytes()))
    });
    Ok((entries, problems))
}

/// Report every object in `files/` that no `.trashinfo` describes.
///
/// Such an object has no recorded original path, so it can be neither restored nor
/// attributed. The spec calls it an emergency case that must be clearly presented; it is
/// reported and left untouched here, because guessing a `Path=` could restore somebody's
/// file over an unrelated one and deleting it would destroy the object itself.
fn report_orphaned_objects(
    dir: &File,
    files_dir: &Path,
    info: Option<&File>,
    problems: &mut Vec<String>,
    context: Option<&hics_fm_vfs::OpContext>,
) -> Result<(), VfsError> {
    checkpoint(context)?;
    for item in children(dir, files_dir)? {
        checkpoint(context)?;
        let item = item.map_err(|error| io_error(error.into(), files_dir))?;
        let object_name = OsStr::from_bytes(item.file_name().to_bytes());
        if matches!(object_name.as_bytes(), b"." | b"..") {
            continue;
        }
        let object_path = files_dir.join(object_name);
        let mut info_name = object_name.to_owned();
        info_name.push(OsStr::from_bytes(INFO_SUFFIX));
        if let Some(parent) = info {
            match rustix::fs::statat(parent, &info_name, rustix::fs::AtFlags::SYMLINK_NOFOLLOW) {
                Ok(_) => continue,
                Err(rustix::io::Errno::NOENT) => {},
                Err(error) => {
                    problems.push(format!("{object_path:?}: cannot inspect trashinfo: {error}"));
                    continue;
                },
            }
        }
        problems.push(format!(
            "{object_path:?}: emergency, an object in files/ has no .trashinfo in info/ \
             (its original path is unknown; it is kept and can only be deleted deliberately)"
        ));
    }
    Ok(())
}

/// Position of the entry whose raw name is exactly `name`.
///
/// Callers that hold a listing (the QML panel hands back the row position) resolve it
/// with this, so a display string is never compared against: two names that render alike
/// — a lossy UTF-8 conversion maps different byte sequences to the same replacement
/// character — could otherwise select the wrong entry.
#[must_use]
pub fn index_of(entries: &[TrashEntry], name: &OsStr) -> Option<usize> {
    entries.iter().position(|entry| entry.name == name)
}
