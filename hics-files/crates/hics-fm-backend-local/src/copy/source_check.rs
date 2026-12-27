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
            let identity_matches = synced.local_identity.is_none_or(|actual| {
                actual.device_major == libc::major(before.dev())
                    && actual.device_minor == libc::minor(before.dev())
                    && actual.inode == before.ino()
            });
            Ok(identity_matches
                && synced.size == Some(before.size())
                && synced.mtime.is_some_and(|time| {
                    time.sec == before.mtime() && i64::from(time.nsec) == before.mtime_nsec()
                }))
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
