use super::*;
use std::ffi::CStr;

struct WindowTarget<'a> {
    turn: Option<&'a Turn>,
    root: &'a File,
    parent: &'a [u8],
    name: &'a CStr,
    fd: &'a File,
    identity: hics_fm_vfs::LocalIdentity,
    descriptors: &'a mut Option<crate::namespace::ProcDirectory>,
    ext_clone_rejected: &'a std::sync::OnceLock<u64>,
}

pub(crate) fn copy_inner(
    from: &Uri,
    to: &Uri,
    options: CopyFileOptions,
    decision: impl Into<Option<hics_fm_core::ModeDecision>>,
    context: &OpContext,
    checkpoint: impl FnMut(Checkpoint),
) -> Result<CopyReceipt, VfsError> {
    execute(from, to, options, decision.into(), context, Input::Single, checkpoint)
}

// Only the namespace root is stable for the whole worker turn. Resolve every
// source again, including its parents. Never turn a portal grant into a path.
fn window_source(root: &File, from: &Uri, context: &OpContext) -> Result<File, VfsError> {
    use rustix::fs::{Mode, OFlags};

    let path = from.local_bytes();
    if context.portal_sources.is_some() || path.len() >= 4096 {
        return crate::prepare::pin_copy_source(from, context);
    }
    crate::namespace::split_entry(from)?;
    let relative = path
        .strip_prefix(b"/")
        .ok_or_else(|| VfsError::InvalidInput("absolute source required".into()))?;
    match crate::namespace::beneath(root, relative, OFlags::PATH | OFlags::NOFOLLOW, Mode::empty())
    {
        // Absolute symlink in a parent (or multiple leading separators).
        // Delegate to the normal bounded resolver with the same leaf policy.
        Err(rustix::io::Errno::XDEV) => crate::prepare::pin_copy_source(from, context),
        result => result.map(File::from).map_err(|e| VfsError::from_io(e.into(), from)),
    }
}

#[cfg(test)]
fn private_window(
    files: Vec<(Uri, targets::Destination)>,
    context: &OpContext,
    checkpoint: impl FnMut(Checkpoint) + Send,
) -> Result<Vec<Result<CopyReceipt, VfsError>>, VfsError> {
    let events = std::sync::Mutex::new(checkpoint);
    ordered_window(files, context, |_, point| {
        events.lock().unwrap_or_else(std::sync::PoisonError::into_inner)(point)
    })
}

pub(super) fn ordered_window(
    files: Vec<(Uri, targets::Destination)>,
    context: &OpContext,
    checkpoint: impl Fn(usize, Checkpoint) + Sync,
) -> Result<Vec<Result<CopyReceipt, VfsError>>, VfsError> {
    let Some((parent, fd)) = &context.batch_directory else { return Ok(Vec::new()) };
    if !crate::sys::batch_filesystem(fd.as_raw_fd()) {
        return Ok(Vec::new());
    }
    let Some(identity) =
        crate::sys::stat_at(fd.as_raw_fd(), b"", Follow::NoFollow, StatSync::Refresh)
            .map_err(|e| VfsError::from_io(e, parent))?
            .local_identity
    else {
        return Ok(Vec::new());
    };
    let root = crate::namespace::open(b"/", parent)?;

    let mut window = PrivateWindow {
        files: &files,
        context,
        root: &root,
        parent,
        fd,
        identity,
        ext_clone_rejected: std::sync::OnceLock::new(),
    };
    if files.len() >= 16
        && !context.direct_copy_confirmed
        && let Ok(_permit) = crate::blocking::SLOTS.clone().try_acquire_owned()
    {
        // Establish clone support once before preparing any successor.
        window.files = &files[..1];
        let mut prefix = window.lane(0, None, &checkpoint);
        if prefix.first().is_none_or(Result::is_err) {
            return Ok(prefix);
        }
        window.files = &files[1..];
        let trace = |index, point| checkpoint(index + 1, point);
        // A successful reflink on this mount predicts a longer preparation
        // gap. Never queue for capacity while holding the current permits.
        let extra = prefix[0]
            .as_ref()
            .ok()
            .filter(|receipt| receipt.method == CopyMethod::Reflink)
            .and_then(|_| crate::blocking::SLOTS.clone().try_acquire_owned().ok());
        let width = if extra.is_some() { 3 } else { 2 };
        let output = std::thread::scope(|scope| {
            // Start the whole ring before touching the suffix. Dropping the
            // start senders on spawn failure leaves it safe to run serially.
            let mut workers = Vec::with_capacity(width - 1);
            let mut starts = Vec::with_capacity(width - 1);
            for lane in 1..width {
                let (start, ready) = std::sync::mpsc::sync_channel(1);
                let worker_window = &window;
                workers.push(
                    std::thread::Builder::new()
                        .name("private-copy".into())
                        .spawn_scoped(scope, move || {
                            ready.recv().map_or_else(
                                |_| Vec::new(),
                                |turn| worker_window.lane(lane, Some(turn), trace),
                            )
                        })
                        .ok()?,
                );
                starts.push(start);
            }
            let (send, mut receive) = std::sync::mpsc::sync_channel(1);
            for start in starts {
                let (next, incoming) = std::sync::mpsc::sync_channel(1);
                start.send(Turn { send: next, receive, width }).ok()?;
                receive = incoming;
            }
            let mut lanes = Vec::with_capacity(width);
            lanes.push(window.lane(0, Some(Turn { send, receive, width }), trace).into_iter());
            for worker in workers {
                match worker.join() {
                    Ok(results) => lanes.push(results.into_iter()),
                    Err(panic) => std::panic::resume_unwind(panic),
                }
            }
            let mut prefix = Vec::with_capacity(window.files.len());
            for index in 0..window.files.len() {
                let Some(result) = lanes[index % width].next() else { break };
                let stop = result.is_err();
                prefix.push(result);
                if stop {
                    break;
                }
            }
            Some(prefix)
        });
        prefix.extend(output.unwrap_or_else(|| window.lane(0, None, trace)));
        return Ok(prefix);
    }
    Ok(window.lane(0, None, checkpoint))
}

// At most two unpublished successors. A failed lane drops its sender,
// so successors cannot publish past a conflict, cancellation or panic.
struct Turn {
    width: usize,
    send: std::sync::mpsc::SyncSender<()>,
    receive: std::sync::mpsc::Receiver<()>,
}

struct PrivateWindow<'a> {
    files: &'a [(Uri, targets::Destination)],
    context: &'a OpContext,
    root: &'a File,
    parent: &'a Uri,
    fd: &'a File,
    identity: hics_fm_vfs::LocalIdentity,
    ext_clone_rejected: std::sync::OnceLock<u64>,
}

impl PrivateWindow<'_> {
    fn lane(
        &self,
        start: usize,
        turn: Option<Turn>,
        checkpoint: impl Fn(usize, Checkpoint),
    ) -> Vec<Result<CopyReceipt, VfsError>> {
        let stride = turn.as_ref().map_or(1, |ticket| ticket.width);
        let mut results = Vec::with_capacity(self.files.len().div_ceil(stride));
        let mut descriptors = None;

        let mut component = Vec::with_capacity(256);
        for index in (start..self.files.len()).step_by(stride) {
            let (from, to) = &self.files[index];
            component.clear();
            component.extend_from_slice(to.name());
            component.push(0);
            let name = match CStr::from_bytes_with_nul(&component) {
                Ok(name) => name,
                Err(error) => {
                    results.push(Err(VfsError::InvalidInput(error.to_string())));
                    break;
                },
            };
            // Only this window derives its expectation from this same live handle.
            // Its inode and mount stay pinned across renames. The path does not.
            let target = WindowTarget {
                root: self.root,
                turn: turn.as_ref().filter(|_| index != 0),
                parent: self.parent.local_bytes(),
                name,
                fd: self.fd,
                identity: self.identity,
                descriptors: &mut descriptors,
                ext_clone_rejected: &self.ext_clone_rejected,
            };
            let result = execute(
                from,
                to.uri(),
                CopyFileOptions::private_data(),
                None,
                self.context,
                Input::Window(target),
                |point| checkpoint(index, point),
            );
            let stop = result.is_err();
            results.push(result);
            if stop || turn.as_ref().is_some_and(|t| t.send.send(()).is_err()) {
                break;
            }
        }
        results
    }
}

// A single observation can cover length, mode and publication identity
// only if no metadata or sync operation remains after the mode check.
fn private_policy(options: CopyFileOptions) -> bool {
    !options.preserve_mode
        && !options.preserve_owner
        && !options.preserve_times
        && !options.preserve_xattrs
        && !options.preserve_acl
        && !options.strict_durability
}

// A partial statx mask is never evidence of mode zero or of the correct
// length. Read both fields together from the still-unpublished descriptor.
fn private_mode(
    output: &File,
    snapshot: &hics_fm_vfs::StatxLike,
    expected: u64,
) -> io::Result<u32> {
    let (size, mode) = match (snapshot.size, snapshot.mode) {
        (Some(size), Some(mode)) => (size, mode),
        _ => {
            let metadata = output.metadata()?;
            (snapshot.size.unwrap_or(metadata.size()), snapshot.mode.unwrap_or(metadata.mode()))
        },
    };
    if size != expected {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "private copy length mismatch"));
    }
    Ok(mode & 0o7777)
}

// A private anonymous inode is created with 0600. A restrictive umask
// or a default ACL may narrow that mode. Restore it only in that case,
// and never reuse a pre-chmod observation to authorize publication.
fn verify_private_stage(
    output: &File,
    expected: u64,
    mut chmod: impl FnMut(Permissions) -> io::Result<()>,
) -> io::Result<hics_fm_vfs::StatxLike> {
    let observe =
        || crate::sys::stat_at(output.as_raw_fd(), b"", Follow::NoFollow, StatSync::Refresh);
    let mut snapshot = observe()?;
    if private_mode(output, &snapshot, expected)? != 0o600 {
        chmod(Permissions::from_mode(0o600))?;
        snapshot = observe()?;
        if private_mode(output, &snapshot, expected)? != 0o600 {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "private copy mode mismatch"));
        }
    }
    Ok(snapshot)
}

// The anonymous file never has to be resolved by a numeric procfs name
// on kernels allowing the creator to publish O_TMPFILE via AT_EMPTY_PATH.
// Older kernels can report ENOENT without CAP_DAC_READ_SEARCH. Never
// retry a collision, quota failure or unrelated I/O error.
fn finish_anonymous_link(
    link: rustix::io::Result<()>,
    fallback: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    use rustix::io::Errno;
    match link {
        Err(Errno::NOENT | Errno::INVAL | Errno::OPNOTSUPP) => fallback(),
        result => result.map_err(io::Error::from),
    }
}

fn clone_hint(
    cache: Option<&std::sync::OnceLock<u64>>,
    source: Option<u64>,
    destination: Option<u64>,
) -> Option<(&std::sync::OnceLock<u64>, u64)> {
    cache.zip(destination).filter(|(_, id)| source == Some(*id))
}

enum Input<'a> {
    Single,
    Admitted(File),
    Queued(File, &'a mut observe::Gate, Option<&'a crate::namespace::LocalRoot>),
    Window(WindowTarget<'a>),
}

// The local F5 worker already holds the no-follow descriptor used for
// mount admission. Keep it through the forced identity check and reopen.
// Another pathname lookup could enter a replaced, remote ancestor.
pub(super) fn copy_admitted(
    from: &Uri,
    to: &Uri,
    options: CopyFileOptions,
    context: &OpContext,
    pin: File,
) -> Result<CopyReceipt, VfsError> {
    crate::namespace::split_entry(from)?;
    execute(from, to, options, None, context, Input::Admitted(pin), |_| {})
}

pub(super) fn queued(
    pair: &[Uri; 2],
    options: CopyFileOptions,
    cx: &OpContext,
    pin: File,
    gate: &mut observe::Gate,
    root: Option<&crate::namespace::LocalRoot>,
) -> Result<CopyReceipt, VfsError> {
    execute(&pair[0], &pair[1], options, None, cx, Input::Queued(pin, gate, root), |_| {})
}

fn execute(
    from: &Uri,
    to: &Uri,
    options: CopyFileOptions,
    decision: Option<hics_fm_core::ModeDecision>,
    context: &OpContext,
    input: Input<'_>,
    mut checkpoint: impl FnMut(Checkpoint),
) -> Result<CopyReceipt, VfsError> {
    context.blocking_copy_step()?;
    if options.preserve_acl && !options.preserve_mode {
        return Err(VfsError::InvalidInput("preserving ACL requires preserving mode".into()));
    }
    let mut queued = None;
    let (window, admitted) = match input {
        Input::Queued(file, gate, base) => {
            queued = Some((gate, base));
            (None, Some(file))
        },
        Input::Single => (None, None),
        Input::Admitted(file) => (None, Some(file)),
        Input::Window(target) => (Some(target), None),
    };
    let mut turn = window.as_ref().and_then(|w| w.turn);
    let root = window.as_ref().map(|target| target.root);
    let mut single = None;
    let owned_name;
    let (target_parent, target_name, verified, slot, ext_clone_rejected) = match window {
        Some(target) => (
            target.parent,
            target.name,
            Some((target.fd, target.identity)),
            target.descriptors,
            Some(target.ext_clone_rejected),
        ),
        None => {
            let (parent, name) = crate::namespace::split(to)?;
            owned_name = name;
            (
                parent,
                owned_name.as_c_str(),
                None,
                &mut single,
                context.rejected_clone_mount.as_deref(),
            )
        },
    };
    let pinned = match root {
        Some(root) => window_source(root, from, context)?,
        None => match admitted {
            Some(file) => file,
            None => crate::prepare::pin_copy_source(from, context)?,
        },
    };
    let destination_mount = verified.and_then(|(_, identity)| identity.mount_id);
    let observation = if options.expected_source.is_some() || destination_mount.is_some() {
        let sync =
            if options.expected_source.is_some() { StatSync::Refresh } else { StatSync::Cached };
        Some(
            crate::namespace::CopyObservation::read(&pinned, sync)
                .map_err(|e| VfsError::from_io(e, from))?,
        )
    } else {
        None
    };
    let observed = observation.as_ref().and_then(crate::namespace::CopyObservation::identity);
    if let Some(expected) = options.expected_source
        && observed != Some(expected)
    {
        return Err(VfsError::SourceChanged { uri: from.clone() });
    }
    let initial = pinned.metadata().map_err(|e| VfsError::from_io(e, from))?;
    if initial.size() > observe::STAGE_LIMIT
        && let Some((gate, _)) = queued.as_mut()
    {
        return Err(gate.decline());
    }
    if !initial.is_file() {
        return Err(unsupported("copy_file requires a regular source without following symlinks"));
    }
    // Only private_window verifies the destination filesystem with
    // batch_filesystem. The source must be on that exact live mount.
    let same_local_mount = destination_mount
        .is_some_and(|target_mount| observed.and_then(|id| id.mount_id) == Some(target_mount));
    let await_turn = |slot: &mut Option<&Turn>| -> Result<(), VfsError> {
        if let Some(ticket) = slot.take() {
            ticket.receive.recv().map_err(|_| VfsError::Cancelled)?;
            context.blocking_copy_step()?;
            // The private contract follows the original pinned inode across
            // renames. The forced content check below still runs after this wait.
        }
        Ok(())
    };
    if !same_local_mount || initial.size() > observe::STAGE_LIMIT {
        await_turn(&mut turn)?;
    }
    if !same_local_mount {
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
    }
    let size = i64::try_from(initial.size())
        .map_err(|_| VfsError::InvalidInput("file exceeds signed offset range".into()))?;
    checkpoint(Checkpoint::SourcePinned);
    context.blocking_copy_step()?;
    let (source, fresh) = reopen::source(&pinned, &initial, observation, same_local_mount, slot)
        .map_err(|e| VfsError::from_io(e, from))?;
    checkpoint(Checkpoint::SourceOpened);
    context.check()?;
    // REQ-META-042: never reuse the pin or a cached observation. Only a
    // forced statx on this newly opened handle can supply the baseline.
    let synced = match fresh {
        Some(snapshot) => snapshot,
        None => crate::sys::stat_at(source.as_raw_fd(), b"", Follow::NoFollow, StatSync::Refresh)
            .map_err(|error| VfsError::from_io(error, from))?,
    };
    let refreshed = source_check::reopened_baseline(from, &initial, &synced, || source.metadata())?;
    let before = refreshed.as_ref().unwrap_or(&initial);
    let extra = crate::copy_metadata::Snapshot::read(&source, from, options, context)?;
    let shared = verified.or_else(|| {
        context
            .batch_directory
            .as_ref()
            .filter(|(dir, _)| dir.local_bytes() == target_parent)
            .map(|(_, fd)| fd.as_ref())
            .zip(options.expected_target_parent)
    });
    // The context pins the batch directory through publication and sync.
    let owned_target;
    let target = if let Some((fd, expected)) = shared {
        check_directory(target_parent, expected, to)?;
        fd
    } else {
        owned_target = crate::namespace::open(target_parent, to)?;
        &owned_target
    };
    let mut live_mount = destination_mount;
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
        live_mount = actual.and_then(|id| id.mount_id);
    }
    // A worker can pin its own parent instead of receiving a batch fd.
    // In both cases the captured name must still resolve to the selected directory.
    let verify_parent = || -> Result<(), VfsError> {
        if let Some(expected) = options.expected_target_parent.or_else(|| shared.map(|(_, id)| id))
        {
            check_directory(target_parent, expected, to)?;
            context.check()?;
        }
        Ok(())
    };
    let decision = match decision {
        Some(decision) => decision,
        None => {
            context.blocking_copy_step()?;
            let space = crate::space::measured(target, to)?;
            crate::space_mode::for_space(initial.size(), space)
        },
    };
    let map_target = |e| crate::name_policy::leaf_error(e, target, target_name.to_bytes(), to);
    let owned_sync;
    let sync_directory = if options.strict_durability && shared.is_some() {
        Some(target)
    } else if options.strict_durability {
        owned_sync =
            opened(target, c".", libc::O_RDONLY | libc::O_DIRECTORY, 0).map_err(map_target)?;
        Some(&owned_sync)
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
            return Err(VfsError::insufficient_space(to, decision.needed_bytes));
        }
        checkpoint(Checkpoint::BeforeDirect);
        verify_parent()?;
        context.check()?;
        opened(
            target,
            target_name,
            libc::O_RDWR | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            0o600,
        )
        .map_err(map_target)?
    } else {
        match opened(target, c".", libc::O_TMPFILE | libc::O_RDWR, 0o600) {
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
                if let Some((gate, _)) = queued.as_mut() {
                    return Err(gate.decline());
                }
                await_turn(&mut turn)?;
                let (stage, file) = nfs_stage::Stage::create(target).map_err(map_target)?;
                named_stage = Some(stage);
                file
            },
            Err(error) => return Err(map_target(error)),
        }
    };
    // A single private copy has the same anonymous stage as a window.
    // Probe the actual output, never infer its filesystem from a batch hint.
    let private_stage = !direct
        && named_stage.is_none()
        && private_policy(options)
        && (verified.is_some() || crate::sys::batch_filesystem(output.as_raw_fd()));
    let mut data_bytes = 0u64;
    let prepared = (|| -> Result<_, VfsError> {
        if let Some(progress) = &context.copy_progress {
            progress.begin(initial.size());
            if direct {
                progress.direct_publication(to);
            }
        }
        checkpoint(Checkpoint::StageOpened);
        context.check()?;
        let mut method = CopyMethod::NoData;
        let mut cloned = false;
        // Only a negative capability on this pinned ext mount is reusable.
        // Mixed mounts and file-specific refusals on XFS/Btrfs stay independent.
        let clone_scope =
            clone_hint(ext_clone_rejected, observed.and_then(|src| src.mount_id), live_mount);
        let skip_clone = clone_scope.is_some_and(|(cache, id)| cache.get() == Some(&id));
        if options.reflink
            && !skip_clone
            && (same_local_mount || initial.dev() == output.metadata().map_err(map_target)?.dev())
        {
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
                if error.raw_os_error() == Some(libc::EOPNOTSUPP)
                    && let Some((cache, id)) = clone_scope
                    && crate::sys::copy_io::filesystem(target)
                        .is_ok_and(|fs| fs.f_type == libc::EXT4_SUPER_MAGIC)
                {
                    cache.get_or_init(|| id);
                }
                output.set_len(0).map_err(map_target)?;
            }
            checkpoint(Checkpoint::CloneAttempted);
            context.check()?;
        }
        let mut position = 0;
        if !cloned {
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
                if start > position
                    && let Some(progress) = &context.copy_progress
                {
                    progress.advance_extent(
                        u64::try_from(start).map_err(|e| VfsError::InvalidInput(e.to_string()))?,
                        0,
                    );
                }
                method = paths
                    .transfer(&source, &output, start, end, context, &mut checkpoint)
                    .map_err(|error| match error {
                        VfsError::Io { source, .. }
                            if source.kind() == io::ErrorKind::UnexpectedEof =>
                        {
                            VfsError::SourceChanged { uri: from.clone() }
                        },
                        other => other,
                    })?;
                // Each verified extent is disjoint and bounded by the signed file size.
                data_bytes += end.abs_diff(start);
                position = end;
            }
        }
        context.check()?;
        // FICLONE clones all file data. A successful transfer ending at
        // EOF already established i_size too. Avoid dirtying the inode with
        // a no-op truncate; sparse tails still need an explicit extension.
        if !private_stage || (!cloned && position != size) {
            output.set_len(initial.size()).map_err(map_target)?;
        }
        if let Some(progress) = &context.copy_progress {
            if !cloned {
                progress.advance_extent(initial.size(), 0);
            }
            progress.finalizing();
        }
        checkpoint(Checkpoint::DataComplete);
        context.blocking_copy_step()?;
        // A whole-file clone on the same admitted native mount preserves EOF.
        // verify_private_stage checks its untruncated length below, and the
        // source size is rechecked both here and before publication. Keep the
        // byte probe for streams (including FUSE) and all other transfers.
        if !(private_stage && same_local_mount && cloned) {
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
        }
        let check_source = || {
            let current = source.metadata().map_err(|e| VfsError::from_io(e, from))?;
            if !source_unchanged(from, before, &current) {
                return Err(VfsError::SourceChanged { uri: from.clone() });
            }
            Ok(())
        };
        // A later rename can explain a ctime change after a writer restores
        // size and mtime. Reject changes visible now, even for private clones.
        check_source()?;
        // Ownership is applied before xattrs/ACL and before the final mode. `chown`
        // clears S_ISUID/S_ISGID and may clear capability xattrs, so it must precede
        // both the final chmod and the metadata snapshot publication (REQ-META-057/075).
        let owner_matches = || -> Result<bool, VfsError> {
            let current = output.metadata().map_err(map_target)?;
            Ok(current.uid() == initial.uid() && current.gid() == initial.gid())
        };
        let mut owner_denied = false;
        if options.preserve_owner && !owner_matches()? {
            let current = source.metadata().map_err(|error| VfsError::from_io(error, from))?;
            if (current.uid(), current.gid()) != (initial.uid(), initial.gid()) {
                return Err(VfsError::SourceChanged { uri: from.clone() });
            }
            match crate::sys::copy_io::owner(&source, &output) {
                Ok(()) if !owner_matches()? => {
                    return Err(VfsError::DestinationChanged { uri: to.clone() });
                },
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
        // Sticky is part of the ordinary source mode, not a privilege-bearing bit.
        // `preserve_mode` keeps it; dropping it here would silently change the mode.
        let mode = if options.preserve_mode { initial.mode() & 0o1777 } else { 0o600 };
        let (special, special_bits_cleared) = privilege::special_mode(
            initial.mode(),
            options.preserve_mode,
            owner_denied,
            owner_matches,
        )?;
        let mut warnings = extra.apply(&output, to, context)?;
        checkpoint(Checkpoint::MetadataApplied);
        context.check()?;
        warnings.owner_denied |= owner_denied;
        warnings.nfs_server_denied |= owner_denied && crate::copy_metadata::nfs_target(&output);
        warnings.special_bits_cleared |= special_bits_cleared;
        check_source()?;
        let observed = if private_stage {
            let snapshot = verify_private_stage(&output, initial.size(), |permissions| {
                output.set_permissions(permissions)
            })
            .map_err(map_target)?;
            checkpoint(Checkpoint::ModeApplied);
            context.check()?;
            Some(snapshot)
        } else {
            // REQ-META-074/075/057: ordinary permissions first, privilege bits in a
            // separate *last* chmod after fchown, data and xattrs/ACL.
            output.set_permissions(Permissions::from_mode(mode)).map_err(map_target)?;
            checkpoint(Checkpoint::ModeApplied);
            context.check()?;
            if special != 0 {
                // A visible direct output may have changed group while ACLs
                // were being installed. Never restore privilege bits for it.
                if !owner_matches()? {
                    return Err(VfsError::DestinationChanged { uri: to.clone() });
                }
                output
                    .set_permissions(Permissions::from_mode(mode | special))
                    .map_err(map_target)?;
                checkpoint(Checkpoint::PrivilegeBitsApplied);
                context.check()?;
            }
            let applied = output.metadata().map_err(map_target)?;
            if special != 0 && (applied.uid(), applied.gid()) != (initial.uid(), initial.gid()) {
                return Err(VfsError::DestinationChanged { uri: to.clone() });
            }
            let actual_mode = applied.mode() & 0o7777;
            let expected_mode = mode | special;
            if actual_mode != expected_mode {
                return Err(VfsError::InvalidInput(format!(
                    "copy mode verification failed: expected {expected_mode:o}, got {actual_mode:o}"
                )));
            }
            None
        };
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
            context.check()?;
        }
        if direct || options.strict_durability {
            output.sync_all().map_err(map_target)?;
            checkpoint(Checkpoint::Synced);
            context.check()?;
        }
        let published_identity = match observed {
            Some(snapshot) => snapshot.local_identity,
            None => {
                crate::sys::stat_at(output.as_raw_fd(), b"", Follow::NoFollow, StatSync::Refresh)
                    .map_err(map_target)?
                    .local_identity
            },
        };
        // The speculative pin preceded the engine's directory locks. Once
        // admitted, verify the live route and name before the ordinary final
        // content and parent checks. Consuming the gate forbids any replay.
        if let Some((gate, base)) = queued {
            gate.wait()?;
            context.blocking_copy_step()?;
            let admission::Route::Pinned(live) =
                admission::route_at(&[from.clone(), to.clone()], context, base)?
            else {
                return Err(VfsError::SourceChanged { uri: from.clone() });
            };
            let current =
                crate::sys::stat_at(live.as_raw_fd(), b"", Follow::NoFollow, StatSync::Refresh)
                    .map_err(|e| VfsError::from_io(e, from))?;
            if current.local_identity != options.expected_source {
                return Err(VfsError::SourceChanged { uri: from.clone() });
            }
        }
        await_turn(&mut turn)?;
        checkpoint(Checkpoint::BeforePublish);
        context.blocking_copy_step()?;
        // A pause may have lasted arbitrarily long after the previous observation, so the
        // source is re-read — with `AT_STATX_FORCE_SYNC` (REQ-META-042), because a plain
        // `fstat` answers from the kernel's cached attributes and would not see a change made
        // on another machine sharing this filesystem.
        if !unchanged_strictly(pinned.as_raw_fd(), &source, from, before)? {
            return Err(VfsError::SourceChanged { uri: from.clone() });
        }
        checkpoint(Checkpoint::SourceRevalidated);
        context.check()?;
        if direct {
            verify_parent()?;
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
                    VfsError::NoSpace { source, .. }
                    | VfsError::Io { source, .. }
                    | VfsError::Published { source, .. } => source,
                    other => io::Error::other(other),
                },
            });
        },
        Err(error) => return Err(error.at_write_target(to)),
    };
    if !direct {
        // The forced refresh above may have blocked on a hard NFS mount.
        // A deadline or cancellation observed here still precedes publication.
        context.check()?;
        verify_parent()?;
        let mut via_proc = || reopen::table(slot)?.publish(&output, target, target_name);
        if named_stage.is_none() {
            use rustix::fs::{AtFlags, linkat};
            let link = linkat(&output, c"", target, target_name, AtFlags::EMPTY_PATH);
            finish_anonymous_link(link, via_proc)
        } else {
            via_proc()
        }
        .map_err(map_target)?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::Path, sync::Arc};

    #[test]
    fn clone_hint_requires_live_matching_mounts_and_shared_window() {
        let mut context = OpContext::new(hics_fm_core::DirGeneration(1));
        let independent = context.child();
        context.rejected_clone_mount = Some(Arc::default());
        let child = context.child();
        let cache = child.rejected_clone_mount.as_deref();
        for (src, dst) in [(None, None), (Some(7), None), (None, Some(7)), (Some(7), Some(8))] {
            assert!(clone_hint(cache, src, dst).is_none(), "unverified mount pair");
        }
        assert!(
            clone_hint(cache, Some(7), Some(7)).is_some_and(|(slot, id)| slot.set(id).is_ok()),
            "record refusal"
        );
        let parent = context.rejected_clone_mount.as_deref();
        assert_eq!(parent.and_then(|slot| slot.get()), Some(&7), "shared within window");
        assert!(independent.rejected_clone_mount.is_none(), "independent window");
    }

    fn uri(path: &Path) -> Result<Uri, hics_fm_core::UriError> {
        Uri::from_absolute_bytes(path.as_os_str().as_encoded_bytes())
    }

    #[test]
    fn private_policy_excludes_metadata_and_sync() {
        let private = CopyFileOptions::private_data();
        assert!(private_policy(private), "private copy should verify the anonymous stage");
        for enable in [
            (|o: &mut CopyFileOptions| o.preserve_mode = true) as fn(&mut CopyFileOptions),
            |o| o.preserve_owner = true,
            |o| o.preserve_times = true,
            |o| o.preserve_xattrs = true,
            |o| o.preserve_acl = true,
            |o| o.strict_durability = true,
        ] {
            let mut options = private;
            enable(&mut options);
            assert!(!private_policy(options), "unsafe stage reuse for {options:?}");
        }
    }

    #[test]
    fn admitted_source_survives_name_swap_and_rejects_wrong_identity()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let source = root.path().join("input");
        let target = root.path().join("output");
        fs::write(&source, b"original")?;
        let from = uri(&source)?;
        let to = uri(&target)?;
        let pin = || crate::namespace::entry(from.local_bytes(), libc::O_PATH | libc::O_NOFOLLOW);
        let original = pin()?;
        let mut options = CopyFileOptions::private_data();
        options.expected_source =
            crate::namespace::CopyObservation::read(&original, StatSync::Refresh)?.identity();
        assert!(options.expected_source.is_some(), "missing fixture identity");
        fs::rename(&source, root.path().join("saved"))?;
        fs::write(&source, b"switched")?;
        let cx = OpContext::new(hics_fm_core::DirGeneration(1));
        assert!(
            matches!(
                copy_admitted(&from, &to, options, &cx, pin()?),
                Err(VfsError::SourceChanged { .. })
            ),
            "replacement passed the source identity check"
        );
        hics_fm_test_fs::assert_absent!(target, "wrong source was published");
        copy_admitted(&from, &to, options, &cx, original)?;
        assert_eq!(fs::read(target)?, b"original");
        Ok(())
    }

    #[test]
    fn private_single_verifies_sparse_tail_and_publication_identity()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let source = root.path().join("input");
        fs::write(&source, b"payload")?;
        File::options().write(true).open(&source)?.set_len(131_073)?;
        let expected = fs::read(&source)?;
        let cx = OpContext::new(hics_fm_core::DirGeneration(1));
        for (name, reflink) in [("clone", true), ("buffered", false)] {
            let target = root.path().join(name);
            let mut options = CopyFileOptions::private_data();
            options.reflink = reflink;
            let receipt = copy_inner(&uri(&source)?, &uri(&target)?, options, None, &cx, |_| {})?;
            let actual = fs::symlink_metadata(&target)?;
            assert!(actual.is_file(), "wrong output type for {name}");
            assert_eq!(actual.mode() & 0o7777, 0o600);
            assert_eq!(receipt.logical_bytes, actual.len());
            assert_eq!(fs::read(&target)?, expected);
            let identity = receipt.published_identity.ok_or("missing published inode")?;
            assert_eq!(identity.inode, actual.ino());
        }
        assert_eq!(fs::read(&source)?, expected);
        Ok(())
    }

    #[test]
    fn private_stage_skips_redundant_chmod_and_rechecks_corrections()
    -> Result<(), Box<dyn std::error::Error>> {
        let file = tempfile::tempfile()?;
        file.set_permissions(Permissions::from_mode(0o600))?;
        let initial = verify_private_stage(&file, 0, |_| Err(io::Error::other("redundant chmod")))?;
        for mode in [0o400, 0o640, 0o4500] {
            file.set_permissions(Permissions::from_mode(mode))?;
            assert_eq!(
                verify_private_stage(&file, 0, |_| Ok(())).err().map(|e| e.kind()),
                Some(io::ErrorKind::InvalidData),
                "an ineffective chmod must not authorize mode {mode:o}"
            );
            let corrected = verify_private_stage(&file, 0, |p| file.set_permissions(p))?;
            assert_eq!(corrected.local_identity, initial.local_identity);
            assert_eq!(private_mode(&file, &corrected, 0)?, 0o600);
        }
        Ok(())
    }

    #[test]
    fn private_stage_checks_length_and_mode_with_partial_statx()
    -> Result<(), Box<dyn std::error::Error>> {
        let file = tempfile::tempfile()?;
        file.set_len(4096)?;
        file.set_permissions(Permissions::from_mode(0o640))?;
        let observed =
            crate::sys::stat_at(file.as_raw_fd(), b"", Follow::NoFollow, StatSync::Refresh)?;
        for (size, mode) in [(true, true), (false, true), (true, false), (false, false)] {
            let mut snapshot = observed.clone();
            if !size {
                snapshot.size = None;
            }
            if !mode {
                snapshot.mode = None;
            }
            assert_eq!(private_mode(&file, &snapshot, 4096)?, 0o640);
            assert_eq!(
                private_mode(&file, &snapshot, 4097).err().map(|e| e.kind()),
                Some(io::ErrorKind::InvalidData)
            );
            assert_eq!(
                private_mode(&file, &snapshot, 4095).err().map(|e| e.kind()),
                Some(io::ErrorKind::InvalidData)
            );
        }
        Ok(())
    }

    #[test]
    fn anonymous_link_retries_only_missing_flag_support() {
        use rustix::io::Errno;
        for error in [Errno::NOENT, Errno::INVAL, Errno::OPNOTSUPP] {
            let result =
                finish_anonymous_link(Err(error), || Err(io::ErrorKind::AlreadyExists.into()));
            assert_eq!(result.err().map(|e| e.kind()), Some(io::ErrorKind::AlreadyExists));
        }
        for error in [Errno::EXIST, Errno::IO, Errno::NOSPC, Errno::PERM, Errno::ACCESS] {
            let result = finish_anonymous_link(Err(error), || Ok(()));
            assert_eq!(result.err().and_then(|e| e.raw_os_error()), Some(error.raw_os_error()));
        }
    }

    #[test]
    fn anonymous_publish_refuses_dangling_links_and_pins_stage()
    -> Result<(), Box<dyn std::error::Error>> {
        use std::os::unix::fs::symlink;
        let temp = tempfile::tempdir()?;
        let dir = File::open(temp.path())?;
        let name = temp.path().join("entry");
        let victim = temp.path().join("victim");
        symlink(&victim, &name)?;
        let stage = opened(&dir, c".", libc::O_TMPFILE | libc::O_RDWR, 0o600)?;
        stage.write_all_at(b"new", 0)?;
        let descriptors = crate::namespace::ProcDirectory::open()?;
        let publish = || {
            use rustix::fs::{AtFlags, linkat};
            let link = linkat(&stage, c"", &dir, c"entry", AtFlags::EMPTY_PATH);
            finish_anonymous_link(link, || descriptors.publish(&stage, &dir, c"entry"))
        };
        assert_eq!(publish().err().map(|e| e.kind()), Some(io::ErrorKind::AlreadyExists));
        assert_eq!(fs::read_link(&name)?, victim);
        hics_fm_test_fs::assert_absent!(victim, "published through a dangling link");
        fs::remove_file(&name)?;
        publish()?;
        assert_eq!(fs::metadata(&name)?.ino(), stage.metadata()?.ino());
        assert_eq!(fs::read(&name)?, b"new");
        Ok(())
    }

    #[test]
    fn window_source_rewalks_swapped_parents_and_pins_leaf_links()
    -> Result<(), Box<dyn std::error::Error>> {
        use std::os::unix::fs::symlink;
        let temp = tempfile::tempdir()?;
        let dir = temp.path().join("dir");
        let replacement = temp.path().join("replacement");
        fs::create_dir(&dir)?;
        fs::create_dir(&replacement)?;
        let path = dir.join("data");
        fs::write(&path, "original")?;
        let from = uri(&path)?;
        let root = crate::namespace::open(b"/", &from)?;
        let context = OpContext::new(hics_fm_core::DirGeneration(1));
        let first = window_source(&root, &from, &context)?;
        fs::rename(&dir, temp.path().join("old"))?;
        symlink(&replacement, &dir)?;
        fs::write(&path, "next")?;
        let next = window_source(&root, &from, &context)?;
        assert_eq!(first.metadata()?.len(), 8);
        assert_eq!(next.metadata()?.len(), 4);
        fs::remove_file(&path)?;
        symlink(temp.path().join("old/data"), &path)?;
        assert!(
            window_source(&root, &from, &context)?.metadata()?.is_symlink(),
            "private window followed a replaced leaf"
        );
        Ok(())
    }

    #[test]
    fn private_window_stops_without_publishing_changed_or_cancelled_sources()
    -> Result<(), Box<dyn std::error::Error>> {
        for (point, cancel) in [
            (Checkpoint::SourceOpened, false),
            (Checkpoint::SourceOpened, true),
            (Checkpoint::DataComplete, false),
            (Checkpoint::DataComplete, true),
            (Checkpoint::MetadataApplied, false),
            (Checkpoint::MetadataApplied, true),
        ] {
            let root = tempfile::tempdir()?;
            let dst = root.path().join("dst");
            let src = root.path().join("source");
            fs::create_dir(&dst)?;
            fs::write(&src, b"before")?;
            let mut context = OpContext::new(hics_fm_core::DirGeneration(1));
            context.batch_directory = Some((uri(&dst)?, Arc::new(File::open(&dst)?)));
            let to = uri(&dst.join("target"))?;
            let (_, target) = targets::Destination::split(&to)?;
            let mut triggered = false;
            let mut reached_mode = false;
            let mut change = Ok(());
            let results = private_window(vec![(uri(&src)?, target)], &context, |step| {
                reached_mode |= step == Checkpoint::ModeApplied;
                if step == point {
                    triggered = true;
                    if cancel {
                        context.cancellation.cancel();
                    } else {
                        change = fs::write(&src, b"longer replacement");
                    }
                }
            })?;
            change?;
            assert!(triggered, "the copy must reach {point:?}");
            assert!(!reached_mode, "the copy must stop before mode verification");
            if cancel {
                assert!(
                    matches!(results.as_slice(), [Err(VfsError::Cancelled)]),
                    "cancellation at {point:?} must yield one cancelled result"
                );
                assert_eq!(fs::read(&src)?, b"before");
            } else {
                assert!(
                    matches!(results.as_slice(), [Err(VfsError::SourceChanged { .. })]),
                    "a source change at {point:?} must yield one source change error"
                );
                assert_eq!(fs::read(&src)?, b"longer replacement");
            }
            assert!(
                fs::read_dir(dst)?.next().is_none(),
                "aborting at {point:?} must leave the destination empty"
            );
        }
        Ok(())
    }

    #[test]
    fn private_window_rejects_growth_before_rename_can_hide_it()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let dst = root.path().join("dst");
        let src = root.path().join("source");
        let moved = root.path().join("moved");
        fs::create_dir(&dst)?;
        fs::write(&src, b"before")?;
        let modified = fs::metadata(&src)?.modified()?;
        let mut context = OpContext::new(hics_fm_core::DirGeneration(1));
        context.batch_directory = Some((uri(&dst)?, Arc::new(File::open(&dst)?)));
        let to = uri(&dst.join("target"))?;
        let (_, target) = targets::Destination::split(&to)?;
        let mut change = Ok(());
        let mut reached_owner = false;
        let results = private_window(vec![(uri(&src)?, target)], &context, |step| match step {
            Checkpoint::DataComplete => change = fs::write(&src, b"edited and longer"),
            Checkpoint::OwnerResolved if change.is_ok() => {
                reached_owner = true;
                change = fs::write(&src, b"edited")
                    .and_then(|()| File::open(&src)?.set_modified(modified))
                    .and_then(|()| fs::rename(&src, &moved));
            },
            _ => {},
        })?;
        change?;
        assert_eq!(fs::read_dir(dst)?.count(), 0, "published a stale clone");
        assert!(
            matches!(results.as_slice(), [Err(VfsError::SourceChanged { .. })]),
            "growth must abort the copy"
        );
        assert!(!reached_owner, "source growth escaped the data checkpoint");
        assert_eq!(fs::read(src)?, b"edited and longer");
        Ok(())
    }

    #[test]
    fn private_window_reopens_each_live_inode_after_source_swaps()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let dst = root.path().join("dst");
        fs::create_dir(&dst)?;
        let mut context = OpContext::new(hics_fm_core::DirGeneration(1));
        context.batch_directory = Some((uri(&dst)?, Arc::new(File::open(&dst)?)));
        let mut files = Vec::new();
        // Repeated opens and closes allow fd numbers to be recycled. Each
        // new source gets a distinct payload, despite having the same length.
        for n in 0..64u8 {
            let name = n.to_string();
            let src = root.path().join(&name);
            fs::write(&src, [n; 4096])?;
            let to = uri(&dst.join(&name))?;
            let (_, target) = targets::Destination::split(&to)?;
            files.push((uri(&src)?, target));
        }
        let mut current = 0;
        let mut swap = Ok(());
        let (_, directory) = context.batch_directory.as_ref().ok_or("missing batch directory")?;
        let mut stages = 0;
        let mut clones = 0;
        let results = {
            let events = std::sync::Mutex::new(|index: usize, point| {
                if point == Checkpoint::CloneAttempted {
                    clones += 1;
                }
                if point == Checkpoint::StageOpened {
                    assert_eq!(Arc::strong_count(directory), 1);
                    stages += 1;
                }
                if point == Checkpoint::SourcePinned && swap.is_ok() {
                    let src = root.path().join(index.to_string());
                    swap = fs::rename(&src, root.path().join("old"))
                        .and_then(|()| fs::write(src, [255; 4096]));
                    current += 1;
                }
            });
            ordered_window(files, &context, |index, point| {
                events.lock().unwrap_or_else(std::sync::PoisonError::into_inner)(index, point)
            })?
        };
        swap?;
        assert_eq!(current, 64, "did not pin every source: {results:?}");
        assert_eq!(stages, 64);
        if crate::sys::copy_io::filesystem(directory)?.f_type == libc::EXT4_SUPER_MAGIC
            && results
                .iter()
                .all(|r| r.as_ref().is_ok_and(|v| v.method == CopyMethod::CopyFileRange))
        {
            assert_eq!(clones, 1, "repeated unsupported clone on one ext mount");
        }
        if results.iter().all(|r| r.as_ref().is_ok_and(|v| v.method == CopyMethod::Reflink)) {
            assert_eq!(clones, 64, "supported clones must still run per file");
        }
        assert_eq!(results.len(), 64, "window stopped at a replaced name");
        for (n, result) in (0..64u8).zip(results) {
            result?;
            let name = n.to_string();
            assert_eq!(fs::read(dst.join(&name))?, [n; 4096], "wrong source at {n}");
            assert_eq!(fs::read(root.path().join(name))?, [255; 4096], "replacement edited at {n}");
        }
        Ok(())
    }

    #[test]
    fn private_window_never_inherits_local_status_for_procfs()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let dst = root.path().join("dst");
        fs::create_dir(&dst)?;
        let mut context = OpContext::new(hics_fm_core::DirGeneration(1));
        context.batch_directory = Some((uri(&dst)?, Arc::new(File::open(&dst)?)));
        let local = root.path().join("local");
        fs::write(&local, b"local data")?;
        let mut files = Vec::new();
        for (src, name) in [
            (local.as_path(), "first"),
            (Path::new("/proc/version"), "pseudo"),
            (local.as_path(), "last"),
        ] {
            let to = uri(&dst.join(name))?;
            let (_, target) = targets::Destination::split(&to)?;
            files.push((uri(src)?, target));
        }
        let results = private_window(files, &context, |_| {})?;
        assert!(
            matches!(
                results.as_slice(),
                [
                    Ok(_),
                    Err(VfsError::Unsupported {
                        op: "copy pseudo-files requires bounded stream semantics",
                        ..
                    })
                ]
            ),
            "must stop before publishing pseudo-file: {results:?}"
        );
        assert_eq!(fs::read(dst.join("first"))?, b"local data");
        assert_eq!(fs::read_dir(dst)?.count(), 1, "unexpected targets after refusal");
        Ok(())
    }

    #[test]
    fn private_window_rechecks_parent_between_files_and_before_link()
    -> Result<(), Box<dyn std::error::Error>> {
        for swap in [Checkpoint::Published, Checkpoint::BeforePublish] {
            let root = tempfile::tempdir()?;
            let dst = root.path().join("dst");
            let old = root.path().join("old");
            fs::create_dir(&dst)?;
            let mut context = OpContext::new(hics_fm_core::DirGeneration(1));
            context.batch_directory = Some((uri(&dst)?, Arc::new(File::open(&dst)?)));
            let mut files = Vec::new();
            for name in ["first", "second", "third"] {
                let src = root.path().join(name);
                fs::write(&src, name)?;
                let to = uri(&dst.join(name))?;
                let (_, target) = targets::Destination::split(&to)?;
                files.push((uri(&src)?, target));
            }
            let mut stages = 0;
            let mut replaced = Ok(());
            let expected_stages = if swap == Checkpoint::Published { 1 } else { 2 };
            let results = private_window(files, &context, |point| {
                if point == Checkpoint::StageOpened {
                    stages += 1;
                }
                if point == swap && stages == expected_stages {
                    replaced = fs::rename(&dst, &old).and_then(|()| fs::create_dir(&dst));
                }
            })?;
            replaced?;
            assert!(
                matches!(results.as_slice(), [Ok(_), Err(VfsError::DestinationChanged { .. })]),
                "unexpected prefix after swap at {swap:?}: {results:?}"
            );
            assert_eq!(stages, expected_stages, "staging after swap at {swap:?}");
            assert_eq!(fs::read(old.join("first"))?, b"first", "prefix at {swap:?}");
            assert_eq!(fs::read_dir(&old)?.count(), 1, "old directory at {swap:?}");
            assert_eq!(fs::read_dir(&dst)?.count(), 0, "replacement at {swap:?}");
        }
        Ok(())
    }
    #[test]
    fn ordered_window_cancellation_before_publication_keeps_exact_prefix()
    -> Result<(), Box<dyn std::error::Error>> {
        for stop in [1, 2, 3, 14, 15, 16] {
            let root = tempfile::tempdir()?;
            let dst = root.path().join("dst");
            fs::create_dir(&dst)?;
            let mut context = OpContext::new(hics_fm_core::DirGeneration(1));
            context.batch_directory = Some((uri(&dst)?, Arc::new(File::open(&dst)?)));
            let mut files = Vec::new();
            for index in 0..17 {
                let name = index.to_string();
                let src = root.path().join(&name);
                fs::write(&src, &name)?;
                let (_, target) = targets::Destination::split(&uri(&dst.join(&name))?)?;
                files.push((uri(&src)?, target));
            }
            let results = ordered_window(files, &context, |index, point| {
                if index == stop && point == Checkpoint::BeforePublish {
                    context.cancellation.cancel();
                }
            })?;
            assert_eq!(results.len(), stop + 1, "cancelled prefix at {stop}");
            assert!(
                matches!(results.last(), Some(Err(VfsError::Cancelled))),
                "wrong cancellation at {stop}"
            );
            assert_eq!(fs::read_dir(&dst)?.count(), stop, "suffix published at {stop}");
            for (index, result) in results.into_iter().take(stop).enumerate() {
                result?;
                let name = index.to_string();
                assert_eq!(fs::read_to_string(dst.join(&name))?, name, "wrong payload at {index}");
            }
        }
        Ok(())
    }
}
