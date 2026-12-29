//! Opening for journal.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Access {
    Create,
    Existing,
    Snapshot,
    Startup,
}

impl Journal {
    /// Open an existing parent directory and an owner-only, no-follow journal file.
    /// Takes an exclusive nonblocking advisory lock for this descriptor's lifetime.
    /// # Errors: returns an error when the operation fails.
    #[must_use = "handle the opened resource or propagate the failure"]
    pub fn open(path: &Path, limits: Limits) -> Result<Self, JournalError> {
        Self::open_mode(path, limits, Access::Create)
    }
    /// # Errors: returns an error when the operation fails.
    /// Inspect an existing journal under exclusive ownership checks without creating or appending.
    pub fn open_existing(path: &Path, limits: Limits) -> Result<Self, JournalError> {
        Self::open_mode(path, limits, Access::Existing)
    }
    /// # Errors: returns an error when the operation fails.
    pub(crate) fn open_snapshot(path: &Path, limits: Limits) -> Result<Self, JournalError> {
        Self::open_mode(path, limits, Access::Snapshot)
    }
    // Keep the exclusive lock from replay through candidate selection. Only
    // grant write access after the same parent barrier as a normal reopen.
    pub(crate) fn open_startup(
        path: &Path,
        limits: Limits,
        select: impl FnOnce(&Self) -> Vec<OpId>,
    ) -> Result<(Self, Vec<OpId>), JournalError> {
        let mut journal = Self::open_mode(path, limits, Access::Startup)?;
        let candidates = select(&journal);
        if !candidates.is_empty() {
            check_named_file(&journal.file, &journal.directory, &journal.name)?;
            journal.directory.sync_all()?;
            journal.read_only = false;
        }
        Ok((journal, candidates))
    }

    fn open_mode(path: &Path, limits: Limits, access: Access) -> Result<Self, JournalError> {
        let create = access == Access::Create;
        let write_access = access != Access::Snapshot;
        if !path.is_absolute()
            || limits.record_bytes == 0
            || limits.record_bytes > limits.bytes
            || limits.bytes > 64 * 1024 * 1024
            || limits.events == 0
            || limits.events > 100_000
            || limits.operations == 0
            || limits.operations > 500
        {
            return Err(JournalError::Invalid("invalid absolute path or limits"));
        }
        let parent = path.parent().ok_or(JournalError::Invalid("missing parent"))?;
        let name = path.file_name().ok_or(JournalError::Invalid("missing file name"))?;
        let name = CString::new(name.as_bytes())
            .map_err(|_| JournalError::Invalid("invalid file name"))?;
        let directory = hics_fm_vfs::resolution::state_directory(parent, false)?;
        // SAFETY: geteuid is a side-effect-free process identity query.
        let owner = rustix::process::geteuid().as_raw();
        let directory_meta = directory.metadata()?;
        if directory_meta.uid() != owner || directory_meta.mode() & 0o022 != 0 {
            return Err(JournalError::UnsafeFile);
        }
        use rustix::fs::{FlockOperation, OFlags, flock};
        let open = |exclusive| -> std::io::Result<File> {
            let mut flags = OFlags::NOCTTY | OFlags::NONBLOCK;
            flags |= if write_access { OFlags::RDWR | OFlags::APPEND } else { OFlags::RDONLY };
            if exclusive {
                flags |= OFlags::CREATE | OFlags::EXCL;
            }
            open_leaf(&directory, &name, flags)
        };
        let mut file = match open(create) {
            Err(e) if create && e.kind() == std::io::ErrorKind::AlreadyExists => open(false)?,
            other => other?,
        };
        let meta = file.metadata()?;
        if !meta.is_file() || meta.nlink() != 1 || meta.uid() != owner || meta.mode() & 0o077 != 0 {
            return Err(JournalError::UnsafeFile);
        }
        flock(
            &file,
            if write_access {
                FlockOperation::NonBlockingLockExclusive
            } else {
                FlockOperation::NonBlockingLockShared
            },
        )
        .map_err(std::io::Error::from)?;
        // A competing open may have obtained the old inode just before rotation.
        // After flock the name must still identify the descriptor we locked.
        check_named_file(&file, &directory, &name)?;
        // Also sync on reopen: a prior creation may have failed its directory sync.
        let read_only = matches!(access, Access::Snapshot | Access::Startup);
        if !read_only {
            directory.sync_all()?;
        }
        // open_leaf returns a fresh descriptor. O_APPEND only positions writes.
        let mut bytes = Vec::new();
        (&mut file)
            .take(u64::try_from(limits.bytes).map_err(|_| JournalError::Capacity)? + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() > limits.bytes {
            return Err(JournalError::Capacity);
        }
        let mut journal = Self {
            #[cfg(test)]
            paired_receipts: 0,
            owner_pid: std::process::id(),
            directory,
            name,
            file,
            limits,
            bytes: bytes.len(),
            image: None,
            receipt_buffer: Vec::new(),
            events: Vec::new(),
            states: BTreeMap::new(),
            last_steps: BTreeMap::new(),
            pending_annotations: BTreeMap::new(),
            pending_storage: std::collections::BTreeSet::new(),
            tail_offset: None,
            poisoned: false,
            read_only,
            reservations: BTreeMap::new(),
        };
        let mut offset = 0;
        for line in bytes.split_inclusive(|&byte| byte == b'\n') {
            if line.len() > limits.record_bytes {
                return Err(JournalError::Capacity);
            }
            if !line.ends_with(b"\n") {
                journal.tail_offset = Some(offset);
                break;
            }
            let event: Event =
                serde_json::from_slice(line).map_err(|_| JournalError::Corrupt(offset))?;
            journal.validate(&event).map_err(|error| match error {
                JournalError::Capacity => JournalError::Capacity,
                _ => JournalError::Corrupt(offset),
            })?;
            journal.accept(event);
            offset += line.len();
        }
        journal.image = (write_access && bytes.len() <= IMAGE_LIMIT).then_some(bytes);
        Ok(journal)
    }
}

pub(super) fn open_leaf(
    directory: &File,
    name: &std::ffi::CStr,
    flags: rustix::fs::OFlags,
) -> std::io::Result<File> {
    use rustix::fs::{Mode, OFlags, ResolveFlags, openat2};
    let mode = if flags.contains(OFlags::CREATE) { Mode::RUSR | Mode::WUSR } else { Mode::empty() };
    let resolve = ResolveFlags::BENEATH
        | ResolveFlags::NO_MAGICLINKS
        | ResolveFlags::NO_SYMLINKS
        | ResolveFlags::NO_XDEV;
    Ok(File::from(hics_fm_vfs::resolution::retry(|| {
        openat2(directory, name, flags | OFlags::NOFOLLOW | OFlags::CLOEXEC, mode, resolve)
    })?))
}

pub(super) fn check_named_file(
    file: &File,
    directory: &File,
    name: &std::ffi::CStr,
) -> Result<(), JournalError> {
    let actual = file.metadata()?;
    let named = open_leaf(directory, name, rustix::fs::OFlags::PATH)?.metadata()?;
    if actual.uid() != rustix::process::geteuid().as_raw()
        || actual.nlink() != 1
        || actual.dev() != named.dev()
        || actual.ino() != named.ino()
        || !named.is_file()
        || named.mode() & 0o077 != 0
    {
        return Err(JournalError::UnsafeFile);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_rechecks_name_before_cleanup() -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("journal");
        let replacement = root.path().join("replacement");
        drop(Journal::open(&path, Limits::default())?);
        drop(Journal::open(&replacement, Limits::default())?);
        let candidate = OpId::new()?;
        let mut swapped = None;
        let result = Journal::open_startup(&path, Limits::default(), |_| {
            swapped = Some(std::fs::rename(&replacement, &path));
            vec![candidate]
        });
        swapped.ok_or("selection did not run")??;
        assert!(
            matches!(result, Err(JournalError::UnsafeFile)),
            "startup authorized cleanup on a displaced journal descriptor"
        );
        Ok(())
    }

    #[test]
    fn idle_startup_is_exclusive_and_read_only() -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("journal");
        drop(Journal::open(&path, Limits::default())?);
        let (mut idle, _) = Journal::open_startup(&path, Limits::default(), |_| Vec::new())?;
        assert!(
            matches!(idle.sync_for_recovery(), Err(JournalError::ReadOnly)),
            "idle startup must not authorize writes without the directory barrier"
        );
        assert!(
            matches!(Journal::open_snapshot(&path, Limits::default()),
                Err(JournalError::Io(e)) if e.kind() == std::io::ErrorKind::WouldBlock),
            "candidate selection lost exclusive ownership"
        );
        drop(idle);
        Journal::open_existing(&path, Limits::default())?.sync_for_recovery()?;
        Ok(())
    }
}
