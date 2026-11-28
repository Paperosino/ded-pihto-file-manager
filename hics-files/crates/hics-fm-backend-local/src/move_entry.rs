//! Moving one object, including the cross-filesystem case.
//!
//! Same filesystem: `renameat2(RENAME_NOREPLACE)` through the existing rename primitive
//! (REQ-OPS-040). Different filesystems: copy, verify the copy, then remove the source —
//! and never remove the source before the copy has been verified (REQ-OPS-041). A busy
//! source (`ETXTBSY`/`EBUSY`) keeps the source and reports a partial result
//! (REQ-OPS-043).
//!
//! Content consistency of the copy is owned by the copy engine: it refuses a source
//! whose identity, size, mtime or ctime changed between pinning, data transfer, metadata
//! application and publication (`SourceChanged`). A manual `stat` after the copy cannot
//! detect a same-size rewrite whose timestamps fit in one clock tick, so this module adds
//! no second, weaker verification of its own: it gates the copy on the identity captured
//! before it and trusts the engine's integrity checks.
//!
//! Removing the source is descriptor-based. The source's parent is pinned, the leaf is
//! pinned with `O_PATH|O_NOFOLLOW`, its identity is compared with the identity captured
//! before the copy, and the entry is removed through the pinned parent. A pathname
//! replaced by a symlink, a different inode or a directory after the copy therefore
//! keeps the source untouched.
use hics_fm_core::Uri;
use hics_fm_vfs::{
    CopyFileOptions, CopyWarnings, EntryKind, Follow, LocalIdentity, OpContext, RenameFlags,
    StatSync, VfsBackend, VfsError,
};
use std::{
    ffi::{CString, OsStr},
    fs::File,
    io,
    os::{fd::AsRawFd, unix::ffi::OsStrExt},
    path::{Path, PathBuf},
};

use crate::LocalBackend;

/// How a move was performed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveKind {
    /// A single atomic rename inside one filesystem.
    Rename,
    /// Copy, verify, then remove the source.
    CopyAndDelete,
}

/// Outcome of a successful move.
#[derive(Debug, Clone)]
pub struct MoveReceipt {
    /// Which strategy ran.
    pub kind: MoveKind,
    /// The source path that no longer exists.
    pub source: PathBuf,
    /// The new location.
    pub target: PathBuf,
    /// Explicit metadata losses reported by the copy engine (cross-filesystem only).
    pub warnings: Option<CopyWarnings>,
}

/// What the move observed about the source before copying it.
#[derive(Debug, Clone, Copy)]
struct SourceSnapshot {
    identity: LocalIdentity,
    kind: EntryKind,
    /// Logical size, known only for regular files; used for the free-space check.
    size: Option<u64>,
}

/// A source directory pinned for descriptor-relative entry removal.
struct PinnedParent {
    directory: File,
    name: CString,
}

/// The parent directory of an absolute target URI.
fn to_parent(target: &Uri) -> Result<Uri, VfsError> {
    let bytes = target.local_bytes();
    let split =
        bytes.iter().rposition(|byte| *byte == b'/').filter(|at| *at > 0).ok_or_else(|| {
            VfsError::InvalidInput("цель не указывает родительский каталог".into())
        })?;
    Uri::from_absolute_bytes(&bytes[..split])
        .map_err(|error| VfsError::InvalidInput(error.to_string()))
}

/// Whether the native error means "different filesystem", which needs the copy path.
fn is_cross_device(error: &VfsError) -> bool {
    matches!(error, VfsError::Io { source, .. } if source.raw_os_error() == Some(libc::EXDEV))
}

/// Whether the source is busy and must not be removed even after a verified copy
/// (REQ-OPS-043). Decided from the failed removal's own errno.
fn is_busy(error: &io::Error) -> bool {
    matches!(error.raw_os_error(), Some(libc::EBUSY) | Some(libc::ETXTBSY))
}

fn path_of(uri: &Uri) -> PathBuf {
    PathBuf::from(OsStr::from_bytes(uri.local_bytes()))
}

/// Build copy options that preserve what a move should keep.
fn move_options() -> CopyFileOptions {
    let mut options = CopyFileOptions::private_data();
    options.preserve_mode = true;
    options.preserve_times = true;
    options.preserve_xattrs = true;
    options.preserve_acl = true;
    options.strict_durability = true;
    options
}

fn unsupported(op: &'static str) -> VfsError {
    VfsError::Unsupported { op, scheme: "file" }
}

fn not_found(from: &Uri) -> VfsError {
    VfsError::NotFound { uri: from.clone() }
}

fn io_error(error: io::Error, from: &Uri) -> VfsError {
    if error.kind() == io::ErrorKind::NotFound {
        return not_found(from);
    }
    VfsError::from_io(error, from)
}

/// A refusal after the copy was published (or a copy refused because the source changed).
/// Always reports a partial move: the target may exist, the source was never removed.
fn partial(from: &Uri, error: VfsError) -> VfsError {
    match error {
        VfsError::SourceChanged { .. } => VfsError::Published {
            uri: from.clone(),
            source: io::Error::other(
                "проверка копии не пройдена: источник изменялся, источник оставлен",
            ),
        },
        error => error,
    }
}

/// A source that disappeared after the copy was published was moved by someone else;
/// the target still holds the data, so the move is partial, not complete.
fn source_disappeared(from: &Uri) -> VfsError {
    VfsError::Published {
        uri: from.clone(),
        source: io::Error::other(
            "копия создана, источник исчез до удаления — перемещение неполное",
        ),
    }
}

/// Map a failure of the source-removal step to a partial result. The copy is committed,
/// so "the source could not be removed" is never reported as a plain failure of a
/// no-op request.
fn removal_failed(from: &Uri, error: io::Error) -> VfsError {
    if is_busy(&error) {
        return VfsError::Published {
            uri: from.clone(),
            source: io::Error::other(format!(
                "источник занят ({error}); копия создана, источник оставлен — перемещение неполное"
            )),
        };
    }
    VfsError::Published {
        uri: from.clone(),
        source: io::Error::other(format!(
            "копия создана, но источник не удалён ({error}) — перемещение неполное"
        )),
    }
}

/// Whether the directory has no entries at all; `Err` when it cannot be read.
fn directory_is_empty(path: &Path) -> io::Result<bool> {
    Ok(std::fs::read_dir(path)?.next().is_none())
}

impl PinnedParent {
    fn pin(from: &Uri) -> Result<Self, VfsError> {
        let (parent, name) = crate::namespace::split(from)?;
        let directory = crate::namespace::open(parent, from)?;
        Ok(Self { directory, name })
    }

    fn identity(&self, from: &Uri) -> Result<LocalIdentity, VfsError> {
        crate::sys::stat_at(self.directory.as_raw_fd(), b"", Follow::NoFollow, StatSync::Refresh)
            .map_err(|error| io_error(error, from))?
            .local_identity
            .ok_or_else(|| {
                VfsError::InvalidInput(format!(
                    "идентичность каталога источника недоступна: {from}"
                ))
            })
    }

    /// Pin the leaf without following it and require exactly `expected`.
    fn pin_entry(&self, from: &Uri, expected: LocalIdentity) -> Result<File, VfsError> {
        let pinned = crate::namespace::opened(
            &self.directory,
            &self.name,
            libc::O_PATH | libc::O_NOFOLLOW,
            0,
        )
        .map_err(|error| {
            if error.kind() == io::ErrorKind::NotFound {
                source_disappeared(from)
            } else {
                io_error(error, from)
            }
        })?;
        let observed =
            crate::sys::stat_at(pinned.as_raw_fd(), b"", Follow::NoFollow, StatSync::Refresh)
                .map_err(|error| io_error(error, from))?
                .local_identity;
        if !observed.is_some_and(|actual| expected.matches_observation(actual)) {
            return Err(source_disappeared(from));
        }
        Ok(pinned)
    }

    /// Unlink the leaf through the pinned parent. Called only after [`Self::pin_entry`]
    /// confirmed that the entry is still the copied inode; `unlinkat` without
    /// `AT_REMOVEDIR` never descends into a directory and never follows a symlink.
    fn unlink(&self) -> io::Result<()> {
        // SAFETY: live owned directory FD and one validated NUL-terminated component.
        let status = unsafe { libc::unlinkat(self.directory.as_raw_fd(), self.name.as_ptr(), 0) };
        if status == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
    }

    /// Remove a directory entry through the pinned parent; refuses `ENOTEMPTY`.
    fn remove_directory(&self) -> io::Result<()> {
        // SAFETY: live owned directory FD and one validated NUL-terminated component.
        let status = unsafe {
            libc::unlinkat(self.directory.as_raw_fd(), self.name.as_ptr(), libc::AT_REMOVEDIR)
        };
        if status == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
    }
}

impl LocalBackend {
    /// Move `from` to `to`. The destination must not exist.
    ///
    /// Returns [`MoveKind::Rename`] for same-filesystem moves; for cross-filesystem moves
    /// the object is copied, the copy is verified by the copy engine's own source
    /// integrity checks, and only then is the identity-checked source entry removed.
    pub async fn move_entry(
        &self,
        from: &Uri,
        to: &Uri,
        context: OpContext,
    ) -> Result<MoveReceipt, VfsError> {
        let source = path_of(from);
        let target = path_of(to);
        // Decision authority stays with the kernel: RENAME_NOREPLACE and the copier's
        // linkat publication both refuse an existing entry atomically. This observation
        // only avoids opening the source for an already hopeless request.
        if target.symlink_metadata().is_ok() {
            return Err(VfsError::Io {
                source: io::Error::from_raw_os_error(libc::EEXIST),
                uri: Some(to.clone()),
            });
        }
        // Empty directories and plain files both move by rename when possible.
        match self.rename(from, to, RenameFlags::NoReplace, context.child()).await {
            Ok(()) => Ok(MoveReceipt { kind: MoveKind::Rename, source, target, warnings: None }),
            Err(error) if is_cross_device(&error) => {
                self.move_across_filesystems(from, to, &source, &target, context).await
            },
            Err(error) => Err(error),
        }
    }

    /// Capture the source identity through the same statx path the copy engine uses.
    ///
    /// The copy is gated on this exact identity, so an unavailable identity refuses the
    /// move instead of silently disabling the source-swap check.
    async fn capture_source(
        &self,
        from: &Uri,
        context: OpContext,
    ) -> Result<SourceSnapshot, VfsError> {
        let observed = self.stat(from, Follow::NoFollow, StatSync::Refresh, context).await?;
        let identity = observed.local_identity.ok_or_else(|| {
            VfsError::InvalidInput(format!("идентичность источника недоступна: {from}"))
        })?;
        Ok(SourceSnapshot { identity, kind: observed.kind, size: observed.size })
    }

    /// Copy → verify → remove. Only regular files and empty directories are supported;
    /// anything else is refused before a single byte is copied.
    async fn move_across_filesystems(
        &self,
        from: &Uri,
        to: &Uri,
        source: &Path,
        target: &Path,
        context: OpContext,
    ) -> Result<MoveReceipt, VfsError> {
        let captured = self.capture_source(from, context.child()).await?;
        // Every refusal happens here, before the first byte is copied.
        match captured.kind {
            EntryKind::File => {},
            EntryKind::Directory => {
                if !directory_is_empty(source).map_err(|error| io_error(error, from))? {
                    // A recursive cross-filesystem move needs the tree executor; refuse
                    // instead of copying only the empty directory and reporting success.
                    return Err(unsupported("move directory across filesystems"));
                }
            },
            _ => return Err(unsupported("move special file")),
        }

        // REQ-OPS-027: a copy into another filesystem must know it fits before the first
        // byte is written, otherwise the object is left partial in the destination.
        if captured.kind == EntryKind::File {
            let Some(size) = captured.size else {
                return Err(VfsError::InvalidInput(
                    "размер источника недоступен; свободное место не проверено".into(),
                ));
            };
            let target_parent = to_parent(to)?;
            let space = self.filesystem_space(&target_parent, context.child()).await?;
            if space.read_only {
                return Err(VfsError::InvalidInput(
                    "файловая система назначения доступна только для чтения".into(),
                ));
            }
            let unit = u128::from(space.allocation_unit.max(1));
            let required = u128::from(size).div_ceil(unit) * unit;
            if required > space.available_bytes {
                return Err(VfsError::InvalidInput(format!(
                    "недостаточно места в назначении: нужно {required} байт, доступно {}",
                    space.available_bytes
                )));
            }
        }

        let warnings = match captured.kind {
            EntryKind::File => {
                let mut options = move_options();
                options.expected_source = Some(captured.identity);
                self.copy_file(from, to, options, context.child())
                    .await
                    .map_err(|error| partial(from, error))?
                    .warnings
            },
            _ => {
                self.mkdir(to, 0o755, context.child()).await?;
                CopyWarnings::default()
            },
        };

        // The copy is committed; every failure from here on is a partial move.
        let joined = {
            let from = from.clone();
            tokio::task::spawn_blocking(move || match captured.kind {
                EntryKind::File => remove_file_entry(&from, captured),
                _ => remove_empty_directory_entry(&from, captured),
            })
            .await
        };
        match joined {
            Ok(result) => result?,
            Err(error) => return Err(VfsError::Worker(error.to_string())),
        }
        Ok(MoveReceipt {
            kind: MoveKind::CopyAndDelete,
            source: source.to_path_buf(),
            target: target.to_path_buf(),
            warnings: Some(warnings),
        })
    }
}

/// Remove a copied regular file after re-verifying that the entry is still the copied
/// inode reached through the same parent directory.
fn remove_file_entry(from: &Uri, captured: SourceSnapshot) -> Result<(), VfsError> {
    let parent = PinnedParent::pin(from)?;
    let parent_before = parent.identity(from)?;
    let _pinned = parent.pin_entry(from, captured.identity)?;
    if !parent.identity(from)?.matches_observation(parent_before) {
        return Err(VfsError::SourceChanged { uri: from.clone() });
    }
    parent.unlink().map_err(|error| removal_failed(from, error))
}

/// Remove a copied empty directory. `rmdir` refuses `ENOTEMPTY`, so a directory that got
/// an entry after the copy keeps that entry instead of losing it.
fn remove_empty_directory_entry(from: &Uri, captured: SourceSnapshot) -> Result<(), VfsError> {
    let parent = PinnedParent::pin(from)?;
    let _pinned = parent.pin_entry(from, captured.identity)?;
    parent.remove_directory().map_err(|error| removal_failed(from, error))
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        os::unix::fs::{MetadataExt, symlink},
        path::Path,
    };

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn uri(path: &Path) -> Result<Uri, Box<dyn std::error::Error>> {
        Ok(Uri::from_absolute_bytes(path.as_os_str().as_bytes())?)
    }

    /// The identity of `path` exactly as the move captures it before copying.
    fn identity(path: &Path) -> Result<LocalIdentity, Box<dyn std::error::Error>> {
        let meta = fs::symlink_metadata(path)?;
        Ok(LocalIdentity {
            device_major: u32::try_from(meta.dev() >> 32).unwrap_or_default(),
            device_minor: u32::try_from(meta.dev() & 0xffff_ffff).unwrap_or_default(),
            inode: meta.ino(),
            mount_id: None,
            birth: None,
        })
    }

    fn snapshot(path: &Path) -> Result<SourceSnapshot, Box<dyn std::error::Error>> {
        let kind = match fs::symlink_metadata(path)?.file_type() {
            file if file.is_file() => EntryKind::File,
            directory if directory.is_dir() => EntryKind::Directory,
            link if link.is_symlink() => EntryKind::Symlink,
            _ => EntryKind::Special,
        };
        let size =
            fs::symlink_metadata(path).ok().filter(|meta| meta.is_file()).map(|meta| meta.len());
        Ok(SourceSnapshot { identity: identity(path)?, kind, size })
    }

    /// Focused test for the source-removal step: the copy is already committed, and only
    /// the entry removal is exercised, so the hazard is observed without timing.
    #[test]
    fn removal_never_deletes_a_different_inode_that_replaced_the_source() -> TestResult {
        let root = tempfile::tempdir()?;
        let source = root.path().join("report.txt");
        let saved = root.path().join("saved.txt");
        fs::write(&source, b"copied payload")?;
        fs::write(&saved, b"somebody else's data")?;
        let captured = snapshot(&source)?;
        // Deterministic simulation of a concurrent writer replacing the pathname after the
        // copy: the original inode is renamed away and a different inode takes its name.
        fs::rename(&source, root.path().join("original.txt"))?;
        fs::rename(&saved, &source)?;

        let result = remove_file_entry(&uri(&source)?, captured);

        assert!(matches!(result, Err(VfsError::Published { .. })), "{result:?}");
        assert_eq!(
            fs::read(&source)?,
            b"somebody else's data",
            "the replacement inode must survive an identity mismatch"
        );
        Ok(())
    }

    #[test]
    fn removal_never_deletes_a_symlink_installed_over_the_source() -> TestResult {
        let root = tempfile::tempdir()?;
        let source = root.path().join("report.txt");
        let victim = root.path().join("victim.txt");
        fs::write(&source, b"copied payload")?;
        fs::write(&victim, b"precious")?;
        let captured = snapshot(&source)?;
        // Deterministic simulation: after the copy, the name is a symlink to another file.
        fs::remove_file(&source)?;
        symlink(&victim, &source)?;

        let result = remove_file_entry(&uri(&source)?, captured);

        assert!(matches!(result, Err(VfsError::Published { .. })), "{result:?}");
        assert_eq!(fs::read(&victim)?, b"precious", "a symlink referent is never the source");
        assert!(fs::symlink_metadata(&source)?.file_type().is_symlink(), "only the link remains");
        Ok(())
    }

    #[test]
    fn removal_never_removes_a_directory_that_replaced_the_source() -> TestResult {
        let root = tempfile::tempdir()?;
        let source = root.path().join("report.txt");
        fs::write(&source, b"copied payload")?;
        let captured = snapshot(&source)?;
        // Deterministic simulation: the file name is reused by a directory with entries.
        fs::remove_file(&source)?;
        fs::create_dir(&source)?;
        fs::write(source.join("keep.txt"), b"must stay")?;

        let result = remove_file_entry(&uri(&source)?, captured);

        assert!(matches!(result, Err(VfsError::Published { .. })), "{result:?}");
        assert_eq!(fs::read(source.join("keep.txt"))?, b"must stay");
        Ok(())
    }

    #[test]
    fn busy_removal_reports_a_partial_result_and_keeps_the_source() -> TestResult {
        let root = tempfile::tempdir()?;
        let source = root.path().join("report.txt");
        fs::write(&source, b"copied payload")?;

        // ETXTBSY/EBUSY must be judged from the failed removal, never assumed absent.
        for errno in [libc::ETXTBSY, libc::EBUSY] {
            let error = io::Error::from_raw_os_error(errno);
            assert!(is_busy(&error), "errno {errno} must keep the source");
            let reported = removal_failed(&uri(&source)?, error);
            match reported {
                VfsError::Published { source: cause, .. } => {
                    let message = cause.to_string();
                    assert!(message.contains("занят"), "{message}");
                    assert!(message.contains("неполное"), "{message}");
                },
                other => return Err(format!("expected Published, got {other:?}").into()),
            }
        }
        // A plain failure after publication is still partial: the copy exists.
        let reported = removal_failed(&uri(&source)?, io::Error::from_raw_os_error(libc::EPERM));
        assert!(matches!(reported, VfsError::Published { .. }), "{reported:?}");
        assert_eq!(fs::read(&source)?, b"copied payload");
        Ok(())
    }

    #[test]
    fn source_changed_during_copy_is_reported_as_partial_and_not_published() -> TestResult {
        let from = Uri::from_absolute_bytes(b"/data/report.txt")?;
        let reported = partial(&from, VfsError::SourceChanged { uri: from.clone() });
        match reported {
            VfsError::Published { source, .. } => {
                let message = source.to_string();
                assert!(message.contains("источник"), "{message}");
            },
            other => return Err(format!("expected Published, got {other:?}").into()),
        }
        Ok(())
    }

    /// A directory that gained an entry after being copied must survive: `rmdir` refuses
    /// `ENOTEMPTY` and no recursive deletion exists on this path.
    ///
    /// Deterministic simulation, not a natural race: the identity is captured exactly as
    /// the move captures it, an entry is added, and only the removal step then runs.
    #[test]
    fn empty_directory_removal_refuses_a_directory_that_gained_an_entry() -> TestResult {
        let root = tempfile::tempdir()?;
        let source = root.path().join("empty");
        fs::create_dir(&source)?;
        let captured = snapshot(&source)?;
        fs::write(source.join("late.txt"), b"must stay")?;

        let result = remove_empty_directory_entry(&uri(&source)?, captured);

        assert!(matches!(result, Err(VfsError::Published { .. })), "{result:?}");
        assert_eq!(fs::read(source.join("late.txt"))?, b"must stay");
        Ok(())
    }

    #[test]
    fn source_disappearing_before_removal_is_partial_not_a_false_success() -> TestResult {
        let root = tempfile::tempdir()?;
        let source = root.path().join("report.txt");
        fs::write(&source, b"copied payload")?;
        let captured = snapshot(&source)?;
        fs::remove_file(&source)?;

        let result = remove_file_entry(&uri(&source)?, captured);

        assert!(matches!(result, Err(VfsError::Published { .. })), "{result:?}");
        Ok(())
    }
}
