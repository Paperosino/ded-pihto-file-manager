//! Atomic no-clobber regular-file copy. Unpublished O_TMPFILE is reclaimed by FD lifetime.
mod nfs_stage;
use crate::namespace::opened;
use hics_fm_core::Uri;
use hics_fm_vfs::{
    CopyFileOptions, CopyMethod, CopyReceipt, Follow, OpContext, StatSync, VfsError,
};
use std::{
    ffi::CString,
    fs::{File, Metadata, OpenOptions, Permissions},
    io,
    os::{
        fd::AsRawFd,
        unix::fs::{FileExt, MetadataExt, OpenOptionsExt, PermissionsExt},
    },
};
const CHUNK: usize = 1024 * 1024;
const BUFFER: usize = 256 * 1024;
#[derive(Clone, Copy)]
enum Checkpoint {
    SourcePinned,
    DataComplete,
    BeforePublish,
    Published,
}
/// Try to reuse a single sync-capable directory handle for one local group.
/// An inaccessible, remote or slow filesystem stays on the ordinary path.
pub async fn batch_directory(target: Uri, context: OpContext) -> Option<std::sync::Arc<File>> {
    crate::blocking::run(context, move || {
        use std::os::unix::ffi::OsStrExt;
        let directory = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(std::ffi::OsStr::from_bytes(target.local_bytes()))
            .map_err(|e| VfsError::from_io(e, &target))?;
        Ok(crate::sys::batch_filesystem(directory.as_raw_fd())
            .then(|| std::sync::Arc::new(directory)))
    })
    .await
    .ok()
    .flatten()
}

fn check_directory(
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

pub(crate) fn copy(
    from: Uri,
    to: Uri,
    options: CopyFileOptions,
    context: OpContext,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<CopyReceipt, VfsError>> + Send>> {
    Box::pin(async move {
        // REQ-OPS-944: measure before the blocking worker starts, because choosing the mode
        // is an ordinary await and the worker cannot wait on the filesystem it is about to
        // write to.
        // The size is read before the worker so the decision describes the real data: a zero
        // here would let a large copy pass the check on a full disk.
        let probe = from.clone();
        let destination = to.clone();
        let source_size = crate::blocking::run(context.child(), move || {
            // A swapped directory must not be reported as a capacity query failure.
            // copy_inner still verifies the opened directory before any publication.
            if let Some(expected) = options.expected_target_parent {
                let (parent, _) = crate::namespace::split(&destination)?;
                check_directory(parent, expected, &destination)?;
            }
            std::fs::symlink_metadata(local_path(&probe))
                .map(|meta| meta.len())
                .map_err(|err| VfsError::from_io(err, &probe))
        })
        .await?;
        let decision = crate::space_mode::decide_for(&to, source_size, &context).await?;
        crate::blocking::run_mutation(context, move |context| {
            copy_inner(&from, &to, options, decision, context, |_| {})
        })
        .await
    })
}
/// The filesystem path a local `file://` URI names.
fn local_path(uri: &Uri) -> std::path::PathBuf {
    use std::os::unix::ffi::OsStringExt;
    std::path::PathBuf::from(std::ffi::OsString::from_vec(uri.local_bytes().to_vec()))
}

fn unsupported(op: &'static str) -> VfsError {
    VfsError::Unsupported { op, scheme: "file" }
}
fn unchanged(before: &Metadata, after: &Metadata) -> bool {
    before.dev() == after.dev()
        && before.ino() == after.ino()
        && before.size() == after.size()
        && before.mtime() == after.mtime()
        && before.mtime_nsec() == after.mtime_nsec()
        && before.ctime() == after.ctime()
        && before.ctime_nsec() == after.ctime_nsec()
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

fn copy_inner(
    from: &Uri,
    to: &Uri,
    options: CopyFileOptions,
    decision: hics_fm_core::ModeDecision,
    context: &OpContext,
    mut checkpoint: impl FnMut(Checkpoint),
) -> Result<CopyReceipt, VfsError> {
    context.blocking_copy_step()?;
    if options.preserve_acl && !options.preserve_mode {
        return Err(VfsError::InvalidInput("preserving ACL requires preserving mode".into()));
    }
    let (source_parent, source_name) = crate::namespace::split(from)?;
    let (target_parent, target_name) = crate::namespace::split(to)?;
    let parent = crate::namespace::open(source_parent, from)?;
    // Pin without opening device/FIFO contents. Never follow a source leaf symlink.
    let pinned = opened(&parent, &source_name, libc::O_PATH | libc::O_NOFOLLOW, 0)
        .map_err(|e| VfsError::from_io(e, from))?;
    if let Some(expected) = options.expected_source {
        let observed = crate::sys::stat_at(
            pinned.as_raw_fd(),
            b"",
            hics_fm_vfs::Follow::NoFollow,
            hics_fm_vfs::StatSync::Refresh,
        )
        .map_err(|e| VfsError::from_io(e, from))?
        .local_identity;
        if observed != Some(expected) {
            return Err(VfsError::SourceChanged { uri: from.clone() });
        }
    }
    let initial = pinned.metadata().map_err(|e| VfsError::from_io(e, from))?;
    if !initial.is_file() {
        return Err(unsupported("copy_file requires a regular source without following symlinks"));
    }
    let mut filesystem = std::mem::MaybeUninit::<libc::statfs>::uninit();
    // SAFETY: valid pinned FD; statfs initializes the complete output on success.
    if unsafe { libc::fstatfs(pinned.as_raw_fd(), filesystem.as_mut_ptr()) } != 0 {
        return Err(VfsError::from_io(io::Error::last_os_error(), from));
    }
    let filesystem = unsafe { filesystem.assume_init() };
    if matches!(
        filesystem.f_type,
        libc::PROC_SUPER_MAGIC
            | libc::SYSFS_MAGIC
            | libc::DEBUGFS_MAGIC
            | libc::TRACEFS_MAGIC
            | libc::SECURITYFS_MAGIC
            | libc::CGROUP_SUPER_MAGIC
            | libc::CGROUP2_SUPER_MAGIC
    ) {
        return Err(unsupported("copy pseudo-files requires bounded stream semantics"));
    }
    if options.preserve_mode && initial.mode() & 0o7000 != 0 {
        return Err(unsupported("copy special permission bits requires an explicit policy"));
    }
    let size = i64::try_from(initial.size())
        .map_err(|_| VfsError::InvalidInput("file exceeds signed offset range".into()))?;
    checkpoint(Checkpoint::SourcePinned);
    context.blocking_copy_step()?;
    // This trusted proc path reopens the already pinned regular inode, not the user path.
    let source = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_CLOEXEC | libc::O_NONBLOCK)
        .open(format!("/proc/self/fd/{}", pinned.as_raw_fd()))
        .map_err(|e| VfsError::from_io(e, from))?;
    let before = source.metadata().map_err(|e| VfsError::from_io(e, from))?;
    if !unchanged(&initial, &before) {
        return Err(VfsError::SourceChanged { uri: from.clone() });
    }
    // REQ-META-042: before the copy publishes anything, re-read the inode with
    // `AT_STATX_FORCE_SYNC`. `fstat` on our own descriptor answers from the kernel's cached
    // attributes, which may predate a change made by another process on another node (NFS
    // is the classic case). The forced stat is what makes "the object did not change"
    // a claim about the file rather than about our cache.
    let synced = crate::sys::stat_at(pinned.as_raw_fd(), b"", Follow::NoFollow, StatSync::Refresh)
        .map_err(|error| VfsError::from_io(error, from))?;
    // The forced observation must still describe the object we pinned. Identity alone is
    // not enough — the file can be truncated in place — so the timestamps and size are
    // compared too, exactly as the earlier check does.
    let matches = synced.local_identity.is_some_and(|actual| {
        actual.device_major == libc::major(initial.dev())
            && actual.device_minor == libc::minor(initial.dev())
            && actual.inode == initial.ino()
    }) && synced.size == Some(initial.size())
        && synced.mtime.is_some_and(|time| {
            time.sec == initial.mtime() && i64::from(time.nsec) == initial.mtime_nsec()
        });
    if !matches {
        return Err(VfsError::SourceChanged { uri: from.clone() });
    }
    let extra = crate::copy_metadata::Snapshot::read(&source, from, options, context)?;
    let shared = context
        .batch_directory
        .as_ref()
        .filter(|(dir, _)| dir.local_bytes() == target_parent)
        .zip(options.expected_target_parent);
    let target = if let Some(((_, fd), expected)) = shared {
        check_directory(target_parent, expected, to)?;
        fd.clone()
    } else {
        std::sync::Arc::new(crate::namespace::open(target_parent, to)?)
    };
    if let Some(expected) = options.expected_target_parent {
        let actual = crate::sys::stat_at(
            target.as_raw_fd(),
            b"",
            hics_fm_vfs::Follow::NoFollow,
            hics_fm_vfs::StatSync::Refresh,
        )
        .map_err(|e| VfsError::from_io(e, to))?
        .local_identity;
        if !actual.is_some_and(|actual| expected.matches_observation(actual)) {
            return Err(VfsError::DestinationChanged { uri: to.clone() });
        }
    }
    let map_target = |e| VfsError::from_io(e, to);
    let sync_directory = if options.strict_durability && shared.is_some() {
        Some(target.clone())
    } else if options.strict_durability {
        Some(std::sync::Arc::new(
            opened(&target, c".", libc::O_RDONLY | libc::O_DIRECTORY, 0).map_err(map_target)?,
        ))
    } else {
        None
    };
    context.blocking_copy_step()?;
    // Direct mode changes visibility, not transfer or metadata policy. Reuse the
    // checked parent descriptor even if its original path has since changed.
    let direct = decision.mode == hics_fm_core::CopyMode::Direct;
    let mut named_stage = None;
    let output = if direct {
        opened(
            &target,
            &target_name,
            libc::O_RDWR | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            0o600,
        )
        .map_err(map_target)?
    } else {
        match opened(&target, c".", libc::O_TMPFILE | libc::O_RDWR, 0o600) {
            Ok(file) => file,
            Err(error)
                if matches!(
                    error.raw_os_error(),
                    Some(libc::EOPNOTSUPP | libc::EINVAL | libc::ENOSYS | libc::EISDIR)
                ) =>
            {
                if !crate::sys::is_nfs(&target) {
                    return Err(unsupported("atomic copy requires O_TMPFILE support"));
                }
                context.check()?;
                let (stage, file) = nfs_stage::Stage::create(&target).map_err(map_target)?;
                named_stage = Some(stage);
                file
            },
            Err(error) => return Err(map_target(error)),
        }
    };
    let prepared = (|| -> Result<_, VfsError> {
        if let Some(progress) = &context.copy_progress {
            progress.begin(initial.size());
            if direct {
                progress.direct_publication(to);
            }
        }
        let mut method = CopyMethod::NoData;
        let mut cloned = false;
        if options.reflink && initial.dev() == output.metadata().map_err(map_target)?.dev() {
            context.blocking_copy_step()?;
            // SAFETY: two live regular-file descriptors; FICLONE takes an integer source FD.
            if unsafe { libc::ioctl(output.as_raw_fd(), libc::FICLONE, source.as_raw_fd()) } == 0 {
                cloned = true;
                method = CopyMethod::Reflink;
            } else {
                let error = io::Error::last_os_error();
                if !capability_error(&error) && error.raw_os_error() != Some(libc::ENOTTY) {
                    return Err(map_target(error));
                }
                output.set_len(0).map_err(map_target)?;
            }
        }
        if !cloned {
            let mut position = 0;
            let mut paths = TransferPaths { cfr: true, sendfile: true, buffer: Vec::new() };
            while position < size {
                context.blocking_copy_step()?;
                let (start, end) = if options.preserve_sparse {
                    let start = match seek(&source, position, libc::SEEK_DATA) {
                        Ok(n) => n,
                        Err(e) if e.raw_os_error() == Some(libc::ENXIO) => break,
                        Err(e) if capability_error(&e) => {
                            return Err(unsupported("sparse extent discovery"));
                        },
                        Err(e) => return Err(VfsError::from_io(e, from)),
                    };
                    if start >= size {
                        break;
                    }
                    let end = seek(&source, start, libc::SEEK_HOLE)
                        .map_err(|e| VfsError::from_io(e, from))?
                        .min(size);
                    if start < position || end <= start {
                        return Err(VfsError::InvalidInput("invalid sparse extent".into()));
                    }
                    (start, end)
                } else {
                    (position, size)
                };
                method =
                    paths.transfer(&source, &output, start, end, context).map_err(|error| {
                        match error {
                            VfsError::Io { source, .. }
                                if source.kind() == io::ErrorKind::UnexpectedEof =>
                            {
                                VfsError::SourceChanged { uri: from.clone() }
                            },
                            other => other,
                        }
                    })?;
                position = end;
            }
        }
        output.set_len(initial.size()).map_err(map_target)?;
        if let Some(progress) = &context.copy_progress {
            progress.finalizing();
        }
        checkpoint(Checkpoint::DataComplete);
        context.blocking_copy_step()?;
        // A regular-looking stream can report size zero while yielding data (some
        // virtual/FUSE files). Never publish a truncated fixed-size snapshot as success.
        let mut trailing = [0; 1];
        loop {
            context.blocking_copy_step()?;
            match source.read_at(&mut trailing, initial.size()) {
                Ok(0) => break,
                Ok(_) => return Err(VfsError::SourceChanged { uri: from.clone() }),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {},
                Err(error) => return Err(VfsError::from_io(error, from)),
            }
        }
        if !unchanged(&before, &source.metadata().map_err(|e| VfsError::from_io(e, from))?) {
            return Err(VfsError::SourceChanged { uri: from.clone() });
        }
        let mode = if options.preserve_mode { initial.mode() & 0o777 } else { 0o600 };
        output.set_permissions(Permissions::from_mode(mode)).map_err(map_target)?;
        let warnings = extra.apply(&output, to, context)?;
        if !unchanged(&before, &source.metadata().map_err(|e| VfsError::from_io(e, from))?) {
            return Err(VfsError::SourceChanged { uri: from.clone() });
        }
        if options.preserve_times {
            let times = [
                libc::timespec { tv_sec: initial.atime(), tv_nsec: initial.atime_nsec() },
                libc::timespec { tv_sec: initial.mtime(), tv_nsec: initial.mtime_nsec() },
            ];
            // SAFETY: two initialized timespecs and a live regular output descriptor.
            if unsafe { libc::futimens(output.as_raw_fd(), times.as_ptr()) } != 0 {
                return Err(map_target(io::Error::last_os_error()));
            }
        }
        if direct || options.strict_durability {
            output.sync_all().map_err(map_target)?;
        }
        let published_identity = crate::sys::stat_at(
            output.as_raw_fd(),
            b"",
            hics_fm_vfs::Follow::NoFollow,
            hics_fm_vfs::StatSync::Refresh,
        )
        .map_err(map_target)?
        .local_identity;
        checkpoint(Checkpoint::BeforePublish);
        context.blocking_copy_step()?;
        // A pause may have lasted arbitrarily long after the previous observation, so the
        // source is re-read — with `AT_STATX_FORCE_SYNC` (REQ-META-042), because a plain
        // `fstat` answers from the kernel's cached attributes and would not see a change made
        // on another machine sharing this filesystem.
        if !unchanged_strictly(pinned.as_raw_fd(), &source, from, &before)? {
            return Err(VfsError::SourceChanged { uri: from.clone() });
        }
        if direct {
            let current = crate::sys::stat_at(
                target.as_raw_fd(),
                target_name.to_bytes(),
                Follow::NoFollow,
                StatSync::Refresh,
            )
            .map_err(map_target)?;
            if !published_identity
                .zip(current.local_identity)
                .is_some_and(|(expected, actual)| expected.matches_observation(actual))
            {
                return Err(VfsError::DestinationChanged { uri: to.clone() });
            }
        }
        Ok((method, cloned, warnings, published_identity))
    })();
    let (method, cloned, warnings, published_identity) = match prepared {
        Ok(result) => result,
        // O_EXCL already made the file visible. Never claim rollback or unlink
        // a path which another writer may have reused.
        Err(error) if direct => {
            return Err(VfsError::Published {
                uri: to.clone(),
                source: match error {
                    VfsError::Io { source, .. } | VfsError::Published { source, .. } => source,
                    other => io::Error::other(other),
                },
            });
        },
        Err(error) => return Err(error),
    };
    if !direct {
        let descriptor = CString::new(format!("/proc/self/fd/{}", output.as_raw_fd()))
            .map_err(|e| VfsError::InvalidInput(e.to_string()))?;
        // The forced refresh above may have blocked on a hard NFS mount.
        // A deadline or cancellation observed here still precedes publication.
        context.check()?;
        if let Some((_, expected)) = shared {
            check_directory(target_parent, expected, to)?;
            context.check()?;
        }
        // SAFETY: source is our own live stage FD via procfs. AT_SYMLINK_FOLLOW
        // follows only that trusted proc link, NOT the destination leaf. linkat atomically
        // refuses every existing target entry, including a dangling symlink.
        if unsafe {
            libc::linkat(
                libc::AT_FDCWD,
                descriptor.as_ptr(),
                target.as_raw_fd(),
                target_name.as_ptr(),
                libc::AT_SYMLINK_FOLLOW,
            )
        } != 0
        {
            return Err(map_target(io::Error::last_os_error()));
        }
    }
    checkpoint(Checkpoint::Published);
    // Cancellation after publication must not conceal a committed namespace change.
    if let Some(stage) = named_stage {
        drop(output);
        stage.finish().map_err(|source| VfsError::Published { uri: to.clone(), source })?;
    }
    if let Some(directory) = sync_directory {
        directory.sync_all().map_err(|source| VfsError::Published { uri: to.clone(), source })?;
    }
    let mut receipt = CopyReceipt::new(initial.size(), method, cloned || options.preserve_sparse);
    if direct {
        receipt = receipt.with_safety(hics_fm_vfs::CopySafety::Direct);
    }
    receipt.published_identity = published_identity;
    receipt.warnings = warnings;
    Ok(receipt)
}
fn capability_error(error: &io::Error) -> bool {
    matches!(
        error.raw_os_error(),
        Some(libc::ENOSYS | libc::EOPNOTSUPP | libc::EXDEV | libc::EINVAL)
    )
}
fn seek(file: &File, offset: i64, whence: i32) -> io::Result<i64> {
    // SAFETY: owned descriptor; scalar offset and valid whence, no borrowed pointers.
    let result = unsafe { libc::lseek(file.as_raw_fd(), offset, whence) };
    if result < 0 { Err(io::Error::last_os_error()) } else { Ok(result) }
}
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
    ) -> Result<CopyMethod, VfsError> {
        let fail = |source| VfsError::Io { source, uri: None };
        let mut method = CopyMethod::NoData;
        while position < end {
            context.blocking_copy_step()?;
            let count = usize::try_from((end - position).min(CHUNK as i64))
                .map_err(|e| VfsError::InvalidInput(e.to_string()))?;
            let n = if self.cfr {
                let mut input = position;
                let mut output = position;
                // SAFETY: two owned regular FDs and distinct initialized offset pointers.
                let n = unsafe {
                    libc::copy_file_range(
                        source.as_raw_fd(),
                        &mut input,
                        target.as_raw_fd(),
                        &mut output,
                        count,
                        0,
                    )
                };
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
                let mut offset = position;
                // SAFETY: owned FDs and initialized source offset pointer; target position set above.
                let n = unsafe {
                    libc::sendfile(target.as_raw_fd(), source.as_raw_fd(), &mut offset, count)
                };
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
                let n = match source.read_at(&mut self.buffer[..count], offset) {
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    result => result.map_err(fail)?,
                };
                let mut written = 0;
                while written < n {
                    context.blocking_copy_step()?;
                    match target.write_at(&self.buffer[written..n], offset + written as u64) {
                        Ok(0) => return Err(fail(io::Error::from(io::ErrorKind::WriteZero))),
                        Ok(n) => written += n,
                        Err(e) if e.kind() == io::ErrorKind::Interrupted => {},
                        Err(e) => return Err(fail(e)),
                    }
                }
                method = CopyMethod::Buffered;
                isize::try_from(n).map_err(|e| VfsError::InvalidInput(e.to_string()))?
            };
            if n == 0 {
                return Err(fail(io::Error::from(io::ErrorKind::UnexpectedEof)));
            }
            position += i64::try_from(n).map_err(|e| VfsError::InvalidInput(e.to_string()))?;
            if let Some(progress) = &context.copy_progress {
                progress.advance_to(
                    u64::try_from(position).map_err(|e| VfsError::InvalidInput(e.to_string()))?,
                );
            }
        }
        Ok(method)
    }
}

#[cfg(test)]
mod tests {
    /// A decision that selects the safe path, so tests that predate the mode choice keep
    /// exercising staging and atomic publication.
    fn roomy() -> hics_fm_core::ModeDecision {
        hics_fm_core::choose_mode(0, Some(u128::MAX / 2), 1 << 40)
    }

    use super::*;
    use hics_fm_core::DirGeneration;
    use std::{
        os::unix::{ffi::OsStrExt, fs::symlink},
        path::Path,
    };
    type TestResult = Result<(), Box<dyn std::error::Error>>;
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
        assert!(!dst.join("c").exists() && !old.join("c").exists(), "neither folder may receive c");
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
        let copy = || -> TestResult {
            let receipt = copy_inner(
                &uri(&src)?,
                &uri(&dst)?,
                policy,
                hics_fm_core::choose_mode(1 << 22, Some(0), 1 << 30),
                &context(),
                |_| {},
            )?;
            assert!(receipt.sparse_preserved);
            assert!(receipt.published_identity.is_some());
            assert_eq!(receipt.safety, hics_fm_vfs::CopySafety::Direct);
            Ok(())
        };
        copy()?;
        let meta = std::fs::metadata(&dst)?;
        assert!(meta.blocks() * 512 < meta.len() / 2);
        assert_eq!(meta.mode() & 0o777, 0o640);
        assert_eq!(std::fs::read(&dst)?, std::fs::read(&src)?);
        std::fs::write(&dst, b"existing")?;
        assert!(copy().is_err());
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
        assert!(progress.direct_path().is_none());
        assert!(matches!(result, Err(VfsError::Published { .. })));
        assert_eq!(std::fs::read(dst)?, b"other");
        Ok(())
    }
    #[tokio::test]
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
            assert!(!target.exists(), "nothing may be published when the copy does not succeed");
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
                    assert!(
                        !target.exists(),
                        "nothing may be published when the copy does not succeed"
                    );
                },
                _ => {
                    assert!(
                        matches!(result, Err(VfsError::SourceChanged { .. })),
                        "a replaced source must report SourceChanged, got {result:?}"
                    );
                    assert!(
                        !target.exists(),
                        "nothing may be published when the copy does not succeed"
                    );
                },
            }
            assert_ne!(pause.status(), PauseStatus::Paused);
            assert_eq!(std::fs::read_dir(root.path())?.count(), if action == 0 { 2 } else { 1 });
        }
        Ok(())
    }
    #[tokio::test]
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
        assert!(!target.exists(), "nothing may be published when the copy does not succeed");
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
        assert!(!target.exists(), "nothing may be published when the copy does not succeed");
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
                        assert!(
                            !target.exists(),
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
            assert!(!target.exists(), "nothing may be published when the copy does not succeed");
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
            assert!(!target.exists(), "nothing may be published when the copy does not succeed");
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
            matches!(result, Err(VfsError::Io { source, .. }) if source.raw_os_error() == Some(libc::EEXIST))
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
        assert!(!target.exists(), "nothing may be published when the copy does not succeed");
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
                assert!(!target.exists(), "a replaced source must not leave a target behind")
            },
            Err(error) => return Err(error.into()),
        }
        assert_eq!(std::fs::read(source)?, b"replacement");
        Ok(())
    }
    #[test]
    fn fallback_transfers_exact_multichunk_data_and_reports_short_read() -> TestResult {
        let root = tempfile::tempdir()?;
        let source = tempfile::tempfile_in(root.path())?;
        let bytes: Vec<_> =
            (0..CHUNK * 3 + 17).map(|n| u8::try_from(n % 251)).collect::<Result<_, _>>()?;
        source.write_all_at(&bytes, 0)?;
        for (cfr, sendfile, expected) in
            [(false, true, CopyMethod::Sendfile), (false, false, CopyMethod::Buffered)]
        {
            let target = tempfile::tempfile_in(root.path())?;
            let mut paths = TransferPaths { cfr, sendfile, buffer: Vec::new() };
            let size = i64::try_from(bytes.len())?;
            let method = paths.transfer(&source, &target, 0, size, &context())?;
            assert!(
                method == expected || (!sendfile && method == CopyMethod::Buffered),
                "expected {expected:?} (sendfile={sendfile}), got {method:?}"
            );
            let mut actual = vec![0; bytes.len()];
            target.read_exact_at(&mut actual, 0)?;
            assert_eq!(actual, bytes);
            assert!(
                matches!(paths.transfer(&source, &target, size, size + 1, &context()), Err(VfsError::Io { ref source, .. }) if source.kind() == io::ErrorKind::UnexpectedEof)
            );
        }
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
                assert!(
                    !target.exists(),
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
        assert_eq!(
            unsafe {
                libc::fsetxattr(
                    file.as_raw_fd(),
                    c"user.state".as_ptr(),
                    b"old".as_ptr().cast(),
                    3,
                    0,
                )
            },
            0
        );
        let mut options = options();
        options.preserve_xattrs = true;
        let mut native_result = 0;
        let result =
            copy_inner(&uri(&source)?, &uri(&target)?, options, roomy(), &context(), |point| {
                if matches!(point, Checkpoint::DataComplete) {
                    // SAFETY: same owned fixture descriptor and valid name/value buffers.
                    native_result = unsafe {
                        libc::fsetxattr(
                            file.as_raw_fd(),
                            c"user.state".as_ptr(),
                            b"new".as_ptr().cast(),
                            3,
                            0,
                        )
                    };
                }
            });
        assert_eq!(native_result, 0);
        assert!(
            matches!(result, Err(VfsError::SourceChanged { .. })),
            "a source replaced mid-transfer must report SourceChanged, got {result:?}"
        );
        assert!(!target.exists(), "nothing may be published when the copy does not succeed");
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
