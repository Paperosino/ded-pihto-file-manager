//! Source check for copy.
use super::*;

fn same_file_times(before: &Metadata, after: &Metadata) -> bool {
    before.dev() == after.dev()
        && before.ino() == after.ino()
        && before.size() == after.size()
        && before.mtime() == after.mtime()
        && before.mtime_nsec() == after.mtime_nsec()
}
fn unchanged(before: &Metadata, after: &Metadata) -> bool {
    same_file_times(before, after)
        && before.ctime() == after.ctime()
        && before.ctime_nsec() == after.ctime_nsec()
}
// Apply the same magic-link policy before admission and at revalidation.
// O_PATH keeps a FIFO inert, and NOFOLLOW observes the leaf itself.
pub(super) fn source_metadata(from: &Uri) -> io::Result<Metadata> {
    crate::namespace::entry(from.local_bytes(), libc::O_PATH | libc::O_NOFOLLOW)?.metadata()
}

fn source_path_moved(from: &Uri, expected: &Metadata) -> bool {
    match source_metadata(from) {
        Ok(meta) => meta.dev() != expected.dev() || meta.ino() != expected.ino(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => true,
        Err(_) => false,
    }
}
pub(super) fn source_unchanged(from: &Uri, before: &Metadata, after: &Metadata) -> bool {
    unchanged(before, after) || (same_file_times(before, after) && source_path_moved(from, before))
}
pub(super) fn same_inode(before: &Metadata, synced: &hics_fm_vfs::StatxLike) -> bool {
    synced.local_identity.is_some_and(|id| {
        id.device_major == libc::major(before.dev())
            && id.device_minor == libc::minor(before.dev())
            && id.inode == before.ino()
    })
}

fn same_content_fields(before: &Metadata, synced: &hics_fm_vfs::StatxLike) -> bool {
    same_inode(before, synced)
        && synced.size == Some(before.size())
        && synced.mtime.is_some_and(|time| {
            time.sec == before.mtime() && i64::from(time.nsec) == before.mtime_nsec()
        })
}

fn same_ctime(before: &Metadata, synced: &hics_fm_vfs::StatxLike) -> bool {
    synced.ctime.is_some_and(|time| {
        time.sec == before.ctime() && i64::from(time.nsec) == before.ctime_nsec()
    })
}

// None means the original observation is still the exact baseline. If the
// pinned inode was renamed, retain the post-rename timestamp for later checks.
pub(super) fn reopened_baseline(
    from: &Uri,
    initial: &Metadata,
    synced: &hics_fm_vfs::StatxLike,
    reread: impl FnOnce() -> io::Result<Metadata>,
) -> Result<Option<Metadata>, VfsError> {
    if synced.kind != hics_fm_vfs::EntryKind::File || !same_content_fields(initial, synced) {
        return Err(VfsError::SourceChanged { uri: from.clone() });
    }
    if same_ctime(initial, synced) {
        return Ok(None);
    }
    if synced.ctime.is_some() && !source_path_moved(from, initial) {
        return Err(VfsError::SourceChanged { uri: from.clone() });
    }
    let current = reread().map_err(|error| VfsError::from_io(error, from))?;
    if !source_unchanged(from, initial, &current) {
        return Err(VfsError::SourceChanged { uri: from.clone() });
    }
    Ok(Some(current))
}

/// Whether the pinned inode still matches `before`, observed with a forced statx.
///
/// Falls back to `fstat` when the kernel cannot do a forced stat (an ancient kernel or a
/// filesystem without `statx` support): a weaker check is better than refusing every copy,
/// and `fstat` on our own descriptor is still accurate for changes made on this machine.
pub(super) fn unchanged_strictly(
    fd: i32,
    source: &std::fs::File,
    from: &Uri,
    before: &Metadata,
) -> Result<bool, VfsError> {
    match crate::sys::stat_at(fd, b"", Follow::NoFollow, StatSync::Refresh) {
        Ok(synced) => {
            if !same_content_fields(before, &synced) {
                return Ok(false);
            }
            if same_ctime(before, &synced) {
                return Ok(true);
            }
            // A writer may have restored size and mtime during a pause.
            // Retain the existing distinction between an edit and a moved pin.
            if synced.ctime.is_some() {
                return Ok(source_path_moved(from, before));
            }
            let after = source.metadata().map_err(|error| VfsError::from_io(error, from))?;
            Ok(source_unchanged(from, before, &after))
        },
        Err(_) => {
            Ok(unchanged(before, &source.metadata().map_err(|e| VfsError::from_io(e, from))?))
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn forced_baseline_reuses_only_complete_matching_observations()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("source");
        let from = Uri::from_absolute_bytes(path.as_os_str().as_encoded_bytes())?;
        let file = File::create(path)?;
        let initial = file.metadata()?;
        let mut synced =
            crate::sys::stat_at(file.as_raw_fd(), b"", Follow::NoFollow, StatSync::Refresh)?;
        let redundant = || Err(io::Error::other("unexpected second observation"));
        assert!(
            reopened_baseline(&from, &initial, &synced, redundant)?.is_none(),
            "fresh baseline was not reused"
        );
        synced.kind = hics_fm_vfs::EntryKind::Symlink;
        assert!(
            matches!(
                reopened_baseline(&from, &initial, &synced, redundant),
                Err(VfsError::SourceChanged { .. })
            ),
            "wrong kind accepted despite matching inode and timestamps"
        );
        synced.kind = hics_fm_vfs::EntryKind::File;
        let stamp = synced.ctime.as_mut().ok_or("missing ctime")?;
        stamp.nsec ^= 1;
        assert!(
            matches!(
                reopened_baseline(&from, &initial, &synced, redundant),
                Err(VfsError::SourceChanged { .. })
            ),
            "changed ctime with matching size and mtime accepted"
        );
        synced.ctime = None;
        assert!(
            reopened_baseline(&from, &initial, &synced, || file.metadata())?.is_some(),
            "partial mask reused"
        );
        synced.local_identity = None;
        assert!(
            matches!(
                reopened_baseline(&from, &initial, &synced, redundant),
                Err(VfsError::SourceChanged { .. })
            ),
            "missing identity accepted"
        );
        Ok(())
    }

    #[test]
    fn copy_size_probe_rejects_magic_parent_and_keeps_link_leaf()
    -> Result<(), Box<dyn std::error::Error>> {
        let tmp = tempfile::tempdir()?;
        let leaf = tmp.path().join("link");
        std::os::unix::fs::symlink("missing", &leaf)?;
        let direct = Uri::from_absolute_bytes(leaf.as_os_str().as_encoded_bytes())?;
        assert!(source_metadata(&direct)?.is_symlink(), "leaf must not be dereferenced");
        let held = File::open(tmp.path())?;
        let redirect = format!("/proc/thread-self/fd/{}/link", held.as_raw_fd());
        let uri = Uri::from_absolute_bytes(redirect.as_bytes())?;
        assert_eq!(source_metadata(&uri).err().and_then(|e| e.raw_os_error()), Some(libc::ELOOP));
        Ok(())
    }
}
