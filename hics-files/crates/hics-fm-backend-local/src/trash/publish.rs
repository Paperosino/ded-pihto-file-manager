use super::*;

pub(crate) fn trash_impl(
    original: &Path,
    expected: Option<LocalIdentity>,
    context: Option<&hics_fm_vfs::OpContext>,
    authorize: impl FnOnce() -> Result<(), VfsError>,
) -> Result<TrashedObject, VfsError> {
    if let Some(cx) = context {
        cx.check()?;
    }
    if !original.is_absolute() {
        return Err(invalid("only absolute paths can be trashed"));
    }
    let uri = Uri::from_absolute_bytes(original.as_os_str().as_bytes())
        .map_err(|error| invalid(error.to_string()))?;
    let (parent_bytes, name) = crate::namespace::split(&uri)?;
    let source_error =
        |error| if expected.is_some() { checked_source_error(error, &uri) } else { error };
    let parent = crate::namespace::open(parent_bytes, &uri).map_err(source_error)?;
    let original = recorded_source(&parent, &name, &uri)?;
    let pin = crate::namespace::opened(&parent, &name, libc::O_PATH | libc::O_NOFOLLOW, 0)
        .map_err(|error| source_error(VfsError::from_io(error, &uri)))?;
    let identity = observe_source(&pin, b"", &uri)?;
    if expected.is_some_and(|id| !id.matches_observation(identity))
        || observe_source(&parent, name.as_bytes(), &uri)? != identity
    {
        return Err(VfsError::SourceChanged { uri });
    }
    {
        let stat = crate::sys::stat_at(
            pin.as_raw_fd(),
            b"",
            hics_fm_vfs::Follow::NoFollow,
            hics_fm_vfs::StatSync::Refresh,
        )
        .map_err(|e| VfsError::from_io(e, &uri))?;
        crate::sys::removal::preflight(stat.attributes, stat.attributes_mask, &uri)?;
    }
    if inside_a_trash(&original)? {
        // Refuse to trash an object that already lives inside a trash directory.
        return Err(invalid("the object is already inside the trash"));
    }
    if let Some(cx) = context {
        cx.check()?;
    }
    let location = choose_trash_root(&original)?;
    let files_dir = location.root.join("files");
    let info_dir = location.root.join("info");
    let original_name =
        original.file_name().ok_or_else(|| invalid("cannot trash the filesystem root"))?.to_owned();
    let stored = if location.mount_scoped {
        let base = relative_base(&location.root).ok_or_else(|| invalid("invalid mount trash"))?;
        original.strip_prefix(base).map_err(|_| invalid("source outside trash mount"))?
    } else {
        &original
    };
    let body = format!(
        "{GROUP_HEADER}\nPath={}\nDeletionDate={}\n",
        percent_encode(stored),
        deletion_date()
    );
    let root = location::checked_root(&location.root, current_uid())?;
    let claim_dir = child_directory(&root, c"info", &info_dir)?;
    let target_dir = child_directory(&root, c"files", &files_dir)?;
    let name_raw = name;
    // A worker waiting here has not created a description or moved the source.
    // Revalidate after the parent has granted the mutation, before reserving a name.
    authorize()?;
    if expected.is_some() && observe_source(&parent, name_raw.as_bytes(), &uri)? != identity {
        return Err(VfsError::SourceChanged { uri });
    }
    let claim = claim_name(
        &files_dir,
        &info_dir,
        &target_dir,
        &claim_dir,
        unique_names(&original_name),
        context,
    )?;
    let Claim { name, info_path, info: mut info_file } = claim;
    let claim_identity = observe_source(&info_file, b"", &uri)?;
    let rollback = || rollback_claim(&claim_dir, &info_path, claim_identity);
    // Crash ordering: the info, and its directory entry, are durable before the object
    // moves. A crash after this point leaves an info without an object, which `list`
    // reports; the reverse order would leave an object whose original path is unknown.
    if let Err(error) = info_file.write_all(body.as_bytes()).and_then(|()| info_file.sync_all()) {
        rollback();
        return Err(io_error(error, &info_path));
    }
    if let Err(error) = claim_dir.sync_all() {
        rollback();
        return Err(io_error(error, &info_dir));
    }

    let Some(source_name) = original.file_name() else {
        rollback();
        return Err(invalid("cannot trash the filesystem root"));
    };
    let target = files_dir.join(&name);
    let mut anchors = None;
    let moved = (|| {
        verify_layout(&location.root, &root, &claim_dir, &target_dir, &uri)?;
        if observe_source(
            &claim_dir,
            info_path.file_name().ok_or_else(|| invalid("missing claim name"))?.as_bytes(),
            &uri,
        )? != claim_identity
        {
            return Err(VfsError::SourceChanged { uri: uri.clone() });
        }
        if recorded_source(&parent, &name_raw, &uri)? != original
            || observe_source(&parent, source_name.as_bytes(), &uri)? != identity
        {
            return Err(VfsError::SourceChanged { uri: uri.clone() });
        }
        if expected.is_some() {
            let parent = &parent;
            let pin = &pin;
            anchors = Some([
                observe_source(parent, b"", &uri)?,
                observe_source(&target_dir, b"", &uri)?,
                claim_identity,
            ]);
            if let Some(cx) = context {
                cx.check()?;
            }
            rename_noreplace(parent, OsStr::from_bytes(source_name.as_bytes()), &target_dir, &name)
                .map_err(|error| {
                    checked_source_error(crate::sys::removal::denied(error, pin, &uri), &uri)
                })?;
            // Publication has happened: an uncertain post-observation must retain info
            // and report Published, never pretend that the source stayed untouched.
            match observe_source(&target_dir, name.as_bytes(), &uri) {
                Ok(actual) if actual == identity => Ok(()),
                observation => Err(VfsError::Published {
                    uri: Uri::from_absolute_bytes(target.as_os_str().as_bytes())
                        .map_err(|error| invalid(error.to_string()))?,
                    source: io::Error::other(format!(
                        "checked trash rename published but destination identity is uncertain: {observation:?}"
                    )),
                }),
            }
        } else {
            match rename_noreplace(&parent, source_name, &target_dir, &name) {
                Err(error) if error.raw_os_error() == Some(libc::EXDEV) => {
                    let leaf = valid_object_name(&name)?;
                    fallback_copy(&pin, &target_dir, &leaf, &original, &target, || Ok(()))
                },
                result => result.map_err(|error| io_error(error, &original)),
            }
        }
    })();
    let moved = match moved {
        Err(VfsError::Io { source, .. })
            if expected.is_some() && source.raw_os_error() == Some(libc::EXDEV) =>
        {
            Err(VfsError::Unsupported {
                op: "identity-checked cross-filesystem trash",
                scheme: "file",
            })
        },
        other => other,
    };
    if let Err(error) = settle_claim(moved, rollback) {
        if matches!(error, VfsError::Published { .. }) {
            // A retained copy still needs its description and size cache.
            if let Err(error) = crate::trash_sizes::refresh(&location) {
                tracing::warn!(code = error.code(), "trash size refresh failed");
            }
        }
        return Err(error);
    }
    // The object has moved. A failed directory sync costs only the durability of this last
    // step, and reporting failure here would claim the object is still in place.
    if let Err(error) = target_dir.sync_all().map_err(|e| io_error(e, &files_dir)) {
        tracing::warn!(code = error.code(), "published trash directory sync failed");
    }
    // Refresh the size cache so a directory entry can be shown with its size without
    // walking the tree later (Trash Specification §7). A failure here costs only cache
    // accuracy, never the trashing itself, so it is not reported as an error.
    if let Err(error) = crate::trash_sizes::refresh(&location) {
        tracing::warn!(code = error.code(), "trash size refresh failed");
    }
    Ok(TrashedObject { original, trashed: target, info: info_path, anchors })
}

// Revalidation must never authorize a new descriptor for publication.
// The original files/ handle also serves the post-publication sync.
fn verify_layout(
    path: &Path,
    root: &File,
    info: &File,
    files: &File,
    uri: &Uri,
) -> Result<(), VfsError> {
    let current = location::checked_root(path, current_uid())?;
    if observe_source(&current, b"", uri)? != observe_source(root, b"", uri)?
        || observe_source(root, b"info", uri)? != observe_source(info, b"", uri)?
        || observe_source(root, b"files", uri)? != observe_source(files, b"", uri)?
    {
        return Err(VfsError::SourceChanged { uri: uri.clone() });
    }
    Ok(())
}

#[test]
fn claim_probes_and_rollback_stay_with_the_original_pair() -> Result<(), Box<dyn std::error::Error>>
{
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("trash");
    fs::create_dir(&path)?;
    ensure_layout(&path)?;
    let uri = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
    let root = location::checked_root(&path, current_uid())?;
    let files_dir = path.join("files");
    let info_dir = path.join("info");
    let files = child_directory(&root, c"files", &files_dir)?;
    let info = child_directory(&root, c"info", &info_dir)?;
    verify_layout(&path, &root, &info, &files, &uri)?;
    // A dangling link also occupies a name. The replacement directory is empty.
    std::os::unix::fs::symlink("missing", files_dir.join("item"))?;
    fs::rename(&files_dir, path.join("saved"))?;
    fs::create_dir(&files_dir)?;
    let claim =
        claim_name(&files_dir, &info_dir, &files, &info, unique_names(OsStr::new("item")), None)?;
    assert_eq!(claim.name, OsStr::new("item.1"));
    assert!(
        matches!(
            verify_layout(&path, &root, &info, &files, &uri),
            Err(VfsError::SourceChanged { .. })
        ),
        "replacement payload directory accepted"
    );
    let id = observe_source(&claim.info, b"", &uri)?;
    let old = tmp.path().join("old");
    fs::rename(&path, &old)?;
    fs::create_dir(&path)?;
    ensure_layout(&path)?;
    fs::write(&claim.info_path, b"foreign")?;
    assert!(
        matches!(
            verify_layout(&path, &root, &info, &files, &uri),
            Err(VfsError::SourceChanged { .. })
        ),
        "replacement root accepted"
    );
    remove_claim(&info, &claim.info_path, id)?;
    assert_eq!(fs::read(&claim.info_path)?, b"foreign");
    assert_eq!(fs::read_dir(old.join("info"))?.count(), 0);
    Ok(())
}

#[test]
fn nested_trash_detection_propagates_unresolvable_info() -> Result<(), Box<dyn std::error::Error>> {
    let tmp = tempfile::tempdir()?;
    let file = tmp.path().join("files/sub/file");
    let info = tmp.path().join("info");
    fs::create_dir_all(tmp.path().join("files/sub"))?;
    assert!(!inside_a_trash(&file)?, "missing info was considered a directory");
    std::os::unix::fs::symlink("info", &info)?;
    assert!(inside_a_trash(&file).is_err(), "loop silently treated as a missing info directory");
    fs::remove_file(&info)?;
    fs::create_dir(&info)?;
    assert!(inside_a_trash(&file)?, "nested trash was missed");
    Ok(())
}
