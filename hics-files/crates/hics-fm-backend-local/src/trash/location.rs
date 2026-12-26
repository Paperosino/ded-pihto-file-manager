//! location module for trash.
use super::*;
use crate::linux::mount_id_of;
static DATA_HOME: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Select the trusted absolute host data directory before using home trash.
/// Rebinding a live backend to a different namespace is not supported.
pub fn install_data_home(path: impl AsRef<std::path::Path>) -> Result<(), VfsError> {
    let path = path.as_ref().to_path_buf();
    if !path.is_absolute() || path.components().any(|c| c == Component::ParentDir) {
        return Err(invalid("invalid trash data directory"));
    }
    if let Err(other) = DATA_HOME.set(path) {
        if DATA_HOME.get() != Some(&other) {
            return Err(invalid("trash data directory already selected"));
        }
    }
    Ok(())
}

/// Standalone host opt-in to XDG defaults. Does not create directories.
pub fn environment_data_home() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("XDG_DATA_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
    {
        return Some(dir);
    }
    std::env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .filter(|home| home.is_absolute())
        .map(|home| home.join(".local/share"))
}

/// The explicit data root, absent until the host selects one.
#[must_use]
pub fn data_home() -> Option<PathBuf> {
    DATA_HOME.get().cloned()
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
    crate::linux::real_uid()
}

/// A filesystem as seen from one path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MountFacts {
    /// `st_dev` of the path (or of its nearest existing ancestor).
    pub device: u64,
    /// `statx` mount id when the kernel reports one: a unique mount instance, so two
    /// btrfs subvolumes (which share `st_dev`) still differ.
    pub mount_id: Option<u64>,
    /// `statvfs(3)` flags of the filesystem.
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
        flags: crate::sys::mount_flags(probe)?,
    })
}

/// Whether `path` is a directory that can receive new entries.
fn is_writable_directory(path: &Path) -> bool {
    path.is_dir() && crate::sys::mount_flags(path).is_some_and(|flags| flags & libc::ST_RDONLY == 0)
}

/// Open a directory relative to `path` without following a final symlink.
fn open_private_dir(path: &Path) -> Result<File, VfsError> {
    crate::namespace::entry(
        path.as_os_str().as_encoded_bytes(),
        libc::O_DIRECTORY | libc::O_NOFOLLOW,
    )
    .map_err(|error| io_error(error, path))
}

fn private_dir_meta(dir: &File, path: &Path) -> Result<std::fs::Metadata, VfsError> {
    let meta = dir.metadata().map_err(|error| io_error(error, path))?;
    if !meta.is_dir() || meta.uid() != current_uid() {
        return Err(invalid(format!(
            "trash directory is not owned by the current user: {}",
            path.display()
        )));
    }
    Ok(meta)
}

/// Tighten an already-opened directory to owner-only permissions via its descriptor.
fn make_private_fd(dir: &File, path: &Path) -> Result<(), VfsError> {
    let meta = private_dir_meta(dir, path)?;
    if meta.mode() & 0o077 != 0 {
        dir.set_permissions(fs::Permissions::from_mode(0o700))
            .map_err(|error| io_error(error, path))?;
        let repaired = private_dir_meta(dir, path)?;
        if repaired.mode() & 0o077 != 0 {
            return Err(invalid(format!(
                "cannot make trash directory private: {}",
                path.display()
            )));
        }
    }
    Ok(())
}

fn open_child_dir(parent: &File, name: impl AsRef<OsStr>, path: &Path) -> Result<File, VfsError> {
    let cname = CString::new(name.as_ref().as_bytes())
        .map_err(|_| invalid("invalid trash directory name"))?;
    let flags = rustix::fs::OFlags::RDONLY
        | rustix::fs::OFlags::DIRECTORY
        | rustix::fs::OFlags::NOFOLLOW
        | rustix::fs::OFlags::CLOEXEC;
    match crate::namespace::beneath(parent, cname.as_c_str(), flags, rustix::fs::Mode::empty()) {
        Ok(file) => Ok(file.into()),
        Err(rustix::io::Errno::NOENT) => {
            match rustix::fs::mkdirat(
                parent,
                cname.as_c_str(),
                rustix::fs::Mode::from_bits_retain(0o700),
            ) {
                Ok(()) | Err(rustix::io::Errno::EXIST) => {},
                Err(error) => return Err(io_error(std::io::Error::from(error), path)),
            }
            crate::namespace::beneath(parent, cname.as_c_str(), flags, rustix::fs::Mode::empty())
                .map(Into::into)
                .map_err(|error| io_error(std::io::Error::from(error), path))
        },
        Err(rustix::io::Errno::LOOP | rustix::io::Errno::NOTDIR) => Err(invalid(format!(
            "refusing a symbolic link as a trash subdirectory: {}",
            path.display()
        ))),
        Err(error) => Err(io_error(std::io::Error::from(error), path)),
    }
}

fn ensure_layout_fd(root: &File, root_path: &Path) -> Result<(), VfsError> {
    for child in ["files", "info"] {
        let dir_path = root_path.join(child);
        let dir = open_child_dir(root, child, &dir_path)?;
        private_dir_meta(&dir, &dir_path)?;
        make_private_fd(&dir, &dir_path)?;
    }
    Ok(())
}

/// Create `files/` and `info/` for a trash root that already exists.
///
/// Each child is created with mkdirat and opened relative to the verified root
/// descriptor with O_NOFOLLOW; an existing symlink or foreign directory is never
/// followed or chmodded by path.
pub fn ensure_layout(root: &Path) -> Result<(), VfsError> {
    let dir = open_private_dir(root)?;
    private_dir_meta(&dir, root)?;
    ensure_layout_fd(&dir, root)
}

/// Create a private trash root (`files/` + `info/` inside it) or tighten an existing one.
///
/// The directory is opened with O_NOFOLLOW after creation and its type/owner are
/// checked on the descriptor; the layout is then built relative to that descriptor.
/// A raced symlink or foreign directory makes creation fail instead of being adopted.
pub fn create_private_directory(path: &Path) -> Result<(), VfsError> {
    let parent = path.parent().ok_or_else(|| invalid("trash root has no parent"))?;
    let name = path.file_name().ok_or_else(|| invalid("trash root has no name"))?;
    let parent_dir = open_private_dir(parent)?;
    private_dir_meta(&parent_dir, parent)?;
    let cname = CString::new(name.as_bytes()).map_err(|_| invalid("invalid trash root name"))?;
    match rustix::fs::mkdirat(
        &parent_dir,
        cname.as_c_str(),
        rustix::fs::Mode::from_bits_retain(0o700),
    ) {
        Ok(()) | Err(rustix::io::Errno::EXIST) => {},
        Err(error) => return Err(io_error(std::io::Error::from(error), path)),
    }
    let flags = rustix::fs::OFlags::RDONLY
        | rustix::fs::OFlags::DIRECTORY
        | rustix::fs::OFlags::NOFOLLOW
        | rustix::fs::OFlags::CLOEXEC;
    let dir: File =
        crate::namespace::beneath(&parent_dir, cname.as_c_str(), flags, rustix::fs::Mode::empty())
            .map(Into::into)
            .map_err(|error| io_error(std::io::Error::from(error), path))?;
    private_dir_meta(&dir, path)?;
    make_private_fd(&dir, path)?;
    ensure_layout_fd(&dir, path)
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
/// This also applies to non-world-writable .Trash roots.
pub(super) fn usable_shared_directory(mode: u32) -> bool {
    mode & 0o1000 != 0
}

/// Whether `$topdir/.Trash` passes every check the spec lists for it.
///
/// Spec: “The implementation also MUST check that this directory is not a symbolic link.
/// If any of these checks fail, the implementation MUST NOT use this directory for either
/// trashing or undeleting files, even if an appropriate $uid directory (see below)
/// already exists in it.”
pub(super) fn topdir_trash_passes(path: &Path, expected_uid: u32) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| {
        meta.is_dir()
            && (meta.uid() == 0 || meta.uid() == expected_uid)
            && usable_shared_directory(meta.mode())
    })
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
            // create_private_directory opens O_NOFOLLOW and verifies the descriptor,
            // so an existing symlink/foreign directory is refused rather than adopted.
            if create_private_directory(&root).is_ok() {
                return MountTrashOutcome::Ready(root);
            }
        }
    } else {
        let root = private_trash_root(topdir, uid);
        if create_private_directory(&root).is_ok() {
            return MountTrashOutcome::Ready(root);
        }
    }
    // Fallback to method (2); the same descriptor verification governs reuse.
    let root = private_trash_root(topdir, uid);
    if create_private_directory(&root).is_ok() {
        return MountTrashOutcome::Ready(root);
    }
    MountTrashOutcome::Unavailable
}

/// A fresh profile may not yet have ~/.local/share. Create only the missing
/// components of the selected data root, never chmod existing host directories.
/// A mount-specific trash must never create missing mount points this way.
fn create_home_trash(home: &Path) -> Result<(), VfsError> {
    let data = home.parent().ok_or_else(home_unavailable_error)?;
    let mut ancestor = data;
    let mut missing = Vec::new();
    let mut parent = loop {
        match open_private_dir(ancestor) {
            Ok(dir) => break dir,
            Err(VfsError::NotFound { .. }) => {
                missing.push(ancestor);
                ancestor = ancestor.parent().ok_or_else(home_unavailable_error)?;
            },
            Err(error) => return Err(error),
        }
    };
    private_dir_meta(&parent, ancestor)?;
    for path in missing.into_iter().rev() {
        let name = path.file_name().ok_or_else(home_unavailable_error)?;
        parent = open_child_dir(&parent, name, path)?;
        private_dir_meta(&parent, path)?;
    }
    let dir = open_child_dir(&parent, "Trash", home)?;
    make_private_fd(&dir, home)?;
    ensure_layout_fd(&dir, home)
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
pub(super) fn choose_trash_root(original: &Path) -> Result<TrashLocation, VfsError> {
    let uid = current_uid();
    let home = home_trash().ok_or_else(home_unavailable_error)?;
    let same_filesystem = mount_facts(&home)
        // Rename moves the directory entry, including when it is a link to another volume.
        .zip(original.parent().and_then(mount_facts))
        .is_some_and(|(home_facts, object_facts)| home_facts.same_filesystem(&object_facts));
    let matching = mount_point_of(original).filter(|dir| topdir_accepts_trash(dir));
    let Some(topdir) = matching else {
        // No top directory is known for this path, so nothing can be mounted on another
        // filesystem: the home trash is the only trash, exactly as the spec's main rule
        // describes.
        create_home_trash(&home)?;
        return Ok(TrashLocation { root: home, mount_scoped: false });
    };
    if same_filesystem {
        // The home trash is on the filesystem this object lives on: store it there.
        create_home_trash(&home)?;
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
        create_home_trash(&home)?;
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
pub(super) fn copy_into_trash_with(
    original: &Path,
    target: &Path,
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
        let mut input = crate::namespace::entry(
            source.as_os_str().as_encoded_bytes(),
            libc::O_NONBLOCK | libc::O_NOFOLLOW,
        )
        .map_err(|error| io_error(error, source))?;
        if !input.metadata().map_err(|error| io_error(error, source))?.is_file() {
            return Err(invalid("source changed to a non-regular file during trash copy"));
        }
        let mut output = File::from(
            crate::namespace::absolute(
                target.as_os_str().as_encoded_bytes(),
                libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW,
                0o600,
            )
            .map_err(|error| io_error(error, target))?,
        );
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
    let target_dir = crate::namespace::entry(
        target.as_os_str().as_encoded_bytes(),
        libc::O_DIRECTORY | libc::O_NOFOLLOW,
    )
    .map_err(|error| io_error(error, target))?;
    let read = fs::read_dir(source).map_err(|error| io_error(error, source))?;
    for item in read {
        // Skipping an unreadable child would allow removal of an incomplete source tree.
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
    let native = crate::linux::space(&name).map_err(|e| io_error(e, parent))?;
    let read_only = native.f_flag & libc::ST_RDONLY != 0;
    Ok((u128::from(native.f_bavail) * u128::from(native.f_frsize), read_only))
}

fn home_unavailable_error() -> VfsError {
    invalid("no home trash: missing host data directory")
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

/// Only an access refusal on the home layout authorizes delegation. Never
/// reinterpret a bad owner, link, malformed layout or a failed move as a retry.
pub(super) fn home_blocked(original: &Path) -> bool {
    use rustix::fs::{Access, AtFlags, accessat};
    let Some(home) = home_trash() else { return false };
    if !original
        .parent()
        .and_then(mount_facts)
        .zip(mount_facts(&home))
        .is_some_and(|(a, b)| a.same_filesystem(&b))
    {
        return false;
    }
    for path in [&home, &home.join("files"), &home.join("info")] {
        match open_private_dir(path) {
            Ok(dir) => {
                if private_dir_meta(&dir, path).is_err() {
                    return false;
                }
                match accessat(&dir, c".", Access::WRITE_OK | Access::EXEC_OK, AtFlags::empty()) {
                    Err(rustix::io::Errno::ACCESS | rustix::io::Errno::ROFS) => return true,
                    Err(_) => return false,
                    Ok(()) => {},
                }
            },
            Err(VfsError::NotFound { .. }) => {
                if path == &home {
                    return home.parent().and_then(|p| open_private_dir(p).ok()).is_some_and(
                        |dir| {
                            matches!(
                                accessat(
                                    &dir,
                                    c".",
                                    Access::WRITE_OK | Access::EXEC_OK,
                                    AtFlags::empty()
                                ),
                                Err(rustix::io::Errno::ACCESS | rustix::io::Errno::ROFS)
                            )
                        },
                    );
                }
            },
            Err(VfsError::PermissionDenied { .. }) => return true,
            Err(_) => return false,
        }
    }
    false
}
