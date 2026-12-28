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

pub use crate::mounted_read::recycled_view::{PanelEntries, PanelRow, panel_entries, panel_size};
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
pub use listing::list_with_context;

fn checkpoint(context: Option<&hics_fm_vfs::OpContext>) -> Result<(), VfsError> {
    context.map_or(Ok(()), hics_fm_vfs::OpContext::check)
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
    trash_impl(original, None, None, || Ok(()))
}

/// Trash only a freshly observed match of the caller's captured no-follow identity.
/// The source inode and parent stay pinned throughout. The final name check precedes
/// `renameat2`; Linux provides no atomic inode-conditional rename, so a concurrent
/// replacement in that syscall gap can still move another object. Identity is not a
/// content snapshot. Cross-filesystem pathname copying is refused in this mode.
pub fn trash_checked(original: &Path, expected: LocalIdentity) -> Result<TrashedObject, VfsError> {
    trash_impl(original, Some(expected), None, || Ok(()))
}

/// The operation remains cancellable up to the final rename. After publication
/// the receipt must describe the actual result even if cancellation arrives.
pub fn trash_with_context(
    original: &Path,
    expected: LocalIdentity,
    context: &hics_fm_vfs::OpContext,
) -> Result<TrashedObject, VfsError> {
    trash_impl(original, Some(expected), Some(context), || Ok(()))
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
pub(crate) use publish::trash_impl as trash_authorized;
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

/// Resolve only the requested receipt. Discovery would probe every mount, and
/// listing the entire trash would also touch unrelated children and sidecars.
pub(crate) fn resolve_receipt(
    payload: &Uri,
    original: &Uri,
    expected: LocalIdentity,
) -> Result<TrashEntry, VfsError> {
    let changed = || VfsError::SourceChanged { uri: payload.clone() };
    let path = Path::new(OsStr::from_bytes(payload.local_bytes()));
    let name = path.file_name().ok_or_else(changed)?;
    let root = path.parent().and_then(Path::parent).ok_or_else(changed)?;
    if root.components().any(|c| c == Component::ParentDir)
        || root.join("files").join(name).as_os_str().as_bytes() != payload.local_bytes()
    {
        return Err(changed());
    }
    // Even an absolute Path in the sidecar must belong to a real home or
    // mount-scoped trash. Never treat a caller-supplied directory as trusted.
    let base = relative_base(root).ok_or_else(changed)?;
    let pinned = location::checked_root(root, current_uid())?;
    let files = child_directory(&pinned, c"files", path)?;
    let info = child_directory(&pinned, c"info", root)?;
    let mut sidecar = name.to_owned();
    sidecar.push(OsStr::from_bytes(INFO_SUFFIX));
    let info_path = root.join("info").join(sidecar);
    let file = open_info(&info, &info_path).map_err(|_| changed())?;
    let record = read_record(&file, &info_path, Some(&base)).map_err(|_| changed())?;
    if record.original.as_os_str().as_bytes() != original.local_bytes() {
        return Err(changed());
    }
    rustix::fs::statat(&files, name, rustix::fs::AtFlags::SYMLINK_NOFOLLOW)
        .map_err(|_| changed())?;
    let entry = TrashEntry {
        name: name.to_owned(),
        original: record.original,
        deletion_date: record.date,
        info_path,
        object_path: path.to_owned(),
        info_identity: record.identity,
    };
    if !matches_receipt(&entry, expected, payload)? {
        return Err(changed());
    }
    Ok(entry)
}

pub(crate) mod manage;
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
mod tests;
