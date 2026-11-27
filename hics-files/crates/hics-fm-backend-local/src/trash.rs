//! freedesktop.org Trash specification 1.0 for the local backend.
//!
//! Layout per spec:
//! * home trash: `$XDG_DATA_HOME/Trash/{files,info}` (falls back to `~/.local/share`);
//! * removable volumes: `<mount>/.Trash/$uid/{files,info}` when the volume is not the
//!   home filesystem, or `<mount>/.Trash-$uid/{files,info}` when `.Trash` is not usable;
//! * every trashed object is one `.trashinfo` file: `[Trash Info]`, `Path=` (the
//!   absolute original path, percent-encoded) and `DeletionDate=` in local time.
//!
//! What this module deliberately does **not** do: it never guesses an original path,
//! never moves a file back from an unparsable `.trashinfo`, and never deletes a
//! `.trashinfo` it could not read. Restoration is a namespace rename performed by the
//! caller with the path parsed here.
use hics_fm_core::Uri;
use hics_fm_vfs::VfsError;
use std::{
    collections::hash_map::DefaultHasher,
    ffi::{OsStr, OsString},
    fs::{self, File, OpenOptions},
    hash::{Hash, Hasher},
    io::{self, Write},
    os::unix::ffi::{OsStrExt, OsStringExt},
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
};

/// One entry of `<trash>/info/<name>.trashinfo`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrashEntry {
    /// File name shared by `files/<name>` and `info/<name>.trashinfo`.
    pub name: OsString,
    /// Absolute original path, exact bytes as recorded in `Path=`.
    pub original: PathBuf,
    /// Local-time deletion stamp exactly as recorded.
    pub deletion_date: String,
    /// Absolute path of the `.trashinfo` file backing this entry.
    pub info_path: PathBuf,
    /// Absolute path of the object inside `files/`.
    pub object_path: PathBuf,
}

/// A trash directory pair (`files/` and `info/`) plus where it was found.
#[derive(Debug, Clone)]
pub struct TrashLocation {
    /// Directory that contains `files/` and `info/`.
    pub root: PathBuf,
    /// True for the per-mount trash directories.
    pub mount_scoped: bool,
}

/// Result of moving one object into the trash.
#[derive(Debug, Clone)]
pub struct TrashedObject {
    /// Original absolute path (kept exactly; never decoded lossily).
    pub original: PathBuf,
    /// Where the object now lives inside `files/`.
    pub trashed: PathBuf,
    /// The `.trashinfo` that describes it.
    pub info: PathBuf,
}

fn invalid(message: impl Into<String>) -> VfsError {
    VfsError::InvalidInput(message.into())
}

fn io_error(error: io::Error, path: &Path) -> VfsError {
    // The URI is only context for the message; a path the URI type rejects (for
    // example a one-line limit) must not hide the original io error.
    match Uri::from_absolute_bytes(path.as_os_str().as_bytes()) {
        Ok(uri) => VfsError::from_io(error, &uri),
        Err(_) => VfsError::Io { source: error, uri: None },
    }
}

/// `$XDG_DATA_HOME` (or `~/.local/share`), as trash-spec 1.0 defines it.
#[must_use]
pub fn data_home() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("XDG_DATA_HOME").filter(|value| !value.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    std::env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .map(|home| PathBuf::from(home).join(".local/share"))
}

/// The home trash directory (`.../Trash`).
#[must_use]
pub fn home_trash() -> Option<PathBuf> {
    data_home().map(|data| data.join("Trash"))
}

/// Find the filesystem that contains `path` by matching its `st_dev` in `/proc/mounts`.
///
/// Returns the mount point with the longest matching prefix, because several mounts can
/// share a device. The home filesystem always uses the home trash.
fn mount_point_of(path: &Path) -> Option<PathBuf> {
    // A not-yet-existing object has no metadata; its parent decides the filesystem.
    let stat = match fs::metadata(path) {
        Ok(stat) => stat,
        Err(_) => fs::metadata(path.parent()?).ok()?,
    };
    let device = stat.dev();
    let mounts = fs::read_to_string("/proc/mounts").ok()?;
    let mut best: Option<PathBuf> = None;
    for line in mounts.lines() {
        let mut fields = line.split_whitespace();
        if fields.next().is_none() {
            continue;
        }
        let Some(mount) = fields.next() else { continue };
        // /proc/mounts escapes spaces as \040.
        let mount = mount.replace("\\040", " ");
        let mount_path = PathBuf::from(mount);
        let Ok(mount_stat) = fs::metadata(&mount_path) else { continue };
        if mount_stat.dev() != device {
            continue;
        }
        if !path.starts_with(&mount_path) && mount_path != Path::new("/") {
            continue;
        }
        let better = best
            .as_ref()
            .is_none_or(|current| mount_path.as_os_str().len() > current.as_os_str().len());
        if better {
            best = Some(mount_path);
        }
    }
    best
}

/// Directories that may hold the trash for `path`, in probe order.
fn candidate_trash_roots(path: &Path) -> Vec<TrashLocation> {
    let mut roots = Vec::new();
    if let Some(home) = home_trash() {
        roots.push(TrashLocation { root: home, mount_scoped: false });
    }
    let uid = unsafe { libc::getuid() };
    if let Some(mount) = mount_point_of(path) {
        if mount != Path::new("/") || !path.starts_with("/home") {
            roots.push(TrashLocation {
                root: mount.join(".Trash").join(uid.to_string()),
                mount_scoped: true,
            });
            roots.push(TrashLocation {
                root: mount.join(format!(".Trash-{uid}")),
                mount_scoped: true,
            });
        }
    }
    roots
}

/// Create `files/` and `info/` for a trash root the first time it is used.
fn ensure_layout(root: &Path) -> Result<(), VfsError> {
    for child in ["files", "info"] {
        let dir = root.join(child);
        match fs::create_dir_all(&dir) {
            Ok(()) => {},
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {},
            Err(error) => return Err(io_error(error, &dir)),
        }
        // Private by default; the spec requires the directories to be user-owned.
        let _ = fs::set_permissions(&dir, fs::Permissions::from_mode(0o700));
    }
    Ok(())
}

/// Whether the caller may write into an existing per-mount trash (spec §"Directory
/// Verification"): the directory must be ours, a directory, not a symlink and not
/// writable by others unless it has the sticky bit.
fn usable_mount_trash(root: &Path) -> bool {
    let Ok(meta) = fs::symlink_metadata(root) else { return false };
    let uid = unsafe { libc::getuid() };
    if !meta.is_dir() || meta.uid() != uid {
        return false;
    }
    let mode = meta.mode();
    let sticky = mode & 0o1000 != 0;
    let group_writable = mode & 0o020 != 0;
    let other_writable = mode & 0o002 != 0;
    !(group_writable || other_writable) || sticky
}

fn percent_encode(path: &Path) -> String {
    let mut out = String::with_capacity(path.as_os_str().len());
    for &byte in path.as_os_str().as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => {
                out.push(byte as char);
            },
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn percent_decode(value: &str) -> Result<OsString, VfsError> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            if index + 2 >= bytes.len() {
                return Err(invalid("truncated percent escape in .trashinfo Path"));
            }
            let hex = std::str::from_utf8(&bytes[index + 1..index + 3])
                .map_err(|_| invalid("invalid percent escape in .trashinfo Path"))?;
            let byte = u8::from_str_radix(hex, 16)
                .map_err(|_| invalid("invalid percent escape in .trashinfo Path"))?;
            out.push(byte);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    Ok(OsString::from_vec(out))
}

/// Local time formatting required by the spec: `YYYY-MM-DDTHH:MM:SS`.
fn deletion_date() -> String {
    // SAFETY: `localtime_r` writes into the provided struct and takes a valid time_t.
    unsafe {
        let mut now: libc::time_t = 0;
        libc::time(&mut now);
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&now, &mut tm).is_null() {
            return String::from("1970-01-01T00:00:00");
        }
        format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
            tm.tm_year + 1900,
            tm.tm_mon + 1,
            tm.tm_mday,
            tm.tm_hour,
            tm.tm_min,
            tm.tm_sec
        )
    }
}

/// Parse a `.trashinfo` body. Unknown keys are ignored (the spec allows extensions);
/// a missing `Path`, a relative `Path` and a `Path` containing `..` are rejected.
pub fn parse_info(body: &str) -> Result<(PathBuf, String), VfsError> {
    let mut in_group = false;
    let mut path: Option<OsString> = None;
    let mut date = String::new();
    for raw in body.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') {
            in_group = line.eq_ignore_ascii_case("[Trash Info]");
            continue;
        }
        if !in_group {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else { continue };
        match key.trim() {
            "Path" => path = Some(percent_decode(value.trim())?),
            "DeletionDate" => date = value.trim().to_owned(),
            _ => {},
        }
    }
    let path = path.ok_or_else(|| invalid(".trashinfo has no Path entry"))?;
    let path = PathBuf::from(path);
    if !path.is_absolute() || path.components().any(|part| part == std::path::Component::ParentDir)
    {
        return Err(invalid(".trashinfo Path must be absolute and free of '..'"));
    }
    Ok((path, date))
}

/// Read one `.trashinfo` file. Refuses to follow a symlink leaf.
fn read_info(info_path: &Path) -> Result<(PathBuf, String), VfsError> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(info_path)
        .map_err(|error| io_error(error, info_path))?;
    let meta = file.metadata().map_err(|error| io_error(error, info_path))?;
    if !meta.is_file() || meta.len() > 64 * 1024 {
        return Err(invalid("refusing an oversized or non-regular .trashinfo"));
    }
    let body = fs::read_to_string(info_path).map_err(|error| io_error(error, info_path))?;
    parse_info(&body)
}

/// List a trash directory. Unreadable or malformed entries are reported, not skipped:
/// a silent skip would hide files the user cannot restore.
pub fn list(location: &TrashLocation) -> Result<(Vec<TrashEntry>, Vec<String>), VfsError> {
    let info_dir = location.root.join("info");
    let files_dir = location.root.join("files");
    let mut entries = Vec::new();
    let mut problems = Vec::new();
    let Ok(read) = fs::read_dir(&info_dir) else {
        return Ok((entries, problems));
    };
    for item in read {
        let Ok(item) = item else { continue };
        let info_path = item.path();
        let Some(name) = info_path.file_name().and_then(OsStr::to_str).map(str::to_owned) else {
            problems.push(format!("{info_path:?}: non-UTF-8 trashinfo name"));
            continue;
        };
        // The object keeps its full name: "restore-me.txt" + ".trashinfo", not a
        // replaced extension ("restore-me" without ".txt" would lose the suffix).
        let Some(object_name) = name.strip_suffix(".trashinfo") else { continue };
        if object_name.is_empty() {
            problems.push(format!("{info_path:?}: empty object name"));
            continue;
        }
        match read_info(&info_path) {
            Ok((original, deletion_date)) => entries.push(TrashEntry {
                name: OsString::from(object_name),
                original,
                deletion_date,
                info_path: info_path.clone(),
                object_path: files_dir.join(object_name),
            }),
            Err(error) => problems.push(format!("{info_path:?}: {error}")),
        }
    }
    entries.sort_by(|a, b| b.deletion_date.cmp(&a.deletion_date));
    Ok((entries, problems))
}

/// Whether a `.trashinfo` name is already taken.
fn name_taken(files_dir: &Path, info_dir: &Path, name: &OsStr) -> bool {
    let mut info_name = name.to_owned();
    info_name.push(".trashinfo");
    files_dir.join(name).symlink_metadata().is_ok() || info_dir.join(info_name).exists()
}

/// Pick a unique object name the way the spec describes: the original name, then the
/// name with a numeric suffix, all within the filesystem name length limit.
fn unique_name(files_dir: &Path, info_dir: &Path, original: &OsStr) -> OsString {
    let base = original.to_string_lossy().into_owned();
    if !name_taken(files_dir, info_dir, original) {
        return original.to_owned();
    }
    let stem = {
        let (stem, extension) = match base.rsplit_once('.') {
            Some((stem, extension)) if !stem.is_empty() => (stem.to_owned(), Some(extension.to_owned())),
            _ => (base.clone(), None),
        };
        (stem, extension)
    };
    for counter in 1..=10_000 {
        let candidate = match &stem.1 {
            Some(extension) => format!("{}.{counter}.{extension}", stem.0),
            None => format!("{}.{counter}", stem.0),
        };
        let candidate = OsString::from(candidate);
        if !name_taken(files_dir, info_dir, &candidate) {
            return candidate;
        }
    }
    let mut hasher = DefaultHasher::new();
    original.hash(&mut hasher);
    OsString::from(format!("{base}.{:02x}", hasher.finish() & 0xff_ff_ff_ff))
}

/// Next available trash root for an object at `original`.
fn trash_root_for(original: &Path) -> Result<TrashLocation, VfsError> {
    for location in candidate_trash_roots(original) {
        // An existing per-mount trash must pass the spec's directory verification;
        // an absent one is created below with private permissions.
        if location.mount_scoped
            && location.root.exists()
            && !usable_mount_trash(&location.root)
        {
            continue;
        }
        ensure_layout(&location.root)?;
        return Ok(location);
    }
    Err(invalid("no usable trash directory for this filesystem"))
}

/// Move one object into the trash and write its `.trashinfo`.
///
/// The `.trashinfo` is created before the object moves, so a crash can leave an info
/// file without an object but never an orphaned object; restoring such an entry fails
/// with a clear error instead of guessing.
pub fn trash(original: &Path) -> Result<TrashedObject, VfsError> {
    if !original.is_absolute() {
        return Err(invalid("only absolute paths can be trashed"));
    }
    if original.symlink_metadata().is_err() {
        return Err(io_error(io::Error::from(io::ErrorKind::NotFound), original));
    }
    if let Some(trash_dir_of_same_fs) = original
        .ancestors()
        .find(|ancestor| ancestor.file_name().is_some_and(|name| name == "files"))
    {
        // Refuse to trash an object that already lives inside a trash directory.
        if trash_dir_of_same_fs.parent().is_some_and(|parent| parent.join("info").is_dir()) {
            return Err(invalid("the object is already inside the trash"));
        }
    }
    let location = trash_root_for(original)?;
    let files_dir = location.root.join("files");
    let info_dir = location.root.join("info");
    let original_name = original
        .file_name()
        .ok_or_else(|| invalid("cannot trash the filesystem root"))?
        .to_owned();
    let name = unique_name(&files_dir, &info_dir, &original_name);
    let mut info_name = name.clone();
    info_name.push(".trashinfo");
    let info_path = info_dir.join(&info_name);
    let body = format!(
        "[Trash Info]\nPath={}\nDeletionDate={}\n",
        percent_encode(original),
        deletion_date()
    );
    let mut info_file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(&info_path)
        .map_err(|error| io_error(error, &info_path))?;
    info_file.write_all(body.as_bytes()).map_err(|error| io_error(error, &info_path))?;
    info_file.sync_all().map_err(|error| io_error(error, &info_path))?;
    drop(info_file);

    let target = files_dir.join(&name);
    match fs::rename(original, &target) {
        Ok(()) => {},
        Err(error) => {
            // The object did not move: roll back only the info file we just created.
            let _ = fs::remove_file(&info_path);
            return Err(io_error(error, original));
        },
    }
    Ok(TrashedObject { original: original.to_path_buf(), trashed: target, info: info_path })
}

/// Read the original path recorded for a trashed object.
pub fn original_path_of(entry: &TrashEntry) -> Result<PathBuf, VfsError> {
    let (original, _) = read_info(&entry.info_path)?;
    Ok(original)
}

/// Remove a `.trashinfo` after its object left the trash (restore or permanent delete).
pub fn remove_info(entry: &TrashEntry) -> Result<(), VfsError> {
    fs::remove_file(&entry.info_path).map_err(|error| io_error(error, &entry.info_path))
}

/// Path used by restore: the recorded original, or `original_alt` when the caller has
/// confirmed an alternative because the original location is occupied.
#[must_use]
pub fn restore_target(entry: &TrashEntry, alternative: Option<&Path>) -> PathBuf {
    alternative.map_or_else(|| entry.original.clone(), Path::to_path_buf)
}

/// Move a trashed object back. The caller decides the destination: the recorded
/// original path, or an alternative the user picked because the original is occupied.
/// The `.trashinfo` is removed only after the object has actually moved.
pub fn restore(entry: &TrashEntry, destination: &Path) -> Result<(), VfsError> {
    if !destination.is_absolute() {
        return Err(invalid("restore destination must be absolute"));
    }
    if destination.symlink_metadata().is_ok() {
        // The spec forbids silently renaming on collision: the caller must offer a choice.
        return Err(invalid(format!("restore destination is occupied: {}", destination.display())));
    }
    if entry.object_path.symlink_metadata().is_err() {
        return Err(io_error(io::Error::from(io::ErrorKind::NotFound), &entry.object_path));
    }
    if let Some(parent) = destination.parent() {
        if !parent.is_dir() {
            return Err(invalid(format!("restore parent does not exist: {}", parent.display())));
        }
    }
    fs::rename(&entry.object_path, destination).map_err(|error| io_error(error, destination))?;
    // The namespace change succeeded; a stale trashinfo would make the entry reappear,
    // so removal failure is reported as an uncertain operation instead of success.
    fs::remove_file(&entry.info_path).map_err(|error| io_error(error, &entry.info_path))?;
    Ok(())
}

/// Permanently delete a trashed object and its `.trashinfo`.
///
/// This is the explicit "empty trash" path (REQ-OPS-064): callers must confirm it and
/// must never bind it to the plain Delete key.
pub fn purge(entry: &TrashEntry) -> Result<(), VfsError> {
    let meta = entry
        .object_path
        .symlink_metadata()
        .map_err(|error| io_error(error, &entry.object_path))?;
    let result = if meta.is_dir() {
        fs::remove_dir_all(&entry.object_path)
    } else {
        fs::remove_file(&entry.object_path)
    };
    result.map_err(|error| io_error(error, &entry.object_path))?;
    fs::remove_file(&entry.info_path).map_err(|error| io_error(error, &entry.info_path))
}

/// Handle used to keep the trash directories alive while a restore runs.
pub fn open_dir(path: &Path) -> Result<File, VfsError> {
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_PATH | libc::O_DIRECTORY | libc::O_CLOEXEC)
        .open(path)
        .map_err(|error| io_error(error, path))
}