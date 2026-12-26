//! The Trash specification treats an object without a corresponding info file
//! as an emergency. Conversely, a crash may leave metadata with no object to
//! restore. Report both cases without guessing destinations or deleting records.
//!
//! freedesktop.org Trash specification 1.0
//! (<https://specifications.freedesktop.org/trash/1.0/>) for the local backend.
//!
//! Layout per spec:
//! * home trash: `$XDG_DATA_HOME/Trash/{files,info}` (falls back to `~/.local/share`);
//! * removable volumes: `<mount>/.Trash/$uid/{files,info}` when `.Trash` exists there and
//!   passes the spec's checks, or `<mount>/.Trash-$uid/{files,info}` otherwise;
//! * every trashed object is one `.trashinfo` file: `[Trash Info]`, `Path=` (the original
//!   path, percent-encoded bytes) and `DeletionDate=` in local time.
//!
//! What this module deliberately does **not** do: it never guesses an original path,
//! never moves a file back from an unparsable `.trashinfo`, and never deletes a
//! `.trashinfo` it could not read. Restoration is a namespace rename performed by the
//! caller with the path parsed here.
//!
//! Every name handled here is an [`OsString`]: `files/<name>` bytes are kept exactly as
//! the kernel reports them, so an object whose name is not valid UTF-8 can be listed,
//! restored and purged like any other. Callers must address an entry by its position in
//! the listing or by its raw bytes ([`index_of`]), never by a display string.
use hics_fm_core::Uri;
use hics_fm_vfs::{EntryKind, Follow, LocalIdentity, StatSync, VfsError};
use std::{
    collections::hash_map::DefaultHasher,
    ffi::{CStr, CString, OsStr, OsString},
    fs::{self, File},
    hash::{Hash, Hasher},
    io::{self, Read, Write},
    os::fd::AsRawFd,
    os::unix::ffi::{OsStrExt, OsStringExt},
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Component, Path, PathBuf},
};

/// `[Trash Info]`, the mandatory first line of every `.trashinfo`
/// (<https://specifications.freedesktop.org/trash/1.0/#contents-of-a-trash-directory>).
const GROUP_HEADER: &str = "[Trash Info]";

/// Longest `.trashinfo` body accepted from another application.
const MAX_INFO_BYTES: u64 = 64 * 1024;

pub use crate::trash_common::TrashLocation;
use crate::trash_common::children;
pub(crate) use crate::trash_common::{invalid, io_error, percent_decode, percent_encode};
pub use hics_fm_vfs::TrashEntry;

/// Result of moving one object into the trash.
#[derive(Debug, Clone)]
pub struct TrashedObject {
    /// Original absolute path (kept exactly; never decoded lossily).
    pub original: PathBuf,
    /// Where the object now lives inside `files/`.
    pub trashed: PathBuf,
    /// Original parent, trash payload parent and claimed description, in that order.
    pub anchors: Option<[LocalIdentity; 3]>,
    /// Description paired with the published payload.
    pub info: PathBuf,
}

/// Validate decoded bytes before resolving an optional, explicitly known base.
/// Trash spec 1.0 §6 uses XDG_DATA_HOME for home trash and the mount topdir for
/// per-mount trash. Parent components are forbidden even when percent-encoded.
fn recorded_path_with_base(bytes: Vec<u8>, base: Option<&Path>) -> Result<PathBuf, VfsError> {
    if bytes.is_empty() || bytes.contains(&0) {
        return Err(invalid(".trashinfo Path is empty or contains NUL"));
    }
    let path = PathBuf::from(OsString::from_vec(bytes));
    if path.components().any(|part| part == Component::ParentDir) {
        return Err(invalid(".trashinfo Path must not contain '..'"));
    }
    if path.is_absolute() {
        return Ok(path);
    }
    let base = base.ok_or_else(|| invalid("relative .trashinfo Path has no known base"))?;
    if !base.is_absolute()
        || base.as_os_str().as_bytes().contains(&0)
        || base.components().any(|part| part == Component::ParentDir)
    {
        return Err(invalid(".trashinfo base must be absolute and contain no '..'"));
    }
    if path.file_name().is_none() {
        return Err(invalid(".trashinfo Path must name an object"));
    }
    Ok(base.join(path))
}

#[cfg(test)]
fn recorded_path(bytes: Vec<u8>) -> Result<PathBuf, VfsError> {
    recorded_path_with_base(bytes, None)
}

/// Resolve relative Paths only for a known home trash or a verified mount layout.
/// Merely naming a directory `.Trash-UID` does not make its parent a mount topdir.
fn relative_base(root: &Path) -> Option<PathBuf> {
    let uid = current_uid();
    if home_trash().as_deref() == Some(root) && usable_existing_trash(root, uid) {
        return data_home().filter(|base| base.is_absolute());
    }
    let topdir = if root.file_name()? == OsStr::new(&format!(".Trash-{uid}")) {
        root.parent()?
    } else if root.file_name()? == OsStr::new(&uid.to_string())
        && root.parent()?.file_name()? == ".Trash"
        && topdir_trash_passes(root.parent()?, uid)
    {
        root.parent()?.parent()?
    } else {
        return None;
    };
    if !usable_existing_trash(root, uid) || mount_point_of(root).as_deref() != Some(topdir) {
        return None;
    }
    Some(topdir.to_path_buf())
}

/// Move one name without ever replacing an existing destination.
///
/// Both FDs are owned live directories and both names are NUL-terminated single
/// components, so the kernel decides the collision atomically: an existing destination is
/// `EEXIST`, never overwritten. A pre-check cannot do this — the object that appears
/// between the check and the rename would be destroyed by a plain `rename(2)`.
fn rename_noreplace(from_dir: &File, from: &OsStr, to_dir: &File, to: &OsStr) -> io::Result<()> {
    let from =
        CString::new(from.as_bytes()).map_err(|_| io::Error::from_raw_os_error(libc::EINVAL))?;
    let to = CString::new(to.as_bytes()).map_err(|_| io::Error::from_raw_os_error(libc::EINVAL))?;
    // SAFETY: both FDs are owned live directories and both names are NUL-terminated single
    // components. The kernel performs the existence test and the move as one step.
    let status = crate::linux::rename(
        from_dir.as_raw_fd(),
        &from,
        to_dir.as_raw_fd(),
        &to,
        libc::RENAME_NOREPLACE,
    );
    if status == 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    match error.raw_os_error() {
        // The destination really is occupied: the caller reports "occupied" and offers an
        // alternative.
        Some(libc::EEXIST) => Err(io::Error::from_raw_os_error(libc::EEXIST)),
        // A kernel or filesystem without `RENAME_NOREPLACE`: a plain rename would be a
        // silent overwrite, so this is reported as unsupported instead of downgraded.
        Some(libc::ENOSYS | libc::EINVAL | libc::EOPNOTSUPP) => {
            let details = format!("atomic rename without replacement is unsupported here: {error}");
            Err(io::Error::new(io::ErrorKind::Unsupported, details))
        },
        _ => Err(error),
    }
}

/// Open a directory that will be the base of a namespace operation.
///
/// The descriptor pins the directory itself, so renaming its pathname cannot redirect
/// the operation.
#[must_use = "check the directory descriptor before accessing its children"]
fn open_directory(path: &Path) -> Result<File, VfsError> {
    crate::namespace::entry(path.as_os_str().as_encoded_bytes(), libc::O_PATH | libc::O_DIRECTORY)
        .map_err(|error| io_error(error, path))
}

/// Sync a directory so the entries created in it survive a crash.
fn sync_directory(dir: &Path) -> Result<(), VfsError> {
    // An `O_PATH` descriptor cannot be synced, so this opens read-only instead.
    let handle = crate::namespace::entry(dir.as_os_str().as_encoded_bytes(), libc::O_DIRECTORY)
        .map_err(|error| io_error(error, dir))?;
    handle.sync_all().map_err(|error| io_error(error, dir))
}

#[path = "trash/location.rs"]
mod location;
#[path = "trash/tree.rs"]
pub(crate) mod tree;
pub use location::*;
/// Make a path absolute without touching the filesystem; `.` and `..` are resolved the
/// way the kernel resolves them, so `/proc/mounts` prefixes compare byte-wise.
fn absolute_lexical(path: &Path) -> Option<PathBuf> {
    // Core paths never resolve relative to the process CWD; callers must pass an
    // absolute path (REQ-ENG-034).
    let absolute = if path.is_absolute() { path } else { return None };
    let mut parts: Vec<&OsStr> = Vec::new();
    for part in absolute.components() {
        match part {
            Component::RootDir => parts.clear(),
            Component::CurDir => {},
            Component::ParentDir => {
                parts.pop();
            },
            Component::Normal(name) => parts.push(name),
            Component::Prefix(_) => return None,
        }
    }
    let mut out = PathBuf::from("/");
    for part in parts {
        out.push(part);
    }
    Some(out)
}

/// Undo the octal escapes `/proc/mounts` uses for space, tab, newline and backslash
/// (`\040`, `\011`, `\012`, `\134`).
fn unescape_mount_path(field: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(field.len());
    let mut index = 0;
    while index < field.len() {
        let escape = field
            .get(index..index + 4)
            .filter(|slice| slice.first() == Some(&b'\\'))
            .and_then(|slice| slice.get(1..))
            .and_then(|digits| std::str::from_utf8(digits).ok())
            .and_then(|digits| u8::from_str_radix(digits, 8).ok());
        match escape {
            Some(byte) => {
                out.push(byte);
                index += 4;
            },
            None => {
                // `get` keeps even this branch free of indexing panics.
                out.extend(field.get(index..index + 1).unwrap_or_default());
                index += 1;
            },
        }
    }
    out
}

/// Local time formatting required by the spec: `YYYY-MM-DDThh:mm:ss`.
///
/// Spec: “The key “DeletionDate” contains the date and time when the file/directory was
/// trashed. The date and time are to be in the YYYY-MM-DDThh:mm:ss format (see RFC 3339).
/// The time zone should be the user's (or filesystem's) local time.”
fn deletion_date() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|d| libc::time_t::try_from(d.as_secs()).ok());
    let Some(t) = now.and_then(crate::linux::local_calendar) else {
        return "1970-01-01T00:00:00".into();
    };
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        t.year, t.month, t.day, t.hour, t.minute, t.second
    )
}

/// Parse a `.trashinfo` body.
///
/// Spec: “Its first line must be [Trash Info].” … “The implementation MUST ignore any
/// other lines in this file, except the first line (must be [Trash Info]) and these two
/// key/value pairs. If a string that starts with “Path=” or “DeletionDate=” occurs
/// several times, the first occurence is to be used.”
///
/// A missing `Path`, a relative `Path` and a `Path` containing `..` are rejected; unknown
/// keys are ignored, as the spec allows. Use [`parse_info_with_base`] when the
/// originating trash location has been verified.
pub fn parse_info(body: &str) -> Result<(PathBuf, String), VfsError> {
    parse_info_at(body, None)
}

/// Parse with a caller-verified base (XDG_DATA_HOME or the mount topdir), never the
/// `info/` directory or the parent of `.Trash/UID`. No filesystem mutation occurs.
pub fn parse_info_with_base(body: &str, base: &Path) -> Result<(PathBuf, String), VfsError> {
    parse_info_at(body, Some(base))
}

fn parse_info_at(body: &str, base: Option<&Path>) -> Result<(PathBuf, String), VfsError> {
    let mut path: Option<Vec<u8>> = None;
    let mut date: Option<String> = None;
    let mut lines = body.lines();
    if lines.next() != Some(GROUP_HEADER) {
        return Err(invalid("invalid first line of .trashinfo"));
    }
    for line in lines {
        let Some((key, value)) = line.split_once('=') else { continue };
        match key.trim() {
            // Only the first occurrence counts; a later one cannot override it.
            "Path" if path.is_none() => path = Some(percent_decode(value.trim())?),
            "DeletionDate" if date.is_none() => date = Some(value.trim().to_owned()),
            _ => {},
        }
    }
    let path = path.ok_or_else(|| invalid(".trashinfo has no Path entry"))?;
    Ok((recorded_path_with_base(path, base)?, date.unwrap_or_default()))
}

fn trash_directory(path: &Path) -> Result<File, VfsError> {
    crate::namespace::entry(
        path.as_os_str().as_encoded_bytes(),
        libc::O_PATH | libc::O_DIRECTORY | libc::O_NOFOLLOW,
    )
    .map_err(|error| io_error(error, path))
}

fn open_info(dir: &File, path: &Path) -> Result<File, VfsError> {
    let name = path.file_name().ok_or_else(|| invalid("missing trashinfo name"))?;
    crate::namespace::beneath(
        dir,
        name,
        rustix::fs::OFlags::RDONLY | rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK,
        rustix::fs::Mode::empty(),
    )
    .map(File::from)
    .map_err(|error| io_error(error.into(), path))
}

#[cfg(test)]
fn read_info_checked(info_path: &Path, base: Option<&Path>) -> Result<(PathBuf, String), VfsError> {
    let dir = trash_directory(info_path.parent().ok_or_else(|| invalid("missing info parent"))?)?;
    read_record(&open_info(&dir, info_path)?, info_path, base).map(|r| (r.original, r.date))
}

struct Record {
    original: PathBuf,
    date: String,
    identity: (u64, u64),
}

fn read_record(file: &File, info_path: &Path, base: Option<&Path>) -> Result<Record, VfsError> {
    let meta = file.metadata().map_err(|error| io_error(error, info_path))?;
    if !meta.is_file() {
        // Includes a FIFO, whose `open` above must not block waiting for a writer.
        return Err(invalid("refusing a non-regular .trashinfo"));
    }
    if meta.nlink() > 1 {
        // A hardlink would let purge() unlink a file outside the trash after the object.
        return Err(invalid("refusing a multiply-linked .trashinfo"));
    }
    if meta.len() > MAX_INFO_BYTES {
        return Err(invalid("refusing an oversized .trashinfo"));
    }
    let body = read_info_body(file, info_path)?;
    let (original, date) = parse_info_at(&body, base)?;
    Ok(Record { original, date, identity: (meta.dev(), meta.ino()) })
}

/// Metadata is only a precheck: another writer can grow this same inode afterward.
fn read_info_body(file: &File, info_path: &Path) -> Result<String, VfsError> {
    let mut body = Vec::new();
    file.take(MAX_INFO_BYTES + 1)
        .read_to_end(&mut body)
        .map_err(|error| io_error(error, info_path))?;
    if body.len() as u64 > MAX_INFO_BYTES {
        return Err(invalid("refusing an oversized .trashinfo"));
    }
    String::from_utf8(body)
        .map_err(|error| io_error(io::Error::new(io::ErrorKind::InvalidData, error), info_path))
}

/// The `.trashinfo` suffix as bytes, so names never pass through text.
const INFO_SUFFIX: &[u8] = b".trashinfo";

fn optional_directory(path: &Path) -> Result<Option<File>, VfsError> {
    match trash_directory(path) {
        Ok(dir) => Ok(Some(dir)),
        Err(VfsError::NotFound { .. }) => Ok(None),
        Err(error) => Err(error),
    }
}

/// List a trash directory. Unreadable or malformed entries are reported, not skipped:
/// a silent skip would hide files the user cannot restore.
///
/// Names are [`OsString`]s holding the exact bytes of `info/<name>.trashinfo` minus the
/// suffix. A name that is not valid UTF-8 is listed like any other, because the spec
/// stores “the sequence of bytes produced by the file system” and nothing here converts a
/// name to text. The result order is stable (newest first, then by raw name), so a caller
/// that re-lists gets the same positions for the same entries.
pub fn list(location: &TrashLocation) -> Result<(Vec<TrashEntry>, Vec<String>), VfsError> {
    let base = relative_base(&location.root);
    let info_dir = location.root.join("info");
    let files_dir = location.root.join("files");
    let mut entries = Vec::new();
    let mut problems = Vec::new();
    let files = optional_directory(&files_dir)?;
    let info = optional_directory(&info_dir)?;
    if let Some(dir) = files.as_ref() {
        report_orphaned_objects(dir, &files_dir, info.as_ref(), &mut problems)?;
    }
    let Some(parent) = info else { return Ok((entries, problems)) };
    for item in children(&parent, &info_dir)? {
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
) -> Result<(), VfsError> {
    for item in children(dir, files_dir)? {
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

/// Generate only as many candidates as needed. The storage name is opaque:
/// the original byte path is preserved in the description, even at NAME_MAX.
fn unique_names(original: &OsStr) -> impl Iterator<Item = OsString> + '_ {
    let bytes = original.as_bytes();
    let split =
        bytes.iter().rposition(|b| *b == b'.').filter(|dot| *dot > 0).unwrap_or(bytes.len());
    let (stem, extension) = bytes.split_at(split);
    let mut hasher = DefaultHasher::new();
    original.hash(&mut hasher);
    let digest = hasher.finish();
    (0..=10_000u32).map(move |counter| {
        let suffix = if counter == 0 { String::new() } else { format!(".{counter}") };
        if bytes.len() + suffix.len() + INFO_SUFFIX.len() > 255 {
            return OsString::from(format!("hics-{digest:016x}{suffix}"));
        }
        OsString::from_vec([stem, suffix.as_bytes(), extension].concat())
    })
}

/// One object name claimed by an already created `info/<name>.trashinfo`.
struct Claim {
    name: OsString,
    info_path: PathBuf,
    info: File,
}

/// Claim a free name by creating its `.trashinfo` with `O_EXCL`.
///
/// Spec: “the implementation MUST create the corresponding file in $trash/info first.
/// Moreover, it MUST try to do this in an atomic fashion, so that if two processes try to
/// trash files with the same filename this will result in two different trash files. On
/// Unix-line systems this is done by generating a filename, and then opening with
/// `O_EXCL`.” The kernel decides, so a name another process just claimed is skipped.
fn claim_name(
    files_dir: &Path,
    info_dir: &Path,
    directory: &File,
    candidates: impl Iterator<Item = OsString>,
    context: Option<&hics_fm_vfs::OpContext>,
) -> Result<Claim, VfsError> {
    let mut last_error = None;
    for name in candidates {
        if let Some(cx) = context {
            cx.check()?;
        }
        let target = files_dir.join(&name);
        match target.symlink_metadata() {
            Ok(_) => continue,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {},
            Err(error) => return Err(io_error(error, &target)),
        }
        let mut info_name = name.clone();
        info_name.push(OsStr::from_bytes(INFO_SUFFIX));
        let info_path = info_dir.join(&info_name);
        use rustix::fs::{Mode, OFlags};
        let info = match crate::namespace::beneath(
            directory,
            &info_name,
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        )
        .map_err(io::Error::from)
        {
            Ok(fd) => File::from(fd),
            // Lost the claim to another process: try the next candidate name.
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                last_error = Some(error);
                continue;
            },
            Err(error) => return Err(io_error(error, &info_path)),
        };
        return Ok(Claim { name, info_path, info });
    }
    Err(match last_error {
        Some(error) => io_error(error, info_dir),
        None => invalid("no free name for the trashed object: every candidate is taken"),
    })
}

/// Whether `path` is already inside a trash directory (`<root>/files/<name>`).
fn inside_a_trash(path: &Path) -> bool {
    path.ancestors().any(|ancestor| {
        ancestor.file_name().is_some_and(|name| name == "files")
            && ancestor.parent().is_some_and(|parent| parent.join("info").is_dir())
    })
}

/// Move one object into the trash and write its `.trashinfo`.
///
/// Spec: “When trashing a file or directory, the implementation MUST create the
/// corresponding file in $trash/info first. Moreover, it MUST try to do this in an atomic
/// fashion, so that if two processes try to trash files with the same filename this will
/// result in two different trash files. On Unix-line systems this is done by generating a
/// filename, and then opening with O_EXCL.”
///
/// The `.trashinfo` is created with `O_EXCL` before the object moves, so a crash can
/// leave an info file without an object but never an orphaned object; such an entry is
/// reported by [`list`] instead of being guessed at.
pub fn trash(original: &Path) -> Result<TrashedObject, VfsError> {
    trash_impl(original, None, None)
}

/// Trash only a freshly observed match of the caller's captured no-follow identity.
/// The source inode and parent stay pinned throughout. The final name check precedes
/// `renameat2`; Linux provides no atomic inode-conditional rename, so a concurrent
/// replacement in that syscall gap can still move another object. Identity is not a
/// content snapshot. Cross-filesystem pathname copying is refused in this mode.
pub fn trash_checked(original: &Path, expected: LocalIdentity) -> Result<TrashedObject, VfsError> {
    trash_impl(original, Some(expected), None)
}

/// The operation remains cancellable up to the final rename. After publication
/// the receipt must describe the actual result even if cancellation arrives.
pub fn trash_with_context(
    original: &Path,
    expected: LocalIdentity,
    context: &hics_fm_vfs::OpContext,
) -> Result<TrashedObject, VfsError> {
    trash_impl(original, Some(expected), Some(context))
}

fn checked_source_error(error: VfsError, uri: &Uri) -> VfsError {
    match error {
        VfsError::NotFound { .. } => VfsError::SourceChanged { uri: uri.clone() },
        VfsError::Io { source, .. } if source.raw_os_error() == Some(libc::ENOTDIR) => {
            VfsError::SourceChanged { uri: uri.clone() }
        },
        other => other,
    }
}

fn observe_source(dir: &File, name: &[u8], uri: &Uri) -> Result<LocalIdentity, VfsError> {
    crate::sys::stat_at(dir.as_raw_fd(), name, Follow::NoFollow, StatSync::Refresh)
        .map_err(|error| checked_source_error(VfsError::from_io(error, uri), uri))?
        .local_identity
        .ok_or_else(|| VfsError::SourceChanged { uri: uri.clone() })
}

fn trash_impl(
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

/// A failed fallback and a failed rename have exactly one rollback owner.
fn settle_claim(result: Result<(), VfsError>, rollback: impl FnOnce()) -> Result<(), VfsError> {
    if matches!(&result, Err(error) if !matches!(error, VfsError::Published { .. })) {
        rollback();
    }
    result
}

/// Use the original directory and the identity of the still-open description.
fn rollback_claim(claim_dir: &File, info_path: &Path, claim_identity: LocalIdentity) {
    if let Err(error) = remove_claim(claim_dir, info_path, claim_identity) {
        // Preserve the original operation error. Never log the user's file name.
        tracing::warn!(code = error.code(), "trash claim rollback failed");
    }
}

fn remove_claim(
    claim_dir: &File,
    info_path: &Path,
    claim_identity: LocalIdentity,
) -> Result<(), VfsError> {
    let name = info_path.file_name().ok_or_else(|| invalid("missing claim name"))?;
    let uri = Uri::from_absolute_bytes(info_path.as_os_str().as_bytes())
        .map_err(|e| invalid(e.to_string()))?;
    // Linux has no inode-conditional unlink. Refuse an observed replacement.
    if observe_source(claim_dir, name.as_bytes(), &uri)? != claim_identity {
        return Err(VfsError::SourceChanged { uri });
    }
    let name = CString::new(name.as_bytes()).map_err(|_| invalid("invalid claim name"))?;
    unlink_at(claim_dir, &name, info_path)?;
    claim_dir.sync_all().map_err(|error| io_error(error, info_path))
}

/// Run fallback fixtures through the same settlement and identity check as trash_impl.
#[cfg(test)]
fn copy_into_trash(
    original: &Path,
    target: &Path,
    info_path: &Path,
    info_dir: &Path,
) -> Result<(), VfsError> {
    let dir = open_directory(info_dir)?;
    let info = File::open(info_path).map_err(|e| io_error(e, info_path))?;
    let uri = Uri::from_absolute_bytes(info_path.as_os_str().as_bytes())
        .map_err(|e| invalid(e.to_string()))?;
    let identity = observe_source(&info, b"", &uri)?;
    settle_claim(copy_into_trash_with(original, target, || Ok(())), || {
        rollback_claim(&dir, info_path, identity)
    })
}

/// Derive Path= from the pinned parent. Never resolve the final symlink.
/// A detached or renamed directory must not produce an unusable restore path.
fn recorded_source(parent: &File, leaf: &std::ffi::CStr, uri: &Uri) -> Result<PathBuf, VfsError> {
    let path = crate::namespace::ProcPin::new(parent)
        .and_then(|pin| pin.path())
        .map_err(|e| VfsError::from_io(e, uri))?;
    let reopened = crate::namespace::open(path.as_os_str().as_bytes(), uri)
        .map_err(|e| checked_source_error(e, uri))?;
    if observe_source(&reopened, b"", uri)? != observe_source(parent, b"", uri)? {
        return Err(VfsError::SourceChanged { uri: uri.clone() });
    }
    Ok(path.join(OsStr::from_bytes(leaf.to_bytes())))
}

/// Read the original path recorded for a trashed object.
pub fn original_path_of(entry: &TrashEntry) -> Result<PathBuf, VfsError> {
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
    Ok(record.original)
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
    if check.is_some() {
        if let Some((_, cx)) = check {
            if let Some((uri, expected)) = &cx.destination_guard {
                let actual = observe_source(&destination_dir, b"", uri)?;
                if !expected.matches_observation(actual) {
                    return Err(VfsError::DestinationChanged { uri: uri.clone() });
                }
            }
        }
    }
    verify_pair(entry, files_dir, check.is_some())?;
    let files_dir = trash_directory(files_dir)?;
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

fn verify_pair(entry: &TrashEntry, files_dir: &Path, require_owned: bool) -> Result<(), VfsError> {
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
    original_path_of(entry)?;
    removable_info(entry)?;
    Ok(())
}

/// Permanently delete a trashed object and its `.trashinfo`.
///
/// This is the explicit "empty trash" path (REQ-OPS-064): callers must confirm it and
/// must never bind it to the plain Delete key.
pub fn purge(entry: &TrashEntry) -> Result<(), VfsError> {
    purge_checked(entry, None)
}

/// Confirm both names before touching the payload. A stale record must not
/// remove a later object that reused its basename.
pub(crate) fn purge_checked(
    entry: &TrashEntry,
    expected: Option<LocalIdentity>,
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
    verify_pair(entry, files_dir, expected.is_some())?;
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
    if observed.kind == EntryKind::Directory {
        crate::sys::removal::purge_directory(&files_dir, &name, &selected)
            .map_err(|source| VfsError::Published { uri: uri.clone(), source })?;
    } else {
        crate::sys::removal::verify_purge_target(&files_dir, &name, &selected)
            .map_err(|error| io_error(error, &entry.object_path))?;
        unlink_at(&files_dir, &name, &entry.object_path)?;
    }
    remove_info(entry).map_err(|error| VfsError::Published { uri, source: io::Error::other(error) })
}

/// The entry's raw name as a single, non-special path component.
///
/// An empty name, `.` and `..` would make the trash root itself the operand; a `/` or NUL
/// would address something outside `files/`. Such an entry is refused before any delete.
fn valid_object_name(name: &OsStr) -> Result<CString, VfsError> {
    let bytes = name.as_bytes();
    check_object_name(name, bytes)?;
    CString::new(bytes.to_vec()).map_err(|_| invalid("invalid object name"))
}

/// Shared name rules for every operation that addresses a trashed object.
fn check_object_name(name: &OsStr, bytes: &[u8]) -> Result<(), VfsError> {
    if bytes.is_empty() || bytes == b"." || bytes == b".." {
        return Err(invalid(format!("refusing to use {name:?}: not an object name")));
    }
    if bytes.contains(&b'/') || bytes.contains(&0) {
        return Err(invalid(format!("refusing to use {name:?}: not a single path component")));
    }
    Ok(())
}

/// `unlinkat(dirfd, name, 0)` — removes the entry itself, never a symlink target.
fn unlink_at(dir: &File, name: &CStr, uri_hint: &Path) -> Result<(), VfsError> {
    // SAFETY: live directory descriptor and a NUL-terminated single-component name.
    let status = crate::linux::unlink(dir.as_raw_fd(), name);
    if status != 0 {
        return Err(io_error(io::Error::last_os_error(), uri_hint));
    }
    Ok(())
}

/// Handle used to keep the trash directories alive while a restore runs.
pub fn open_dir(path: &Path) -> Result<File, VfsError> {
    crate::namespace::entry(path.as_os_str().as_encoded_bytes(), libc::O_PATH | libc::O_DIRECTORY)
        .map_err(|error| io_error(error, path))
}

#[cfg(test)]
#[path = "trash/fallback_copy_tests.rs"]
mod fallback_copy_tests;

#[cfg(test)]
#[path = "trash/info_bounds_tests.rs"]
mod info_bounds_tests;

#[cfg(test)]
#[path = "trash/checked_source_tests.rs"]
mod checked_source_tests;

// Check both before mutating files/ and again immediately before unlinking the record.
fn removable_info(entry: &TrashEntry) -> Result<(File, CString), VfsError> {
    let (device, inode) = entry.info_identity;
    let Some(info_dir) = entry.info_path.parent() else {
        return Err(invalid("a trashinfo must live inside an info/ directory"));
    };
    let Some(info_name) = entry.info_path.file_name() else {
        return Err(invalid("a trashinfo must have a name"));
    };
    let info_dir = trash_directory(info_dir)?;
    let error = |error: io::Error| io_error(error, &entry.info_path);
    let file = open_info(&info_dir, &entry.info_path)?;
    let meta = file.metadata().map_err(error)?;
    if !meta.is_file() || meta.nlink() != 1 || (meta.dev(), meta.ino()) != (device, inode) {
        // The name now describes a different entry (another instance re-trashed under it):
        // removing it would orphan that entry's object, so it is kept and reported.
        return Err(invalid(format!(
            "the trashinfo {} was replaced since it was listed; it was left untouched",
            entry.info_path.display()
        )));
    }
    let observed = crate::sys::stat_at(file.as_raw_fd(), b"", Follow::NoFollow, StatSync::Refresh)
        .map_err(error)?;
    let uri = Uri::from_absolute_bytes(entry.info_path.as_os_str().as_bytes())
        .map_err(|e| invalid(e.to_string()))?;
    crate::sys::removal::preflight(observed.attributes, observed.attributes_mask, &uri)?;
    let name = CString::new(info_name.as_bytes()).map_err(|_| invalid("invalid trashinfo name"))?;
    Ok((info_dir, name))
}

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
        if inside_a_trash(&original) {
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

#[cfg(test)]
mod tests {
    //! The Trash specification treats an object without a corresponding info file
    //! as an emergency. Conversely, a crash may leave metadata with no object to
    //! restore. Report both cases without guessing destinations or deleting records.
    //!
    use super::*;

    /// The spec fragment quoted for each rule the tests pin, so a failing assertion
    /// points at the requirement rather than at an implementation detail.
    #[test]
    fn percent_encoding_round_trips_raw_bytes_and_rejects_bad_escapes() {
        // “it SHOULD store the file name as the sequence of bytes produced by the file
        // system, with characters escaped as in URLs”
        let raw: &[u8] = b"/tmp/\xff\xfe name%20#1\n";
        let path = PathBuf::from(OsString::from_vec(raw.to_vec()));
        let encoded = percent_encode(&path);
        assert!(!encoded.contains('\n') && !encoded.contains(' '), "{encoded}");
        assert_eq!(percent_decode(&encoded).ok(), Some(raw.to_vec()));
        assert!(percent_decode("bad%2").is_err(), "a truncated escape must be refused");
        assert!(percent_decode("%zz").is_err(), "non-hexadecimal digits must be refused");
        assert!(percent_decode("%4").is_err(), "a one-digit escape must be refused");
    }

    #[test]
    fn recorded_paths_must_be_absolute_and_free_of_parent_components() {
        // “it MUST not include a “..” directory, and for files not “under” that
        // directory, absolute pathnames must be used.”
        assert!(recorded_path(b"/home/u/x".to_vec()).is_ok(), "an absolute path is recorded");
        assert!(
            recorded_path(b"relative/x".to_vec()).is_err(),
            "a relative path outside the trash directory must be refused"
        );
        assert!(
            recorded_path(b"/a/../etc/passwd".to_vec()).is_err(),
            "a parent component must be refused, not resolved"
        );
        assert!(recorded_path(Vec::new()).is_err(), "an empty path must be refused");
    }

    #[test]
    fn the_shared_trash_permission_rule_needs_the_sticky_bit() {
        // “the implementation MUST, by default, check for the “sticky bit””.
        assert!(usable_shared_directory(0o1777), "the sticky shared trash is usable");
        assert!(!usable_shared_directory(0o755), "sticky required even for private modes");
        assert!(!usable_shared_directory(0o777), "a world-writable root without sticky is refused");
        assert!(!usable_shared_directory(0o775), "a group-writable root is refused");
    }

    #[test]
    fn unescaping_proc_mounts_fields_preserves_raw_bytes() {
        assert_eq!(unescape_mount_path(b"/mnt/a\\040b"), b"/mnt/a b".to_vec());
        assert_eq!(unescape_mount_path(b"/mnt/tab\\011x"), b"/mnt/tab\tx".to_vec());
        assert_eq!(unescape_mount_path(b"/mnt/\\377raw"), b"/mnt/\xffraw".to_vec());
        assert_eq!(unescape_mount_path(b"/mnt/plain"), b"/mnt/plain".to_vec());
    }

    #[test]
    fn stale_trashinfo_entries_are_reported_not_listed() -> Result<(), Box<dyn std::error::Error>> {
        // “If an info file corresponding to a file/directory in $trash/files is not
        // available, this is an emergency case, and MUST be clearly presented as such.”
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::create_dir_all(root.join("files"))?;
        fs::create_dir_all(root.join("info"))?;
        fs::write(
            root.join("info/ghost.trashinfo"),
            b"[Trash Info]\nPath=/tmp/ghost\nDeletionDate=2026-01-01T00:00:00\n",
        )?;
        let location = TrashLocation { root: root.to_path_buf(), mount_scoped: false };
        let (entries, problems) = list(&location)?;
        assert!(entries.is_empty(), "an info file without an object is not listed");
        assert_eq!(problems.len(), 1, "an orphan trashinfo must be reported: {problems:?}");
        Ok(())
    }

    #[test]
    fn claim_removal_requires_the_original_open_identity() -> Result<(), Box<dyn std::error::Error>>
    {
        let dir = tempfile::tempdir()?;
        let parent = File::open(dir.path())?;
        let path = dir.path().join("entry.trashinfo");
        let file = File::create_new(&path)?;
        let uri = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
        let identity = observe_source(&file, b"", &uri)?;
        let saved = dir.path().join("saved");
        fs::rename(&path, &saved)?;
        fs::write(&path, b"foreign")?;
        assert!(
            matches!(remove_claim(&parent, &path, identity), Err(VfsError::SourceChanged { .. })),
            "claim substitution must report SourceChanged"
        );
        assert_eq!(fs::read(&path)?, b"foreign");
        fs::rename(&saved, &path)?;
        remove_claim(&parent, &path, identity)?;
        hics_fm_test_fs::assert_absent!(path);
        Ok(())
    }
}

#[cfg(test)]
mod copy_fallback_tests {
    //! copy fallback tests module (tests).
    use super::*;

    /// Fallback copying retains the source and reports an explicit partial outcome.
    /// A deterministic helper test exercises this without requiring two mounts.
    #[test]
    fn copy_into_trash_retains_file_and_reports_partial() -> Result<(), VfsError> {
        let root = tempfile::tempdir().map_err(|error| invalid(error.to_string()))?;
        let info_dir = root.path().join("info");
        fs::create_dir_all(&info_dir).map_err(|error| io_error(error, &info_dir))?;
        let source = root.path().join("source.bin");
        let body = vec![7_u8; 40_000];
        fs::write(&source, &body).map_err(|error| io_error(error, &source))?;
        let target = root.path().join("trashed.bin");
        let info_path = info_dir.join("trashed.bin.trashinfo");
        fs::write(&info_path, b"[Trash Info]\n").map_err(|error| io_error(error, &info_path))?;

        let result = copy_into_trash(&source, &target, &info_path, &info_dir);
        assert!(
            matches!(result, Err(VfsError::Published { .. })),
            "retained file needs Published, got {result:?}"
        );
        assert_eq!(fs::read(&source).map_err(|error| io_error(error, &source))?, body);
        assert!(info_path.is_file(), "retained file missing its description {info_path:?}");
        let copied = fs::read(&target).map_err(|error| io_error(error, &target))?;
        assert_eq!(copied, body, "the copy must be byte-identical");
        Ok(())
    }

    #[test]
    fn copy_into_trash_retains_tree_and_reports_partial() -> Result<(), VfsError> {
        let root = tempfile::tempdir().map_err(|error| invalid(error.to_string()))?;
        let info_dir = root.path().join("info");
        fs::create_dir_all(&info_dir).map_err(|error| io_error(error, &info_dir))?;
        let source = root.path().join("tree");
        fs::create_dir_all(source.join("nested/deeper"))
            .map_err(|error| io_error(error, &source))?;
        fs::write(source.join("a.txt"), b"alpha").map_err(|error| io_error(error, &source))?;
        fs::write(source.join("nested/b.txt"), b"beta")
            .map_err(|error| io_error(error, &source))?;
        // A link inside the tree must stay a link, never be followed into the copy.
        std::os::unix::fs::symlink("a.txt", source.join("nested/link"))
            .map_err(|error| io_error(error, &source))?;
        let target = root.path().join("trashed");
        let info_path = info_dir.join("tree.trashinfo");
        fs::write(&info_path, b"[Trash Info]\n").map_err(|error| io_error(error, &info_path))?;

        let result = copy_into_trash(&source, &target, &info_path, &info_dir);
        assert!(
            matches!(result, Err(VfsError::Published { .. })),
            "retained tree needs Published, got {result:?}"
        );
        assert_eq!(fs::read(source.join("a.txt")).map_err(|e| io_error(e, &source))?, b"alpha");
        assert_eq!(
            fs::read(source.join("nested/b.txt")).map_err(|e| io_error(e, &source))?,
            b"beta"
        );
        assert_eq!(fs::read_link(source.join("nested/link")).ok(), Some(PathBuf::from("a.txt")));
        assert!(
            source.join("nested/deeper").is_dir(),
            "retirement removed a nested source directory at {source:?}"
        );
        assert!(info_path.is_file(), "retained tree missing its description {info_path:?}");
        assert_eq!(fs::read(target.join("a.txt")).map_err(|e| io_error(e, &target))?, b"alpha");
        assert_eq!(
            fs::read(target.join("nested/b.txt")).map_err(|e| io_error(e, &target))?,
            b"beta"
        );
        let link =
            fs::symlink_metadata(target.join("nested/link")).map_err(|e| io_error(e, &target))?;
        assert!(link.file_type().is_symlink(), "a symlink must be recreated, not followed");
        assert_eq!(
            fs::read_link(target.join("nested/link")).ok(),
            Some(std::path::PathBuf::from("a.txt")),
            "the link target is preserved verbatim"
        );
        Ok(())
    }

    #[test]
    fn a_failed_copy_rolls_back_the_claim_and_the_destination() -> Result<(), VfsError> {
        let root = tempfile::tempdir().map_err(|error| invalid(error.to_string()))?;
        let info_dir = root.path().join("info");
        fs::create_dir_all(&info_dir).map_err(|error| io_error(error, &info_dir))?;
        let source = root.path().join("tree");
        fs::create_dir(&source).map_err(|error| io_error(error, &source))?;
        // `target`'s parent does not exist, so `create_dir` fails after the claim.
        let target = root.path().join("missing/trashed");
        let info_path = info_dir.join("tree.trashinfo");
        fs::write(&info_path, b"[Trash Info]\n").map_err(|error| io_error(error, &info_path))?;

        let error = copy_into_trash(&source, &target, &info_path, &info_dir)
            .err()
            .ok_or_else(|| invalid("a copy into a missing parent must fail"))?;
        assert!(!error.to_string().is_empty(), "a refused copy must explain itself to the user");
        assert!(source.is_dir(), "the source directory must be untouched");
        hics_fm_test_fs::assert_absent!(info_path, "the claimed trashinfo must be rolled back");
        hics_fm_test_fs::assert_absent!(target, "nothing may be created at the destination");
        Ok(())
    }
}
