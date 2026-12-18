//! Atomic no-clobber regular-file copy. Unpublished O_TMPFILE is reclaimed by FD lifetime.
mod nfs_stage;
use crate::namespace::opened;
use hics_fm_core::Uri;
use hics_fm_vfs::{
    CopyFileOptions, CopyMethod, CopyReceipt, CopySafety, Follow, OpContext, SourceIdentity,
    StatSync, StreamDestination, StreamSource, VfsError,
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
const MAX_EXTENTS: usize = 1_000_000;
const CHUNK: usize = 1024 * 1024;
const BUFFER: usize = 256 * 1024;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Checkpoint {
    SourcePinned,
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
const STREAM_READ: u32 = 1024 * 1024;

fn copy_stream(
    from: Uri,
    stream: StreamSource,
    to: Uri,
    options: CopyFileOptions,
    context: OpContext,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<CopyReceipt, VfsError>> + Send>> {
    Box::pin(async move {
        context.check()?;
        if !from.is_archive() {
            return Err(VfsError::InvalidInput(
                "stream destination requires an archive source".into(),
            ));
        }
        if !to.is_local() {
            return Err(VfsError::Unsupported { op: "copy", scheme: "archive" });
        }
        if options.expected_source.is_some() {
            return Err(VfsError::Unsupported {
                op: "archive source local identity",
                scheme: "archive",
            });
        }
        if options.preserve_mode
            || options.preserve_owner
            || options.preserve_times
            || options.preserve_xattrs
            || options.preserve_acl
        {
            return Err(VfsError::Unsupported {
                op: "archive metadata preservation",
                scheme: "archive",
            });
        }
        let identity = match &stream.identity {
            SourceIdentity::Archive(identity) => identity,
            _ => {
                return Err(VfsError::Unsupported {
                    op: "stream source identity",
                    scheme: "archive",
                });
            },
        };
        if identity.member_uri != from.as_str() || identity.member_size != stream.logical_bytes {
            return Err(VfsError::InvalidInput(
                "archive stream source identity does not match its URI or length".into(),
            ));
        }
        let decision = crate::space_mode::decide_for(&to, stream.logical_bytes, &context).await?;
        let runtime = tokio::runtime::Handle::try_current().map_err(|_| {
            VfsError::InvalidInput("stream copy requires a running Tokio runtime".into())
        })?;
        crate::blocking::run_mutation(context, move |context| {
            copy_stream_inner(&from, &stream, &to, options, decision, context, &runtime)
        })
        .await
    })
}

fn copy_stream_inner(
    from: &Uri,
    stream: &StreamSource,
    to: &Uri,
    options: CopyFileOptions,
    decision: hics_fm_core::ModeDecision,
    context: &OpContext,
    runtime: &tokio::runtime::Handle,
) -> Result<CopyReceipt, VfsError> {
    context.blocking_copy_step()?;
    let identity = match &stream.identity {
        SourceIdentity::Archive(identity) => identity,
        _ => {
            return Err(VfsError::Unsupported { op: "stream source identity", scheme: "archive" });
        },
    };
    if identity.member_uri != from.as_str() || identity.member_size != stream.logical_bytes {
        return Err(VfsError::InvalidInput(
            "archive stream source identity does not match its URI or length".into(),
        ));
    }
    if options.expected_source.is_some() {
        return Err(VfsError::Unsupported {
            op: "archive source local identity",
            scheme: "archive",
        });
    }
    if options.preserve_mode
        || options.preserve_owner
        || options.preserve_times
        || options.preserve_xattrs
        || options.preserve_acl
    {
        return Err(VfsError::Unsupported {
            op: "archive metadata preservation",
            scheme: "archive",
        });
    }
    let (target_parent, target_name) = crate::namespace::split(to)?;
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
    let direct = decision.mode == hics_fm_core::CopyMode::Direct;
    let mut named_stage = None;
    let output = if direct {
        if !context.direct_copy_confirmed {
            return Err(map_target(io::Error::from_raw_os_error(libc::ENOSPC)));
        }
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
                context.check()?;
                let (stage, file) = nfs_stage::Stage::create(&target).map_err(map_target)?;
                named_stage = Some(stage);
                file
            },
            Err(error) => return Err(map_target(error)),
        }
    };
    let prepared = (|| -> Result<Option<hics_fm_vfs::LocalIdentity>, VfsError> {
        if let Some(progress) = &context.copy_progress {
            progress.begin(stream.logical_bytes);
            if direct {
                progress.direct_publication(to);
            }
        }
        let mut offset = 0u64;
        while offset < stream.logical_bytes {
            context.blocking_copy_step()?;
            let remaining = stream.logical_bytes - offset;
            let want = u32::try_from(remaining.min(u64::from(STREAM_READ)))
                .map_err(|_| VfsError::InvalidInput("invalid stream read length".into()))?;
            let data = runtime.block_on(stream.handle.read_at(offset, want, context.child()))?;
            if data.is_empty() {
                return Err(VfsError::SourceChanged { uri: from.clone() });
            }
            write_chunk(&data, offset, context, |data, at| output.write_at(data, at))?;
            let written = u64::try_from(data.len())
                .map_err(|_| VfsError::InvalidInput("invalid stream read length".into()))?;
            offset = offset
                .checked_add(written)
                .ok_or_else(|| VfsError::InvalidInput("stream offset overflow".into()))?;
            if let Some(progress) = &context.copy_progress {
                progress.advance_extent(offset, written);
            }
        }
        let extra =
            runtime.block_on(stream.handle.read_at(stream.logical_bytes, 1, context.child()))?;
        if !extra.is_empty() {
            return Err(VfsError::SourceChanged { uri: from.clone() });
        }
        output.set_len(stream.logical_bytes).map_err(map_target)?;
        if let Some(progress) = &context.copy_progress {
            progress.finalizing();
        }
        let actual = output.metadata().map_err(map_target)?;
        if actual.len() != stream.logical_bytes {
            return Err(VfsError::InvalidInput("stream copy size verification failed".into()));
        }
        output.set_permissions(Permissions::from_mode(0o600)).map_err(map_target)?;
        let actual_mode = output.metadata().map_err(map_target)?.mode() & 0o7777;
        if actual_mode != 0o600 {
            return Err(VfsError::InvalidInput(format!(
                "stream copy mode verification failed: expected 600, got {actual_mode:o}"
            )));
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
        context.blocking_copy_step()?;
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
        Ok(published_identity)
    })();
    let published_identity = match prepared {
        Ok(result) => result,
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
        context.check()?;
        if let Some((_, expected)) = shared {
            check_directory(target_parent, expected, to)?;
            context.check()?;
        }
        if crate::sys::copy_io::link(&descriptor, target.as_raw_fd(), &target_name) != 0 {
            return Err(map_target(io::Error::last_os_error()));
        }
    }
    if let Some(stage) = named_stage {
        drop(output);
        stage.finish().map_err(|source| VfsError::Published { uri: to.clone(), source })?;
    }
    if let Some(directory) = sync_directory {
        directory.sync_all().map_err(|source| VfsError::Published { uri: to.clone(), source })?;
    }
    let mut receipt = CopyReceipt::new(stream.logical_bytes, CopyMethod::ArchiveStream, false);
    if direct {
        receipt = receipt.with_safety(CopySafety::Direct);
    }
    receipt.published_identity = published_identity;
    Ok(receipt)
}

impl StreamDestination for crate::LocalBackend {
    fn copy_file_from_stream(
        &self,
        source: &Uri,
        stream: StreamSource,
        target: &Uri,
        options: CopyFileOptions,
        context: OpContext,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<CopyReceipt, VfsError>> + Send>>
    {
        copy_stream(source.clone(), stream, target.clone(), options, context)
    }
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
    let filesystem =
        crate::sys::copy_io::filesystem(&pinned).map_err(|e| VfsError::from_io(e, from))?;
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
        // Capacity can drop after the UI preflight, including between tree entries.
        // Never downgrade to a visible partial file without explicit consent.
        if !context.direct_copy_confirmed {
            return Err(map_target(io::Error::from_raw_os_error(libc::ENOSPC)));
        }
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
                // A private staging directory is the portable safe fallback when the
                // filesystem rejects O_TMPFILE. Publication still uses the pinned file
                // descriptor and no-clobber link/rename; the payload is never visible
                // under the final name before verification.
                context.check()?;
                let (stage, file) = nfs_stage::Stage::create(&target).map_err(map_target)?;
                named_stage = Some(stage);
                file
            },
            Err(error) => return Err(map_target(error)),
        }
    };
    let mut data_bytes = 0u64;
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
            if crate::sys::copy_io::clone_data(output.as_raw_fd(), source.as_raw_fd()) == 0 {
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
            // copy_file_range may clone extents too. An independent copy
            // always materializes data through the bounded read/write path.
            let mut paths = TransferPaths {
                cfr: options.reflink,
                sendfile: options.reflink,
                buffer: Vec::new(),
            };
            let mut extent_count = 0;
            while position < size {
                context.blocking_copy_step()?;
                if options.preserve_sparse && extent_count >= MAX_EXTENTS {
                    // Keep the copied prefix. Never issue another extent query on the tail.
                    data_bytes +=
                        stream_sparse_tail(&source, &output, position, size, context, from)?;
                    method = CopyMethod::Buffered;
                    break;
                }
                let (start, end) = if options.preserve_sparse {
                    extent_count += 1;
                    let start = match seek(&source, position, libc::SEEK_DATA) {
                        Ok(n) => n,
                        Err(e) if e.raw_os_error() == Some(libc::ENXIO) => break,
                        Err(e) if capability_error(&e) => {
                            data_bytes += stream_sparse_tail(
                                &source, &output, position, size, context, from,
                            )?;
                            method = CopyMethod::Buffered;
                            break;
                        },
                        Err(e) => return Err(VfsError::from_io(e, from)),
                    };
                    if start >= size {
                        break;
                    }
                    let end = match seek(&source, start, libc::SEEK_HOLE) {
                        Ok(n) => n.min(size),
                        Err(e) if capability_error(&e) => {
                            data_bytes += stream_sparse_tail(
                                &source, &output, position, size, context, from,
                            )?;
                            method = CopyMethod::Buffered;
                            break;
                        },
                        Err(e) => return Err(VfsError::from_io(e, from)),
                    };
                    if start < position || end <= start {
                        return Err(VfsError::InvalidInput("invalid sparse extent".into()));
                    }
                    (start, end)
                } else {
                    (position, size)
                };
                // A seek completed the gap even if the following data read stalls.
                if start > position {
                    if let Some(progress) = &context.copy_progress {
                        progress.advance_extent(
                            u64::try_from(start)
                                .map_err(|e| VfsError::InvalidInput(e.to_string()))?,
                            0,
                        );
                    }
                }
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
                // Each verified extent is disjoint and bounded by the signed file size.
                data_bytes += end.abs_diff(start);
                position = end;
            }
        }
        output.set_len(initial.size()).map_err(map_target)?;
        if let Some(progress) = &context.copy_progress {
            if !cloned {
                progress.advance_extent(initial.size(), 0);
            }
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
        // Ownership is applied before xattrs/ACL and before the final mode. `chown`
        // clears S_ISUID/S_ISGID and may clear capability xattrs, so it must precede
        // both the final chmod and the metadata snapshot publication (REQ-META-057/075).
        let current = output.metadata().map_err(map_target)?;
        let mut owner_denied = false;
        if options.preserve_owner
            && (current.uid() != initial.uid() || current.gid() != initial.gid())
        {
            match crate::sys::copy_io::owner(&output, initial.uid(), initial.gid()) {
                Ok(()) => {},
                Err(error) if matches!(error.raw_os_error(), Some(libc::EPERM | libc::EACCES)) => {
                    // Ownership is a best-effort privilege, but the loss must be
                    // reported rather than silently claiming a cp -a copy (META-077).
                    owner_denied = true;
                },
                Err(error) => return Err(map_target(error)),
            }
        }
        checkpoint(Checkpoint::OwnerResolved);
        let current = output.metadata().map_err(map_target)?;
        let owner_matches = current.uid() == initial.uid() && current.gid() == initial.gid();
        // Sticky is part of the ordinary source mode, not a privilege-bearing bit.
        // `preserve_mode` keeps it; dropping it here would silently change the mode.
        let mode = if options.preserve_mode { initial.mode() & 0o1777 } else { 0o600 };
        let mut special_bits_cleared = false;
        let special = if !options.preserve_mode {
            0
        } else if owner_matches {
            initial.mode() & 0o6000
        } else {
            // Never turn a foreign SUID/SGID file into an executable for the
            // copying user's owner/group. The requirement is to clear and report.
            special_bits_cleared = initial.mode() & 0o6000 != 0;
            0
        };
        let mut warnings = extra.apply(&output, to, context)?;
        checkpoint(Checkpoint::MetadataApplied);
        warnings.owner_denied |= owner_denied;
        warnings.special_bits_cleared |= special_bits_cleared;
        if !unchanged(&before, &source.metadata().map_err(|e| VfsError::from_io(e, from))?) {
            return Err(VfsError::SourceChanged { uri: from.clone() });
        }
        // REQ-META-074/075/057: ordinary permissions first, privilege bits in a
        // separate *last* chmod after fchown, data and xattrs/ACL. A single combined
        // mode would lose the provenance of the privilege grant and is not accepted.
        output.set_permissions(Permissions::from_mode(mode)).map_err(map_target)?;
        checkpoint(Checkpoint::ModeApplied);
        if special != 0 {
            output.set_permissions(Permissions::from_mode(mode | special)).map_err(map_target)?;
            checkpoint(Checkpoint::PrivilegeBitsApplied);
        }
        let actual_mode = output.metadata().map_err(map_target)?.mode() & 0o7777;
        let expected_mode = mode | special;
        if actual_mode != expected_mode {
            return Err(VfsError::InvalidInput(format!(
                "copy mode verification failed: expected {expected_mode:o}, got {actual_mode:o}"
            )));
        }
        if options.preserve_times {
            let times = [
                libc::timespec { tv_sec: initial.atime(), tv_nsec: initial.atime_nsec() },
                libc::timespec { tv_sec: initial.mtime(), tv_nsec: initial.mtime_nsec() },
            ];
            // SAFETY: two initialized timespecs and a live regular output descriptor.
            if crate::sys::copy_io::times(output.as_raw_fd(), &times) != 0 {
                return Err(map_target(io::Error::last_os_error()));
            }
            checkpoint(Checkpoint::TimesApplied);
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
        if crate::sys::copy_io::link(&descriptor, target.as_raw_fd(), &target_name) != 0 {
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
    if !cloned {
        receipt.hole_bytes = initial.size().checked_sub(data_bytes);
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

use crate::sys::copy_io::seek;
// The output is newly created and the suffix has never been written. Skip
// aligned all-zero pages even when the filesystem cannot enumerate holes.
fn stream_sparse_tail(
    source: &File,
    output: &File,
    position: i64,
    size: i64,
    context: &OpContext,
    from: &Uri,
) -> Result<u64, VfsError> {
    let mut written = 0u64;
    let checked = |n: i64| u64::try_from(n).map_err(|e| VfsError::InvalidInput(e.to_string()));
    let mut at = checked(position)?;
    let end = checked(size)?;
    let mut buf = vec![0; BUFFER];
    while at < end {
        context.blocking_copy_step()?;
        let limit = usize::try_from((end - at).min(BUFFER as u64))
            .map_err(|e| VfsError::InvalidInput(e.to_string()))?;
        let n = match source.read_at(&mut buf[..limit], at) {
            Ok(0) => return Err(VfsError::SourceChanged { uri: from.clone() }),
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(VfsError::from_io(e, from)),
        };
        let previous = written;
        let mut pending = 0;
        let mut pos = 0;
        while pos < n {
            let next = n.min(pos + 4096 - (((at % 4096) as usize + pos) % 4096));
            if buf[pos..next].iter().all(|b| *b == 0) {
                if pending < pos {
                    written += (pos - pending) as u64;
                    write_chunk(
                        &buf[pending..pos],
                        at + pending as u64,
                        context,
                        |data, offset| output.write_at(data, offset),
                    )?;
                }
                pending = next;
            }
            pos = next;
        }
        written += (n - pending) as u64;
        write_chunk(&buf[pending..n], at + pending as u64, context, |data, offset| {
            output.write_at(data, offset)
        })?;
        at += n as u64;
        if let Some(progress) = &context.copy_progress {
            progress.advance_extent(at, written - previous);
        }
    }
    Ok(written)
}

fn write_chunk(
    mut data: &[u8],
    mut offset: u64,
    context: &OpContext,
    mut write: impl FnMut(&[u8], u64) -> io::Result<usize>,
) -> Result<(), VfsError> {
    let fail = |source| VfsError::Io { source, uri: None };
    while !data.is_empty() {
        context.blocking_copy_step()?;
        match write(data, offset) {
            Ok(0) => return Err(fail(io::ErrorKind::WriteZero.into())),
            Ok(n) => {
                data = &data[n..];
                offset += n as u64;
            },
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {},
            Err(e) => return Err(fail(e)),
        }
    }
    Ok(())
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
                let n = match source.read_at(&mut self.buffer[..count], offset) {
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    result => result.map_err(fail)?,
                };
                write_chunk(&self.buffer[..n], offset, context, |data, at| {
                    target.write_at(data, at)
                })?;
                method = CopyMethod::Buffered;
                isize::try_from(n).map_err(|e| VfsError::InvalidInput(e.to_string()))?
            };
            if n == 0 {
                return Err(fail(io::Error::from(io::ErrorKind::UnexpectedEof)));
            }
            position += i64::try_from(n).map_err(|e| VfsError::InvalidInput(e.to_string()))?;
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
#[path = "copy_privilege_tests.rs"]
mod privilege_tests;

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
                matches!(paths.transfer(&source, &target, size, size + 1, &context()), Err(VfsError::Io { ref source, .. }) if source.kind() == io::ErrorKind::UnexpectedEof),
                "copy beyond source size {size} did not return UnexpectedEof"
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
#[path = "copy_timing_tests.rs"]
mod timing_tests;

#[cfg(test)]
mod stream_tests {
    use super::*;
    use hics_fm_core::DirGeneration;
    use hics_fm_vfs::{
        ArchiveSourceIdentity, FileHandle, ReadRequest, ReadSource, StreamDestination,
    };
    use std::sync::Arc;

    struct Bytes(Arc<[u8]>);

    impl ReadSource for Bytes {
        fn read_at(&self, offset: u64, length: usize, cx: OpContext) -> ReadRequest {
            let bytes = Arc::clone(&self.0);
            Box::pin(async move {
                cx.check()?;
                if length > 1024 * 1024 {
                    return Err(VfsError::InvalidInput("read length exceeds one MiB".into()));
                }
                let Ok(start) = usize::try_from(offset) else {
                    return Ok(Vec::new());
                };
                if start >= bytes.len() {
                    return Ok(Vec::new());
                }
                let end = start.saturating_add(length).min(bytes.len());
                Ok(bytes[start..end].to_vec())
            })
        }
    }

    fn archive_source() -> Result<Uri, Box<dyn std::error::Error>> {
        Ok(Uri::parse("archive:///tmp/does-not-exist.zip!/member")?)
    }

    #[tokio::test]
    async fn archive_stream_copies_to_local_without_a_local_source_fd()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let target_path = root.path().join("target");
        let target = Uri::from_absolute_bytes(target_path.as_os_str().as_encoded_bytes())?;
        let from = archive_source()?;
        let payload = b"archive stream payload".to_vec();
        let size = u64::try_from(payload.len())?;
        let stream = StreamSource {
            handle: FileHandle::new(Bytes(Arc::<[u8]>::from(payload.clone()))),
            identity: SourceIdentity::Archive(ArchiveSourceIdentity {
                container_device_major: 1,
                container_device_minor: 2,
                container_inode: 3,
                container_size: 4,
                container_mtime_sec: 5,
                container_mtime_nsec: 6,
                container_ctime_sec: 7,
                container_ctime_nsec: 8,
                member_uri: from.as_str().to_owned(),
                member_size: size,
                member_crc32: 0,
            }),
            logical_bytes: size,
        };
        let receipt = crate::LocalBackend
            .copy_file_from_stream(
                &from,
                stream,
                &target,
                CopyFileOptions::private_data(),
                OpContext::new(DirGeneration(1)),
            )
            .await?;
        assert_eq!(receipt.method, CopyMethod::ArchiveStream, "stream transfer must be recorded");
        assert_eq!(receipt.logical_bytes, size, "receipt logical length");
        assert!(receipt.published_identity.is_some(), "published identity is required");
        assert_eq!(std::fs::read(&target_path)?, payload, "destination bytes");
        Ok(())
    }

    #[tokio::test]
    async fn stream_destination_refuses_archive_target_and_unavailable_metadata()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let local_target = Uri::from_absolute_bytes(root.path().as_os_str().as_encoded_bytes())?;
        let from = archive_source()?;
        let stream = StreamSource {
            handle: FileHandle::new(Bytes(Arc::<[u8]>::from(b"x".to_vec()))),
            identity: SourceIdentity::Archive(ArchiveSourceIdentity {
                container_device_major: 1,
                container_device_minor: 2,
                container_inode: 3,
                container_size: 4,
                container_mtime_sec: 5,
                container_mtime_nsec: 6,
                container_ctime_sec: 7,
                container_ctime_nsec: 8,
                member_uri: from.as_str().to_owned(),
                member_size: 1,
                member_crc32: 0,
            }),
            logical_bytes: 1,
        };
        let archive_target = Uri::parse("archive:///tmp/x.zip!/y")?;
        let error = crate::LocalBackend
            .copy_file_from_stream(
                &from,
                stream,
                &archive_target,
                CopyFileOptions::private_data(),
                OpContext::new(DirGeneration(1)),
            )
            .await;
        assert!(
            matches!(error, Err(VfsError::Unsupported { op: "copy", scheme: "archive" })),
            "archive target must be a typed refusal, got {error:?}"
        );

        let mut options = CopyFileOptions::private_data();
        options.preserve_owner = true;
        let stream = StreamSource {
            handle: FileHandle::new(Bytes(Arc::<[u8]>::from(b"x".to_vec()))),
            identity: SourceIdentity::Archive(ArchiveSourceIdentity {
                container_device_major: 1,
                container_device_minor: 2,
                container_inode: 3,
                container_size: 4,
                container_mtime_sec: 5,
                container_mtime_nsec: 6,
                container_ctime_sec: 7,
                container_ctime_nsec: 8,
                member_uri: from.as_str().to_owned(),
                member_size: 1,
                member_crc32: 0,
            }),
            logical_bytes: 1,
        };
        let error = crate::LocalBackend
            .copy_file_from_stream(
                &from,
                stream,
                &local_target,
                options,
                OpContext::new(DirGeneration(1)),
            )
            .await;
        assert!(
            matches!(
                error,
                Err(VfsError::Unsupported {
                    op: "archive metadata preservation",
                    scheme: "archive"
                })
            ),
            "unavailable metadata preservation must be refused, got {error:?}"
        );
        Ok(())
    }
}
