//! Atomic no-clobber regular-file copy. Unpublished O_TMPFILE is reclaimed by FD lifetime.
pub(crate) mod nfs_stage;
use crate::namespace::opened;
use hics_fm_core::Uri;
use hics_fm_vfs::{
    CopyFileOptions, CopyMethod, CopyReceipt, Follow, OpContext, StatSync, VfsError,
};
use std::{
    ffi::CString,
    fs::{File, Metadata, Permissions},
    io,
    os::{
        fd::AsRawFd,
        unix::{
            ffi::OsStrExt,
            fs::{FileExt, MetadataExt, PermissionsExt},
        },
    },
    path::Path,
};
const MAX_EXTENTS: usize = 1_000_000;
const CHUNK: usize = 1024 * 1024;
const BUFFER: usize = 256 * 1024;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Checkpoint {
    SourcePinned,
    SourceOpened,
    StageOpened,
    CloneAttempted,
    Chunk(CopyMethod),
    Synced,
    SourceRevalidated,
    DataComplete,
    OwnerResolved,
    MetadataApplied,
    ModeApplied,
    PrivilegeBitsApplied,
    TimesApplied,
    BeforePublish,
    Published,
}
/// Try to reuse a single sync-capable directory handle for one local group.
/// An inaccessible, remote or slow filesystem stays on the ordinary path.
pub async fn batch_directory(target: Uri, context: OpContext) -> Option<std::sync::Arc<File>> {
    crate::blocking::run(context, move || {
        use rustix::fs::{Mode, OFlags};
        let root = crate::namespace::open(b"/", &target)?;
        let relative = target
            .local_bytes()
            .strip_prefix(b"/")
            .ok_or_else(|| VfsError::InvalidInput("absolute batch destination required".into()))?;
        let name = if relative.is_empty() { b".".as_slice() } else { relative };
        let directory = crate::namespace::beneath(
            &root,
            name,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW,
            Mode::empty(),
        )
        .map(File::from)
        .map_err(|e| VfsError::from_io(e.into(), &target))?;
        Ok(crate::sys::batch_filesystem(directory.as_raw_fd())
            .then(|| std::sync::Arc::new(directory)))
    })
    .await
    .ok()
    .flatten()
}

pub(crate) fn check_directory(
    path: &[u8],
    expected: hics_fm_vfs::LocalIdentity,
    to: &Uri,
) -> Result<(), VfsError> {
    let actual = crate::sys::stat_at(libc::AT_FDCWD, path, Follow::NoFollow, StatSync::Refresh)
        .map_err(|_| VfsError::DestinationChanged { uri: to.clone() })?
        .local_identity;
    if actual != Some(expected) {
        return Err(VfsError::DestinationChanged { uri: to.clone() });
    }
    Ok(())
}

mod admission;
pub(crate) use admission::copy;

fn unsupported(op: &'static str) -> VfsError {
    VfsError::Unsupported { op, scheme: "file" }
}
fn same_file_times(before: &Metadata, after: &Metadata) -> bool {
    before.dev() == after.dev()
        && before.ino() == after.ino()
        && before.size() == after.size()
        && before.mtime() == after.mtime()
        && before.mtime_nsec() == after.mtime_nsec()
}
fn unchanged(before: &Metadata, after: &Metadata) -> bool {
    same_file_times(before, after)
        && before.ctime() == after.ctime()
        && before.ctime_nsec() == after.ctime_nsec()
}
fn source_path_moved(from: &Uri, expected: &Metadata) -> bool {
    let path = Path::new(std::ffi::OsStr::from_bytes(from.local_bytes()));
    match std::fs::symlink_metadata(path) {
        Ok(meta) => meta.dev() != expected.dev() || meta.ino() != expected.ino(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => true,
        Err(_) => false,
    }
}
fn source_unchanged(from: &Uri, before: &Metadata, after: &Metadata) -> bool {
    unchanged(before, after) || (same_file_times(before, after) && source_path_moved(from, before))
}
/// Whether the pinned inode still matches `before`, observed with a forced statx.
///
/// Falls back to `fstat` when the kernel cannot do a forced stat (an ancient kernel or a
/// filesystem without `statx` support): a weaker check is better than refusing every copy,
/// and `fstat` on our own descriptor is still accurate for changes made on this machine.
fn unchanged_strictly(
    fd: i32,
    source: &std::fs::File,
    from: &Uri,
    before: &Metadata,
) -> Result<bool, VfsError> {
    match crate::sys::stat_at(fd, b"", Follow::NoFollow, StatSync::Refresh) {
        Ok(synced) => {
            let identity_matches = synced.local_identity.is_none_or(|actual| {
                actual.device_major == libc::major(before.dev())
                    && actual.device_minor == libc::minor(before.dev())
                    && actual.inode == before.ino()
            });
            Ok(identity_matches
                && synced.size == Some(before.size())
                && synced.mtime.is_some_and(|time| {
                    time.sec == before.mtime() && i64::from(time.nsec) == before.mtime_nsec()
                }))
        },
        Err(_) => {
            Ok(unchanged(before, &source.metadata().map_err(|e| VfsError::from_io(e, from))?))
        },
    }
}

mod execute;
use execute::copy_inner;
fn capability_error(error: &io::Error) -> bool {
    matches!(
        error.raw_os_error(),
        Some(libc::ENOSYS | libc::EOPNOTSUPP | libc::EXDEV | libc::EINVAL)
    )
}

use crate::sys::copy_io::seek;
mod buffered;
pub(crate) use buffered::write_chunk;
use buffered::{invalid_buffer, stream_sparse_tail};

struct TransferPaths {
    cfr: bool,
    sendfile: bool,
    buffer: Vec<u8>,
}
impl TransferPaths {
    fn transfer(
        &mut self,
        source: &File,
        target: &File,
        mut position: i64,
        end: i64,
        context: &OpContext,
        checkpoint: &mut impl FnMut(Checkpoint),
    ) -> Result<CopyMethod, VfsError> {
        let fail = |source| VfsError::Io { source, uri: None };
        let mut method = CopyMethod::NoData;
        while position < end {
            context.blocking_copy_step()?;
            let count = usize::try_from((end - position).min(CHUNK as i64))
                .map_err(|e| VfsError::InvalidInput(e.to_string()))?;
            let n = if self.cfr {
                let n = crate::sys::copy_io::range(source, target, position, count);
                if n < 0 {
                    let error = io::Error::last_os_error();
                    if error.kind() == io::ErrorKind::Interrupted {
                        continue;
                    }
                    if capability_error(&error) {
                        self.cfr = false;
                        continue;
                    }
                    return Err(fail(error));
                }
                if n == 0 {
                    self.cfr = false;
                    continue;
                }
                method = CopyMethod::CopyFileRange;
                n
            } else if self.sendfile {
                seek(target, position, libc::SEEK_SET).map_err(fail)?;
                let n = crate::sys::copy_io::send(source, target, position, count);
                if n < 0 {
                    let error = io::Error::last_os_error();
                    if error.kind() == io::ErrorKind::Interrupted {
                        continue;
                    }
                    if capability_error(&error) {
                        self.sendfile = false;
                        continue;
                    }
                    return Err(fail(error));
                }
                if n == 0 {
                    self.sendfile = false;
                    continue;
                }
                method = CopyMethod::Sendfile;
                n
            } else {
                if self.buffer.is_empty() {
                    self.buffer.resize(BUFFER, 0);
                }
                let count = count.min(self.buffer.len());
                let offset =
                    u64::try_from(position).map_err(|e| VfsError::InvalidInput(e.to_string()))?;
                let n = match source
                    .read_at(self.buffer.get_mut(..count).ok_or_else(invalid_buffer)?, offset)
                {
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    result => result.map_err(fail)?,
                };
                write_chunk(
                    self.buffer.get(..n).ok_or_else(invalid_buffer)?,
                    offset,
                    context,
                    |data, at| target.write_at(data, at),
                )?;
                method = CopyMethod::Buffered;
                isize::try_from(n).map_err(|e| VfsError::InvalidInput(e.to_string()))?
            };
            if n == 0 {
                return Err(fail(io::Error::from(io::ErrorKind::UnexpectedEof)));
            }
            position += i64::try_from(n).map_err(|e| VfsError::InvalidInput(e.to_string()))?;
            checkpoint(Checkpoint::Chunk(method));
            if let Some(progress) = &context.copy_progress {
                progress.advance_extent(
                    u64::try_from(position).map_err(|e| VfsError::InvalidInput(e.to_string()))?,
                    n.unsigned_abs() as u64,
                );
            }
        }
        Ok(method)
    }
}

#[cfg(test)]
mod privilege_tests {
    //! Privilege-bit ordering checks.
    use super::*;
    use hics_fm_core::DirGeneration;
    use std::{os::unix::ffi::OsStrExt, path::Path};

    type TestResult = Result<(), Box<dyn std::error::Error>>;
    fn roomy() -> hics_fm_core::ModeDecision {
        hics_fm_core::choose_mode(0, Some(u128::MAX / 2), 1 << 40)
    }
    fn uri(path: &Path) -> Result<Uri, hics_fm_core::UriError> {
        Uri::from_absolute_bytes(path.as_os_str().as_bytes())
    }
    fn context() -> OpContext {
        OpContext::new(DirGeneration(1))
    }
    fn options() -> CopyFileOptions {
        let mut options = CopyFileOptions::private_data();
        options.reflink = false;
        options
    }

    fn supplementary_group(exclude: u32) -> Option<u32> {
        let status = std::fs::read_to_string("/proc/self/status").ok()?;
        let line = status.lines().find(|line| line.starts_with("Groups:"))?;
        line.strip_prefix("Groups:")?
            .split_whitespace()
            .filter_map(|value| value.parse::<u32>().ok())
            .find(|gid| *gid != exclude)
    }

    #[test]
    fn owner_sgid_sticky_and_privilege_bits_follow_the_required_stage_order() -> TestResult {
        let root = tempfile::tempdir()?;
        let src = root.path().join("sgid-source");
        let dst = root.path().join("sgid-target");
        std::fs::write(&src, b"owner and mode payload")?;
        let primary_gid = std::fs::metadata(&src)?.gid();
        let Some(group) = supplementary_group(primary_gid) else {
            hics_fm_core::test_support::skipped(
                "owner_sgid_sticky_and_privilege_bits_follow_the_required_stage_order",
                "the process has no supplementary group for a successful fchown fixture",
            );
            return Ok(());
        };
        // chown clears SUID/SGID, so set the source group before applying the
        // privileged and sticky bits that the copy is expected to reproduce.
        std::os::unix::fs::chown(&src, None, Some(group))?;
        std::fs::set_permissions(&src, Permissions::from_mode(0o7750))?;
        let mut policy = options();
        policy.preserve_mode = true;
        policy.preserve_owner = true;
        policy.preserve_times = true;
        let mut stages = Vec::new();
        let receipt = copy_inner(&uri(&src)?, &uri(&dst)?, policy, roomy(), &context(), |step| {
            stages.push(step)
        })?;
        assert_eq!(
            stages,
            [
                Checkpoint::SourcePinned,
                Checkpoint::SourceOpened,
                Checkpoint::StageOpened,
                Checkpoint::Chunk(CopyMethod::Buffered),
                Checkpoint::DataComplete,
                Checkpoint::OwnerResolved,
                Checkpoint::MetadataApplied,
                Checkpoint::ModeApplied,
                Checkpoint::PrivilegeBitsApplied,
                Checkpoint::TimesApplied,
                Checkpoint::BeforePublish,
                Checkpoint::SourceRevalidated,
                Checkpoint::Published,
            ],
            "metadata stage order for owner+SGID+sticky copy"
        );
        let meta = std::fs::metadata(&dst)?;
        assert_eq!(meta.uid(), std::fs::metadata(&src)?.uid(), "source uid after copy");
        assert_eq!(meta.gid(), group, "source gid after copy");
        assert_eq!(meta.mode() & 0o7777, 0o7750, "SUID, SGID and sticky bits after copy");
        assert!(receipt.warnings.is_empty(), "a permitted owner change is not a warning");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    /// A decision that selects the safe path, so tests that predate the mode choice keep
    /// exercising staging and atomic publication.
    fn roomy() -> hics_fm_core::ModeDecision {
        hics_fm_core::choose_mode(0, Some(u128::MAX / 2), 1 << 40)
    }

    mod cancel_tests;
    mod operation_contract;
    mod transfer_tests;
    #[test]
    fn fallback_transfers_exact_multichunk_data_and_reports_short_read() -> TestResult {
        transfer_tests::check_fallbacks()
    }
    use super::*;
    use hics_fm_core::DirGeneration;
    use std::{
        os::unix::{ffi::OsStrExt, fs::symlink},
        path::Path,
    };
    #[test]
    fn capacity_failure_stops_at_first_rejected_offset() -> TestResult {
        let target = hics_fm_core::Uri::parse("file:///dest")?;
        for errno in [libc::ENOSPC, libc::EDQUOT] {
            let mut offsets = Vec::new();
            let result = write_chunk(b"abcdef", 17, &context(), |_, at| {
                offsets.push(at);
                if offsets.len() == 1 {
                    Ok(2)
                } else if offsets.len() == 2 {
                    Err(io::Error::from_raw_os_error(errno))
                } else {
                    Ok(0)
                }
            })
            .map_err(|error| error.at_write_target(&target));
            assert_eq!(offsets, [17, 19]);
            assert!(
                matches!(result,Err(VfsError::NoSpace{uri,source,..}) if uri==target && source.raw_os_error()==Some(errno)),
                "report the failed write without retrying"
            );
        }
        Ok(())
    }
    type TestResult = Result<(), Box<dyn std::error::Error>>;
    #[test]
    fn short_writes_retry_at_exact_offset_and_stop_on_zero() -> TestResult {
        let mut offsets = Vec::new();
        let mut bytes = Vec::new();
        write_chunk(b"abcdefg", 19, &context(), |data, at| {
            offsets.push(at);
            if offsets.len() == 2 {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let n = 3.min(data.len());
            bytes.extend_from_slice(&data[..n]);
            Ok(n)
        })?;
        assert_eq!(offsets, [19, 22, 22, 25], "EINTR cannot advance the output position");
        assert_eq!(bytes, b"abcdefg", "short writes must neither skip nor duplicate data");
        let zero = write_chunk(b"x", 8, &context(), |_, _| Ok(0));
        assert!(
            matches!(&zero,Err(VfsError::Io{source,..}) if source.kind()==io::ErrorKind::WriteZero),
            "zero progress at offset 8 must stop with WriteZero, got {zero:?}"
        );
        Ok(())
    }

    #[test]
    fn capability_fallback_never_masks_storage_failures() {
        for code in [libc::EXDEV, libc::EOPNOTSUPP, libc::ENOSYS, libc::EINVAL] {
            assert!(
                capability_error(&io::Error::from_raw_os_error(code)),
                "expected fallback for errno {code}"
            );
        }
        for code in [libc::ENOSPC, libc::EIO, libc::EACCES, libc::EDQUOT] {
            assert!(
                !capability_error(&io::Error::from_raw_os_error(code)),
                "must propagate errno {code}"
            );
        }
    }

    #[test]
    fn sparse_tail_keeps_prefix_holes_and_unaligned_last_byte() -> TestResult {
        let input = tempfile::tempfile()?;
        let output = tempfile::tempfile()?;
        let from = uri(Path::new("/test/sparse"))?;
        let size = 4 * BUFFER as i64 + 31;
        input.write_all_at(b"end", u64::try_from(size)? - 3)?;
        output.write_all_at(b"prefix", 0)?;
        let result = stream_sparse_tail(&input, &output, 6, size, &context(), &from)?;
        // Starting at byte 6 splits the last page after six zero bytes.
        assert_eq!(result, 31 - 6, "only the final nonzero fragment is written");
        let mut expected = vec![0; usize::try_from(size)?];
        expected[..6].copy_from_slice(b"prefix");
        expected[usize::try_from(size)? - 3..].copy_from_slice(b"end");
        let mut actual = vec![0; expected.len()];
        output.read_exact_at(&mut actual, 0)?;
        assert_eq!(
            actual.iter().zip(&expected).position(|(a, b)| a != b),
            None,
            "first mismatched offset after streaming tail"
        );
        assert!(output.metadata()?.blocks() * 512 < BUFFER as u64, "zero pages must remain sparse");
        let short = stream_sparse_tail(&input, &output, size, size + 1, &context(), &from);
        assert!(
            matches!(short, Err(VfsError::SourceChanged { .. })),
            "premature EOF must fail: {short:?}"
        );
        Ok(())
    }

    fn uri(path: &Path) -> Result<Uri, hics_fm_core::UriError> {
        Uri::from_absolute_bytes(path.as_os_str().as_bytes())
    }
    fn context() -> OpContext {
        OpContext::new(DirGeneration(1))
    }
    fn options() -> CopyFileOptions {
        let mut options = CopyFileOptions::private_data();
        options.reflink = false;
        options
    }
    #[test]
    fn shared_group_rechecks_the_current_destination_before_publication() -> TestResult {
        let root = tempfile::tempdir()?;
        let src = root.path().join("source");
        let dst = root.path().join("target");
        let old = root.path().join("old");
        std::fs::write(&src, b"source")?;
        std::fs::create_dir(&dst)?;
        let mut ctx = context();
        let fd = std::sync::Arc::new(File::open(&dst)?);
        let mut policy = options();
        policy.strict_durability = true;
        policy.expected_target_parent =
            crate::sys::stat_at(fd.as_raw_fd(), b"", Follow::NoFollow, StatSync::Refresh)?
                .local_identity;
        assert!(policy.expected_target_parent.is_some(), "test requires parent identity");
        ctx.batch_directory = Some((uri(&dst)?, fd));
        for name in ["a", "b"] {
            copy_inner(&uri(&src)?, &uri(&dst.join(name))?, policy, roomy(), &ctx.child(), |_| {})?;
            assert_eq!(std::fs::read(dst.join(name))?, b"source", "shared directory copy {name}");
        }
        let mut replaced = Ok(());
        let result = copy_inner(
            &uri(&src)?,
            &uri(&dst.join("c"))?,
            policy,
            roomy(),
            &ctx.child(),
            |point| {
                if matches!(point, Checkpoint::BeforePublish) {
                    replaced = std::fs::rename(&dst, &old).and_then(|()| std::fs::create_dir(&dst));
                }
            },
        );
        replaced?;
        assert!(
            matches!(result, Err(VfsError::DestinationChanged { .. })),
            "replaced batch destination must stop: {result:?}"
        );
        hics_fm_test_fs::assert_absent!(dst.join("c"), "neither folder may receive c");
        hics_fm_test_fs::assert_absent!(old.join("c"), "neither folder may receive c");
        Ok(())
    }
    #[test]
    fn direct_sparse_copy_preserves_extents_identity_and_exclusive_name() -> TestResult {
        let root = tempfile::tempdir()?;
        let src = root.path().join("src");
        let dst = root.path().join("dst");
        let file = File::create(&src)?;
        file.write_all_at(b"tail", 4 * 1024 * 1024)?;
        file.set_permissions(Permissions::from_mode(0o640))?;
        let mut policy = options();
        policy.preserve_mode = true;
        let low = hics_fm_core::choose_mode(1 << 22, Some(0), 1 << 30);
        let refused = copy_inner(&uri(&src)?, &uri(&dst)?, policy, low, &context(), |_| {});
        assert!(
            refused.is_err(),
            "unexpected direct publication without confirmation: {refused:?}"
        );
        hics_fm_test_fs::assert_absent!(dst, "unconfirmed direct copy created a file");
        let mut confirmed = context();
        confirmed.direct_copy_confirmed = true;
        let copy = || -> TestResult {
            let receipt = copy_inner(
                &uri(&src)?,
                &uri(&dst)?,
                policy,
                hics_fm_core::choose_mode(1 << 22, Some(0), 1 << 30),
                &confirmed.child(),
                |_| {},
            )?;
            assert!(receipt.sparse_preserved, "sparse copy receipt lost hole preservation");
            assert!(
                receipt.published_identity.is_some(),
                "publication returned no destination identity"
            );
            assert_eq!(receipt.safety, hics_fm_vfs::CopySafety::Direct);
            Ok(())
        };
        copy()?;
        let meta = std::fs::metadata(&dst)?;
        assert!(
            meta.blocks() * 512 < meta.len() / 2,
            "sparse copy allocated {} blocks for {} bytes",
            meta.blocks(),
            meta.len()
        );
        assert_eq!(meta.mode() & 0o777, 0o640);
        assert_eq!(std::fs::read(&dst)?, std::fs::read(&src)?);
        std::fs::write(&dst, b"existing")?;
        assert!(copy().is_err(), "direct copy accepted an occupied destination {dst:?}");
        assert_eq!(std::fs::read(dst)?, b"existing");
        Ok(())
    }

    #[test]
    fn direct_name_replacement_reports_publication_and_keeps_replacement() -> TestResult {
        let root = tempfile::tempdir()?;
        let src = root.path().join("src");
        let dst = root.path().join("dst");
        let replacement = root.path().join("replacement");
        std::fs::write(&src, b"original")?;
        std::fs::write(&replacement, b"other")?;
        let mut swap = Ok(());
        let mut ctx = context();
        ctx.direct_copy_confirmed = true;
        let progress = std::sync::Arc::new(hics_fm_vfs::CopyProgress::default());
        ctx.copy_progress = Some(progress.clone());
        let result = copy_inner(
            &uri(&src)?,
            &uri(&dst)?,
            options(),
            hics_fm_core::choose_mode(8, Some(0), 1024),
            &ctx,
            |step| {
                if matches!(step, Checkpoint::BeforePublish) {
                    swap = std::fs::rename(&replacement, &dst);
                }
            },
        );
        swap?;
        assert_eq!(progress.direct_path(), Some(uri(&dst)?));
        assert_eq!(progress.snapshot().logical_bytes, 8);
        progress.begin(1);
        assert!(
            progress.direct_path().is_none(),
            "failed transfer retained direct publication state"
        );
        assert!(
            matches!(result, Err(VfsError::Published { .. })),
            "post-publication failure misclassified"
        );
        assert_eq!(std::fs::read(dst)?, b"other");
        Ok(())
    }
    #[tokio::test(start_paused = true)]
    async fn native_pause_before_publication_resumes_cancels_and_revalidates() -> TestResult {
        use hics_fm_vfs::{CopyPause, PauseStatus};
        use std::{sync::Arc, time::Duration};
        for action in 0..3 {
            let root = tempfile::tempdir()?;
            let source = root.path().join("source");
            let target = root.path().join("target");
            std::fs::write(&source, b"complete data")?;
            let pause = Arc::new(CopyPause::default());
            let mut states = pause.subscribe();
            let mut context = context();
            context.copy_pause = Some(pause.clone());
            let cancellation = context.cancellation.clone();
            let from = uri(&source)?;
            let to = uri(&target)?;
            let worker = tokio::task::spawn_blocking(move || {
                copy_inner(&from, &to, options(), roomy(), &context, |point| {
                    if matches!(point, Checkpoint::BeforePublish) {
                        if let Some(pause) = &context.copy_pause {
                            pause.request(true);
                        }
                    }
                })
            });
            {
                let _state = tokio::time::timeout(
                    Duration::from_secs(3),
                    states.wait_for(|state| state.status() == PauseStatus::Paused),
                )
                .await??;
            }
            hics_fm_test_fs::assert_absent!(
                target,
                "nothing may be published when the copy does not succeed"
            );
            if action == 1 {
                cancellation.cancel();
            } else {
                if action == 2 {
                    std::fs::write(&source, b"changed source while paused")?;
                }
                pause.request(false);
            }
            let result = tokio::time::timeout(Duration::from_secs(3), worker).await??;
            match action {
                0 => {
                    result?;
                    assert_eq!(std::fs::read(&target)?, b"complete data");
                },
                1 => {
                    assert!(
                        matches!(result, Err(VfsError::Cancelled)),
                        "a cancelled copy must report Cancelled, got {result:?}"
                    );
                    hics_fm_test_fs::assert_absent!(
                        target,
                        "nothing may be published when the copy does not succeed"
                    );
                },
                _ => {
                    assert!(
                        matches!(result, Err(VfsError::SourceChanged { .. })),
                        "a replaced source must report SourceChanged, got {result:?}"
                    );
                    hics_fm_test_fs::assert_absent!(
                        target,
                        "nothing may be published when the copy does not succeed"
                    );
                },
            }
            assert_ne!(pause.status(), PauseStatus::Paused);
            assert_eq!(std::fs::read_dir(root.path())?.count(), if action == 0 { 2 } else { 1 });
        }
        Ok(())
    }
    #[tokio::test(start_paused = true)]
    async fn dropping_paused_mutation_owner_wakes_worker_and_reclaims_temp() -> TestResult {
        use hics_fm_vfs::{CopyPause, PauseStatus};
        use std::{sync::Arc, time::Duration};
        let root = tempfile::tempdir()?;
        let source = root.path().join("source");
        let target = root.path().join("target");
        std::fs::write(&source, b"owned data")?;
        let mut context = context();
        let pause = Arc::new(CopyPause::default());
        context.copy_pause = Some(pause.clone());
        let mut states = pause.subscribe();
        let from = uri(&source)?;
        let to = uri(&target)?;
        let (finished, completion) = tokio::sync::oneshot::channel();
        let operation = crate::blocking::run_mutation(context, move |context| {
            let result = copy_inner(&from, &to, options(), roomy(), context, |point| {
                if matches!(point, Checkpoint::BeforePublish) {
                    if let Some(pause) = &context.copy_pause {
                        pause.request(true);
                    }
                }
            });
            let _ = finished.send(matches!(result, Err(VfsError::Cancelled)));
            result
        });
        let owner = tokio::spawn(operation);
        {
            let _state = tokio::time::timeout(
                Duration::from_secs(3),
                states.wait_for(|state| state.status() == PauseStatus::Paused),
            )
            .await??;
        }
        hics_fm_test_fs::assert_absent!(
            target,
            "nothing may be published when the copy does not succeed"
        );
        owner.abort();
        assert!(
            owner.await.is_err_and(|error| error.is_cancelled()),
            "aborting the owning task must surface as cancellation, not a panic"
        );
        assert!(
            tokio::time::timeout(Duration::from_secs(3), completion).await??,
            "the worker must finish (as cancelled) within 3 s of the owner abort"
        );
        assert_ne!(pause.status(), PauseStatus::Paused);
        hics_fm_test_fs::assert_absent!(
            target,
            "nothing may be published when the copy does not succeed"
        );
        assert_eq!(std::fs::read_dir(root.path())?.count(), 1);
        assert_eq!(std::fs::read(source)?, b"owned data");
        Ok(())
    }
    #[test]
    fn pause_after_publication_does_not_hide_success() -> TestResult {
        use hics_fm_vfs::{CopyPause, PauseStatus};
        let root = tempfile::tempdir()?;
        let source = root.path().join("source");
        let target = root.path().join("target");
        std::fs::write(&source, b"committed")?;
        let mut context = context();
        let pause = std::sync::Arc::new(CopyPause::default());
        context.copy_pause = Some(pause.clone());
        let receipt =
            copy_inner(&uri(&source)?, &uri(&target)?, options(), roomy(), &context, |point| {
                if matches!(point, Checkpoint::Published) {
                    pause.request(true);
                    context.cancellation.cancel();
                }
            })?;
        assert_eq!(receipt.logical_bytes, 9);
        assert_eq!(pause.status(), PauseStatus::Requested);
        assert_eq!(std::fs::read(target)?, b"committed");
        Ok(())
    }
    #[test]
    fn real_copy_progress_covers_data_before_publication_but_never_implies_success() -> TestResult {
        use hics_fm_vfs::{CopyProgress, CopyStage};
        use std::sync::Arc;
        let root = tempfile::tempdir()?;
        let source = root.path().join("source");
        let target = root.path().join("target");
        for sparse in [false, true] {
            let file = File::create(&source)?;
            file.set_len(4 * CHUNK as u64 + 37)?;
            if !sparse {
                file.write_all_at(&vec![0x5a; 4 * CHUNK + 37], 0)?;
            } else {
                file.write_all_at(b"last", 4 * CHUNK as u64)?;
            }
            let mut context = context();
            let progress = Arc::new(CopyProgress::default());
            context.copy_progress = Some(progress.clone());
            let mut staged = false;
            let result =
                copy_inner(&uri(&source)?, &uri(&target)?, options(), roomy(), &context, |point| {
                    if matches!(point, Checkpoint::DataComplete) {
                        let state = progress.snapshot();
                        assert_eq!(state.total_bytes, Some(4 * CHUNK as u64 + 37));
                        assert_eq!(state.logical_bytes, 4 * CHUNK as u64 + 37);
                        assert_eq!(state.stage, CopyStage::Finalizing);
                        hics_fm_test_fs::assert_absent!(
                            target,
                            "nothing may be published when the copy does not succeed"
                        );
                        staged = true;
                        context.cancellation.cancel();
                    }
                });
            assert!(staged, "the temporary file must exist before it is published");
            assert!(
                matches!(result, Err(VfsError::Cancelled)),
                "cancellation at any checkpoint must report Cancelled"
            );
            hics_fm_test_fs::assert_absent!(
                target,
                "nothing may be published when the copy does not succeed"
            );
            assert_eq!(std::fs::read_dir(root.path())?.count(), 1);
            assert_eq!(progress.snapshot().stage, CopyStage::Finalizing);
        }
        Ok(())
    }
    #[test]
    fn cancellation_before_publication_reclaims_unnamed_inode() -> TestResult {
        let root = tempfile::tempdir()?;
        let source = root.path().join("source");
        let target = root.path().join("target");
        std::fs::write(&source, b"complete data")?;
        for (stage, stage_name) in [
            (Checkpoint::DataComplete, "data-complete"),
            (Checkpoint::BeforePublish, "before-publish"),
        ] {
            let context = context();
            let result =
                copy_inner(&uri(&source)?, &uri(&target)?, options(), roomy(), &context, |point| {
                    if std::mem::discriminant(&point) == std::mem::discriminant(&stage) {
                        context.cancellation.cancel();
                    }
                });
            assert!(
                matches!(result, Err(VfsError::Cancelled)),
                "cancellation at the {stage_name} checkpoint must report Cancelled"
            );
            hics_fm_test_fs::assert_absent!(
                target,
                "nothing may be published when the copy does not succeed"
            );
            assert_eq!(std::fs::read_dir(root.path())?.count(), 1);
            assert_eq!(std::fs::read(&source)?, b"complete data");
        }
        Ok(())
    }
    #[test]
    fn cancellation_after_publication_returns_actual_success() -> TestResult {
        let root = tempfile::tempdir()?;
        let source = root.path().join("source");
        let target = root.path().join("target");
        std::fs::write(&source, b"complete data")?;
        let context = context();
        let receipt =
            copy_inner(&uri(&source)?, &uri(&target)?, options(), roomy(), &context, |point| {
                if matches!(point, Checkpoint::Published) {
                    context.cancellation.cancel();
                }
            })?;
        assert_eq!(receipt.logical_bytes, 13);
        assert_eq!(std::fs::read(target)?, b"complete data");
        Ok(())
    }
    #[test]
    fn concurrent_target_symlink_is_not_followed_or_removed() -> TestResult {
        let root = tempfile::tempdir()?;
        let source = root.path().join("source");
        let target = root.path().join("target");
        let sentinel = root.path().join("sentinel");
        std::fs::write(&source, b"copy")?;
        std::fs::write(&sentinel, b"keep")?;
        let mut injected = Ok(());
        let result =
            copy_inner(&uri(&source)?, &uri(&target)?, options(), roomy(), &context(), |point| {
                if matches!(point, Checkpoint::BeforePublish) {
                    injected = symlink(&sentinel, &target);
                }
            });
        injected?;
        assert!(
            matches!(result, Err(VfsError::Io { source, .. }) if source.raw_os_error() == Some(libc::EEXIST)),
            "publication collision did not report EEXIST"
        );
        assert_eq!(std::fs::read(&sentinel)?, b"keep");
        assert_eq!(std::fs::read_link(&target)?, sentinel);
        assert_eq!(std::fs::read_dir(root.path())?.count(), 3);
        Ok(())
    }
    #[test]
    fn changed_source_is_not_published() -> TestResult {
        let root = tempfile::tempdir()?;
        let source = root.path().join("source");
        let target = root.path().join("target");
        std::fs::write(&source, b"copy")?;
        let mut changed = Ok(());
        let result =
            copy_inner(&uri(&source)?, &uri(&target)?, options(), roomy(), &context(), |point| {
                if matches!(point, Checkpoint::DataComplete) {
                    changed = std::fs::write(&source, b"now different size");
                }
            });
        changed?;
        assert!(
            matches!(result, Err(VfsError::SourceChanged { .. })),
            "a resized source must report SourceChanged, got {result:?}"
        );
        hics_fm_test_fs::assert_absent!(
            target,
            "nothing may be published when the copy does not succeed"
        );
        assert_eq!(std::fs::read_dir(root.path())?.count(), 1);
        Ok(())
    }
    #[test]
    fn path_replacement_does_not_switch_pinned_source() -> TestResult {
        let root = tempfile::tempdir()?;
        let source = root.path().join("source");
        let saved = root.path().join("saved");
        let target = root.path().join("target");
        let replacement = root.path().join("replacement");
        std::fs::write(&source, b"original")?;
        std::fs::write(&replacement, b"replacement")?;
        let mut changed = Ok(());
        // Namespace replacement changes the pinned inode's ctime. It must either
        // reject that observation or copy the pinned inode; never copy replacement.
        let result =
            copy_inner(&uri(&source)?, &uri(&target)?, options(), roomy(), &context(), |point| {
                if matches!(point, Checkpoint::SourcePinned) {
                    changed = std::fs::rename(&source, &saved)
                        .and_then(|()| std::fs::rename(&replacement, &source));
                }
            });
        changed?;
        match result {
            Ok(_) => assert_eq!(std::fs::read(&target)?, b"original"),
            Err(VfsError::SourceChanged { .. }) => {
                hics_fm_test_fs::assert_absent!(
                    target,
                    "a replaced source must not leave a target behind"
                )
            },
            Err(error) => return Err(error.into()),
        }
        assert_eq!(std::fs::read(source)?, b"replacement");
        Ok(())
    }
    #[test]
    fn destination_parent_replacement_cannot_redirect_publication() -> TestResult {
        let root = tempfile::tempdir()?;
        let source = root.path().join("source");
        let destination = root.path().join("destination");
        let saved = root.path().join("saved");
        let outside = root.path().join("outside");
        std::fs::write(&source, b"complete")?;
        std::fs::create_dir(&destination)?;
        std::fs::create_dir(&outside)?;
        let target = destination.join("target");
        let mut changed = Ok(());
        copy_inner(&uri(&source)?, &uri(&target)?, options(), roomy(), &context(), |point| {
            if matches!(point, Checkpoint::BeforePublish) {
                hics_fm_test_fs::assert_absent!(
                    target,
                    "nothing may be published when the copy does not succeed"
                );
                changed = std::fs::rename(&destination, &saved)
                    .and_then(|()| symlink(&outside, &destination));
            }
        })?;
        changed?;
        assert_eq!(std::fs::read(saved.join("target"))?, b"complete");
        assert_eq!(std::fs::read_dir(outside)?.count(), 0);
        Ok(())
    }
    #[test]
    fn changed_xattr_after_snapshot_prevents_publication() -> TestResult {
        let root = tempfile::tempdir()?;
        let source = root.path().join("source");
        let target = root.path().join("target");
        std::fs::write(&source, b"contents")?;
        let file = File::open(&source)?;
        // SAFETY: owned source FD and valid name/value buffers.
        let name = std::ffi::CString::new("user.state")?;
        crate::sys::access::set_attribute(&file, &name, b"old")?;
        let mut options = options();
        options.preserve_xattrs = true;
        let mut native_result = None;
        let result =
            copy_inner(&uri(&source)?, &uri(&target)?, options, roomy(), &context(), |point| {
                if matches!(point, Checkpoint::DataComplete) {
                    // SAFETY: same owned fixture descriptor and valid name/value buffers.
                    native_result = Some(crate::sys::access::set_attribute(&file, &name, b"new"));
                }
            });
        native_result.ok_or("checkpoint not reached")??;
        assert!(
            matches!(result, Err(VfsError::SourceChanged { .. })),
            "a source replaced mid-transfer must report SourceChanged, got {result:?}"
        );
        hics_fm_test_fs::assert_absent!(
            target,
            "nothing may be published when the copy does not succeed"
        );
        assert_eq!(std::fs::read_dir(root.path())?.count(), 1);
        Ok(())
    }
}

#[cfg(test)]
mod sync_tests {
    use super::*;
    use std::os::unix::fs::MetadataExt;

    /// REQ-META-042: the check before publishing sees an in-place edit.
    ///
    /// The file keeps its inode and its device; only its size and mtime move. An identity
    /// comparison alone would pass and the copy would publish stale bytes, so this test
    /// changes the content without replacing the file.
    #[test]
    fn an_in_place_edit_is_visible_to_the_forced_check() -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("source");
        std::fs::write(&path, vec![0x41u8; 64 * 1024])?;
        let from = Uri::from_absolute_bytes(path.as_os_str().as_encoded_bytes())?;
        let file = std::fs::File::open(&path)?;
        let pinned = file.metadata()?;

        // Unchanged: the check passes.
        assert!(
            unchanged_strictly(file.as_raw_fd(), &file, &from, &pinned)?,
            "an untouched file must pass"
        );

        // Edited in place: same inode, different bytes and size. The check compares size
        // as well as mtime precisely so it does not depend on the clock advancing.
        std::fs::write(&path, vec![0x42u8; 1024])?;
        let after = std::fs::metadata(&path)?;
        assert_eq!(
            after.ino(),
            pinned.ino(),
            "the inode must not change for this test to mean anything"
        );
        assert!(
            !unchanged_strictly(file.as_raw_fd(), &file, &from, &pinned)?,
            "an in-place edit must be detected through the pinned descriptor"
        );
        Ok(())
    }
}

#[cfg(test)]
mod timing_tests {
    //! copy timing tests module (tests).
    use super::*;
    use std::path::Path;
    use std::time::{Duration, Instant};
    type TestResult = Result<(), Box<dyn std::error::Error>>;
    fn roomy() -> hics_fm_core::ModeDecision {
        hics_fm_core::choose_mode(0, Some(u128::MAX / 2), 1 << 40)
    }
    fn uri(path: &Path) -> Result<Uri, hics_fm_core::UriError> {
        use std::os::unix::ffi::OsStrExt;
        Uri::from_absolute_bytes(path.as_os_str().as_bytes())
    }
    fn context() -> OpContext {
        OpContext::new(hics_fm_core::DirGeneration(1))
    }
    fn options() -> CopyFileOptions {
        let mut options = CopyFileOptions::private_data();
        options.reflink = false;
        options
    }
    #[test]
    fn rename_of_pinned_source_continues_operation() -> TestResult {
        let root = tempfile::tempdir()?;
        let source = root.path().join("source");
        let moved = root.path().join("moved");
        let target = root.path().join("target");
        std::fs::write(&source, b"original")?;
        let mut changed = Ok(());
        let result =
            copy_inner(&uri(&source)?, &uri(&target)?, options(), roomy(), &context(), |point| {
                if matches!(point, Checkpoint::SourcePinned) {
                    changed = std::fs::rename(&source, &moved);
                }
            });
        changed?;
        result?;
        assert_eq!(std::fs::read(&target)?, b"original");
        assert_eq!(std::fs::read(&moved)?, b"original");
        hics_fm_test_fs::assert_absent!(
            source,
            "renamed source must not remain under its old name"
        );
        Ok(())
    }

    #[test]
    fn cancellation_is_acknowledged_within_one_second_at_every_copy_checkpoint() -> TestResult {
        let stages = [
            Checkpoint::SourcePinned,
            Checkpoint::SourceOpened,
            Checkpoint::StageOpened,
            Checkpoint::CloneAttempted,
            Checkpoint::Chunk(CopyMethod::Buffered),
            Checkpoint::DataComplete,
            Checkpoint::OwnerResolved,
            Checkpoint::MetadataApplied,
            Checkpoint::ModeApplied,
            Checkpoint::PrivilegeBitsApplied,
            Checkpoint::TimesApplied,
            Checkpoint::Synced,
            Checkpoint::BeforePublish,
            Checkpoint::SourceRevalidated,
            Checkpoint::Published,
        ];
        for stage in stages {
            let root = tempfile::tempdir()?;
            let source = root.path().join("source");
            let target = root.path().join("target");
            std::fs::write(&source, b"timed cancellation data")?;
            if stage == Checkpoint::PrivilegeBitsApplied {
                std::fs::set_permissions(
                    &source,
                    std::os::unix::fs::PermissionsExt::from_mode(0o4755),
                )?;
            }
            let context = context();
            let cancellation = context.cancellation.clone();
            let mut test_options = options();
            test_options.preserve_mode = true;
            test_options.preserve_times = true;
            test_options.reflink = stage == Checkpoint::CloneAttempted;
            test_options.strict_durability = true;
            // Measure from the cancellation request, excluding transfer and
            // earlier syncs. A missing checkpoint must fail even after publication.
            let mut requested = None;
            let result = copy_inner(
                &uri(&source)?,
                &uri(&target)?,
                test_options,
                roomy(),
                &context,
                |point| {
                    if point == stage {
                        requested.get_or_insert_with(Instant::now);
                        cancellation.cancel();
                    }
                },
            );
            let elapsed =
                requested.ok_or_else(|| format!("checkpoint {stage:?} not reached"))?.elapsed();
            assert!(
                elapsed < Duration::from_secs(1),
                "cancellation at {stage:?} exceeded one second: {elapsed:?}, result={result:?}"
            );
            if stage == Checkpoint::Published {
                result?;
                assert_eq!(std::fs::read(&target)?, b"timed cancellation data");
            } else {
                assert!(
                    matches!(result, Err(VfsError::Cancelled)),
                    "cancellation at {stage:?} must return Cancelled, got {result:?}"
                );
                hics_fm_test_fs::assert_absent!(
                    target,
                    "a cancelled copy must not publish its target"
                );
            }
            assert_eq!(std::fs::read(&source)?, b"timed cancellation data");
        }
        Ok(())
    }
    #[tokio::test(start_paused = true)]
    async fn blocking_pause_cancellation_acknowledges_within_one_second() -> TestResult {
        use hics_fm_vfs::{CopyPause, PauseStatus};
        use std::{
            sync::Arc,
            time::{Duration, Instant},
        };
        let root = tempfile::tempdir()?;
        let source = root.path().join("source");
        let target = root.path().join("target");
        std::fs::write(&source, b"blocked cancellation data")?;
        let pause = Arc::new(CopyPause::default());
        let mut states = pause.subscribe();
        let mut context = context();
        context.copy_pause = Some(pause.clone());
        let cancellation = context.cancellation.clone();
        let from = uri(&source)?;
        let to = uri(&target)?;
        let worker = tokio::task::spawn_blocking(move || {
            copy_inner(&from, &to, options(), roomy(), &context, |point| {
                if point == Checkpoint::BeforePublish {
                    if let Some(pause) = &context.copy_pause {
                        pause.request(true);
                    }
                }
            })
        });
        {
            let _state = tokio::time::timeout(
                Duration::from_secs(3),
                states.wait_for(|state| state.status() == PauseStatus::Paused),
            )
            .await??;
        }
        let started = Instant::now();
        cancellation.cancel();
        let result = tokio::time::timeout(Duration::from_secs(1), worker).await??;
        let elapsed = started.elapsed();
        assert!(
            elapsed < Duration::from_secs(1),
            "blocked pause cancellation exceeded one second: {elapsed:?}"
        );
        assert!(
            matches!(result, Err(VfsError::Cancelled)),
            "blocked pause cancellation must return Cancelled, got {result:?}"
        );
        hics_fm_test_fs::assert_absent!(target, "a cancelled blocked copy must not publish");
        Ok(())
    }
}
