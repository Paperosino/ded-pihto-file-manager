//! Linux local backend: bounded getdents64 listing and descriptor-relative statx.
#![deny(rustdoc::broken_intra_doc_links)]

mod acl;
mod ancestry;
mod blocking;
mod copy;
mod handle;
pub use copy::batch_directory;
mod copy_metadata;
mod create_file;
mod directory_metadata;
mod hardlink;
mod inspection;
mod metadata;
pub use inspection::{FileInspection, FileRegion, inspect_file};
mod mkdir;
mod move_entry;
pub use move_entry::{MoveKind, MoveReceipt};
mod namespace;
mod permission_edit;
pub use permission_edit::set_selected_mode;
mod poll;
mod prepare;
mod rename;
mod retirement;
mod sync_directory;
pub use retirement::{
    PreparedRetirement, RetainedSourceAnchor, RetainedSourceRestore, RetirementClaim,
    RetirementDisposition, RetirementNode,
};
mod space;
mod space_mode;
mod symlink_copy;
pub mod trash;
pub mod trash_sizes;
mod watch;
pub use prepare::{PreparedFile, PreparedOpen};
use sys::xattr_fd;
pub use watch::initialize_watch_budget;
mod sys;
pub use sys::removal::remove_checked;
pub use sys::{inotify, linux, sealed};

use std::{
    ffi::OsStr,
    fs::OpenOptions,
    os::{
        fd::AsRawFd,
        unix::{ffi::OsStrExt, fs::OpenOptionsExt},
    },
};

use hics_fm_core::{EntryId, EntryName, Uri};
use hics_fm_vfs::{
    DirEntry, DirStream, DirectoryBatch, EntryKind, ListOptions, OpContext, VfsBackend, VfsError,
};
use tokio::sync::mpsc;

/// Local filesystem listing backend. All blocking filesystem work lives in spawn_blocking.
#[derive(Debug, Default)]
pub struct LocalBackend;

impl VfsBackend for LocalBackend {
    fn set_mode_checked(
        &self,
        uri: &Uri,
        expected: hics_fm_vfs::LocalIdentity,
        previous: u32,
        mode: u32,
        keep_special: bool,
        context: OpContext,
    ) -> hics_fm_vfs::PermissionRequest {
        Box::pin(permission_edit::set_guarded_mode(
            uri.clone(),
            expected,
            Some(previous),
            mode,
            keep_special,
            context,
        ))
    }
    fn open_read(&self, uri: &Uri, cx: OpContext) -> hics_fm_vfs::OpenRequest {
        handle::open(uri.clone(), cx)
    }
    fn watcher(&self) -> Option<&dyn hics_fm_vfs::Watcher> {
        Some(self)
    }

    fn sync_directory(
        &self,
        directory: &Uri,
        expected: hics_fm_vfs::LocalIdentity,
        context: OpContext,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), VfsError>> + Send>> {
        sync_directory::sync(directory.clone(), expected, context)
    }

    fn check_tree_destination(
        &self,
        directory: &Uri,
        expected: hics_fm_vfs::LocalIdentity,
        source_directories: Vec<hics_fm_vfs::LocalIdentity>,
        context: OpContext,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), VfsError>> + Send>> {
        ancestry::check(directory.clone(), expected, source_directories, context)
    }

    fn filesystem_space(
        &self,
        directory: &Uri,
        context: OpContext,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<Output = Result<hics_fm_vfs::FilesystemSpace, VfsError>> + Send,
        >,
    > {
        space::query(directory.clone(), context)
    }

    fn copy_file(
        &self,
        from: &Uri,
        to: &Uri,
        options: hics_fm_vfs::CopyFileOptions,
        context: OpContext,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<hics_fm_vfs::CopyReceipt, VfsError>> + Send>,
    > {
        copy::copy(from.clone(), to.clone(), options, context)
    }

    fn rename(
        &self,
        from: &Uri,
        to: &Uri,
        flags: hics_fm_vfs::RenameFlags,
        context: OpContext,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), VfsError>> + Send>> {
        rename::rename(from.clone(), to.clone(), flags, context)
    }

    fn trash_checked(
        &self,
        source: &Uri,
        expected: hics_fm_vfs::LocalIdentity,
        context: OpContext,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<hics_fm_vfs::TrashReceipt, VfsError>> + Send>,
    > {
        let source = source.clone();
        blocking::run_mutation(context, move |cx| {
            use std::os::unix::ffi::OsStrExt;
            let path = std::path::Path::new(std::ffi::OsStr::from_bytes(source.local_bytes()));
            let outcome = trash::trash_with_context(path, expected, cx)?;
            Uri::from_absolute_bytes(outcome.trashed.as_os_str().as_bytes())
                .map(|payload| hics_fm_vfs::TrashReceipt { payload, anchors: outcome.anchors })
                .map_err(|error| VfsError::Published {
                    uri: source,
                    source: std::io::Error::other(error),
                })
        })
    }

    fn resolve_trashed(
        &self,
        payload: &Uri,
        original: &Uri,
        info: hics_fm_vfs::LocalIdentity,
        context: OpContext,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<hics_fm_vfs::TrashEntry, VfsError>> + Send>,
    > {
        let payload = payload.clone();
        let original = original.clone();
        blocking::run(context.child(), move || {
            use std::os::unix::ffi::OsStrExt;
            context.check()?;
            let path = std::path::Path::new(std::ffi::OsStr::from_bytes(payload.local_bytes()));
            for location in trash::discover_all() {
                if path.parent() != Some(location.root.join("files").as_path()) {
                    continue;
                }
                let (entries, _) = trash::list(&location)?;
                for entry in entries {
                    context.check()?;
                    if entry.object_path != path
                        || entry.original.as_os_str().as_bytes() != original.local_bytes()
                    {
                        continue;
                    }
                    let meta = sys::stat_at(
                        libc::AT_FDCWD,
                        entry.info_path.as_os_str().as_bytes(),
                        hics_fm_vfs::Follow::NoFollow,
                        hics_fm_vfs::StatSync::Refresh,
                    )
                    .map_err(|e| VfsError::from_io(e, &payload))?;
                    if meta.local_identity.is_some_and(|id| info.matches_observation(id)) {
                        return Ok(entry);
                    }
                }
            }
            Err(VfsError::SourceChanged { uri: payload })
        })
    }

    fn restore_trash_checked(
        &self,
        entry: hics_fm_vfs::TrashEntry,
        target: &Uri,
        expected: hics_fm_vfs::LocalIdentity,
        context: OpContext,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), VfsError>> + Send>> {
        let target = target.clone();
        blocking::run_mutation(context, move |cx| {
            use std::os::unix::ffi::OsStrExt;
            let destination =
                std::path::Path::new(std::ffi::OsStr::from_bytes(target.local_bytes()));
            trash::restore_observed(&entry, destination, Some((expected, cx)))
        })
    }

    fn purge_trash_checked(
        &self,
        entry: hics_fm_vfs::TrashEntry,
        expected: hics_fm_vfs::LocalIdentity,
        context: OpContext,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), VfsError>> + Send>> {
        blocking::run_mutation(context, move |cx| {
            cx.check()?;
            trash::purge_checked(&entry, Some(expected))
        })
    }

    fn unlink_checked(
        &self,
        uri: &Uri,
        expected: hics_fm_vfs::LocalIdentity,
        context: OpContext,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), VfsError>> + Send>> {
        let uri = uri.clone();
        blocking::run_mutation(context, move |context| remove_checked(&uri, expected, context))
    }

    fn mkdir(
        &self,
        uri: &Uri,
        mode: u32,
        context: OpContext,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), VfsError>> + Send>> {
        mkdir::create(uri.clone(), mode, context)
    }

    fn copy_symlink(
        &self,
        from: &Uri,
        to: &Uri,
        options: hics_fm_vfs::SymlinkCopyOptions,
        context: OpContext,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<Output = Result<hics_fm_vfs::SymlinkCopyReceipt, VfsError>>
                + Send,
        >,
    > {
        symlink_copy::copy(from.clone(), to.clone(), options, context)
    }

    fn set_directory_metadata(
        &self,
        from: &Uri,
        to: &Uri,
        options: hics_fm_vfs::DirectoryMetadataOptions,
        context: OpContext,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<
                    Output = Result<hics_fm_vfs::DirectoryMetadataReceipt, VfsError>,
                > + Send,
        >,
    > {
        directory_metadata::apply(from.clone(), to.clone(), options, context)
    }

    fn hard_link(
        &self,
        from: &Uri,
        to: &Uri,
        expected_source: hics_fm_vfs::LocalIdentity,
        expected_parent: hics_fm_vfs::LocalIdentity,
        context: OpContext,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<hics_fm_vfs::LocalIdentity, VfsError>> + Send>,
    > {
        hardlink::create(from.clone(), to.clone(), expected_source, expected_parent, context)
    }

    fn mkdir_checked(
        &self,
        uri: &Uri,
        mode: u32,
        expected_parent: hics_fm_vfs::LocalIdentity,
        context: OpContext,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<hics_fm_vfs::LocalIdentity, VfsError>> + Send>,
    > {
        mkdir::create_checked(uri.clone(), mode, expected_parent, context)
    }

    fn create_file_checked(
        &self,
        uri: &Uri,
        mode: u32,
        expected_parent: hics_fm_vfs::LocalIdentity,
        context: OpContext,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<hics_fm_vfs::LocalIdentity, VfsError>> + Send>,
    > {
        create_file::create(uri.clone(), mode, expected_parent, context)
    }

    fn stat(
        &self,
        uri: &Uri,
        follow: hics_fm_vfs::Follow,
        sync: hics_fm_vfs::StatSync,
        context: OpContext,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<hics_fm_vfs::StatxLike, VfsError>> + Send>,
    > {
        metadata::stat(uri.clone(), follow, sync, context)
    }

    fn set_mode(
        &self,
        uri: &Uri,
        mode: u32,
        keep_special_bits: bool,
        context: OpContext,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<Output = Result<hics_fm_vfs::PermissionChange, VfsError>>
                + Send,
        >,
    > {
        permission_edit::set_mode(uri.clone(), mode, keep_special_bits, context)
    }

    fn list(
        &self,
        uri: &Uri,
        options: ListOptions,
        context: OpContext,
    ) -> Result<DirStream, VfsError> {
        start_listing(uri, options, context, None)
    }
}
fn start_listing(
    uri: &Uri,
    options: ListOptions,
    context: OpContext,
    maintenance: Option<hics_fm_vfs::mounts::Maintenance>,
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
        if let Err(error) = list_directory(&uri, &options, &context, &send, maintenance.as_ref()) {
            let _ = send(Err(error));
        }
    });
    Ok(DirStream::new(receiver, stream_context, worker).with_admission(slot))
}

/// A child URI from a parent and an entry name.
fn join_child(parent: &Uri, entry: &DirEntry) -> Result<Uri, VfsError> {
    let mut bytes = parent.local_bytes().to_vec();
    if !bytes.ends_with(b"/") {
        bytes.push(b'/');
    }
    bytes.extend_from_slice(entry.name.as_bytes());
    Uri::from_absolute_bytes(&bytes).map_err(|error| VfsError::InvalidInput(error.to_string()))
}

// A vanished leaf is skipped without losing the rest of this batch.
fn populate_listing_metadata(
    fd: std::os::fd::RawFd,
    entry: &mut DirEntry,
    uri: &Uri,
    options: &ListOptions,
    maintenance: Option<&hics_fm_vfs::mounts::Maintenance>,
    context: &OpContext,
) -> Result<bool, VfsError> {
    if options.stat_all || entry.kind == EntryKind::Unknown {
        if let Some(scan) = maintenance {
            scan.checkpoint(context)?;
        }
        // REQ-META-036: a row needs the basic statistics and nothing else; birth
        // time and mount id are asked for only on the lazy path that compares them.
        match sys::stat_listing_at(fd, entry.name.as_bytes(), options.stat_sync) {
            Ok(meta) => {
                if meta.kind != EntryKind::Unknown {
                    entry.kind = meta.kind;
                }
                entry.size = meta.size;
                entry.uid = meta.uid;
                entry.gid = meta.gid;
                entry.nlink = meta.nlink;
                // REQ-META-004: the allocated size is what a sparse file actually
                // occupies; the logical size alone overstates it by the size of
                // every hole.
                entry.allocated = meta.blocks.and_then(|blocks| blocks.checked_mul(512));
                entry.modified = meta.mtime;
                entry.local_identity = meta.local_identity;
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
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
    }
    Ok(true)
}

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
        let present = populate_listing_metadata(
            directory.as_raw_fd(),
            &mut entry,
            &uri,
            &options,
            None,
            &context,
        )?;
        assert_eq!(present, name != "missing");
        assert_eq!(entry.kind, kind);
        assert_eq!(entry.local_identity.is_some(), present);
    }
    Ok(())
}

fn list_directory(
    uri: &Uri,
    options: &ListOptions,
    context: &OpContext,
    send: &impl Fn(Result<DirectoryBatch, VfsError>) -> Result<(), VfsError>,
    maintenance: Option<&hics_fm_vfs::mounts::Maintenance>,
) -> Result<(), VfsError> {
    context.blocking_copy_step()?;
    if let Some(scan) = maintenance {
        scan.checkpoint(context)?;
    }
    // A trailing slash can force symlink resolution before O_NOFOLLOW takes effect.
    // Preserve ordinary navigation spelling; guarded opens use the actual leaf component.
    let path = uri.local_bytes();
    let path = if options.expected_directory.is_some() {
        let end = path.iter().rposition(|byte| *byte != b'/').map_or(1, |at| at + 1);
        &path[..end]
    } else {
        path
    };
    let directory = OpenOptions::new()
        .read(true)
        .custom_flags(
            libc::O_DIRECTORY
                | libc::O_CLOEXEC
                | if options.expected_directory.is_some() { libc::O_NOFOLLOW } else { 0 },
        )
        .open(OsStr::from_bytes(path))
        .map_err(|error| VfsError::from_io(error, uri))?;
    let fd = directory.as_raw_fd();
    if let Some(expected) = options.expected_directory {
        let actual =
            sys::stat_at(fd, b".", hics_fm_vfs::Follow::NoFollow, hics_fm_vfs::StatSync::Refresh)
                .map_err(|error| VfsError::from_io(error, uri))?;
        if actual.kind != EntryKind::Directory
            || !actual.local_identity.is_some_and(|id| expected.matches_observation(id))
        {
            return Err(VfsError::SourceChanged { uri: uri.clone() });
        }
    }
    let mut buffer = vec![0_u8; options.dirent_buffer_kib * 1024];
    let mut entries = Vec::with_capacity(options.batch_max);
    let mut next_id = 0_u64;
    loop {
        context.blocking_copy_step()?;
        if let Some(scan) = maintenance {
            scan.checkpoint(context)?;
        }
        let count =
            sys::read_directory(fd, &mut buffer).map_err(|error| VfsError::from_io(error, uri))?;
        if count == 0 {
            break;
        }
        let records =
            sys::decode_records(buffer.get(..count).ok_or_else(|| {
                VfsError::InvalidInput("invalid directory buffer length".into())
            })?)?;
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
            let mut entry = DirEntry::new(EntryId(next_id), name, sys::kind(raw_type));
            if !populate_listing_metadata(fd, &mut entry, uri, options, maintenance, context)? {
                continue;
            }
            entries.push(entry);
            if entries.len() == options.batch_max {
                send(Ok(DirectoryBatch::new(
                    context.generation,
                    std::mem::replace(&mut entries, Vec::with_capacity(options.batch_max)),
                    false,
                )))?;
            }
        }
    }
    context.blocking_copy_step()?;
    send(Ok(DirectoryBatch::new(context.generation, entries, true)))
}

impl LocalBackend {
    /// Count the entries of a directory (REQ-META-028).
    ///
    /// Counting reads the directory, so it runs on the blocking pool with the caller's
    /// cancellation and deadline: a directory of a hundred thousand entries must stay
    /// interruptible rather than freezing the interface it is meant to describe.
    pub fn count_entries(
        &self,
        uri: &Uri,
        context: OpContext,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<u64, VfsError>> + Send + '_>>
    {
        let uri = uri.clone();
        Box::pin(async move {
            let mut options = ListOptions::default();
            options.include_hidden = true;
            options.stat_all = false;
            let gate = hics_fm_vfs::mounts::listing_mount(&uri)
                .await
                .map(|(_, id)| hics_fm_vfs::mounts::Maintenance::for_mount(id));
            if let Some(scan) = &gate {
                scan.wait(&context).await?;
            }
            let mut stream = start_listing(&uri, options, context.clone(), gate)?;
            let mut total = 0u64;
            while let Some(batch) = stream.next().await {
                let batch = batch?;
                context.check()?;
                total = total.saturating_add(batch.entries.len() as u64);
            }
            stream.close().await.map_err(|error| VfsError::InvalidInput(error.to_string()))?;
            Ok(total)
        })
    }

    /// The extended access ACL of one entry (REQ-META-118).
    ///
    /// One attribute read on the blocking pool, through a descriptor rather than the path,
    /// so it stays correct when the name is replaced while the properties panel is open.
    pub fn access_acl(
        &self,
        uri: &Uri,
        context: OpContext,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<Output = Result<hics_fm_vfs::AclSnapshot, VfsError>>
                + Send
                + '_,
        >,
    > {
        metadata::access_acl(uri.clone(), context)
    }

    /// Measure a directory tree's occupied size (REQ-META-029/030).
    ///
    /// The walk descends with the caller's cancellation checked at every directory, counts
    /// each `(device, inode)` once — a hard link elsewhere in the tree must not inflate the
    /// total — and never follows a symlink, because following one could walk outside the
    /// tree and attribute someone else's data to this folder.
    pub fn directory_size(
        &self,
        uri: &Uri,
        context: OpContext,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<Output = Result<hics_fm_core::SizeTally, VfsError>> + Send + '_,
        >,
    > {
        let uri = uri.clone();
        Box::pin(async move {
            context.check()?;
            let plan = hics_fm_vfs::mounts::MountPlan::load().await;
            let mut tally = hics_fm_core::SizeTally::default();
            let root = LocalBackend
                .stat(
                    &uri,
                    hics_fm_vfs::Follow::NoFollow,
                    hics_fm_vfs::StatSync::Refresh,
                    context.child(),
                )
                .await?;
            let root_id =
                root.local_identity.ok_or_else(|| VfsError::SourceChanged { uri: uri.clone() })?;
            let mut visited = std::collections::HashSet::from([(
                root_id.device_major,
                root_id.device_minor,
                root_id.inode,
            )]);
            let mut pending = vec![(uri, root_id)];
            while let Some((directory, expected)) = pending.pop() {
                context.check()?;
                let mut options = ListOptions::default();
                options.include_hidden = true;
                options.expected_directory = Some(expected);
                options.stat_all = true;
                let gate = plan
                    .lookup(&directory)
                    .map(|(_, id)| hics_fm_vfs::mounts::Maintenance::for_mount(id));
                if let Some(scan) = &gate {
                    scan.wait(&context).await?;
                }
                let mut stream = start_listing(&directory, options, context.clone(), gate)?;
                while let Some(batch) = stream.next().await {
                    let batch = batch?;
                    for entry in &batch.entries {
                        context.check()?;
                        let id = entry
                            .local_identity
                            .ok_or_else(|| VfsError::SourceChanged { uri: directory.clone() })?;
                        let identity = (
                            (u64::from(id.device_major) << 32) | u64::from(id.device_minor),
                            id.inode,
                        );
                        let (Some(allocated), Some(logical)) = (entry.allocated, entry.size) else {
                            return Err(VfsError::InvalidInput("missing size metadata".into()));
                        };
                        tally.add(Some(identity), allocated, logical);
                        if entry.kind == EntryKind::Directory
                            && visited.insert((id.device_major, id.device_minor, id.inode))
                        {
                            pending.push((join_child(&directory, entry)?, id));
                        }
                    }
                }
                stream.close().await.map_err(|error| VfsError::InvalidInput(error.to_string()))?;
            }
            Ok(tally)
        })
    }

    /// Prepare a stable local file descriptor or identify a directory on the bounded I/O pool.
    /// This follows symlinks but never executes their target.
    pub fn prepare_open(
        &self,
        uri: &Uri,
        context: OpContext,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<PreparedOpen, VfsError>> + Send>>
    {
        let uri = uri.clone();
        blocking::run(context, move || prepare::open(&uri))
    }
}

// A single producer builds the next batch while one waits in the channel.
// A second buffered slot would allow three batches ahead of the consumer.
fn listing_channel<T>() -> (mpsc::Sender<T>, mpsc::Receiver<T>) {
    mpsc::channel(1)
}

#[tokio::test]
async fn prefetch_includes_the_producer_batch() -> Result<(), Box<dyn std::error::Error>> {
    let (sender, mut receiver) = listing_channel();
    sender.try_send(1)?;
    let second = sender.try_send(2);
    assert!(
        matches!(second, Err(mpsc::error::TrySendError::Full(2))),
        "second send to a full channel must return item 2 as Full, got {second:?}"
    );
    assert_eq!(receiver.recv().await, Some(1));
    sender.try_send(2)?;
    receiver.close();
    assert_eq!(sender.send(3).await.map_err(|e| e.0), Err(3));
    Ok(())
}
