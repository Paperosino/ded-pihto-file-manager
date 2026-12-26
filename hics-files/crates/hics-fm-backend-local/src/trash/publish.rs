use super::*;

pub(super) fn trash_impl(
    original: &Path,
    expected: Option<LocalIdentity>,
    context: Option<&hics_fm_vfs::OpContext>,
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
    if inside_a_trash(&original) {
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
    let claim_dir = crate::namespace::entry(
        info_dir.as_os_str().as_encoded_bytes(),
        libc::O_DIRECTORY | libc::O_NOFOLLOW,
    )
    .map_err(|error| io_error(error, &info_dir))?;
    let name_raw = name;
    let claim =
        claim_name(&files_dir, &info_dir, &claim_dir, unique_names(&original_name), context)?;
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
        let target_dir = trash_directory(&files_dir)?;
        let current_info = trash_directory(&info_dir)?;
        if observe_source(&current_info, b"", &uri)? != observe_source(&claim_dir, b"", &uri)?
            || observe_source(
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
    if let Err(error) = sync_directory(&files_dir) {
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
