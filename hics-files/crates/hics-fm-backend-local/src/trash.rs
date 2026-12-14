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
    fs::{self, File, OpenOptions},
    hash::{Hash, Hasher},
    io::{self, Read, Write},
    os::fd::AsRawFd,
    os::unix::ffi::{OsStrExt, OsStringExt},
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    path::{Component, Path, PathBuf},
};

/// `[Trash Info]`, the mandatory first line of every `.trashinfo`
/// (<https://specifications.freedesktop.org/trash/1.0/#contents-of-a-trash-directory>).
const GROUP_HEADER: &str = "[Trash Info]";

/// Longest `.trashinfo` body accepted from another application.
const MAX_INFO_BYTES: u64 = 64 * 1024;

/// One entry of `<trash>/info/<name>.trashinfo`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrashEntry {
    /// File name shared by `files/<name>` and `info/<name>.trashinfo`, exact bytes.
    pub name: OsString,
    /// Absolute original path, decoded bytes resolved against a known base if relative.
    pub original: PathBuf,
    /// Local-time deletion stamp exactly as recorded.
    pub deletion_date: String,
    /// Absolute path of the `.trashinfo` file backing this entry.
    pub info_path: PathBuf,
    /// Absolute path of the object inside `files/`.
    pub object_path: PathBuf,
    /// `(device, inode)` of the `.trashinfo` that was read. Removal goes through this
    /// identity: unlinking by pathname after another instance re-created the entry would
    /// delete that newer entry's description and orphan its object.
    pub info_identity: (u64, u64),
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

pub(crate) fn invalid(message: impl Into<String>) -> VfsError {
    VfsError::InvalidInput(message.into())
}

pub(crate) fn io_error(error: io::Error, path: &Path) -> VfsError {
    // The URI is only context for the message; a path the URI type rejects (for
    // example a one-line limit) must not hide the original io error.
    match Uri::from_absolute_bytes(path.as_os_str().as_bytes()) {
        Ok(uri) => VfsError::from_io(error, &uri),
        Err(_) => VfsError::Io { source: error, uri: None },
    }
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
    let status = unsafe {
        libc::renameat2(
            from_dir.as_raw_fd(),
            from.as_ptr(),
            to_dir.as_raw_fd(),
            to.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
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
fn open_directory(path: &Path) -> Result<File, VfsError> {
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_PATH | libc::O_DIRECTORY | libc::O_CLOEXEC)
        .open(path)
        .map_err(|error| io_error(error, path))
}

/// Sync a directory so the entries created in it survive a crash.
fn sync_directory(dir: &Path) -> Result<(), VfsError> {
    // An `O_PATH` descriptor cannot be synced, so this opens read-only instead.
    let handle = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_CLOEXEC)
        .open(dir)
        .map_err(|error| io_error(error, dir))?;
    handle.sync_all().map_err(|error| io_error(error, dir))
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

/// Every trash directory the user can see, home trash first.
///
/// Spec (<https://specifications.freedesktop.org/trash/1.0/#trash-directories>):
/// “For showing trashed files, implementations SHOULD support (1) and (2) at the same
/// time”, i.e. the home trash *and* the per-mount trashes of every mounted top directory.
///
/// Only locations that already exist as a usable trash are returned: discovery never
/// creates a directory, because listing must not have side effects. Each candidate is
/// checked with the same rules as trashing — a real directory, owned by this user, not a
/// symlink — so a foreign `.Trash` is never listed.
///
/// Directories are de-duplicated by device and inode, so a top directory that is also the
/// home filesystem contributes one entry, not two.
#[must_use]
pub fn discover_all() -> Vec<TrashLocation> {
    let uid = current_uid();
    let mut found: Vec<TrashLocation> = Vec::new();
    let mut seen: Vec<(u64, u64)> = Vec::new();
    let mut consider = |root: PathBuf, mount_scoped: bool| {
        if !usable_existing_trash(&root, uid) {
            return;
        }
        let Ok(meta) = fs::symlink_metadata(root.join("files")) else { return };
        if seen.contains(&(meta.dev(), meta.ino())) {
            return;
        }
        seen.push((meta.dev(), meta.ino()));
        found.push(TrashLocation { root, mount_scoped });
    };
    if let Some(home) = home_trash() {
        consider(home, false);
    }
    for topdir in mount_points() {
        // Method (1): the administrator's shared `.Trash`, then this user's subdirectory.
        let shared = topdir.join(".Trash");
        if topdir_trash_passes(&shared, uid) {
            consider(shared.join(uid.to_string()), true);
        }
        // Method (2): the per-user directory on that mount.
        consider(private_trash_root(&topdir, uid), true);
    }
    found
}

/// Whether `root` is an existing trash this user may list: a real directory, owned by
/// `uid`, with real `files/` and `info/` children.
///
/// Exposed for tests: [`discover_all`] can only reach directories that sit on a real mount
/// point, so the rejection rules are pinned here where a test can build each case.
pub fn usable_existing_trash(root: &Path, uid: u32) -> bool {
    if verify_trash_root(root, uid).is_err() {
        return false;
    }
    ["files", "info"].iter().all(|child| {
        let path = root.join(child);
        fs::symlink_metadata(&path)
            .is_ok_and(|meta| meta.is_dir() && !meta.file_type().is_symlink())
    })
}

/// Every mount point from `/proc/mounts` that is an absolute, real directory.
///
/// This is the *path* list only; identity decisions stay with [`MountFacts`]. Order is the
/// kernel's, and duplicates (one filesystem mounted twice) are kept because each mount can
/// carry its own `.Trash-$uid`.
fn mount_points() -> Vec<PathBuf> {
    let Ok(mounts) = fs::read("/proc/mounts") else { return Vec::new() };
    let mut points = Vec::new();
    for line in mounts.split(|byte| *byte == b'\n') {
        let mut fields = line.split(|byte| *byte == b' ');
        if fields.next().is_none() {
            continue;
        }
        let Some(mount) = fields.next() else { continue };
        let path = PathBuf::from(OsString::from_vec(unescape_mount_path(mount)));
        if path.components().next() != Some(Component::RootDir) || !path.is_dir() {
            continue;
        }
        points.push(path);
    }
    points
}

/// The numeric user id used for `$topdir/.Trash/$uid` and `$topdir/.Trash-$uid`.
#[must_use]
pub fn current_uid() -> u32 {
    // SAFETY: `getuid` has no preconditions and cannot fail.
    unsafe { libc::getuid() }
}

/// Current `statfs(2)` flags of `path`, or `0` when they cannot be read.
///
/// The flags are part of the filesystem identity used by [`MountFacts`], and the only
/// mount property that decides whether a top directory can receive a trash at all.
fn statfs_flags(path: &Path) -> u64 {
    let Ok(name) = CString::new(path.as_os_str().as_bytes()) else { return 0 };
    let mut buffer = std::mem::MaybeUninit::<libc::statfs>::uninit();
    // SAFETY: `name` is NUL-terminated and points at a valid path; statfs initialises the
    // whole struct on success, which is the only case the value is read.
    let status = unsafe { libc::statfs(name.as_ptr(), buffer.as_mut_ptr()) };
    if status != 0 {
        return 0;
    }
    // SAFETY: the successful call above initialised the struct.
    let filled = unsafe { buffer.assume_init() };
    // `f_type` is a kernel fs-magic value: it is compared as bits, so the sign it carries
    // on some libc bindings is not meaningful here.
    #[allow(clippy::cast_sign_loss)]
    let magic = filled.f_type as u64;
    magic
}

/// `statx(2)` mount id of `path`, when the kernel reports one.
///
/// The mount id identifies a *mount*, so it separates two mounts that share `st_dev`
/// (two btrfs subvolumes, or a bind mount of the same tree) and unites one mount reached
/// through different paths.
fn mount_id_of(path: &Path) -> Option<u64> {
    let Ok(name) = CString::new(path.as_os_str().as_bytes()) else { return None };
    let mut raw = std::mem::MaybeUninit::<libc::statx>::uninit();
    // SAFETY: `name` is NUL-terminated; statx fills the struct on success, the only case
    // it is read.
    let status = unsafe {
        libc::statx(
            libc::AT_FDCWD,
            name.as_ptr(),
            libc::AT_SYMLINK_NOFOLLOW | libc::AT_NO_AUTOMOUNT | libc::AT_STATX_FORCE_SYNC,
            libc::STATX_BASIC_STATS | libc::STATX_MNT_ID,
            raw.as_mut_ptr(),
        )
    };
    if status != 0 {
        return None;
    }
    // SAFETY: the successful call above initialised the struct.
    let filled = unsafe { raw.assume_init() };
    (filled.stx_mask & libc::STATX_MNT_ID != 0).then_some(filled.stx_mnt_id)
}

/// A filesystem as seen from one path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MountFacts {
    /// `st_dev` of the path (or of its nearest existing ancestor).
    pub device: u64,
    /// `statx` mount id when the kernel reports one: a unique mount instance, so two
    /// btrfs subvolumes (which share `st_dev`) still differ.
    pub mount_id: Option<u64>,
    /// `statfs(2)` flags of the filesystem.
    pub flags: u64,
}

impl MountFacts {
    /// Whether two paths are on the same filesystem.
    ///
    /// “Same filesystem” is decided conservatively: a differing `st_dev`, a differing
    /// mount id or a differing flag set all mean “different”, so an object is never
    /// renamed across a filesystem boundary. `st_dev` alone is not sufficient, because a
    /// btrfs filesystem gives every subvolume the same device number and a bind mount
    /// reports the mounted filesystem's device; the mount id closes both gaps, and the
    /// flag set closes the case of one device mounted read-only elsewhere.
    #[must_use]
    pub fn same_filesystem(&self, other: &Self) -> bool {
        self.device == other.device
            && match (self.mount_id, other.mount_id) {
                (Some(left), Some(right)) => left == right,
                _ => true,
            }
            && self.flags == other.flags
    }
}

/// Mount facts of a path; a symlinked path is followed, because the operation touches
/// its target. `None` when the path and all its ancestors are missing.
#[must_use]
pub fn mount_facts(path: &Path) -> Option<MountFacts> {
    let mut probe = path;
    let stat = loop {
        match fs::metadata(probe) {
            Ok(stat) => break stat,
            Err(_) => probe = probe.parent()?,
        }
    };
    Some(MountFacts {
        device: stat.dev(),
        mount_id: mount_id_of(probe),
        flags: statfs_flags(probe),
    })
}

/// Whether `path` is a directory that can receive new entries.
fn is_writable_directory(path: &Path) -> bool {
    path.is_dir() && statfs_flags(path) & libc::ST_RDONLY == 0
}

fn mode_of(path: &Path) -> Result<u32, VfsError> {
    Ok(fs::symlink_metadata(path).map_err(|error| io_error(error, path))?.mode())
}

/// Tighten `path` to owner-only permissions when other users can reach it.
fn make_private(path: &Path) -> Result<(), VfsError> {
    if mode_of(path)? & 0o077 != 0 {
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))
            .map_err(|error| io_error(error, path))?;
    }
    Ok(())
}

/// Create `files/` and `info/` for a trash root that already exists.
///
/// Spec: “A trash directory contains two subdirectories, named info and files”
/// (<https://specifications.freedesktop.org/trash/1.0/#contents-of-a-trash-directory>).
///
/// Neither subdirectory may be a symlink: following one would chmod a foreign directory
/// to `0700` and later rename objects into it.
pub fn ensure_layout(root: &Path) -> Result<(), VfsError> {
    for child in ["files", "info"] {
        let dir = root.join(child);
        match fs::symlink_metadata(&dir) {
            Ok(meta) if meta.file_type().is_symlink() => {
                return Err(invalid(format!(
                    "refusing a symbolic link as a trash subdirectory: {}",
                    dir.display()
                )));
            },
            Ok(meta) if meta.is_dir() => {},
            Ok(_) => {
                return Err(invalid(format!(
                    "trash subdirectory is not a directory: {}",
                    dir.display()
                )));
            },
            Err(_) => fs::create_dir_all(&dir).map_err(|error| io_error(error, &dir))?,
        }
        make_private(&dir)?;
    }
    Ok(())
}

/// Create a private trash root (`files/` + `info/` inside it) or tighten an existing one.
///
/// Spec: “When trashing a file, if this directory does not exist for the current user,
/// the implementation MUST immediately create it, without any warnings or delays for the
/// user” — for both `$topdir/.Trash/$uid` and `$topdir/.Trash-$uid`.
pub fn create_private_directory(path: &Path) -> Result<(), VfsError> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => {
            return Err(invalid(format!(
                "refusing a symbolic link as a trash root: {}",
                path.display()
            )));
        },
        Ok(meta) if meta.is_dir() => {},
        Ok(_) => return Err(invalid(format!("trash root is not a directory: {}", path.display()))),
        Err(_) => fs::create_dir_all(path).map_err(|error| io_error(error, path))?,
    }
    make_private(path)?;
    ensure_layout(path)
}

/// Ownership and type checks, factored out so they can be tested without root.
pub fn verify_trash_root(path: &Path, expected_uid: u32) -> Result<(), VfsError> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => {
            Err(invalid(format!("trash root is a symbolic link: {}", path.display())))
        },
        Ok(meta) if !meta.is_dir() => {
            Err(invalid(format!("trash root is not a directory: {}", path.display())))
        },
        Ok(meta) if meta.uid() != expected_uid => Err(invalid(format!(
            "trash root has a foreign owner (uid {} != {expected_uid}): {}",
            meta.uid(),
            path.display()
        ))),
        Ok(_) => Ok(()),
        Err(error) => Err(io_error(error, path)),
    }
}

/// Permission rule for an administrator-created `$topdir/.Trash`.
///
/// Spec (<https://specifications.freedesktop.org/trash/1.0/#trash-directories>, method 1):
/// “An administrator can create an $topdir/.Trash directory. The permissions on this
/// directories should permit all users who can trash files at all to write in it.; and
/// the “sticky bit” in the permissions must be set”, and “If this directory is present,
/// the implementation MUST, by default, check for the “sticky bit””.
///
/// The check is applied by default, so a `.Trash` that other users could rename or delete
/// entries in (group- or world-writable without the sticky bit) fails and the
/// implementation falls back to method (2). A private `.Trash` needs no sticky bit,
/// because nobody but its owner can touch it.
fn usable_shared_directory(mode: u32) -> bool {
    (mode & 0o022) == 0 || mode & 0o1000 != 0
}

/// Whether `$topdir/.Trash` passes every check the spec lists for it.
///
/// Spec: “The implementation also MUST check that this directory is not a symbolic link.
/// If any of these checks fail, the implementation MUST NOT use this directory for either
/// trashing or undeleting files, even if an appropriate $uid directory (see below)
/// already exists in it.”
fn topdir_trash_passes(path: &Path, expected_uid: u32) -> bool {
    if verify_trash_root(path, expected_uid).is_err() {
        return false;
    }
    fs::symlink_metadata(path).is_ok_and(|meta| usable_shared_directory(meta.mode()))
}

/// Whether a top-directory trash can be created or reused for `uid`.
///
/// Used by tests to tell the two spec outcomes apart: when this is true the per-mount
/// trash must win, and when it is false the home-trash failsafe is the documented result.
#[must_use]
pub fn mount_candidates_available(topdir: &Path, uid: u32) -> bool {
    matches!(mount_candidates(topdir, uid), MountTrashOutcome::Ready(_))
}

/// `$topdir/.Trash/$uid`: the per-user trash inside an administrator's shared `.Trash`.
fn shared_trash_root(topdir: &Path, uid: u32) -> PathBuf {
    topdir.join(".Trash").join(uid.to_string())
}

/// `$topdir/.Trash-$uid`: the per-user trash used when `.Trash` is absent or unusable.
fn private_trash_root(topdir: &Path, uid: u32) -> PathBuf {
    topdir.join(format!(".Trash-{uid}"))
}

/// Whether a top directory can carry a per-mount trash at all.
fn topdir_accepts_trash(topdir: &Path) -> bool {
    !topdir.as_os_str().is_empty() && is_writable_directory(topdir)
}

/// Result of applying the spec's two top-directory methods on one top directory.
#[derive(Debug)]
enum MountTrashOutcome {
    /// A per-mount trash root, already carrying `files/` and `info/`.
    Ready(PathBuf),
    /// Neither method (1) nor (2) worked; the spec then allows the home trash.
    Unavailable,
}

/// Apply the spec's method (1) then method (2) on one top directory.
///
/// Spec (<https://specifications.freedesktop.org/trash/1.0/#trash-directories>):
/// “If the directory exists and passes the checks, a subdirectory of the $topdir/.Trash
/// directory is to be used as the user's trash directory for this partition/device. The
/// name of this subdirectory is the numeric identifier of the current user
/// ($topdir/.Trash/$uid).” and “If an $topdir/.Trash directory is absent, an
/// $topdir/.Trash-$uid directory is to be used”.
///
/// When method (1) fails at any point (the `.Trash` fails the checks, its `$uid`
/// subdirectory belongs to someone else, or the system refuses to create it), the spec
/// requires the fallback: “When trashing a file, if the method (1) fails at any point …
/// the implementation MUST, by default, fall back to method (2)”.
fn mount_candidates(topdir: &Path, uid: u32) -> MountTrashOutcome {
    let shared = topdir.join(".Trash");
    if fs::symlink_metadata(&shared).is_ok() {
        if topdir_trash_passes(&shared, uid) {
            let root = shared_trash_root(topdir, uid);
            // An existing `$topdir/.Trash/$uid` that is a symlink, foreign or a file is
            // not ours to use; the creation below then fails and method (2) follows.
            let ours_or_absent =
                verify_trash_root(&root, uid).is_ok() || fs::symlink_metadata(&root).is_err();
            if ours_or_absent && create_private_directory(&root).is_ok() {
                return MountTrashOutcome::Ready(root);
            }
        }
    } else {
        let root = private_trash_root(topdir, uid);
        if fs::symlink_metadata(&root).is_err() && create_private_directory(&root).is_ok() {
            return MountTrashOutcome::Ready(root);
        }
    }
    // Fallback to method (2). An existing `.Trash-$uid` must be verifiably ours before it
    // is reused; otherwise it is left alone rather than adopted.
    let root = private_trash_root(topdir, uid);
    let ours = match fs::symlink_metadata(&root) {
        Ok(_) => verify_trash_root(&root, uid).is_ok(),
        Err(_) => true,
    };
    if ours && create_private_directory(&root).is_ok() {
        return MountTrashOutcome::Ready(root);
    }
    MountTrashOutcome::Unavailable
}

/// The trash root to use for `original`, following the spec's selection rules.
///
/// Spec (<https://specifications.freedesktop.org/trash/1.0/#trash-directories>): the home
/// trash “SHOULD function as the user's main trash directory. Files that the user trashes
/// from the same file system (device/partition) SHOULD be stored here”; top-directory
/// trashing selects `$topdir/.Trash/$uid` when `.Trash` passes the checks and
/// `$topdir/.Trash-$uid` otherwise; and “If both (1) and (2) fail (that is, no
/// $topdir/.Trash directory exists, and an attempt to create $topdir/.Trash-$uid fails),
/// the implementation MUST either trash the file into the user's “home trash” or refuse
/// to trash it.”
///
/// The home trash is used when the object is on the filesystem that owns it, and as the
/// spec's fallback otherwise — but only if it is on the same filesystem as the object: a
/// `rename(2)` across filesystems fails with `EXDEV` and copying is not implemented here,
/// so using another filesystem's trash would lose the file. In that case the operation is
/// refused, which the spec explicitly allows.
fn choose_trash_root(original: &Path) -> Result<TrashLocation, VfsError> {
    let uid = current_uid();
    let home = home_trash().ok_or_else(home_unavailable_error)?;
    let same_filesystem = mount_facts(&home)
        .zip(mount_facts(original))
        .is_some_and(|(home_facts, object_facts)| home_facts.same_filesystem(&object_facts));
    let matching = mount_point_of(original).filter(|dir| topdir_accepts_trash(dir));
    let Some(topdir) = matching else {
        // No top directory is known for this path, so nothing can be mounted on another
        // filesystem: the home trash is the only trash, exactly as the spec's main rule
        // describes.
        create_private_directory(&home)?;
        return Ok(TrashLocation { root: home, mount_scoped: false });
    };
    if same_filesystem {
        // The home trash is on the filesystem this object lives on: store it there.
        create_private_directory(&home)?;
        return Ok(TrashLocation { root: home, mount_scoped: false });
    }
    if let MountTrashOutcome::Ready(root) = mount_candidates(&topdir, uid) {
        return Ok(TrashLocation { root, mount_scoped: true });
    }
    // Both top-directory methods failed. Spec §5 permits the "failsafe" outcome here:
    // trashing into the home trash by copying. That needs a filesystem that can hold the
    // object, so it is offered only when the home trash is writable and the object is not
    // larger than the free space — otherwise refusing is the only option that cannot lose
    // the object.
    if home_can_accept(&home, original) {
        create_private_directory(&home)?;
        return Ok(TrashLocation { root: home, mount_scoped: false });
    }
    Err(invalid(format!(
        "no usable trash directory on this filesystem for {}: `{}` has neither a usable \
         .Trash/$uid nor a creatable .Trash-$uid, and the home trash cannot accept the \
         object either (cross-filesystem copy refused)",
        original.display(),
        topdir.display()
    )))
}

/// Copy into the fallback trash without destructively retiring the source.
/// Linux has no conditional unlink-by-inode; descriptor checks cannot authorize
/// unlinking a mutable pathname. Explicit retirement belongs to the operation engine.
fn copy_into_trash(
    original: &Path,
    target: &Path,
    info_path: &Path,
    info_dir: &Path,
) -> Result<(), VfsError> {
    copy_into_trash_with(original, target, info_path, info_dir, || Ok(()))
}

/// Test barrier at the point where source replacement/addition used to be deleted.
fn copy_into_trash_with(
    original: &Path,
    target: &Path,
    info_path: &Path,
    info_dir: &Path,
    after_copy: impl FnOnce() -> io::Result<()>,
) -> Result<(), VfsError> {
    // Creation acknowledgement, not a pathname existence check: an EEXIST target
    // belongs to somebody else and must never acquire this operation's trashinfo.
    let mut root_created = false;
    let copied = copy_tree_into_trash(original, target, &mut root_created)
        .and_then(|()| target.parent().map_or(Ok(()), sync_directory));
    if let Err(error) = copied {
        // Never recursively clean up a mutable destination pathname. Another writer
        // could have replaced it or added data; keep uncertain data for explicit review.
        if root_created {
            return Err(VfsError::Published {
                uri: Uri::from_absolute_bytes(target.as_os_str().as_bytes())
                    .map_err(|error| invalid(error.to_string()))?,
                source: io::Error::other(format!(
                    "cross-filesystem trash is incomplete: source `{}` was not removed; \
                     a possibly partial copy at `{}` was retained: {error}",
                    original.display(),
                    target.display()
                )),
            });
        }
        rollback_claim(info_dir, info_path);
        return Err(error);
    }
    // The seam has no production failure; tests propagate fixture I/O without panic.
    let barrier_detail = match after_copy() {
        Ok(()) => String::new(),
        Err(error) => format!("; copy barrier failed: {error}"),
    };
    // Preserve the info so the retained copy remains discoverable. Published is an
    // error, never a completed trash receipt. The copy is not a filesystem snapshot.
    Err(VfsError::Published {
        uri: Uri::from_absolute_bytes(target.as_os_str().as_bytes())
            .map_err(|error| invalid(error.to_string()))?,
        source: io::Error::other(format!(
            "cross-filesystem trash is incomplete: a copy was kept at `{}`; source `{}` \
             was not removed and must be reviewed explicitly; the copy is not a snapshot{barrier_detail}",
            target.display(),
            original.display()
        )),
    })
}

/// Copy a regular file, directory or symlink, preserving permission bits.
/// This is not a snapshot or a verification receipt and never authorizes source removal.
///
/// Symlinks are recreated as symlinks and never followed: a link inside the trashed tree
/// must stay a link, both for fidelity and because following it could copy data from
/// outside the tree into the trash.
fn copy_tree_into_trash(source: &Path, target: &Path, created: &mut bool) -> Result<(), VfsError> {
    let meta = fs::symlink_metadata(source).map_err(|error| io_error(error, source))?;
    if meta.file_type().is_symlink() {
        let link = fs::read_link(source).map_err(|error| io_error(error, source))?;
        std::os::unix::fs::symlink(&link, target).map_err(|error| io_error(error, target))?;
        *created = true;
        return Ok(());
    }
    if !meta.is_dir() {
        if !meta.is_file() {
            return Err(invalid("special files cannot be copied into the fallback trash"));
        }
        let mut input = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(source)
            .map_err(|error| io_error(error, source))?;
        if !input.metadata().map_err(|error| io_error(error, source))?.is_file() {
            return Err(invalid("source changed to a non-regular file during trash copy"));
        }
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(target)
            .map_err(|error| io_error(error, target))?;
        *created = true;
        io::copy(&mut input, &mut output).map_err(|error| io_error(error, target))?;
        // Permissions are applied after the copy so a read-only source stays copyable.
        output.set_permissions(meta.permissions()).map_err(|error| io_error(error, target))?;
        output.sync_all().map_err(|error| io_error(error, target))?;
        return Ok(());
    }
    fs::create_dir(target).map_err(|error| io_error(error, target))?;
    *created = true;
    // Namespace O_PATH handles cannot fchmod/fsync. Open a real directory handle
    // before applying restrictive modes, and never follow a substituted symlink.
    let target_dir = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(target)
        .map_err(|error| io_error(error, target))?;
    let read = fs::read_dir(source).map_err(|error| io_error(error, source))?;
    for item in read {
        // An unreadable entry must stop the copy.  used to skip it, and the
        // caller then removed the whole source: the entry was in neither place afterwards.
        let item = item.map_err(|error| io_error(error, source))?;
        let name = item.file_name();
        let mut child_created = false;
        copy_tree_into_trash(&source.join(&name), &target.join(&name), &mut child_created)?;
    }
    // Keep the descriptor open before applying potentially non-searchable modes;
    // sync both the copied entries and final directory permissions through that FD.
    target_dir.set_permissions(meta.permissions()).map_err(|error| io_error(error, target))?;
    target_dir.sync_all().map_err(|error| io_error(error, target))?;
    Ok(())
}

/// Whether the home trash can take an object from another filesystem by copying.
///
/// Spec §5: “The implementation MAY also support trashing files from the rest of the
/// system … into the home trash. This is a ”failsafe“ method”. Copying is only safe when
/// the destination has room for the object, so this checks free space (and reports a
/// read-only home trash) before promising anything.
fn home_can_accept(home: &Path, original: &Path) -> bool {
    let Ok(meta) = fs::symlink_metadata(original) else { return false };
    let Ok(facts) = space_facts(home) else { return false };
    if facts.1 {
        // Read-only destination.
        return false;
    }
    if meta.is_dir() {
        // A directory's own stat says nothing about its contents, so the tree is measured
        // with the same block accounting `du -B1` uses. Symlinks are counted as links and
        // never followed, so the estimate cannot wander outside the tree.
        return crate::trash_sizes::disk_usage(original)
            .is_ok_and(|needed| u128::from(needed) <= facts.0);
    }
    u128::from(meta.len()) <= facts.0
}

/// Free space of the filesystem holding `root`: available bytes and a read-only flag.
///
/// `statvfs` directly rather than the async backend query, because trashing is a
/// synchronous operation here.
fn space_facts(root: &Path) -> Result<(u128, bool), VfsError> {
    let parent = root.parent().unwrap_or(root);
    let name = CString::new(parent.as_os_str().as_bytes())
        .map_err(|_| invalid("invalid path for a space query"))?;
    // SAFETY: `name` is a valid NUL-terminated path and `native` is writable storage.
    let mut native = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    if unsafe { libc::statvfs(name.as_ptr(), native.as_mut_ptr()) } != 0 {
        return Err(io_error(std::io::Error::last_os_error(), parent));
    }
    // SAFETY: statvfs initialized the structure on success.
    let native = unsafe { native.assume_init() };
    let read_only = native.f_flag & libc::ST_RDONLY != 0;
    Ok((u128::from(native.f_bavail) * u128::from(native.f_frsize), read_only))
}

fn home_unavailable_error() -> VfsError {
    invalid("no home trash: neither XDG_DATA_HOME nor HOME is set")
}

/// The trash root this implementation would use to trash `original`.
///
/// It creates `files/` and `info/` as needed, which is what the spec requires “without
/// any warnings or delays for the user”; the location is returned for tests and
/// diagnostics.
pub fn trash_root_for(original: &Path) -> Result<TrashLocation, VfsError> {
    choose_trash_root(original)
}

/// The per-mount trash root `mount_candidates` picks for `topdir`, or `None` when both
/// spec methods fail there.
///
/// Exposed so the selection rules (sticky-bit check, symlink refusal, creation order) can
/// be pinned on a synthetic top directory without mounting anything.
#[doc(hidden)]
#[must_use]
pub fn mount_trash_for_tests(topdir: &Path, uid: u32) -> Option<PathBuf> {
    match mount_candidates(topdir, uid) {
        MountTrashOutcome::Ready(root) => Some(root),
        MountTrashOutcome::Unavailable => None,
    }
}

/// Top directory (`$topdir`) of `path` according to `/proc/mounts`.
///
/// Spec definition: “Top directory , $topdir — the directory where a file system is
/// mounted.”
///
/// `/proc/mounts` supplies mount-point *paths* only; it is not treated as evidence about
/// filesystem identity, because two mounts of one btrfs filesystem share `st_dev`, one
/// mount can be covered by submounts, and a bind mount of a single file has no directory
/// that could hold `.Trash-$uid`. [`MountFacts`] decides identity; a top directory here
/// is a mount point that is a real directory and covers `path`.
#[must_use]
pub fn mount_point_of(path: &Path) -> Option<PathBuf> {
    let mounts = fs::read("/proc/mounts").ok()?;
    let path = absolute_lexical(path)?;
    let mut best: Option<PathBuf> = None;
    for line in mounts.split(|byte| *byte == b'\n') {
        let mut fields = line.split(|byte| *byte == b' ');
        if fields.next().is_none() {
            continue;
        }
        let Some(mount) = fields.next() else { continue };
        let mount_path = PathBuf::from(OsString::from_vec(unescape_mount_path(mount)));
        if mount_path.components().next() != Some(Component::RootDir) {
            // A relative mount point cannot be a top directory of an absolute path.
            continue;
        }
        if !path.starts_with(&mount_path) || !mount_path.is_dir() {
            // Not covering `path`, or a bind-mounted file rather than a directory.
            continue;
        }
        let longer = best
            .as_ref()
            .is_none_or(|current| mount_path.as_os_str().len() > current.as_os_str().len());
        if longer {
            best = Some(mount_path);
        }
    }
    best
}

/// Make a path absolute without touching the filesystem; `.` and `..` are resolved the
/// way the kernel resolves them, so `/proc/mounts` prefixes compare byte-wise.
fn absolute_lexical(path: &Path) -> Option<PathBuf> {
    let joined;
    let absolute = if path.is_absolute() {
        path
    } else {
        joined = std::env::current_dir().ok()?.join(path);
        &joined
    };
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

pub(crate) fn percent_encode(path: &Path) -> String {
    let mut out = String::with_capacity(path.as_os_str().len());
    for &byte in path.as_os_str().as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => {
                out.push(char::from(byte));
            },
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Percent-decode a `Path=` value into the exact bytes the filesystem produced.
///
/// Spec: “The value type for this key is “string”; it SHOULD store the file name as the
/// sequence of bytes produced by the file system, with characters escaped as in URLs (as
/// defined by RFC 2396, section 2).” Decoding therefore yields bytes, not a `String`: a
/// name that is not valid UTF-8 survives the round trip.
pub(crate) fn percent_decode(value: &str) -> Result<Vec<u8>, VfsError> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let digits = bytes
                .get(index + 1..index + 3)
                .ok_or_else(|| invalid("truncated percent escape in .trashinfo Path"))?;
            let hex = std::str::from_utf8(digits)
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
    Ok(out)
}

/// Local time formatting required by the spec: `YYYY-MM-DDThh:mm:ss`.
///
/// Spec: “The key “DeletionDate” contains the date and time when the file/directory was
/// trashed. The date and time are to be in the YYYY-MM-DDThh:mm:ss format (see RFC 3339).
/// The time zone should be the user's (or filesystem's) local time.”
fn deletion_date() -> String {
    // SAFETY: `time` and `localtime_r` write only into the variables provided here.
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
    let mut in_group = false;
    for raw in body.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') {
            in_group = line.eq_ignore_ascii_case(GROUP_HEADER);
            continue;
        }
        if !in_group {
            continue;
        }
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

/// The whole parse, including the “first line must be [Trash Info]” rule.
fn parse_info_checked(
    body: &str,
    base: Option<&Path>,
) -> Result<(PathBuf, String, bool), VfsError> {
    let (path, date) = parse_info_at(body, base)?;
    let first = body.lines().next().unwrap_or_default().trim();
    Ok((path, date, first.eq_ignore_ascii_case(GROUP_HEADER)))
}

/// Read one `.trashinfo` file: no symlink leaf, a regular single-link file, bounded size.
fn read_info(info_path: &Path) -> Result<(PathBuf, String), VfsError> {
    let root = info_path.parent().and_then(Path::parent);
    let base = root.and_then(relative_base);
    let (path, date, _) = read_info_checked(info_path, base.as_deref())?;
    Ok((path, date))
}

fn read_info_checked(
    info_path: &Path,
    base: Option<&Path>,
) -> Result<(PathBuf, String, bool), VfsError> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK)
        .open(info_path)
        .map_err(|error| io_error(error, info_path))?;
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
    let body = read_info_body(&file, info_path)?;
    parse_info_checked(&body, base)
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
    let Ok(read) = fs::read_dir(&info_dir) else {
        return Ok((entries, problems));
    };
    for item in read.flatten() {
        let info_path = item.path();
        let Some(info_name) = info_path.file_name() else {
            problems.push(format!("{info_path:?}: entry without a name"));
            continue;
        };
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
        let (original, deletion_date, header_ok) =
            match read_info_checked(&info_path, base.as_deref()) {
                Ok(parsed) => parsed,
                Err(error) => {
                    problems.push(format!("{info_path:?}: {error}"));
                    continue;
                },
            };
        if !header_ok {
            problems.push(format!("{info_path:?}: first line must be {GROUP_HEADER}"));
        }
        let name = OsString::from_vec(object_name.to_vec());
        let object_path = files_dir.join(&name);
        let Ok(info_meta) = info_path.symlink_metadata() else { continue };
        // Spec: “If an info file corresponding to a file/directory in $trash/files is not
        // available, this is an emergency case, and MUST be clearly presented as such to
        // the user or to the system administrator.” The mirror case — an info file whose
        // object is gone — leaves nothing to restore; it is a crash window of [`trash`]
        // and is reported as well. Neither case is repaired here: an object is never
        // guessed and an info is never deleted.
        match object_path.symlink_metadata() {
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
            info_identity: (info_meta.dev(), info_meta.ino()),
        });
    }
    report_orphaned_objects(&files_dir, &info_dir, &mut problems);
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
fn report_orphaned_objects(files_dir: &Path, info_dir: &Path, problems: &mut Vec<String>) {
    let Ok(read) = fs::read_dir(files_dir) else { return };
    for item in read.flatten() {
        let object_path = item.path();
        let Some(object_name) = object_path.file_name() else { continue };
        let mut info_name = object_name.to_owned();
        info_name.push(OsStr::from_bytes(INFO_SUFFIX));
        if info_dir.join(&info_name).symlink_metadata().is_ok() {
            // An info exists: the object is either listed or already reported.
            continue;
        }
        problems.push(format!(
            "{object_path:?}: emergency, an object in files/ has no .trashinfo in info/ \
             (its original path is unknown; it is kept and can only be deleted deliberately)"
        ));
    }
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

/// Whether a `.trashinfo` name is already taken.
fn name_taken(files_dir: &Path, info_dir: &Path, name: &OsStr) -> bool {
    let mut info_name = name.to_owned();
    info_name.push(".trashinfo");
    files_dir.join(name).symlink_metadata().is_ok() || info_dir.join(info_name).exists()
}

/// Pick a unique object name: the original name, then `stem.N.ext`, then a hashed tail.
///
/// Spec: “The names of files in this directory are to be determined by the
/// implementation; the only limitation is that they must be unique within the directory.
/// Even if a file with the same name and location gets trashed many times, each
/// subsequent trashing must not overwrite a previous copy.”
///
/// The bytes of the original name are kept (`OsStr` is split on the last `.`), so a
/// non-UTF-8 name is never rewritten through a lossy conversion.
fn unique_names(files_dir: &Path, info_dir: &Path, original: &OsStr) -> Vec<OsString> {
    let mut candidates = vec![original.to_owned()];
    let bytes = original.as_bytes();
    let split = bytes.iter().rposition(|byte| *byte == b'.').filter(|dot| *dot > 0);
    let (stem, extension) = match split {
        Some(dot) => (bytes.get(..dot).unwrap_or_default(), bytes.get(dot..)),
        None => (bytes, None),
    };
    for counter in 1..=10_000u32 {
        let mut candidate = stem.to_vec();
        candidate.extend_from_slice(format!(".{counter}").as_bytes());
        if let Some(extension) = extension {
            candidate.extend_from_slice(extension);
        }
        candidates.push(OsString::from_vec(candidate));
    }
    let mut hasher = DefaultHasher::new();
    original.hash(&mut hasher);
    let mut candidate = bytes.to_vec();
    candidate.extend_from_slice(format!(".{:08x}", hasher.finish() & 0xffff_ffff).as_bytes());
    candidates.push(OsString::from_vec(candidate));
    // Taken names are skipped as a shortcut only: the move itself refuses to replace
    // anything, so two processes racing for one name cannot destroy each other's object.
    candidates.into_iter().filter(|name| !name_taken(files_dir, info_dir, name)).collect()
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
    candidates: Vec<OsString>,
    body: &str,
) -> Result<Claim, VfsError> {
    let mut last_error = None;
    for name in candidates {
        if name_taken(files_dir, info_dir, &name) {
            continue;
        }
        let mut info_name = name.clone();
        info_name.push(OsStr::from_bytes(INFO_SUFFIX));
        let info_path = info_dir.join(&info_name);
        let mut info = match OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(&info_path)
        {
            Ok(info) => info,
            // Lost the claim to another process: try the next candidate name.
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                last_error = Some(error);
                continue;
            },
            Err(error) => return Err(io_error(error, &info_path)),
        };
        if let Err(error) = info.write_all(body.as_bytes()).and_then(|()| info.sync_all()) {
            // Roll back only the file just claimed; no other instance ever sees it.
            drop(info);
            let _ = fs::remove_file(&info_path);
            return Err(io_error(error, &info_path));
        }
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
    trash_impl(original, None)
}

/// Trash only a freshly observed match of the caller's captured no-follow identity.
/// The source inode and parent stay pinned throughout. The final name check precedes
/// `renameat2`; Linux provides no atomic inode-conditional rename, so a concurrent
/// replacement in that syscall gap can still move another object. Identity is not a
/// content snapshot. Cross-filesystem pathname copying is refused in this mode.
pub fn trash_checked(original: &Path, expected: LocalIdentity) -> Result<TrashedObject, VfsError> {
    trash_impl(original, Some(expected))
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

fn trash_impl(original: &Path, expected: Option<LocalIdentity>) -> Result<TrashedObject, VfsError> {
    if !original.is_absolute() {
        return Err(invalid("only absolute paths can be trashed"));
    }
    // Resolve `..` and symlinked parents BEFORE inspecting the object: a path such as
    // `/tmp/a/nested/../file.txt` does name a real file, but `lstat` on the raw text fails
    // with ENOENT, which would report a healthy object as missing. `Path=` is written from
    // the resolved path for the same reason (the spec forbids `..` there).
    let uri = Uri::from_absolute_bytes(original.as_os_str().as_bytes())
        .map_err(|error| invalid(error.to_string()))?;
    let original = actual_path(original).map_err(|error| {
        if expected.is_some() { checked_source_error(error, &uri) } else { error }
    })?;
    // Pin and check before selecting/creating any trash root or claiming info.
    let checked_source = if let Some(expected) = expected {
        let (parent, name) = crate::namespace::split(&uri)?;
        let parent = crate::namespace::open(parent, &uri)
            .map_err(|error| checked_source_error(error, &uri))?;
        let pin = crate::namespace::opened(&parent, &name, libc::O_PATH | libc::O_NOFOLLOW, 0)
            .map_err(|error| checked_source_error(VfsError::from_io(error, &uri), &uri))?;
        let identity = observe_source(&pin, b"", &uri)?;
        if !expected.matches_observation(identity)
            || observe_source(&parent, name.as_bytes(), &uri)? != identity
        {
            return Err(VfsError::SourceChanged { uri });
        }
        Some((parent, name, pin, identity))
    } else {
        None
    };
    // The leaf itself is never resolved: trashing a symlink moves the link, not its target.
    if checked_source.is_none() {
        original.symlink_metadata().map_err(|error| io_error(error, &original))?;
    }
    if inside_a_trash(&original) {
        // Refuse to trash an object that already lives inside a trash directory.
        return Err(invalid("the object is already inside the trash"));
    }
    let location = choose_trash_root(&original)?;
    let files_dir = location.root.join("files");
    let info_dir = location.root.join("info");
    let original_name =
        original.file_name().ok_or_else(|| invalid("cannot trash the filesystem root"))?.to_owned();
    let body = format!(
        "{GROUP_HEADER}\nPath={}\nDeletionDate={}\n",
        percent_encode(&original),
        deletion_date()
    );
    let claim_dir = open_directory(&info_dir)?;
    let claim = claim_name(
        &files_dir,
        &info_dir,
        unique_names(&files_dir, &info_dir, &original_name),
        &body,
    )?;
    let Claim { name, info_path, info: info_file } = claim;
    let claim_identity = observe_source(&info_file, b"", &uri)?;
    let rollback = || {
        let Some(info_name) = info_path.file_name() else { return };
        let Ok(name) = CString::new(info_name.as_bytes()) else { return };
        // Refuse any observed replacement of our still-open claim. As with rename,
        // Linux has no inode-conditional unlink: a final check→unlink race remains.
        let Ok(observed) = crate::sys::stat_at(
            claim_dir.as_raw_fd(),
            name.as_bytes(),
            Follow::NoFollow,
            StatSync::Refresh,
        ) else {
            return;
        };
        if observed.local_identity == Some(claim_identity) {
            let _ = unlink_at(&claim_dir, &name, &info_path);
        }
    };
    // Crash ordering: the info, and its directory entry, are durable before the object
    // moves. A crash after this point leaves an info without an object, which `list`
    // reports; the reverse order would leave an object whose original path is unknown.
    if let Err(error) = sync_directory(&info_dir) {
        rollback();
        return Err(error);
    }
    let source_parent = original.parent().unwrap_or_else(|| Path::new("/"));
    let Some(source_name) = original.file_name() else {
        rollback();
        return Err(invalid("cannot trash the filesystem root"));
    };
    let target = files_dir.join(&name);
    let moved = (|| {
        let target_dir = open_directory(&files_dir)?;
        if let Some((parent, source_name, pin, identity)) = &checked_source {
            if observe_source(parent, source_name.as_bytes(), &uri)? != *identity {
                return Err(VfsError::SourceChanged { uri: uri.clone() });
            }
            rename_noreplace(parent, OsStr::from_bytes(source_name.as_bytes()), &target_dir, &name)
                .map_err(|error| {
                    checked_source_error(crate::sys::removal::denied(error, pin, &uri), &uri)
                })?;
            // Publication has happened: an uncertain post-observation must retain info
            // and report Published, never pretend that the source stayed untouched.
            match observe_source(&target_dir, name.as_bytes(), &uri) {
                Ok(actual) if actual == *identity => Ok(()),
                observation => Err(VfsError::Published {
                    uri: Uri::from_absolute_bytes(target.as_os_str().as_bytes())
                        .map_err(|error| invalid(error.to_string()))?,
                    source: io::Error::other(format!(
                        "checked trash rename published but destination identity is uncertain: {observation:?}"
                    )),
                }),
            }
        } else {
            let source_dir = open_directory(source_parent)?;
            rename_noreplace(&source_dir, source_name, &target_dir, &name)
                .map_err(|error| io_error(error, &original))
        }
    })();
    // `EXDEV` means the object lives on another filesystem and the chosen trash is the
    // Home-trash failsafe retains the source and reports partial until the caller
    // provides an explicit retirement/review protocol.
    let moved = match moved {
        Err(VfsError::Io { source, .. }) if source.raw_os_error() == Some(libc::EXDEV) => {
            if checked_source.is_some() {
                Err(VfsError::Unsupported {
                    op: "identity-checked cross-filesystem trash",
                    scheme: "file",
                })
            } else {
                copy_into_trash(&original, &target, &info_path, &info_dir)
            }
        },
        other => other,
    };
    match moved {
        Ok(()) => {},
        Err(error @ VfsError::Published { .. }) => {
            // Retained fallback copy needs its info and size cache even on partial error.
            let _ = crate::trash_sizes::refresh(&location);
            return Err(error);
        },
        Err(error) => {
            // The object did not move: roll back only the info claimed above. A concurrent
            // instance that trashed the same name holds its own info file. The unlink goes
            // through the `info/` descriptor by name, never through a pathname that a
            // swapped `info/` symlink could redirect.
            rollback();
            return Err(error);
        },
    }
    // The object has moved. A failed directory sync costs only the durability of this last
    // step, and reporting failure here would claim the object is still in place.
    let _ = sync_directory(&files_dir);
    // Refresh the size cache so a directory entry can be shown with its size without
    // walking the tree later (Trash Specification §7). A failure here costs only cache
    // accuracy, never the trashing itself, so it is not reported as an error.
    let _ = crate::trash_sizes::refresh(&location);
    Ok(TrashedObject { original, trashed: target, info: info_path })
}

/// Remove a `.trashinfo` this process just claimed, through the `info/` descriptor.
///
/// Best effort by design: the caller is already reporting the original failure, and a
/// leftover info without an object is the same crash state [`list`] reports. The unlink
/// is `unlinkat` on the opened directory with the entry's own single-component name, so a
/// pathname swap between claim and rollback cannot redirect it. The name carries the
/// `.trashinfo` suffix, so it is validated for NUL and `/` only.
fn rollback_claim(info_dir: &Path, info_path: &Path) {
    let Some(info_name) = info_path.file_name() else { return };
    let bytes = info_name.as_bytes();
    if bytes.is_empty() || bytes.contains(&b'/') || bytes.contains(&0) {
        return;
    }
    let Ok(name) = CString::new(bytes.to_vec()) else { return };
    let Ok(dir) = open_directory(info_dir) else { return };
    // SAFETY: live directory descriptor and a NUL-terminated single-component name.
    unsafe {
        libc::unlinkat(dir.as_raw_fd(), name.as_ptr(), 0);
    }
}

/// The path an operation really touches once `..` and symlinked parents are resolved, so
/// the trash chosen for an object lives on the same filesystem the object is on.
fn actual_path(path: &Path) -> Result<PathBuf, VfsError> {
    let parent = path.parent().unwrap_or_else(|| Path::new("/"));
    let leaf = path.file_name();
    let parent = fs::canonicalize(parent).map_err(|error| io_error(error, parent))?;
    Ok(match leaf {
        Some(leaf) => parent.join(leaf),
        None => parent,
    })
}

/// Read the original path recorded for a trashed object.
pub fn original_path_of(entry: &TrashEntry) -> Result<PathBuf, VfsError> {
    let (original, _) = read_info(&entry.info_path)?;
    Ok(original)
}

/// Remove a `.trashinfo` after its object left the trash (restore or permanent delete).
pub fn remove_info(entry: &TrashEntry) -> Result<(), VfsError> {
    let (device, inode) = entry.info_identity;
    let Some(info_dir) = entry.info_path.parent() else {
        return Err(invalid("a trashinfo must live inside an info/ directory"));
    };
    let Some(info_name) = entry.info_path.file_name() else {
        return Err(invalid("a trashinfo must have a name"));
    };
    let info_dir = open_directory(info_dir)?;
    let error = |error: io::Error| io_error(error, &entry.info_path);
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK)
        .open(&entry.info_path)
        .map_err(error)?;
    let meta = file.metadata().map_err(error)?;
    if (meta.dev(), meta.ino()) != (device, inode) {
        // The name now describes a different entry (another instance re-trashed under it):
        // removing it would orphan that entry's object, so it is kept and reported.
        return Err(invalid(format!(
            "the trashinfo {} was replaced since it was listed; it was left untouched",
            entry.info_path.display()
        )));
    }
    let name = CString::new(info_name.as_bytes()).map_err(|_| invalid("invalid trashinfo name"))?;
    // SAFETY: live directory FD and a NUL-terminated single-component name.
    let status = unsafe { libc::unlinkat(info_dir.as_raw_fd(), name.as_ptr(), 0) };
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
    let files_dir = open_directory(files_dir)?;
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
    remove_info(entry)
}

/// Permanently delete a trashed object and its `.trashinfo`.
///
/// This is the explicit "empty trash" path (REQ-OPS-064): callers must confirm it and
/// must never bind it to the plain Delete key.
pub fn purge(entry: &TrashEntry) -> Result<(), VfsError> {
    // The object is addressed by the opened `files/` directory plus the entry's own name,
    // never by `entry.object_path` alone: a constructed or stale entry whose name is `..`
    // or contains `/` would otherwise resolve to the trash root and delete its neighbours
    // (the object is the *only* thing this function may remove).
    let name = valid_object_name(&entry.name)?;
    let files_dir = entry
        .object_path
        .parent()
        .ok_or_else(|| invalid("a trashed object must live inside a files/ directory"))?;
    // Hold `files/` open for the whole operation: classification and removal then use the
    // same directory, so re-pointing a parent path cannot redirect either step.
    let files_dir = open_directory(files_dir)?;
    // Classify through the pinned directory with `statx(AT_SYMLINK_NOFOLLOW)`: the same
    // descriptor performs the removal, so a replaced name cannot change the decision.
    let observed =
        crate::sys::stat_listing_at(files_dir.as_raw_fd(), name.as_bytes(), StatSync::Refresh)
            .map_err(|error| io_error(error, &entry.object_path))?;
    if observed.kind == EntryKind::Directory {
        // Only a real directory (never a symlink) is removed with its contents. The name is
        // one validated component inside the pinned files/ directory, so the recursive
        // removal stays inside the trash.
        let path = entry.object_path.clone();
        fs::remove_dir_all(&path).map_err(|error| io_error(error, &path))?;
    } else {
        unlink_at(&files_dir, &name, &entry.object_path)?;
    }
    remove_info(entry)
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
    let status = unsafe { libc::unlinkat(dir.as_raw_fd(), name.as_ptr(), 0) };
    if status != 0 {
        return Err(io_error(io::Error::last_os_error(), uri_hint));
    }
    Ok(())
}

/// Handle used to keep the trash directories alive while a restore runs.
pub fn open_dir(path: &Path) -> Result<File, VfsError> {
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_PATH | libc::O_DIRECTORY | libc::O_CLOEXEC)
        .open(path)
        .map_err(|error| io_error(error, path))
}

#[cfg(test)]
mod tests {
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
        assert!(usable_shared_directory(0o755), "a private root-owned style mode is usable");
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
    fn stale_trashinfo_entries_are_reported_not_listed() {
        // “If an info file corresponding to a file/directory in $trash/files is not
        // available, this is an emergency case, and MUST be clearly presented as such.”
        let dir = tempfile::tempdir().unwrap_or_else(|_| unreachable!("tempdir"));
        let root = dir.path();
        let _ = fs::create_dir_all(root.join("files"));
        let _ = fs::create_dir_all(root.join("info"));
        let _ = fs::write(
            root.join("info/ghost.trashinfo"),
            b"[Trash Info]\nPath=/tmp/ghost\nDeletionDate=2026-01-01T00:00:00\n",
        );
        let location = TrashLocation { root: root.to_path_buf(), mount_scoped: false };
        let Ok((entries, problems)) = list(&location) else { unreachable!("list") };
        assert!(entries.is_empty(), "an info file without an object is not listed");
        assert_eq!(problems.len(), 1, "an orphan trashinfo must be reported: {problems:?}");
    }
}

#[cfg(test)]
mod copy_fallback_tests {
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
        assert!(matches!(result, Err(VfsError::Published { .. })));
        assert_eq!(fs::read(&source).map_err(|error| io_error(error, &source))?, body);
        assert!(info_path.is_file());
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
        assert!(matches!(result, Err(VfsError::Published { .. })));
        assert_eq!(fs::read(source.join("a.txt")).map_err(|e| io_error(e, &source))?, b"alpha");
        assert_eq!(
            fs::read(source.join("nested/b.txt")).map_err(|e| io_error(e, &source))?,
            b"beta"
        );
        assert_eq!(fs::read_link(source.join("nested/link")).ok(), Some(PathBuf::from("a.txt")));
        assert!(source.join("nested/deeper").is_dir());
        assert!(info_path.is_file());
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
        assert!(!info_path.exists(), "the claimed trashinfo must be rolled back");
        assert!(!target.exists(), "nothing may be created at the destination");
        Ok(())
    }
}

#[cfg(test)]
mod fallback_copy_tests {
    use super::*;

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
        let result = copy_into_trash_with(&source, &target, &info, &info_dir, || {
            fs::rename(&source, &saved)?;
            fs::write(&source, b"replacement")
        });
        assert!(matches!(result, Err(VfsError::Published { .. })));
        assert_eq!(fs::read(&source)?, b"replacement");
        assert_eq!(fs::read(&saved)?, b"selected");
        assert_eq!(fs::read(&target)?, b"selected");
        assert!(info.exists());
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
        let result = copy_into_trash_with(&source, &target, &info, &info_dir, || {
            fs::write(source.join("new"), b"uncopied")
        });
        assert!(matches!(result, Err(VfsError::Published { .. })));
        assert_eq!(fs::read(source.join("new"))?, b"uncopied");
        assert_eq!(fs::read(source.join("selected"))?, b"selected");
        assert_eq!(fs::read(target.join("selected"))?, b"selected");
        assert!(!target.join("new").exists());
        assert!(info.exists());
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
        assert!(matches!(result, Err(VfsError::Io { .. })));
        assert_eq!(fs::read(&source)?, b"selected");
        assert_eq!(fs::read(&target)?, b"other writer");
        assert!(!info.exists(), "a foreign target must not acquire our trash entry");
        Ok(())
    }

    #[test]
    fn occupied_directory_does_not_acquire_a_trash_entry() -> Result<(), Box<dyn std::error::Error>>
    {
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
        assert!(matches!(result, Err(VfsError::Io { .. })));
        assert!(source.is_dir());
        assert_eq!(fs::read(target.join("foreign"))?, b"other writer");
        assert!(!info.exists(), "an occupied directory must not acquire our entry");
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
        assert!(!target.exists(), "no partial copy is left behind");
        assert!(!info_path.exists(), "the trash info entry is rolled back");
        Ok(())
    }
}

#[cfg(test)]
mod info_bounds_tests {
    use super::*;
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
        let (original, date, canonical) = read_info_checked(&path, None)?;
        assert_eq!(original, Path::new("/original"));
        assert_eq!(date, "2026-01-01T00:00:00");
        assert!(canonical);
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
        let mut writer = OpenOptions::new().append(true).open(&path)?;
        writer.write_all(&vec![b'x'; usize::try_from(MAX_INFO_BYTES)?])?;
        let error = read_info_body(&reader, &path).err().ok_or("growth must be refused")?;
        assert!(matches!(error, VfsError::InvalidInput(ref message)
            if message == "refusing an oversized .trashinfo"));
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
        assert!(matches!(read_info_checked(&path, None),
            Err(VfsError::InvalidInput(message)) if message == "refusing an oversized .trashinfo"));
        Ok(())
    }

    #[test]
    fn bounded_read_preserves_invalid_utf8_io_error() -> Result<(), Box<dyn std::error::Error>> {
        let root = fixture()?;
        let path = root.path().join("invalid.trashinfo");
        fs::write(&path, [0xff])?;
        let error = read_info_checked(&path, None).err().ok_or("invalid UTF-8 must be refused")?;
        assert!(matches!(error, VfsError::Io { source, .. }
            if source.kind() == io::ErrorKind::InvalidData));
        Ok(())
    }
}

#[cfg(test)]
mod checked_source_tests {
    use super::*;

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
        assert!(matches!(trash_checked(&source, identity),
            Err(VfsError::SourceChanged { uri: actual }) if actual == uri));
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
        assert!(matches!(trash_checked(&source, identity),
            Err(VfsError::SourceChanged { uri: actual }) if actual == uri));
        fs::remove_dir(&parent)?;
        assert!(matches!(trash_checked(&source, identity),
            Err(VfsError::SourceChanged { uri: actual }) if actual == uri));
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
        assert!(matches!(
            trash_checked(&source, target_identity),
            Err(VfsError::SourceChanged { .. })
        ));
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
        assert!(matches!(checked_source_error(error, &uri),
            VfsError::PermissionDenied { uri: actual } if actual == uri));
        Ok(())
    }
}
