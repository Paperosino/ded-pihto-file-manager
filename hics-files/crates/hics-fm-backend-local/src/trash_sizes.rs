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
    io::{Read, Write},
    os::unix::ffi::OsStringExt,
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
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
        if !valid_bytes(&decoded) {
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
    root(location).ok().and_then(|dir| read_at(&dir).ok()).unwrap_or_default()
}

fn root(location: &TrashLocation) -> std::io::Result<fs::File> {
    crate::namespace::entry(
        location.root.as_os_str().as_bytes(),
        libc::O_PATH | libc::O_DIRECTORY | libc::O_NOFOLLOW,
    )
}

fn read_at(dir: &fs::File) -> std::io::Result<BTreeMap<OsString, CacheEntry>> {
    const LIMIT: u64 = 8 * 1024 * 1024;
    let file = crate::namespace::opened(
        dir,
        c"directorysizes",
        libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_NOCTTY,
        0,
    )?;
    let m = file.metadata()?;
    if !m.is_file() || m.nlink() != 1 || m.len() > LIMIT {
        return Ok(BTreeMap::new());
    }
    let mut body = String::new();
    if file.take(LIMIT + 1).read_to_string(&mut body)? as u64 > LIMIT {
        return Ok(BTreeMap::new());
    }
    Ok(parse(&body))
}

/// Write the cache atomically: temporary file, `fsync`, then `rename`.
///
/// Spec §7: “implementations MUST use a temporary file followed by an atomic rename()
/// operation”. Each publication gets its own random name, including within a single process.
pub fn write(
    location: &TrashLocation,
    entries: &BTreeMap<OsString, CacheEntry>,
) -> Result<(), VfsError> {
    let dir = root(location).map_err(|e| io_error(e, &location.root))?;
    write_at(location, &dir, entries)
}

fn write_at(
    location: &TrashLocation,
    dir: &fs::File,
    entries: &BTreeMap<OsString, CacheEntry>,
) -> Result<(), VfsError> {
    if entries.keys().any(|name| !valid_bytes(name.as_bytes())) {
        return Err(invalid("invalid trash cache component"));
    }
    let target = location.root.join(FILE_NAME);
    use rustix::fs::{AtFlags, Mode, OFlags};
    let nonce = crate::namespace::nonce().map_err(|error| io_error(error, &target))?;
    let temporary = format!(".directorysizes.{:032x}.tmp", u128::from_le_bytes(nonce));
    let body = encode(entries);
    let mode = Mode::RUSR | Mode::WUSR;
    // Keep a slow write or fsync invisible even if the worker is killed without Drop.
    let (mut file, anonymous) =
        match crate::namespace::beneath(dir, ".", OFlags::WRONLY | OFlags::TMPFILE, mode) {
            Ok(fd) => (fs::File::from(fd), true),
            Err(
                rustix::io::Errno::OPNOTSUPP | rustix::io::Errno::INVAL | rustix::io::Errno::ISDIR,
            ) => {
                let fd = crate::namespace::beneath(
                    dir,
                    temporary.as_str(),
                    OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW,
                    mode,
                )
                .map_err(|error| io_error(error.into(), &target))?;
                (fs::File::from(fd), false)
            },
            Err(error) => return Err(io_error(error.into(), &target)),
        };
    let verify = |file: &fs::File| -> std::io::Result<()> {
        let held = file.metadata()?;
        let named = rustix::fs::statat(dir, temporary.as_str(), AtFlags::SYMLINK_NOFOLLOW)?;
        if named.st_dev != held.dev() || named.st_ino != held.ino() || named.st_nlink != 1 {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        Ok(())
    };
    let mut named = !anonymous;
    let mut publish = || -> std::io::Result<()> {
        crate::mounted_read::reclaim::cache(&temporary, dir, &file)?;
        file.write_all(body.as_bytes())?;
        file.sync_all()?;
        if anonymous {
            rustix::fs::linkat(&file, "", dir, temporary.as_str(), AtFlags::EMPTY_PATH)?;
            named = true;
        }
        verify(&file)?;
        rustix::fs::renameat(dir, temporary.as_str(), dir, FILE_NAME)?;
        Ok(())
    };
    let published = publish();
    if let Err(error) = crate::mounted_read::reclaim::release() {
        tracing::warn!(kind=?error.kind(), "trash cache recovery channel failed");
    }
    if let Err(error) = published {
        if !named {
            return Err(io_error(error, &target));
        }
        // Do not unlink a replacement. Preserve the primary publication error.
        if let Err(cleanup) = verify(&file).and_then(|()| {
            rustix::fs::unlinkat(dir, temporary.as_str(), AtFlags::empty()).map_err(Into::into)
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
    let pin = crate::namespace::entry(
        path.as_os_str().as_encoded_bytes(),
        libc::O_PATH | libc::O_NOFOLLOW,
    )
    .map_err(|e| io_error(e, path))?;
    crate::trash_common::usage(&pin, path, 128)
}

/// Sum all selected roots or propagate the first failure without exposing a partial size.
pub fn refresh_all(roots: &[TrashLocation]) -> Result<u64, VfsError> {
    roots.iter().try_fold(0_u64, |sum, loc| refresh(loc).map(|n| sum.saturating_add(n)))
}

/// Recompute the cache for every trashed directory and return the total trash size.
///
/// This follows the spec's §8 algorithm: list `files/`, keep cached sizes whose
/// `.trashinfo` mtime still matches, recompute the rest, and drop entries whose object is
/// gone. The total includes plain files at their own block usage.
pub fn refresh(location: &TrashLocation) -> Result<u64, VfsError> {
    let files = location.root.join("files");
    let info = location.root.join("info");
    let dir = match root(location) {
        Ok(dir) => dir,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(io_error(e, &location.root)),
    };
    let child_dir = |name: &std::ffi::CStr, path: &Path| match crate::namespace::opened(
        &dir,
        name,
        libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_PATH,
        0,
    ) {
        Ok(fd) => Ok(Some(fd)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(io_error(e, path)),
    };
    let Some(data) = child_dir(c"files", &files)? else { return Ok(0) };
    let descriptions = child_dir(c"info", &info)?;
    let cached = read_at(&dir).unwrap_or_default();
    let mut total = 0_u64;
    let mut keep = BTreeMap::new();
    for row in crate::trash_common::children(&data, &files)? {
        let row = row.map_err(|e| io_error(e.into(), &files))?;
        let leaf = row.file_name();
        if matches!(leaf.to_bytes(), b"." | b"..") {
            continue;
        }
        let pin = crate::trash_common::pin_child(&data, leaf, &files)?;
        let metadata = pin.metadata().map_err(|e| io_error(e, &files))?;
        if !metadata.is_dir() {
            total = total.saturating_add(metadata.blocks().saturating_mul(512));
            continue;
        }
        let name = OsStr::from_bytes(leaf.to_bytes());
        let mut description = name.to_owned();
        description.push(".trashinfo");
        // Missing or unverifiable descriptions still count, but cannot authorize a cache hit.
        let mtime = descriptions
            .as_ref()
            .and_then(|fd| {
                rustix::fs::statat(
                    fd,
                    description.as_os_str(),
                    rustix::fs::AtFlags::SYMLINK_NOFOLLOW,
                )
                .ok()
            })
            .filter(|m| {
                rustix::fs::FileType::from_raw_mode(m.st_mode) == rustix::fs::FileType::RegularFile
                    && m.st_nlink == 1
            })
            .map(|m| m.st_mtime);
        let hit = cached.get(name).filter(|entry| Some(entry.info_mtime) == mtime);
        let size = match hit {
            Some(entry) => entry.size,
            None => crate::trash_common::usage(&pin, &files, 128)?,
        };
        total = total.saturating_add(size);
        if let Some(info_mtime) = mtime {
            keep.insert(name.to_owned(), CacheEntry { size, info_mtime });
        }
    }
    // Cache loss must not discard the computed total.
    if let Err(error) = write_at(location, &dir, &keep) {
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
    valid_bytes(name.as_bytes())
}

fn valid_bytes(name: &[u8]) -> bool {
    !matches!(name, b"" | b"." | b"..") && !name.contains(&b'/') && !name.contains(&0)
}

/// Ensure the cache file itself is not a symlink before writing through it.
pub fn check_target(location: &TrashLocation) -> Result<(), VfsError> {
    let target = location.root.join(FILE_NAME);
    let dir = root(location).map_err(|error| io_error(error, &location.root))?;
    match crate::namespace::opened(&dir, c"directorysizes", libc::O_PATH | libc::O_NOFOLLOW, 0)
        .and_then(|file| file.metadata())
    {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(io_error(error, &target)),
        Ok(meta) if meta.file_type().is_symlink() => Err(invalid(format!(
            "refusing a symbolic link as the size cache: {}",
            target.display()
        ))),
        _ => Ok(()),
    }
}
