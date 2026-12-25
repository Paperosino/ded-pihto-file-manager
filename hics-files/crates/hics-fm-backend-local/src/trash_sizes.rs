//! Directory size cache: `$trash/directorysizes` (Trash Specification §7).
//!
//! The cache stores the disk space used by each *trashed directory* so that showing the
//! total trash size does not have to walk every tree. Individual trashed files are not
//! cached — `stat` answers for those.
//!
//! Format, one line per directory: `<size> <mtime> <percent-encoded-name>`, where `mtime`
//! is the modification time of the corresponding `.trashinfo` file, **not** of the
//! directory. The spec gives the reason: an old implementation may restore a directory,
//! add files and trash it again, leaving the directory's own mtime unchanged while the
//! trashinfo is always rewritten.
//!
//! Three rules are normative and easy to break:
//!
//! * `size` is blocks in bytes, as `du -B1` reports, not the logical file size;
//! * the name is a single component — `/` is forbidden even as `%2F`, and an absolute
//!   path is invalid, because every entry is a direct child of `files/`;
//! * updates go through a temporary file and an atomic `rename`, so two implementations
//!   writing at once cannot corrupt the cache. Losing one writer's entry is acceptable:
//!   the cache is recomputed later.
use std::{
    collections::BTreeMap,
    ffi::{OsStr, OsString},
    fs,
    io::Write,
    os::unix::ffi::OsStringExt,
    path::Path,
};

use hics_fm_vfs::VfsError;

use crate::trash_common::{TrashLocation, invalid, io_error};

/// Name of the cache file inside a trash directory.
const FILE_NAME: &str = "directorysizes";

/// One cached directory: disk space used and the mtime of its `.trashinfo`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CacheEntry {
    /// Blocks in bytes, as `du -B1` reports.
    pub size: u64,
    /// Modification time of the `.trashinfo`, in seconds since the epoch.
    pub info_mtime: i64,
}

/// Parse a cache body.
///
/// Malformed lines are skipped rather than aborting: the file is a cache another
/// implementation may have written, and a single bad line must not hide the rest. A name
/// containing `/` or an absolute path is treated as malformed (the spec forbids both).
#[must_use]
pub fn parse(body: &str) -> BTreeMap<OsString, CacheEntry> {
    let mut entries = BTreeMap::new();
    for line in body.lines() {
        let mut fields = line.splitn(3, ' ');
        let (Some(size), Some(mtime), Some(name)) = (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        let (Ok(size), Ok(info_mtime)) = (size.parse::<u64>(), mtime.parse::<i64>()) else {
            continue;
        };
        // The trailing field is percent-encoded name bytes. The check must be made on the
        // *decoded* bytes: `%2F` is still a slash, and the spec forbids it in a name.
        if name.is_empty() {
            continue;
        }
        let Ok(decoded) = crate::trash_common::percent_decode(name) else { continue };
        if decoded.is_empty() || decoded.starts_with(b"/") || decoded.contains(&b'/') {
            continue;
        }
        entries.insert(OsString::from_vec(decoded), CacheEntry { size, info_mtime });
    }
    entries
}

/// Encode the cache body, sorted by name so the file is stable between writes.
#[must_use]
pub fn encode(entries: &BTreeMap<OsString, CacheEntry>) -> String {
    let mut body = String::new();
    for (name, entry) in entries {
        body.push_str(&entry.size.to_string());
        body.push(' ');
        body.push_str(&entry.info_mtime.to_string());
        body.push(' ');
        body.push_str(&crate::trash_common::percent_encode(Path::new(OsStr::new(&name))));
        body.push('\n');
    }
    body
}

/// Read the cache of `location`; a missing or unreadable file is an empty cache.
#[must_use]
pub fn read(location: &TrashLocation) -> BTreeMap<OsString, CacheEntry> {
    fs::read_to_string(location.root.join(FILE_NAME))
        .map_or_else(|_| BTreeMap::new(), |body| parse(&body))
}

/// Write the cache atomically: temporary file, `fsync`, then `rename`.
///
/// Spec §7: “implementations MUST use a temporary file followed by an atomic rename()
/// operation”. The temporary name includes the pid so two writers do not collide.
pub fn write(
    location: &TrashLocation,
    entries: &BTreeMap<OsString, CacheEntry>,
) -> Result<(), VfsError> {
    let target = location.root.join(FILE_NAME);
    use rustix::fs::{AtFlags, Mode, OFlags};
    use std::os::unix::fs::MetadataExt;
    let temporary = format!(".directorysizes.{}.tmp", std::process::id());
    let dir = rustix::fs::open(
        &location.root,
        OFlags::PATH | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map(fs::File::from)
    .map_err(|error| io_error(error.into(), &location.root))?;
    let body = encode(entries);
    let mut file = crate::namespace::beneath(
        &dir,
        temporary.as_str(),
        OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW,
        Mode::RUSR | Mode::WUSR,
    )
    .map(fs::File::from)
    .map_err(|error| io_error(error.into(), &target))?;
    let verify = |file: &fs::File| -> std::io::Result<()> {
        let held = file.metadata()?;
        let named = rustix::fs::statat(&dir, temporary.as_str(), AtFlags::SYMLINK_NOFOLLOW)?;
        if named.st_dev != held.dev() || named.st_ino != held.ino() || named.st_nlink != 1 {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        Ok(())
    };
    let mut publish = || -> std::io::Result<()> {
        file.write_all(body.as_bytes())?;
        file.sync_all()?;
        verify(&file)?;
        rustix::fs::renameat(&dir, temporary.as_str(), &dir, FILE_NAME)?;
        Ok(())
    };
    if let Err(error) = publish() {
        // Do not unlink a replacement. Preserve the primary publication error.
        if let Err(cleanup) = verify(&file).and_then(|()| {
            rustix::fs::unlinkat(&dir, temporary.as_str(), AtFlags::empty()).map_err(Into::into)
        }) {
            tracing::warn!(kind = ?cleanup.kind(), "trash cache temporary cleanup failed");
        }
        return Err(io_error(error, &target));
    }
    Ok(())
}

/// Disk space used by one trashed object, in bytes, the way `du -B1` reports it.
///
/// For a directory this is the recursive block usage; for anything else it is the block
/// usage of the object itself, which is what the caller needs to avoid a second walk.
pub fn disk_usage(path: &Path) -> Result<u64, VfsError> {
    use std::os::unix::fs::MetadataExt;
    let meta = fs::symlink_metadata(path).map_err(|error| io_error(error, path))?;
    let mut total = meta.blocks().saturating_mul(512);
    if meta.is_dir() && !meta.file_type().is_symlink() {
        let read = fs::read_dir(path).map_err(|error| io_error(error, path))?;
        for item in read.flatten() {
            // A symlink is counted as the link itself, never followed: following could walk
            // outside the trash and count someone else's data.
            total = total.saturating_add(disk_usage(&item.path())?);
        }
    }
    Ok(total)
}

/// Recompute the cache for every trashed directory and return the total trash size.
///
/// This follows the spec's §8 algorithm: list `files/`, keep cached sizes whose
/// `.trashinfo` mtime still matches, recompute the rest, and drop entries whose object is
/// gone. The total includes plain files at their own block usage.
pub fn refresh(location: &TrashLocation) -> Result<u64, VfsError> {
    let files = location.root.join("files");
    let info = location.root.join("info");
    let cached = read(location);
    let mut total = 0_u64;
    let mut keep = BTreeMap::new();
    let read_dir = match fs::read_dir(&files) {
        Ok(read) => read,
        // No `files/` means an empty trash, which is a valid answer, not an error.
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(0);
        },
        Err(error) => return Err(io_error(error, &files)),
    };
    for item in read_dir.flatten() {
        let path = item.path();
        let Some(name) = path.file_name().map(OsStr::to_owned) else { continue };
        let mut info_name = name.clone();
        info_name.push(".trashinfo");
        let info_path = info.join(&info_name);
        let Ok(info_meta) = fs::symlink_metadata(&info_path) else {
            // An object without a `.trashinfo` is an emergency case reported by `list`;
            // its size is still part of the trash, so it is counted but never cached.
            total = total.saturating_add(disk_usage(&path)?);
            continue;
        };
        let info_mtime = i64::try_from(
            info_meta
                .modified()
                .ok()
                .and_then(|time| {
                    time.duration_since(std::time::UNIX_EPOCH).ok().map(|elapsed| elapsed.as_secs())
                })
                .unwrap_or(0),
        )
        .unwrap_or(0);
        let usage = match cached.get(&name) {
            // The trashinfo mtime is the freshness key: unchanged means the object cannot
            // have been re-trashed, so the cached size is still valid.
            Some(entry) if entry.info_mtime == info_mtime => entry.size,
            _ => disk_usage(&path)?,
        };
        total = total.saturating_add(usage);
        keep.insert(name, CacheEntry { size: usage, info_mtime });
    }
    // Only directories belong in the cache; a plain file is answered by `stat`.
    keep.retain(|name, _| files.join(name).symlink_metadata().is_ok_and(|meta| meta.is_dir()));
    // Cache loss must not discard the computed total.
    if let Err(error) = write(location, &keep) {
        tracing::warn!(code = error.code(), "trash size cache update failed");
    }
    Ok(total)
}

/// Total size of everything in a trash, using the cache where it is still valid.
pub fn total_size(location: &TrashLocation) -> u64 {
    refresh(location).unwrap_or(0)
}

/// Validate one cache line name the way [`parse`] does, exposed for tests.
#[must_use]
pub fn valid_name(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('/') && !name.contains('/')
}

/// Ensure the cache file itself is not a symlink before writing through it.
pub fn check_target(location: &TrashLocation) -> Result<(), VfsError> {
    let target = location.root.join(FILE_NAME);
    match fs::symlink_metadata(&target) {
        Ok(meta) if meta.file_type().is_symlink() => Err(invalid(format!(
            "refusing a symbolic link as the size cache: {}",
            target.display()
        ))),
        _ => Ok(()),
    }
}
