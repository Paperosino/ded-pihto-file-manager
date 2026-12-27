//! Moving one object, including the cross-filesystem case.
//!
//! Same filesystem: atomic no-replace rename. Cross-filesystem: verified copy,
//! followed by an explicit source-retained partial outcome. Linux has no conditional
//! unlink-by-inode: checking an O_PATH descriptor before unlinkat leaves a namespace
//! race, and open writers can modify the copied inode after verification. Therefore
//! this API never deletes a cross-filesystem source. Durable claim/review belongs to
//! the operation engine, not a path-based cleanup callback.
use hics_fm_core::Uri;
use hics_fm_vfs::{
    CopyFileOptions, CopyWarnings, EntryKind, Follow, LocalIdentity, OpContext, RenameFlags,
    StatSync, VfsBackend, VfsError,
};
use std::{
    ffi::OsStr,
    io,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
};

use crate::LocalBackend;

/// How a move was performed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum MoveKind {
    /// A single atomic rename inside one filesystem.
    Rename,
    /// Copy published; source was not mutated. Partial move requiring explicit review.
    /// This is an observation, never permission for a later path-based deletion.
    SourceRetained,
}

/// Outcome of a move attempt. Only `Rename` means a completed move.
#[must_use = "SourceRetained is a partial move and requires explicit review"]
#[derive(Debug, Clone)]
pub struct MoveReceipt {
    /// Which strategy ran.
    pub kind: MoveKind,
    /// Original source path; still present or externally changed for `SourceRetained`.
    pub source: PathBuf,
    /// The new location.
    pub target: PathBuf,
    /// Explicit metadata losses reported by the copy engine (cross-filesystem only).
    pub warnings: Option<CopyWarnings>,
    /// Pre-copy evidence only. Does not identify the current source pathname.
    /// Absent for atomic same-filesystem rename.
    pub captured_identity: Option<LocalIdentity>,
    /// Pre-copy entry type, with the same observation-only scope as identity.
    pub captured_kind: Option<EntryKind>,
}

/// What the move observed about the source before copying it.
#[derive(Debug, Clone, Copy)]
struct SourceSnapshot {
    identity: LocalIdentity,
    kind: EntryKind,
    /// Logical size, known only for regular files; used for the free-space check.
    size: Option<u64>,
}

/// The parent directory of an absolute target URI.
fn to_parent(target: &Uri) -> Result<Uri, VfsError> {
    let bytes = target.local_bytes();
    let split = bytes
        .iter()
        .rposition(|byte| *byte == b'/')
        .filter(|at| *at > 0)
        .ok_or_else(|| VfsError::InvalidInput("target has no parent directory".into()))?;
    Uri::from_absolute_bytes(
        bytes.get(..split).ok_or_else(|| VfsError::InvalidInput("missing parent".into()))?,
    )
    .map_err(|error| VfsError::InvalidInput(error.to_string()))
}

/// Whether the native error means "different filesystem", which needs the copy path.
fn is_cross_device(error: &VfsError) -> bool {
    matches!(error, VfsError::Io { source, .. } if source.raw_os_error() == Some(libc::EXDEV))
}

fn path_of(uri: &Uri) -> PathBuf {
    PathBuf::from(OsStr::from_bytes(uri.local_bytes()))
}

/// Build copy options that preserve what a move should keep.
fn move_options() -> CopyFileOptions {
    let mut options = CopyFileOptions::private_data();
    options.preserve_mode = true;
    options.preserve_owner = true;
    options.preserve_times = true;
    options.preserve_xattrs = true;
    options.preserve_acl = true;
    options.allow_metadata_warnings = true;
    options.strict_durability = true;
    options
}

fn unsupported(op: &'static str) -> VfsError {
    VfsError::Unsupported { op, scheme: "file" }
}

/// A refusal after the copy was published (or a copy refused because the source changed).
/// Always reports a partial move: the target may exist, the source was never removed.
fn partial(from: &Uri, error: VfsError) -> VfsError {
    match error {
        VfsError::SourceChanged { .. } => VfsError::Published {
            uri: from.clone(),
            source: io::Error::other(
                "copy verification failed: source changed, source left in place",
            ),
        },
        error => error,
    }
}

/// Check the captured object without following a replacement symlink. The
/// source can still change after this observation, so it must always be retained.
fn directory_is_empty(from: &Uri, expected: LocalIdentity) -> Result<bool, VfsError> {
    use std::os::fd::AsRawFd;
    let (parent, name) = crate::namespace::split(from)?;
    let parent = crate::namespace::open(parent, from)?;
    let changed = || VfsError::SourceChanged { uri: from.clone() };
    let dir = crate::namespace::opened(
        &parent,
        &name,
        libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW,
        0,
    )
    .map_err(|error| match error.raw_os_error() {
        Some(libc::ENOENT | libc::ENOTDIR | libc::ELOOP) => changed(),
        _ => VfsError::from_io(error, from),
    })?;
    let observed = crate::sys::stat_at(dir.as_raw_fd(), b"", Follow::NoFollow, StatSync::Refresh)
        .map_err(|error| VfsError::from_io(error, from))?;
    if observed.local_identity != Some(expected) {
        return Err(changed());
    }
    let map = |error: rustix::io::Errno| VfsError::from_io(error.into(), from);
    let mut entries = rustix::fs::Dir::new(dir).map_err(map)?;
    while let Some(entry) = entries.read() {
        if !matches!(entry.map_err(map)?.file_name().to_bytes(), b"." | b"..") {
            return Ok(false);
        }
    }
    Ok(true)
}

impl LocalBackend {
    /// Move `from` to `to`. The destination must not exist.
    ///
    /// Returns [`MoveKind::Rename`] for same-filesystem moves; for cross-filesystem moves
    /// the copy engine verifies/publishes the copy and returns `SourceRetained`.
    /// Callers must surface that variant as partial and must not count it as completed.
    pub async fn move_entry(
        &self,
        from: &Uri,
        to: &Uri,
        context: OpContext,
    ) -> Result<MoveReceipt, VfsError> {
        context.check()?;
        let source = path_of(from);
        let target = path_of(to);
        // Avoid transferring to an occupied cross-device name. Only no-replace
        // publication decides races. Keep the observation on the blocking pool.
        match self.stat(to, Follow::NoFollow, StatSync::Refresh, context.child()).await {
            Ok(_) => {
                return Err(VfsError::Io {
                    source: io::Error::from_raw_os_error(libc::EEXIST),
                    uri: Some(to.clone()),
                });
            },
            Err(VfsError::NotFound { .. }) => {},
            Err(error) => return Err(error),
        }
        context.check()?;
        // Empty directories and plain files both move by rename when possible.
        match self.rename(from, to, RenameFlags::NoReplace, context.child()).await {
            Ok(()) => Ok(MoveReceipt {
                kind: MoveKind::Rename,
                source,
                target,
                warnings: None,
                captured_identity: None,
                captured_kind: None,
            }),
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
            VfsError::InvalidInput(format!("source identity unavailable: {from}"))
        })?;
        Ok(SourceSnapshot { identity, kind: observed.kind, size: observed.size })
    }

    /// Copy → verify → retain. Only regular files and empty directories are supported;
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
                let uri = from.clone();
                let empty = crate::blocking::run(context.child(), move || {
                    directory_is_empty(&uri, captured.identity)
                })
                .await?;
                if !empty {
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
                    "source size unavailable; free space not checked".into(),
                ));
            };
            let target_parent = to_parent(to)?;
            let space = self.filesystem_space(&target_parent, context.child()).await?;
            if space.read_only {
                return Err(VfsError::InvalidInput("destination filesystem is read-only".into()));
            }
            let unit = u128::from(space.allocation_unit.max(1));
            let required = u128::from(size).div_ceil(unit) * unit;
            if required > space.available_bytes {
                return Err(VfsError::InvalidInput(format!(
                    "destination free space too small: need {required} bytes, available {}",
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

        // No post-copy path mutation: neither FD pinning nor a final stat makes
        // unlinkat conditional on identity. Keep the source even after cancellation.
        Ok(MoveReceipt {
            kind: MoveKind::SourceRetained,
            source: source.to_path_buf(),
            target: target.to_path_buf(),
            warnings: Some(warnings),
            captured_identity: Some(captured.identity),
            captured_kind: Some(captured.kind),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hics_fm_core::DirGeneration;
    use std::fs;

    type TestResult = Result<(), Box<dyn std::error::Error>>;
    fn uri(path: &Path) -> Result<Uri, Box<dyn std::error::Error>> {
        Ok(Uri::from_absolute_bytes(path.as_os_str().as_bytes())?)
    }

    #[tokio::test]
    async fn directory_probe_rejects_replaced_directory_and_link_to_original() -> TestResult {
        let root = tempfile::tempdir()?;
        let source = root.path().join("source");
        let saved = root.path().join("saved");
        fs::create_dir(&source)?;
        let from = uri(&source)?;
        let snapshot = LocalBackend.capture_source(&from, OpContext::new(DirGeneration(1))).await?;
        assert!(
            directory_is_empty(&from, snapshot.identity)?,
            "empty directory rejected before replacement: {from}"
        );
        fs::rename(&source, &saved)?;
        fs::create_dir(&source)?;
        assert!(
            matches!(
                directory_is_empty(&from, snapshot.identity),
                Err(VfsError::SourceChanged { .. })
            ),
            "replacement directory accepted: {from}"
        );
        fs::remove_dir(&source)?;
        std::os::unix::fs::symlink(&saved, &source)?;
        let original =
            LocalBackend.capture_source(&uri(&saved)?, OpContext::new(DirGeneration(2))).await?;
        assert!(
            matches!(
                directory_is_empty(&from, original.identity),
                Err(VfsError::SourceChanged { .. })
            ),
            "followed symlink to original directory: {from}"
        );
        Ok(())
    }

    // Invoke the EXDEV implementation directly: deterministic coverage without relying
    // on mount layout. This is not a naturally reproduced filesystem race.
    #[tokio::test]
    async fn retained_file_survives_replacement_and_late_open_writer() -> TestResult {
        use std::io::Write;
        let root = tempfile::tempdir()?;
        let source = root.path().join("source");
        let target = root.path().join("target");
        let saved = root.path().join("saved");
        fs::write(&source, b"verified bytes")?;
        let mut writer = fs::OpenOptions::new().write(true).open(&source)?;
        let result = LocalBackend
            .move_across_filesystems(
                &uri(&source)?,
                &uri(&target)?,
                &source,
                &target,
                OpContext::new(DirGeneration(1)),
            )
            .await?;
        assert_eq!(result.kind, MoveKind::SourceRetained);
        fs::rename(&source, &saved)?;
        fs::write(&source, b"replacement must survive")?;
        writer.write_all(b"late writer!!!")?;
        assert_eq!(fs::read(&target)?, b"verified bytes");
        assert_eq!(fs::read(&source)?, b"replacement must survive");
        assert_eq!(fs::read(&saved)?, b"late writer!!!");
        Ok(())
    }

    #[tokio::test]
    async fn cancelled_cross_device_copy_preserves_source_and_publishes_nothing() -> TestResult {
        let root = tempfile::tempdir()?;
        let source = root.path().join("source");
        let target = root.path().join("target");
        fs::write(&source, b"keep me")?;
        let context = OpContext::new(DirGeneration(1));
        context.cancellation.cancel();
        let result = LocalBackend
            .move_across_filesystems(&uri(&source)?, &uri(&target)?, &source, &target, context)
            .await;
        assert!(
            result.is_err(),
            "cancelled move unexpectedly succeeded for {source:?} to {target:?}"
        );
        assert_eq!(fs::read(&source)?, b"keep me");
        hics_fm_test_fs::assert_absent!(target, "cancelled move published {target:?}");
        Ok(())
    }

    #[tokio::test]
    async fn retained_empty_directory_keeps_late_entries() -> TestResult {
        let root = tempfile::tempdir()?;
        let source = root.path().join("source");
        let target = root.path().join("target");
        fs::create_dir(&source)?;
        let result = LocalBackend
            .move_across_filesystems(
                &uri(&source)?,
                &uri(&target)?,
                &source,
                &target,
                OpContext::new(DirGeneration(1)),
            )
            .await?;
        assert_eq!(result.kind, MoveKind::SourceRetained);
        fs::write(source.join("late"), b"not in copied snapshot")?;
        assert_eq!(fs::read(source.join("late"))?, b"not in copied snapshot");
        assert!(target.is_dir(), "empty directory publication missing at {target:?}");
        hics_fm_test_fs::assert_absent!(
            target.join("late"),
            "late child incorrectly copied into {target:?}"
        );
        Ok(())
    }
}
