use super::*;

pub(super) fn start_listing(
    uri: &Uri,
    options: ListOptions,
    context: OpContext,
    maintenance: Option<hics_fm_vfs::mounts::Maintenance>,
    anchor: Option<(std::sync::Arc<std::fs::File>, usize)>,
) -> Result<DirStream, VfsError> {
    context.check()?;
    if !(32..=256).contains(&options.dirent_buffer_kib) {
        return Err(VfsError::InvalidInput("listing.dirent_buffer_kib.range".into()));
    }
    if !(256..=4096).contains(&options.batch_max) {
        return Err(VfsError::InvalidInput("batch_max must be between 256 and 4096".into()));
    }
    let runtime = tokio::runtime::Handle::try_current()
        .map_err(|_| VfsError::InvalidInput("listing requires a running Tokio runtime".into()))?;
    static LISTINGS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(64);
    let slot = std::sync::Arc::new(LISTINGS.try_acquire().map_err(|_| {
        VfsError::BackendUnavailable { scheme: "file".into(), reason: "listing_limit" }
    })?);
    let producer_slot = slot.clone();
    let (sender, receiver) = listing_channel();
    let context = context.child();
    let stream_context = context.clone();
    let uri = uri.clone();
    let worker = tokio::task::spawn_blocking(move || {
        let _slot = producer_slot;
        let send = |value| -> Result<(), VfsError> {
            // This block_on runs only on the dedicated blocking FS pool, never a runtime/UI thread.
            runtime.block_on(async {
                let deadline = async {
                    match context.deadline {
                        Some(at) => {
                            tokio::time::sleep_until(tokio::time::Instant::from_std(at)).await
                        },
                        None => std::future::pending::<()>().await,
                    }
                };
                tokio::select! {
                    biased;
                    _ = context.cancellation.cancelled() => Err(VfsError::Cancelled),
                    _ = deadline => Err(VfsError::Timeout),
                    result = sender.send(value) => result.map_err(|_| VfsError::Cancelled),
                }
            })
        };
        if let Err(error) = list_directory(
            &uri,
            &options,
            &context,
            &send,
            maintenance.as_ref(),
            anchor.as_ref(),
            (sys::read_directory, |_| {}),
        ) {
            if send(Err(error)).is_err() {
                tracing::debug!(target:"hics_files", "Directory stream closed before error delivery");
            }
        }
    });
    Ok(DirStream::new(receiver, stream_context, worker).with_admission(slot))
}

/// A child URI from a parent and an entry name.
pub(super) fn join_child(parent: &Uri, entry: &DirEntry) -> Result<Uri, VfsError> {
    let mut bytes = parent.local_bytes().to_vec();
    if !bytes.ends_with(b"/") {
        bytes.push(b'/');
    }
    bytes.extend_from_slice(entry.name.as_bytes());
    Uri::from_absolute_bytes(&bytes).map_err(|error| VfsError::InvalidInput(error.to_string()))
}

// A vanished leaf is skipped without losing the rest of this batch.
pub(super) fn observe_entries(
    batch: &mut sys::stat_batch::Batch,
    fd: std::os::fd::RawFd,
    entries: &mut [DirEntry],
    uri: &Uri,
    options: &ListOptions,
    maintenance: Option<&hics_fm_vfs::mounts::Maintenance>,
    context: &OpContext,
) -> Result<Vec<bool>, VfsError> {
    let needs = |e: &DirEntry| options.stat_all || e.kind == EntryKind::Unknown;
    let names: Vec<_> = entries.iter().filter(|e| needs(e)).map(|e| e.name.as_bytes()).collect();
    if let Some(scan) = maintenance {
        scan.checkpoint(context)?;
    }
    context.blocking_copy_step()?;
    let mask = if options.persistent_identity { sys::LAZY_MASK } else { sys::LISTING_MASK };
    let _timer = hics_fm_vfs::telemetry::StatBatchTimer::start(names.len());
    let mut replies =
        batch.observe(fd, &names, options.stat_sync, mask, context).map(Vec::into_iter);
    let mut keep = Vec::with_capacity(entries.len());
    for entry in entries {
        context.blocking_copy_step()?;
        if !needs(entry) {
            keep.push(true);
            continue;
        }
        let reply = match replies.as_mut() {
            Some(rows) => {
                rows.next().ok_or_else(|| VfsError::InvalidInput("missing statx result".into()))?
            },
            None if options.persistent_identity => sys::stat_at(
                fd,
                entry.name.as_bytes(),
                hics_fm_vfs::Follow::NoFollow,
                options.stat_sync,
            ),
            None => sys::stat_listing_at(fd, entry.name.as_bytes(), options.stat_sync),
        };
        match reply {
            Ok(meta) => {
                entry.apply_observation(&meta);
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                keep.push(false);
                continue;
            },
            // Keep the dirent, never invent a size or identity. Device and I/O
            // errors still terminate the scan. Mutation plans stay strict.
            Err(error)
                if options.allow_missing_metadata
                    && maintenance.is_none()
                    && options.expected_directory.is_none()
                    && matches!(
                        error.raw_os_error(),
                        Some(
                            libc::EACCES
                                | libc::EPERM
                                | libc::EOVERFLOW
                                | libc::ENODATA
                                | libc::EOPNOTSUPP
                        )
                    ) => {},
            Err(error) => return Err(VfsError::from_io(error, uri)),
        }
        keep.push(true);
    }
    Ok(keep)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum ListStep {
    Admission,
    Pinned,
    Opened,
    Volume,
    Identity,
    Read,
    Decoded,
    Names,
    Attributes,
    Link,
    Batch,
    End,
}

pub(super) fn list_directory(
    uri: &Uri,
    options: &ListOptions,
    context: &OpContext,
    send: &impl Fn(Result<DirectoryBatch, VfsError>) -> Result<(), VfsError>,
    maintenance: Option<&hics_fm_vfs::mounts::Maintenance>,
    anchor: Option<&(std::sync::Arc<std::fs::File>, usize)>,
    (mut read, mut observe): (
        impl FnMut(std::os::fd::RawFd, &mut [u8]) -> std::io::Result<usize>,
        impl FnMut(ListStep),
    ),
) -> Result<(), VfsError> {
    observe(ListStep::Admission);
    context.blocking_copy_step()?;
    if let Some(scan) = maintenance {
        scan.checkpoint(context)?;
    }
    // A trailing slash can force symlink resolution before O_NOFOLLOW takes effect.
    // Preserve ordinary navigation spelling; guarded opens use the actual leaf component.
    let path = uri.local_bytes();
    let path = if options.expected_directory.is_some() {
        let end = path.iter().rposition(|byte| *byte != b'/').map_or(1, |at| at + 1);
        path.get(..end).ok_or_else(|| VfsError::InvalidInput("invalid directory path".into()))?
    } else {
        path
    };
    // Ordinary navigation may select a directory symlink. Resolve that once
    // with O_PATH, then enumerate "." relative to the pinned directory.
    let pin = if let Some((root, prefix)) = anchor {
        use rustix::fs::{Mode, OFlags, ResolveFlags};
        let suffix =
            path.get(*prefix..).ok_or_else(|| VfsError::SourceChanged { uri: uri.clone() })?;
        let suffix = suffix.strip_prefix(b"/").unwrap_or(suffix);
        let relative = if suffix.is_empty() { b".".as_slice() } else { suffix };
        match namespace::confined(
            root.as_ref(),
            OsStr::from_bytes(relative),
            OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
            ResolveFlags::NO_XDEV | ResolveFlags::NO_SYMLINKS,
        ) {
            Ok(fd) => std::fs::File::from(fd),

            Err(e) => return Err(VfsError::from_io(e.into(), uri)),
        }
    } else {
        namespace::entry(
            path,
            libc::O_PATH
                | libc::O_DIRECTORY
                | if options.expected_directory.is_some() { libc::O_NOFOLLOW } else { 0 },
        )
        .map_err(|error| VfsError::from_io(error, uri))?
    };
    observe(ListStep::Pinned);
    context.check()?;
    let directory = std::fs::File::from(
        sys::open_at(
            Some(&pin),
            c".",
            libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            0,
        )
        .map_err(|error| VfsError::from_io(error, uri))?,
    );
    drop(pin);
    let fd = directory.as_raw_fd();
    observe(ListStep::Opened);
    context.check()?;
    let remote = listing_volume::remote(&directory);
    observe(ListStep::Volume);
    context.check()?;
    if let Some(expected) = options.expected_directory {
        let _slot = remote.then(|| listing_volume::Permit::acquire(context)).transpose()?;
        let actual = sys::stat_at(fd, b".", hics_fm_vfs::Follow::NoFollow, options.stat_sync)
            .map_err(|error| VfsError::from_io(error, uri))?;
        observe(ListStep::Identity);
        context.check()?;
        if actual.kind != EntryKind::Directory
            || !actual.local_identity.is_some_and(|id| expected.matches_observation(id))
        {
            return Err(VfsError::SourceChanged { uri: uri.clone() });
        }
    }
    let mut buffer = vec![0_u8; options.dirent_buffer_kib * 1024];
    let mut entries = Vec::with_capacity(options.batch_max);
    let mut next_id = 0_u64;
    let mut batch = sys::stat_batch::Batch::default();
    // Only the interactive view opts in. Keep one bounded prefix until the
    // threshold is known, without a second directory walk or a path reopen.
    let mut adaptive = options.stat_all
        && options.allow_missing_metadata
        && options.defer_large_view.is_some()
        && options.expected_directory.is_none()
        && !remote
        && maintenance.is_none()
        && anchor.is_none();
    let mut policy = options.clone();
    let mut prefix = Vec::new();
    loop {
        context.blocking_copy_step()?;
        if let Some(scan) = maintenance {
            scan.checkpoint(context)?;
        }
        let count = read(fd, &mut buffer).map_err(|error| VfsError::from_io(error, uri))?;
        observe(ListStep::Read);
        context.check()?;
        if count == 0 && prefix.is_empty() {
            break;
        }
        let records =
            sys::decode_records(buffer.get(..count).ok_or_else(|| {
                VfsError::InvalidInput("invalid directory buffer length".into())
            })?)?;
        observe(ListStep::Decoded);
        context.check()?;
        let mut pending = std::mem::take(&mut prefix);
        pending.reserve(records.len());
        for (bytes, raw_type) in records {
            context.blocking_copy_step()?;
            if bytes == b"." || bytes == b".." {
                continue;
            }
            let name =
                EntryName::new(bytes).map_err(|error| VfsError::InvalidInput(error.to_string()))?;
            if !options.include_hidden && name.is_hidden() {
                continue;
            }
            next_id = next_id
                .checked_add(1)
                .ok_or_else(|| VfsError::InvalidInput("entry identity exhausted".into()))?;
            pending.push(DirEntry::new(EntryId(next_id), name, sys::kind(raw_type)));
        }
        observe(ListStep::Names);
        context.check()?;
        if adaptive && count != 0 {
            if pending.len() <= 5000 {
                prefix = pending;
                continue;
            }
            adaptive = false;
            policy.stat_all = false;
            if let Some(deferred) = &policy.defer_large_view {
                deferred.store(true, std::sync::atomic::Ordering::Release);
            }
        }
        let mut pending = pending.into_iter();
        while !pending.as_slice().is_empty() {
            let width = if remote { 1 } else { pending.len().min(sys::stat_batch::WIDTH) };
            let mut chunk: Vec<_> = pending.by_ref().take(width).collect();
            let keep = {
                let _slot = remote.then(|| listing_volume::Permit::acquire(context)).transpose()?;
                let keep = observe_entries(
                    &mut batch,
                    fd,
                    &mut chunk,
                    uri,
                    &policy,
                    maintenance,
                    context,
                )?;
                observe(ListStep::Attributes);
                context.check()?;
                for entry in &mut chunk {
                    if entry.kind == EntryKind::Symlink {
                        observe(ListStep::Link);
                        context.check()?;
                        // A separate O_PATH probe never supplies row metadata. Do not follow
                        // magic links or trigger mounts across a filesystem boundary.
                        use rustix::fs::{Mode, OFlags, ResolveFlags};
                        let policy = if anchor.is_some()
                            || maintenance.is_some()
                            || options.expected_directory.is_some()
                        {
                            namespace::Observation::AnchoredListing
                        } else {
                            namespace::Observation::Listing
                        };
                        entry.broken_link =
                            namespace::observe_target(&directory, entry.name.as_bytes(), policy)
                                .or_else(|err| {
                                    // NO_XDEV also refuses the initial jump to / in an absolute
                                    // symlink. Start that lookup at / and keep the same fence.
                                    if err != rustix::io::Errno::XDEV
                                        || policy != namespace::Observation::Listing
                                    {
                                        return Err(err);
                                    }
                                    let dst = rustix::fs::readlinkat(
                                        &directory,
                                        entry.name.as_bytes(),
                                        Vec::new(),
                                    )?;
                                    let Some(relative) = dst.as_bytes().strip_prefix(b"/") else {
                                        return Err(err);
                                    };
                                    let root = namespace::absolute(
                                        b"/",
                                        libc::O_PATH | libc::O_DIRECTORY,
                                        0,
                                    )
                                    .map_err(|error| {
                                        rustix::io::Errno::from_io_error(&error)
                                            .unwrap_or(rustix::io::Errno::IO)
                                    })?;
                                    // Repeated leading slashes are equivalent on Linux. A second
                                    // slash must not turn a dirfd lookup back into an absolute one.
                                    let relative = &relative
                                        [relative.iter().take_while(|&&b| b == b'/').count()..];
                                    if relative.is_empty() {
                                        return Ok(root);
                                    }
                                    namespace::confined(
                                        &root,
                                        relative,
                                        OFlags::PATH,
                                        Mode::empty(),
                                        ResolveFlags::NO_XDEV,
                                    )
                                })
                                .is_err_and(|e| {
                                    matches!(
                                        e,
                                        rustix::io::Errno::NOENT
                                            | rustix::io::Errno::NOTDIR
                                            | rustix::io::Errno::LOOP
                                    )
                                });
                    }
                }
                keep
            };
            for (entry, visible) in chunk.into_iter().zip(keep) {
                if !visible {
                    continue;
                }
                entries.push(entry);
                if entries.len() == options.batch_max {
                    observe(ListStep::Batch);
                    context.check()?;
                    send(Ok(DirectoryBatch::new(
                        context.generation,
                        std::mem::replace(&mut entries, Vec::with_capacity(options.batch_max)),
                        false,
                    )))?;
                }
            }
        }
        if count == 0 {
            break;
        }
    }
    context.blocking_copy_step()?;
    observe(ListStep::End);
    context.check()?;
    send(Ok(DirectoryBatch::new(context.generation, entries, true)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_dirent_uses_nofollow_stat_even_without_eager_metadata()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let directory = std::fs::File::open(root.path())?;
        let _socket = std::os::unix::net::UnixListener::bind(root.path().join("socket"))?;
        std::fs::write(root.path().join("regular"), b"abc")?;
        std::fs::create_dir(root.path().join("folder"))?;
        std::os::unix::fs::symlink("absent", root.path().join("link"))?;
        let mut options = ListOptions::default();
        options.stat_all = false;
        let uri = Uri::from_absolute_bytes(root.path().as_os_str().as_bytes())?;
        let context = OpContext::new(hics_fm_core::DirGeneration(1));
        for (name, kind) in [
            ("socket", EntryKind::Special),
            ("regular", EntryKind::File),
            ("folder", EntryKind::Directory),
            ("link", EntryKind::Symlink),
            ("missing", EntryKind::Unknown),
        ] {
            let mut entry = DirEntry::new(
                EntryId(1),
                EntryName::new(name.as_bytes().to_vec())?,
                sys::kind(libc::DT_UNKNOWN),
            );
            let present = observe_entries(
                &mut sys::stat_batch::Batch::default(),
                directory.as_raw_fd(),
                std::slice::from_mut(&mut entry),
                &uri,
                &options,
                None,
                &context,
            )?;
            let present = present[0];
            assert_eq!(present, name != "missing");
            assert_eq!(entry.kind, kind);
            assert_eq!(entry.local_identity.is_some(), present);
        }
        Ok(())
    }
}
