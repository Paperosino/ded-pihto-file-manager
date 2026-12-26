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
fn source_path_moved(from: &Uri, expected: &Metadata) -> bool {
    let path = Path::new(std::ffi::OsStr::from_bytes(from.local_bytes()));
    match std::fs::symlink_metadata(path) {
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
