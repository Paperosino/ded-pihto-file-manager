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

// Children of one pinned root, including when a partial layout is being
// inspected. A missing child is not the same as a symlink or permission error.
fn child_directory(root: &File, name: &CStr, hint: &Path) -> Result<File, VfsError> {
    crate::namespace::opened(root, name, libc::O_DIRECTORY | libc::O_NOFOLLOW, 0)
        .map_err(|error| io_error(error, hint))
}

mod listing;
pub use listing::index_of;
pub use listing::list;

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
    payloads: &File,
    directory: &File,
    candidates: impl Iterator<Item = OsString>,
    context: Option<&hics_fm_vfs::OpContext>,
) -> Result<Claim, VfsError> {
    let mut last_error = None;
    for name in candidates {
        if let Some(cx) = context {
            cx.check()?;
        }
        match rustix::fs::statat(payloads, &name, rustix::fs::AtFlags::SYMLINK_NOFOLLOW) {
            Ok(_) => continue,
            Err(rustix::io::Errno::NOENT) => {},
            Err(error) => return Err(io_error(error.into(), &files_dir.join(&name))),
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
fn inside_a_trash(path: &Path) -> Result<bool, VfsError> {
    for ancestor in path.ancestors().filter(|p| p.file_name() == Some(OsStr::new("files"))) {
        let root = ancestor.parent().ok_or_else(|| invalid("missing trash parent"))?;
        let dir = trash_directory(root)?;
        match crate::namespace::observe_target(&dir, b"info", crate::namespace::Observation::Follow)
        {
            Ok(fd) => {
                if File::from(fd).metadata().map_err(|e| io_error(e, root))?.is_dir() {
                    return Ok(true);
                }
            },
            Err(rustix::io::Errno::NOENT) => {},
            Err(e) => return Err(io_error(e.into(), &root.join("info"))),
        }
    }
    Ok(false)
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

mod publish;
use publish::trash_impl;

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

mod manage;
pub(crate) use manage::matches_receipt;
pub use manage::original_path_of;
pub use manage::purge;
pub(crate) use manage::purge_checked;
pub use manage::remove_info;
pub use manage::restore;
pub(crate) use manage::restore_observed;
pub use manage::restore_target;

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

mod portal;
pub use portal::portal_candidate;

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

    fn capture(path: &Path) -> Result<LocalIdentity, Box<dyn std::error::Error>> {
        let uri = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
        let (parent, name) = crate::namespace::split(&uri)?;
        let dir = crate::namespace::open(parent, &uri)?;
        Ok(observe_source(&dir, name.as_bytes(), &uri)?)
    }

    #[test]
    fn replacement_is_refused_before_creating_any_trash_entry()
    -> Result<(), Box<dyn std::error::Error>> {
        let fixture = tempfile::tempdir_in("/var/tmp/dpfm")?;
        let source = fixture.path().join("selected");
        let saved = fixture.path().join("saved");
        fs::write(&source, b"selected")?;
        let identity = capture(&source)?;
        fs::rename(&source, &saved)?;
        fs::write(&source, b"replacement")?;
        let uri = Uri::from_absolute_bytes(source.as_os_str().as_bytes())?;
        assert!(
            matches!(trash_checked(&source, identity),
            Err(VfsError::SourceChanged { uri: actual }) if actual == uri),
            "replaced leaf did not return SourceChanged for {source:?}"
        );
        assert_eq!(fs::read(&source)?, b"replacement");
        assert_eq!(fs::read(&saved)?, b"selected");
        assert_eq!(fs::read_dir(fixture.path())?.count(), 2);
        Ok(())
    }

    #[test]
    fn missing_leaf_and_parent_report_the_requested_source_changed()
    -> Result<(), Box<dyn std::error::Error>> {
        let fixture = tempfile::tempdir_in("/var/tmp/dpfm")?;
        let parent = fixture.path().join("parent");
        fs::create_dir(&parent)?;
        let source = parent.join("selected");
        fs::write(&source, b"selected")?;
        let identity = capture(&source)?;
        fs::remove_file(&source)?;
        let uri = Uri::from_absolute_bytes(source.as_os_str().as_bytes())?;
        assert!(
            matches!(trash_checked(&source, identity),
            Err(VfsError::SourceChanged { uri: actual }) if actual == uri),
            "missing leaf did not return SourceChanged for {source:?}"
        );
        fs::remove_dir(&parent)?;
        assert!(
            matches!(trash_checked(&source, identity),
            Err(VfsError::SourceChanged { uri: actual }) if actual == uri),
            "missing parent lost the original path for {source:?}"
        );
        Ok(())
    }

    #[test]
    fn symlink_observation_pins_the_link_and_not_its_referent()
    -> Result<(), Box<dyn std::error::Error>> {
        let fixture = tempfile::tempdir_in("/var/tmp/dpfm")?;
        let source = fixture.path().join("link");
        let target = fixture.path().join("target");
        fs::write(&target, b"referent")?;
        std::os::unix::fs::symlink("target", &source)?;
        let link_identity = capture(&source)?;
        let target_identity = capture(&target)?;
        assert_ne!(link_identity, target_identity);
        assert!(
            matches!(trash_checked(&source, target_identity), Err(VfsError::SourceChanged { .. })),
            "target identity incorrectly authorized link mutation at {source:?}"
        );
        let uri = Uri::from_absolute_bytes(source.as_os_str().as_bytes())?;
        let (parent, name) = crate::namespace::split(&uri)?;
        let dir = crate::namespace::open(parent, &uri)?;
        let pin = crate::namespace::opened(&dir, &name, libc::O_PATH | libc::O_NOFOLLOW, 0)?;
        fs::remove_file(&target)?;
        assert_eq!(observe_source(&pin, b"", &uri)?, link_identity);
        assert_eq!(capture(&source)?, link_identity);
        assert_eq!(fs::read_link(&source)?, Path::new("target"));
        Ok(())
    }

    #[test]
    fn source_error_mapping_preserves_permission_failures() -> Result<(), Box<dyn std::error::Error>>
    {
        let uri = Uri::from_absolute_bytes(b"/permission-denied")?;
        let error = VfsError::from_io(io::Error::from_raw_os_error(libc::EACCES), &uri);
        assert!(
            matches!(checked_source_error(error, &uri),
            VfsError::PermissionDenied { uri: actual } if actual == uri),
            "source error mapping lost PermissionDenied for {uri:?}"
        );
        Ok(())
    }

    #[test]
    fn rollback_preserves_replaced_description_and_redirected_directory()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let dir = root.path().join("info");
        fs::create_dir(&dir)?;
        let claim_dir = open_directory(&dir)?;
        let path = dir.join("x.trashinfo");
        fs::write(&path, b"ours")?;
        let held = File::open(&path)?;
        let identity = capture(&path)?;
        let old = root.path().join("previous");
        fs::rename(&dir, &old)?;
        fs::create_dir(&dir)?;
        fs::write(&path, b"foreign directory")?;
        let replaced = old.join("x.trashinfo");
        fs::rename(&replaced, old.join("saved"))?;
        fs::write(&replaced, b"foreign record")?;
        let result = settle_claim(Err(invalid("injected write failure")), || {
            rollback_claim(&claim_dir, &path, identity)
        });
        assert!(result.is_err(), "rollback must propagate failure for {path:?}: {result:?}");
        assert_eq!(fs::read(&path)?, b"foreign directory", "redirected parent {dir:?}");
        assert_eq!(fs::read(&replaced)?, b"foreign record", "replacement at {replaced:?}");
        drop(held);
        Ok(())
    }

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
    mod fallback_copy {
        //! fallback copy tests module (tests).
        use super::super::*;

        #[test]
        fn crossfs_copy_retains_replaced_file_and_reports_partial()
        -> Result<(), Box<dyn std::error::Error>> {
            let root = tempfile::tempdir()?;
            let source = root.path().join("source");
            let saved = root.path().join("saved");
            let target = root.path().join("target");
            let info_dir = root.path().join("info");
            fs::create_dir(&info_dir)?;
            let info = info_dir.join("source.trashinfo");
            fs::write(&info, b"info")?;
            fs::write(&source, b"selected")?;
            let result = copy_into_trash_with(&source, &target, || {
                fs::rename(&source, &saved)?;
                fs::write(&source, b"replacement")
            });
            assert!(
                matches!(result, Err(VfsError::Published { .. })),
                "replaced-file fallback did not return Published: {result:?}"
            );
            assert_eq!(fs::read(&source)?, b"replacement");
            assert_eq!(fs::read(&saved)?, b"selected");
            assert_eq!(fs::read(&target)?, b"selected");
            assert!(info.exists(), "replacement left the copy without {info:?}");
            Ok(())
        }

        #[test]
        fn crossfs_copy_retains_uncopied_tree_addition() -> Result<(), Box<dyn std::error::Error>> {
            let root = tempfile::tempdir()?;
            let source = root.path().join("source");
            let target = root.path().join("target");
            let info_dir = root.path().join("info");
            fs::create_dir(&source)?;
            fs::create_dir(&info_dir)?;
            let info = info_dir.join("source.trashinfo");
            fs::write(&info, b"info")?;
            fs::write(source.join("selected"), b"selected")?;
            let result = copy_into_trash_with(&source, &target, || {
                fs::write(source.join("new"), b"uncopied")
            });
            assert!(
                matches!(result, Err(VfsError::Published { .. })),
                "late child was not reported as partial: {result:?}"
            );
            assert_eq!(fs::read(source.join("new"))?, b"uncopied");
            assert_eq!(fs::read(source.join("selected"))?, b"selected");
            assert_eq!(fs::read(target.join("selected"))?, b"selected");
            hics_fm_test_fs::assert_absent!(target.join("new"));
            assert!(info.exists(), "partial tree lost description {info:?}");
            Ok(())
        }

        #[test]
        fn fallback_copy_does_not_truncate_or_remove_an_occupied_target()
        -> Result<(), Box<dyn std::error::Error>> {
            let root = tempfile::tempdir()?;
            let source = root.path().join("source");
            let target = root.path().join("target");
            let info_dir = root.path().join("info");
            fs::create_dir(&info_dir)?;
            let info = info_dir.join("source.trashinfo");
            fs::write(&info, b"info")?;
            fs::write(&source, b"selected")?;
            fs::write(&target, b"other writer")?;
            let result = copy_into_trash(&source, &target, &info, &info_dir);
            assert!(
                matches!(result, Err(VfsError::Io { .. })),
                "occupied file did not return an I/O failure: {result:?}"
            );
            assert_eq!(fs::read(&source)?, b"selected");
            assert_eq!(fs::read(&target)?, b"other writer");
            hics_fm_test_fs::assert_absent!(
                info,
                "a foreign target must not acquire our trash entry"
            );
            Ok(())
        }

        #[test]
        fn occupied_directory_does_not_acquire_a_trash_entry()
        -> Result<(), Box<dyn std::error::Error>> {
            let root = tempfile::tempdir()?;
            let source = root.path().join("source");
            let target = root.path().join("target");
            let info_dir = root.path().join("info");
            fs::create_dir(&source)?;
            fs::create_dir(&target)?;
            fs::create_dir(&info_dir)?;
            let info = info_dir.join("source.trashinfo");
            fs::write(&info, b"info")?;
            fs::write(target.join("foreign"), b"other writer")?;
            let result = copy_into_trash(&source, &target, &info, &info_dir);
            assert!(
                matches!(result, Err(VfsError::Io { .. })),
                "occupied directory did not return an I/O failure: {result:?}"
            );
            assert!(source.is_dir(), "refusal removed the source directory {source:?}");
            assert_eq!(fs::read(target.join("foreign"))?, b"other writer");
            hics_fm_test_fs::assert_absent!(
                info,
                "an occupied directory must not acquire our entry"
            );
            Ok(())
        }

        /// When the copy itself fails before the source is touched, the partial copy is removed
        /// and the source is intact — the safe rollback, which must keep working.
        #[test]
        fn a_failed_copy_rolls_back_and_leaves_the_source_whole()
        -> Result<(), Box<dyn std::error::Error>> {
            let root = tempfile::tempdir()?;
            let source = root.path().join("file.txt");
            std::fs::write(&source, b"payload")?;
            let info_dir = root.path().join("info");
            std::fs::create_dir(&info_dir)?;
            let info_path = info_dir.join("file.txt.trashinfo");
            std::fs::write(&info_path, b"[Trash Info]\nPath=/x\n")?;
            let target = root.path().join("missing").join("file.txt");

            let error = copy_into_trash(&source, &target, &info_path, &info_dir)
                .err()
                .ok_or("copying into a missing directory must fail")?;
            assert!(
                !error.to_string().is_empty(),
                "a refused fallback copy must explain itself to the user"
            );
            assert_eq!(std::fs::read(&source)?, b"payload", "the source is untouched");
            hics_fm_test_fs::assert_absent!(target, "no partial copy is left behind");
            hics_fm_test_fs::assert_absent!(info_path, "the trash info entry is rolled back");
            Ok(())
        }

        #[test]
        fn fallback_pins_both_roots_preserves_raw_links_and_strips_privilege()
        -> Result<(), Box<dyn std::error::Error>> {
            let temp = tempfile::tempdir()?;
            let source = temp.path().join("source");
            let dest = temp.path().join("dest");
            let held_source = temp.path().join("held-source");
            let held_dest = temp.path().join("held-dest");
            fs::create_dir_all(source.join("folder"))?;
            fs::create_dir(&dest)?;
            let raw = OsStr::from_bytes(b"folder/name-\xff");
            fs::write(source.join(raw), b"original")?;
            fs::set_permissions(source.join(raw), fs::Permissions::from_mode(0o6755))?;
            let link = OsStr::from_bytes(b"../absent-\xfe");
            std::os::unix::fs::symlink(link, source.join("link"))?;
            let pin = trash_directory(&source)?;
            let dir = trash_directory(&dest)?;
            fs::rename(&source, &held_source)?;
            fs::rename(&dest, &held_dest)?;
            fs::create_dir(&dest)?;
            fs::create_dir(&source)?;
            fs::write(source.join("foreign"), b"unrelated")?;
            let result = fallback_copy(&pin, &dir, c"copy", &source, &dest.join("copy"), || Ok(()));
            assert!(
                matches!(result, Err(VfsError::Published { .. })),
                "fallback cannot claim complete retirement: {result:?}"
            );
            let out = held_dest.join("copy");
            assert_eq!(fs::read(out.join(raw))?, b"original", "wrong source or parent");
            assert_eq!(fs::metadata(out.join(raw))?.mode() & 0o7777, 0o755, "unsafe mode");
            assert_eq!(fs::read_link(out.join("link"))?, Path::new(link), "link bytes");
            assert_eq!(fs::read(held_source.join(raw))?, b"original", "source lost");
            hics_fm_test_fs::assert_absent!(out.join("foreign"), "copied a replacement");
            hics_fm_test_fs::assert_absent!(dest.join("copy"), "wrote through a replacement");
            Ok(())
        }

        #[test]
        fn fallback_special_child_keeps_description_and_both_trees()
        -> Result<(), Box<dyn std::error::Error>> {
            let temp = tempfile::tempdir()?;
            let source = temp.path().join("source");
            let dest = temp.path().join("dest");
            let info = temp.path().join("entry.trashinfo");
            fs::create_dir(&source)?;
            fs::write(&info, b"claim")?;
            let _socket = std::os::unix::net::UnixListener::bind(source.join("socket"))?;
            let result = copy_into_trash(&source, &dest, &info, temp.path());
            assert!(
                matches!(result, Err(VfsError::Published { .. })),
                "partial publication lost: {result:?}"
            );
            assert!(source.join("socket").try_exists()? && dest.is_dir(), "partial trees lost");
            assert_eq!(fs::read(info)?, b"claim", "description was discarded");
            Ok(())
        }

        #[test]
        fn fallback_real_second_volume_retains_original() -> Result<(), Box<dyn std::error::Error>>
        {
            let root = tempfile::tempdir()?;
            let Some(second) = hics_fm_test_fs::verified_second_filesystem(
                root.path(),
                "fallback_real_second_volume_retains_original",
            )?
            else {
                return Ok(());
            };
            let other = tempfile::tempdir_in(second)?;
            let source = root.path().join("source");
            let target = other.path().join("copy");
            fs::create_dir(&source)?;
            fs::write(source.join("data"), b"two volumes")?;
            let parent = trash_directory(root.path())?;
            let pin = trash_directory(&source)?;
            let dest = trash_directory(other.path())?;
            let error = rename_noreplace(&parent, OsStr::new("source"), &dest, OsStr::new("copy"))
                .err()
                .ok_or("rename succeeded across volumes")?;
            assert_eq!(error.raw_os_error(), Some(libc::EXDEV), "expected real EXDEV");
            let result = fallback_copy(&pin, &dest, c"copy", &source, &target, || Ok(()));
            assert!(
                matches!(result, Err(VfsError::Published { .. })),
                "expected partial result: {result:?}"
            );
            for root in [&source, &target] {
                assert_eq!(fs::read(root.join("data"))?, b"two volumes", "wrong tree bytes");
            }
            Ok(())
        }
    }

    mod info_bounds {
        //! info bounds tests module (tests).
        use super::super::*;
        use std::io::Seek;

        fn fixture() -> io::Result<tempfile::TempDir> {
            // Never use the host trash or the machine's /tmp tmpfs.
            tempfile::tempdir_in("/var/tmp/dpfm")
        }

        fn exact_limit_body() -> Result<Vec<u8>, std::num::TryFromIntError> {
            let mut body =
                b"[Trash Info]\nPath=/original\nDeletionDate=2026-01-01T00:00:00\n#".to_vec();
            body.resize(usize::try_from(MAX_INFO_BYTES)?, b'x');
            Ok(body)
        }

        #[test]
        fn exact_byte_limit_is_accepted_and_parsed() -> Result<(), Box<dyn std::error::Error>> {
            let root = fixture()?;
            let path = root.path().join("entry.trashinfo");
            let body = exact_limit_body()?;
            fs::write(&path, &body)?;
            let (original, date) = read_info_checked(&path, None)?;
            assert_eq!(original, Path::new("/original"));
            assert_eq!(date, "2026-01-01T00:00:00");
            Ok(())
        }

        #[test]
        fn descriptor_read_rejects_growth_after_metadata_and_stops_at_limit_plus_one()
        -> Result<(), Box<dyn std::error::Error>> {
            let root = fixture()?;
            let path = root.path().join("growing.trashinfo");
            fs::write(&path, exact_limit_body()?)?;
            let mut reader = File::open(&path)?;
            assert_eq!(reader.metadata()?.len(), MAX_INFO_BYTES);
            let mut writer = std::fs::OpenOptions::new().append(true).open(&path)?;
            writer.write_all(&vec![b'x'; usize::try_from(MAX_INFO_BYTES)?])?;
            let error = read_info_body(&reader, &path).err().ok_or("growth must be refused")?;
            assert!(
                matches!(error, VfsError::InvalidInput(ref message)
            if message == "refusing an oversized .trashinfo"),
                "growth above the trashinfo limit at {path:?} returned {error:?}"
            );
            assert_eq!(
                reader.stream_position()?,
                MAX_INFO_BYTES + 1,
                "read-time protection must consume only one overflow sentinel byte"
            );
            assert_eq!(fs::metadata(&path)?.len(), 2 * MAX_INFO_BYTES);
            Ok(())
        }

        #[test]
        fn metadata_precheck_refuses_an_already_oversized_file()
        -> Result<(), Box<dyn std::error::Error>> {
            let root = fixture()?;
            let path = root.path().join("oversized.trashinfo");
            let mut body = exact_limit_body()?;
            body.push(b'x');
            fs::write(&path, &body)?;
            assert!(
                matches!(read_info_checked(&path, None),
            Err(VfsError::InvalidInput(message)) if message == "refusing an oversized .trashinfo"),
                "accepted a trashinfo one byte over the limit at {path:?} or returned the wrong error"
            );
            Ok(())
        }

        #[test]
        fn bounded_read_preserves_invalid_utf8_io_error() -> Result<(), Box<dyn std::error::Error>>
        {
            let root = fixture()?;
            let path = root.path().join("invalid.trashinfo");
            fs::write(&path, [0xff])?;
            let error =
                read_info_checked(&path, None).err().ok_or("invalid UTF-8 must be refused")?;
            assert!(
                matches!(error, VfsError::Io { ref source, .. }
            if source.kind() == io::ErrorKind::InvalidData),
                "invalid UTF-8 byte ff at {path:?} must report InvalidData, got {error:?}"
            );
            Ok(())
        }

        fn listed() -> Result<(tempfile::TempDir, TrashEntry), Box<dyn std::error::Error>> {
            let root = fixture()?;
            fs::create_dir(root.path().join("info"))?;
            fs::create_dir(root.path().join("files"))?;
            fs::write(root.path().join("files/a"), b"object")?;
            fs::write(
                root.path().join("info/a.trashinfo"),
                b"[Trash Info]\nPath=/first\nDeletionDate=2026-01-01T00:00:00\n",
            )?;
            let (mut entries, problems) =
                list(&TrashLocation { root: root.path().into(), mount_scoped: false })?;
            assert_eq!(problems, Vec::<String>::new());
            Ok((root, entries.pop().ok_or("missing object")?))
        }

        #[test]
        fn receipt_rechecks_contents_and_refuses_redirected_info()
        -> Result<(), Box<dyn std::error::Error>> {
            let (root, entry) = listed()?;
            let payload = Uri::from_absolute_bytes(entry.object_path.as_os_str().as_bytes())?;
            let parent = root.path().join("info");
            let file = open_info(&trash_directory(&parent)?, &entry.info_path)?;
            let id = observe_source(&file, b"", &payload)?;
            assert!(matches_receipt(&entry, id, &payload)?, "valid receipt rejected");
            let original = fs::read(&entry.info_path)?;
            fs::write(
                &entry.info_path,
                b"[Trash Info]\nPath=/other\nDeletionDate=2026-01-01T00:00:00\n",
            )?;
            assert!(matches_receipt(&entry, id, &payload).is_err(), "accepted same-inode edit");
            fs::write(&entry.info_path, original)?;
            fs::rename(&parent, root.path().join("held"))?;
            std::os::unix::fs::symlink("held", &parent)?;
            assert!(matches_receipt(&entry, id, &payload).is_err(), "accepted redirected parent");
            assert_eq!(fs::read(&entry.object_path)?, b"object");
            Ok(())
        }

        #[test]
        fn record_identity_follows_open_file() -> Result<(), Box<dyn std::error::Error>> {
            let (root, entry) = listed()?;
            let file = open_info(&trash_directory(&root.path().join("info"))?, &entry.info_path)?;
            fs::rename(&entry.info_path, root.path().join("saved"))?;
            fs::write(&entry.info_path, fs::read(root.path().join("saved"))?)?;
            let record = read_record(&file, &entry.info_path, None)?;
            assert_eq!(record.identity, entry.info_identity);
            assert_eq!(record.original, Path::new("/first"));
            assert!(original_path_of(&entry).is_err(), "reused name accepted with new inode");
            Ok(())
        }

        #[test]
        fn changed_record_blocks_mutations() -> Result<(), Box<dyn std::error::Error>> {
            let (root, entry) = listed()?;
            for (path, day) in [("other", "01"), ("first", "02")] {
                let body =
                    format!("[Trash Info]\nPath=/{path}\nDeletionDate=2026-01-{day}T00:00:00\n");
                fs::write(&entry.info_path, &body)?;
                let dst = root.path().join("out");
                assert!(restore(&entry, &dst).is_err(), "restored stale record");
                assert!(purge(&entry).is_err(), "purged stale record");
                hics_fm_test_fs::assert_absent!(dst, "unexpected destination");
                assert_eq!(fs::read(&entry.object_path)?, b"object");
                assert_eq!(fs::read_to_string(&entry.info_path)?, body);
            }
            Ok(())
        }

        #[test]
        fn pinned_parent_survives_info_redirect() -> Result<(), Box<dyn std::error::Error>> {
            let (root, entry) = listed()?;
            let path = root.path().join("info");
            let dir = trash_directory(&path)?;
            fs::rename(&path, root.path().join("old"))?;
            std::os::unix::fs::symlink("old", &path)?;
            assert_eq!(open_info(&dir, &entry.info_path)?.metadata()?.ino(), entry.info_identity.1);
            assert!(remove_info(&entry).is_err(), "removed record through redirected parent");
            assert!(entry.info_path.try_exists()?, "missing original record");
            Ok(())
        }

        #[test]
        fn linked_record_survives_cleanup() -> Result<(), Box<dyn std::error::Error>> {
            let (root, entry) = listed()?;
            let alias = root.path().join("alias");
            fs::hard_link(&entry.info_path, &alias)?;
            assert!(remove_info(&entry).is_err(), "removed linked record");
            assert_eq!(fs::read(&entry.info_path)?, fs::read(alias)?);
            Ok(())
        }

        #[test]
        fn missing_info_directory_reports_survivor() -> Result<(), Box<dyn std::error::Error>> {
            let (root, entry) = listed()?;
            fs::rename(root.path().join("info"), root.path().join("saved"))?;
            let (entries, issues) =
                list(&TrashLocation { root: root.path().into(), mount_scoped: false })?;
            assert_eq!(entries.len(), 0);
            assert_eq!(issues.len(), 1);
            assert!(issues[0].contains("emergency"), "not reported as orphan: {issues:?}");
            assert_eq!(fs::read(entry.object_path)?, b"object");
            Ok(())
        }

        #[test]
        fn redirected_files_refused_before_mutation() -> Result<(), Box<dyn std::error::Error>> {
            let (root, entry) = listed()?;
            let path = root.path().join("files");
            fs::rename(&path, root.path().join("old"))?;
            std::os::unix::fs::symlink("old", &path)?;
            assert!(
                list(&TrashLocation { root: root.path().into(), mount_scoped: false }).is_err(),
                "followed redirected files"
            );
            assert!(purge(&entry).is_err(), "purged through redirect");
            assert!(
                restore(&entry, &root.path().join("out")).is_err(),
                "restored through redirect"
            );
            assert_eq!(fs::read(entry.object_path)?, b"object");
            Ok(())
        }

        #[test]
        fn recorded_parent_follows_descriptor_not_old_name()
        -> Result<(), Box<dyn std::error::Error>> {
            let root = fixture()?;
            let old = root.path().join("old");
            let new = root.path().join("new");
            fs::create_dir(&old)?;
            let dir = open_directory(&old)?;
            let uri = Uri::from_absolute_bytes(old.as_os_str().as_bytes())?;
            fs::rename(&old, &new)?;
            fs::create_dir(&old)?;
            assert_eq!(recorded_source(&dir, c"leaf", &uri)?, new.join("leaf"));
            fs::remove_dir(&new)?;
            assert!(recorded_source(&dir, c"leaf", &uri).is_err(), "recorded detached directory");
            Ok(())
        }

        #[test]
        fn missing_info_and_symlink_are_distinct() -> Result<(), Box<dyn std::error::Error>> {
            let (root, entry) = listed()?;
            fs::remove_file(&entry.info_path)?;
            assert!(
                matches!(original_path_of(&entry), Err(VfsError::NotFound { .. })),
                "missing record lost ENOENT"
            );
            std::os::unix::fs::symlink(root.path().join("files/a"), &entry.info_path)?;
            assert!(
                matches!(original_path_of(&entry),Err(VfsError::Io{source,..}) if source.raw_os_error()==Some(libc::ELOOP)),
                "symlink did not preserve ELOOP"
            );
            Ok(())
        }

        #[test]
        fn listing_refuses_regular_info_directory() -> Result<(), Box<dyn std::error::Error>> {
            let root = fixture()?;
            fs::write(root.path().join("info"), b"invalid")?;
            assert!(
                matches!(list(&TrashLocation{root:root.path().into(),mount_scoped:false}),Err(VfsError::Io{source,..}) if source.raw_os_error()==Some(libc::ENOTDIR)),
                "invalid layout silently became empty"
            );
            Ok(())
        }

        #[test]
        fn protected_trash_pair() -> crate::tests::protected::Test {
            use crate::tests::protected::refused;
            let (root, entry) = listed()?;
            let destination = root.path().join("restored");
            let original = fs::read(&entry.info_path)?;
            for path in [&entry.info_path, &entry.object_path] {
                refused(path, || restore(&entry, &destination))?;
                refused(path, || purge(&entry))?;
                assert_eq!(fs::read(&entry.info_path)?, original);
                assert_eq!(fs::read(&entry.object_path)?, b"object");
                assert_eq!(
                    fs::symlink_metadata(&destination).err().map(|e| e.kind()),
                    Some(io::ErrorKind::NotFound)
                );
            }
            refused(&entry.info_path, || remove_info(&entry))
        }
    }
}
