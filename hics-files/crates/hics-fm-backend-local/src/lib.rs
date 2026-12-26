//! Linux local backend: bounded getdents64 listing and descriptor-relative statx.
#![deny(rustdoc::broken_intra_doc_links)]

mod acl;
mod acl_edit;
mod ancestry;
mod mime;
mod thumbnail_io;
mod thumbnails;
pub use mime::{
    MimeCache, ObjectKind, SNIFF_LIMIT, matches_glob as matches_mime_glob, mime_by_name,
    resolve as resolve_mime, resolve_path as mime_for_path, search_paths as mime_search_paths,
    text_or_binary,
};
pub use thumbnails::{
    CacheError, FailPolicy, IncidentLog, PrivateThumbnailSession, SizeClass, Skip, ThumbnailCache,
    ThumbnailMeta, WriteOutcome, annotate_thumbnail, is_stale, parse_metadata, runtime_metadata,
    should_write,
};
mod batch_access;
pub use batch_access::{batch_readable, readable_copy_window};
mod blocking;
mod capabilities;
mod copy;
mod copy_stream;
mod handle;
pub use copy::batch_directory;
mod checksum;
mod copy_metadata;
mod create_file;
mod directory_metadata;
mod hardlink;
pub use checksum::checksum_crc32c;
pub use hardlink::same_link_volume;
mod inspection;
mod metadata;
pub use acl_edit::PosixAcl;
pub use capabilities::{CapabilityInspection, CapabilitySet};
pub mod volume;
pub use inspection::{FileInspection, FileRegion, inspect_file};
mod mkdir;
mod move_entry;
pub use move_entry::{MoveKind, MoveReceipt};
mod name_policy;
pub use name_policy::NamePolicy;
mod namespace;
mod permission_edit;
pub use permission_edit::set_selected_mode;
#[cfg(test)]
mod cancellation_matrix;
mod poll;
mod prepare;
#[cfg(test)]
mod protected_tests;
mod rename;
mod retirement;
mod sync_directory;
pub use retirement::{
    PreparedRetirement, RetainedSourceAnchor, RetainedSourcePurge, RetainedSourceRestore,
    RetirementClaim, RetirementDisposition, RetirementNode,
};
mod space;
mod space_mode;
mod symlink_copy;
pub mod trash;
mod trash_common;
pub mod trash_sizes;
mod watch;
pub use prepare::{PreparedFile, PreparedOpen};
use sys::xattr_fd;
pub use watch::initialize_watch_budget;
mod listing_volume;
mod sys;
pub use sys::fatal::install_native_report;
pub use sys::launch::spawn_desktop;
pub use sys::removal::remove_checked;
pub use sys::{inotify, linux, sealed};
/// Register the Linux syscall provider before the first VFS snapshot. No I/O here.
pub fn install_mount_reader() {
    hics_fm_vfs::mounts::install_reader(sys::mount_table::enumerate);
}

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
    fn capabilities(&self) -> &'static [hics_fm_vfs::Capability] {
        use hics_fm_vfs::Capability as C;
        &[
            C::Stat,
            C::List,
            C::Read,
            C::Watch,
            C::Mode,
            C::Acl,
            C::DirectorySync,
            C::TreeCheck,
            C::Space,
            C::Copy,
            C::RenameNoReplace,
            C::Trash,
            C::RemoveEmpty,
            C::Unlink,
            C::Mkdir,
            C::SymlinkCopy,
            C::DirectoryMetadata,
            C::HardLink,
            C::Create,
            C::CopyXattrs,
            C::SparseCopy,
        ]
    }

    fn set_mode_checked(
        &self,
        uri: &Uri,
        expected: hics_fm_vfs::LocalIdentity,
        previous: u32,
        mode: u32,
        keep_special: bool,
        context: OpContext,
    ) -> hics_fm_vfs::PermissionRequest {
        {
            let future = {
                Box::pin(permission_edit::set_guarded_mode(
                    uri.clone(),
                    expected,
                    Some(previous),
                    mode,
                    keep_special,
                    context,
                ))
            };
            hics_fm_vfs::telemetry::ListingScheme::File
                .measure_request(hics_fm_vfs::telemetry::RequestOperation::SetModeChecked, future)
        }
    }
    fn set_acl_checked(
        &self,
        uri: &Uri,
        expected: hics_fm_vfs::LocalIdentity,
        kind: hics_fm_vfs::AclKind,
        previous: Vec<hics_fm_vfs::AclEntry>,
        entries: Vec<hics_fm_vfs::AclEntry>,
        context: OpContext,
    ) -> hics_fm_vfs::AclRequest {
        {
            let future = {
                Box::pin(acl_edit::set_acl_checked(
                    uri.clone(),
                    expected,
                    kind,
                    previous,
                    entries,
                    context,
                ))
            };
            hics_fm_vfs::telemetry::ListingScheme::File
                .measure_request(hics_fm_vfs::telemetry::RequestOperation::SetAclChecked, future)
        }
    }
    fn open_read(&self, uri: &Uri, cx: OpContext) -> hics_fm_vfs::OpenRequest {
        hics_fm_vfs::telemetry::ListingScheme::File.measure_request(
            hics_fm_vfs::telemetry::RequestOperation::OpenRead,
            handle::open(uri.clone(), cx),
        )
    }
    fn watcher(&self) -> Option<&dyn hics_fm_vfs::Watcher> {
        Some(self)
    }

    fn sync_directory(
        &self,
        directory: &Uri,
        expected: hics_fm_vfs::LocalIdentity,
        context: OpContext,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), VfsError>> + Send + Sync>>
    {
        {
            let future = { sync_directory::sync(directory.clone(), expected, context) };
            hics_fm_vfs::telemetry::ListingScheme::File
                .measure_request(hics_fm_vfs::telemetry::RequestOperation::SyncDirectory, future)
        }
    }

    fn check_tree_destination(
        &self,
        directory: &Uri,
        expected: hics_fm_vfs::LocalIdentity,
        source_directories: Vec<hics_fm_vfs::LocalIdentity>,
        context: OpContext,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), VfsError>> + Send + Sync>>
    {
        {
            let future =
                { ancestry::check(directory.clone(), expected, source_directories, context) };
            hics_fm_vfs::telemetry::ListingScheme::File.measure_request(
                hics_fm_vfs::telemetry::RequestOperation::CheckTreeDestination,
                future,
            )
        }
    }

    fn filesystem_space(
        &self,
        directory: &Uri,
        context: OpContext,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<Output = Result<hics_fm_vfs::FilesystemSpace, VfsError>>
                + Send
                + Sync,
        >,
    > {
        hics_fm_vfs::telemetry::ListingScheme::File.measure_request(
            hics_fm_vfs::telemetry::RequestOperation::FilesystemSpace,
            space::query(directory.clone(), context),
        )
    }

    fn copy_file(
        &self,
        from: &Uri,
        to: &Uri,
        options: hics_fm_vfs::CopyFileOptions,
        context: OpContext,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<Output = Result<hics_fm_vfs::CopyReceipt, VfsError>>
                + Send
                + Sync,
        >,
    > {
        hics_fm_vfs::telemetry::ListingScheme::File.measure_request(
            hics_fm_vfs::telemetry::RequestOperation::CopyFile,
            copy::copy(from.clone(), to.clone(), options, context),
        )
    }

    fn rename(
        &self,
        from: &Uri,
        to: &Uri,
        flags: hics_fm_vfs::RenameFlags,
        context: OpContext,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), VfsError>> + Send + Sync>>
    {
        hics_fm_vfs::telemetry::ListingScheme::File.measure_request(
            hics_fm_vfs::telemetry::RequestOperation::Rename,
            rename::rename(from.clone(), to.clone(), flags, context),
        )
    }

    fn trash_checked(
        &self,
        source: &Uri,
        expected: hics_fm_vfs::LocalIdentity,
        context: OpContext,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<Output = Result<hics_fm_vfs::TrashReceipt, VfsError>>
                + Send
                + Sync,
        >,
    > {
        {
            let future = {
                let source = source.clone();
                blocking::run_mutation(context, move |cx| {
                    use std::os::unix::ffi::OsStrExt;
                    let path =
                        std::path::Path::new(std::ffi::OsStr::from_bytes(source.local_bytes()));
                    let outcome = trash::trash_with_context(path, expected, cx)?;
                    Uri::from_absolute_bytes(outcome.trashed.as_os_str().as_bytes())
                        .map(|payload| hics_fm_vfs::TrashReceipt {
                            payload,
                            anchors: outcome.anchors,
                        })
                        .map_err(|error| VfsError::Published {
                            uri: source,
                            source: std::io::Error::other(error),
                        })
                })
            };
            hics_fm_vfs::telemetry::ListingScheme::File
                .measure_request(hics_fm_vfs::telemetry::RequestOperation::TrashChecked, future)
        }
    }

    fn resolve_trashed(
        &self,
        payload: &Uri,
        original: &Uri,
        info: hics_fm_vfs::LocalIdentity,
        context: OpContext,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<Output = Result<hics_fm_vfs::TrashEntry, VfsError>>
                + Send
                + Sync,
        >,
    > {
        {
            let future = {
                let payload = payload.clone();
                let original = original.clone();
                blocking::run(context.child(), move || {
                    use std::os::unix::ffi::OsStrExt;
                    context.check()?;
                    let path =
                        std::path::Path::new(std::ffi::OsStr::from_bytes(payload.local_bytes()));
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
            };
            hics_fm_vfs::telemetry::ListingScheme::File
                .measure_request(hics_fm_vfs::telemetry::RequestOperation::ResolveTrashed, future)
        }
    }

    fn restore_trash_checked(
        &self,
        entry: hics_fm_vfs::TrashEntry,
        target: &Uri,
        expected: hics_fm_vfs::LocalIdentity,
        context: OpContext,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), VfsError>> + Send + Sync>>
    {
        {
            let future = {
                let target = target.clone();
                blocking::run_mutation(context, move |cx| {
                    use std::os::unix::ffi::OsStrExt;
                    let destination =
                        std::path::Path::new(std::ffi::OsStr::from_bytes(target.local_bytes()));
                    trash::restore_observed(&entry, destination, Some((expected, cx)))
                })
            };
            hics_fm_vfs::telemetry::ListingScheme::File.measure_request(
                hics_fm_vfs::telemetry::RequestOperation::RestoreTrashChecked,
                future,
            )
        }
    }

    fn purge_trash_checked(
        &self,
        entry: hics_fm_vfs::TrashEntry,
        expected: hics_fm_vfs::LocalIdentity,
        context: OpContext,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), VfsError>> + Send + Sync>>
    {
        {
            let future = {
                blocking::run_mutation(context, move |cx| {
                    cx.check()?;
                    trash::purge_checked(&entry, Some(expected))
                })
            };
            hics_fm_vfs::telemetry::ListingScheme::File.measure_request(
                hics_fm_vfs::telemetry::RequestOperation::PurgeTrashChecked,
                future,
            )
        }
    }

    fn rmdir_checked(
        &self,
        uri: &Uri,
        expected: hics_fm_vfs::LocalIdentity,
        context: OpContext,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), VfsError>> + Send + Sync>>
    {
        {
            let future = {
                let uri = uri.clone();
                blocking::run_mutation(context, move |context| {
                    sys::removal::remove_empty(&uri, expected, context)
                })
            };
            hics_fm_vfs::telemetry::ListingScheme::File
                .measure_request(hics_fm_vfs::telemetry::RequestOperation::RmdirChecked, future)
        }
    }

    fn unlink_checked(
        &self,
        uri: &Uri,
        expected: hics_fm_vfs::LocalIdentity,
        context: OpContext,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), VfsError>> + Send + Sync>>
    {
        {
            let future = {
                let uri = uri.clone();
                blocking::run_mutation(context, move |context| {
                    remove_checked(&uri, expected, context)
                })
            };
            hics_fm_vfs::telemetry::ListingScheme::File
                .measure_request(hics_fm_vfs::telemetry::RequestOperation::UnlinkChecked, future)
        }
    }

    fn mkdir(
        &self,
        uri: &Uri,
        mode: u32,
        context: OpContext,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), VfsError>> + Send + Sync>>
    {
        {
            let future = { mkdir::create(uri.clone(), mode, context) };
            hics_fm_vfs::telemetry::ListingScheme::File
                .measure_request(hics_fm_vfs::telemetry::RequestOperation::Mkdir, future)
        }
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
                + Send
                + Sync,
        >,
    > {
        {
            let future = { symlink_copy::copy(from.clone(), to.clone(), options, context) };
            hics_fm_vfs::telemetry::ListingScheme::File
                .measure_request(hics_fm_vfs::telemetry::RequestOperation::CopySymlink, future)
        }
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
                > + Send
                + Sync,
        >,
    > {
        {
            let future = { directory_metadata::apply(from.clone(), to.clone(), options, context) };
            hics_fm_vfs::telemetry::ListingScheme::File.measure_request(
                hics_fm_vfs::telemetry::RequestOperation::SetDirectoryMetadata,
                future,
            )
        }
    }

    fn hard_link(
        &self,
        from: &Uri,
        to: &Uri,
        expected_source: hics_fm_vfs::LocalIdentity,
        expected_parent: hics_fm_vfs::LocalIdentity,
        context: OpContext,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<Output = Result<hics_fm_vfs::LocalIdentity, VfsError>>
                + Send
                + Sync,
        >,
    > {
        {
            let future = {
                hardlink::create(
                    from.clone(),
                    to.clone(),
                    expected_source,
                    expected_parent,
                    context,
                )
            };
            hics_fm_vfs::telemetry::ListingScheme::File
                .measure_request(hics_fm_vfs::telemetry::RequestOperation::HardLink, future)
        }
    }

    fn mkdir_checked(
        &self,
        uri: &Uri,
        mode: u32,
        expected_parent: hics_fm_vfs::LocalIdentity,
        context: OpContext,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<Output = Result<hics_fm_vfs::LocalIdentity, VfsError>>
                + Send
                + Sync,
        >,
    > {
        {
            let future = { mkdir::create_checked(uri.clone(), mode, expected_parent, context) };
            hics_fm_vfs::telemetry::ListingScheme::File
                .measure_request(hics_fm_vfs::telemetry::RequestOperation::MkdirChecked, future)
        }
    }

    fn create_file_checked(
        &self,
        uri: &Uri,
        mode: u32,
        expected_parent: hics_fm_vfs::LocalIdentity,
        context: OpContext,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<Output = Result<hics_fm_vfs::LocalIdentity, VfsError>>
                + Send
                + Sync,
        >,
    > {
        {
            let future = { create_file::create(uri.clone(), mode, expected_parent, context) };
            hics_fm_vfs::telemetry::ListingScheme::File.measure_request(
                hics_fm_vfs::telemetry::RequestOperation::CreateFileChecked,
                future,
            )
        }
    }

    fn stat_siblings(
        &self,
        uris: &[Uri],
        sync: hics_fm_vfs::StatSync,
        concurrency: usize,
        context: OpContext,
    ) -> Option<hics_fm_vfs::StatGroup> {
        metadata::siblings(uris, sync, concurrency, context).map(|future| {
            hics_fm_vfs::telemetry::ListingScheme::File
                .measure_request(hics_fm_vfs::telemetry::RequestOperation::StatSiblings, future)
        })
    }
    fn stat(
        &self,
        uri: &Uri,
        follow: hics_fm_vfs::Follow,
        sync: hics_fm_vfs::StatSync,
        context: OpContext,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<Output = Result<hics_fm_vfs::StatxLike, VfsError>>
                + Send
                + Sync,
        >,
    > {
        hics_fm_vfs::telemetry::ListingScheme::File.measure_request(
            hics_fm_vfs::telemetry::RequestOperation::Stat,
            metadata::stat(uri.clone(), follow, sync, context),
        )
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
                + Send
                + Sync,
        >,
    > {
        {
            let future =
                { permission_edit::set_mode(uri.clone(), mode, keep_special_bits, context) };
            hics_fm_vfs::telemetry::ListingScheme::File
                .measure_request(hics_fm_vfs::telemetry::RequestOperation::SetMode, future)
        }
    }

    fn list(
        &self,
        uri: &Uri,
        options: ListOptions,
        context: OpContext,
    ) -> Result<DirStream, VfsError> {
        hics_fm_vfs::telemetry::ListingScheme::File
            .measure(|| start_listing(uri, options, context, None, None))
    }
}
fn start_listing(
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
fn join_child(parent: &Uri, entry: &DirEntry) -> Result<Uri, VfsError> {
    let mut bytes = parent.local_bytes().to_vec();
    if !bytes.ends_with(b"/") {
        bytes.push(b'/');
    }
    bytes.extend_from_slice(entry.name.as_bytes());
    Uri::from_absolute_bytes(&bytes).map_err(|error| VfsError::InvalidInput(error.to_string()))
}

// A vanished leaf is skipped without losing the rest of this batch.
fn observe_entries(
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

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ListStep {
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

fn list_directory(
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
        &path[..end]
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
        OpenOptions::new()
            .read(true)
            .custom_flags(
                libc::O_PATH
                    | libc::O_DIRECTORY
                    | libc::O_CLOEXEC
                    | if options.expected_directory.is_some() { libc::O_NOFOLLOW } else { 0 },
            )
            .open(OsStr::from_bytes(path))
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
                        use rustix::fs::{Mode, OFlags, ResolveFlags, openat2};
                        entry.broken_link = namespace::retry_resolution(|| {
                            openat2(
                                &directory,
                                entry.name.as_bytes(),
                                OFlags::PATH | OFlags::CLOEXEC,
                                Mode::empty(),
                                ResolveFlags::NO_MAGICLINKS | ResolveFlags::NO_XDEV,
                            )
                        })
                        .or_else(|err| {
                            // NO_XDEV also refuses the initial jump to / in an absolute
                            // symlink. Start that lookup at / and keep the same fence.
                            if err != rustix::io::Errno::XDEV {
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
                            let root = rustix::fs::open(
                                "/",
                                OFlags::PATH | OFlags::CLOEXEC,
                                Mode::empty(),
                            )?;
                            if relative.is_empty() {
                                return Ok(root);
                            }
                            namespace::retry_resolution(|| {
                                openat2(
                                    &root,
                                    relative,
                                    OFlags::PATH | OFlags::CLOEXEC,
                                    Mode::empty(),
                                    ResolveFlags::NO_MAGICLINKS | ResolveFlags::NO_XDEV,
                                )
                            })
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
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<u64, VfsError>> + Send + Sync + '_>,
    > {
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
            let mut stream = start_listing(&uri, options, context.clone(), gate, None)?;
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
                + Sync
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
            dyn std::future::Future<Output = Result<hics_fm_core::SizeTally, VfsError>>
                + Send
                + Sync
                + '_,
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
                    hics_fm_vfs::StatSync::Cached,
                    context.child(),
                )
                .await?;
            let root_id =
                root.local_identity.ok_or_else(|| VfsError::SourceChanged { uri: uri.clone() })?;
            let root_uri = uri.clone();
            let anchor = blocking::run(context.child(), move || {
                let bytes = root_uri.local_bytes();
                let len = bytes.iter().rposition(|b| *b != b'/').map_or(1, |i| i + 1);
                let file = OpenOptions::new()
                    .read(true)
                    .custom_flags(libc::O_PATH | libc::O_DIRECTORY | libc::O_NOFOLLOW)
                    .open(OsStr::from_bytes(&bytes[..len]))
                    .map_err(|e| VfsError::from_io(e, &root_uri))?;
                Ok((std::sync::Arc::new(file), len))
            })
            .await?;
            let mount = root_id.mount_id.or(root.mnt_id);
            let mut visited = std::collections::HashSet::from([(mount, root_id.inode)]);
            let root_path = uri.clone();
            let mut pending = vec![(uri, root_id)];
            while let Some((directory, expected)) = pending.pop() {
                context.check()?;
                let mut options = ListOptions::default();
                options.include_hidden = true;
                options.expected_directory = Some(expected);
                options.persistent_identity = true;
                options.stat_all = true;
                let gate = plan
                    .lookup(&directory)
                    .map(|(_, id)| hics_fm_vfs::mounts::Maintenance::for_mount(id));
                if let Some(scan) = &gate {
                    scan.wait(&context).await?;
                }
                let mut stream = start_listing(
                    &directory,
                    options,
                    context.clone(),
                    gate,
                    Some(anchor.clone()),
                )?;
                while let Some(batch) = stream.next().await {
                    let batch = match batch {
                        Err(VfsError::Io { source, .. })
                            if source.raw_os_error() == Some(libc::EXDEV)
                                && directory != root_path =>
                        {
                            tally.skipped += 1;
                            break;
                        },
                        Err(VfsError::PermissionDenied { .. } | VfsError::NotFound { .. })
                            if directory != root_path =>
                        {
                            tally.skipped += 1;
                            break;
                        },
                        other => other?,
                    };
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
                            && visited.insert((id.mount_id.or(mount), id.inode))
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
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<PreparedOpen, VfsError>> + Send + Sync>,
    > {
        let uri = uri.clone();
        blocking::run(context, move || prepare::open(&uri, false))
    }

    /// FileChooser grants read access to a regular file. Reject a directory or
    /// substituted leaf symlink and never try a writable descriptor.
    pub fn prepare_external_file(
        &self,
        uri: &Uri,
        context: OpContext,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<PreparedOpen, VfsError>> + Send + Sync>,
    > {
        let uri = uri.clone();
        blocking::run(context, move || prepare::open(&uri, true))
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

#[test]
fn unknown_batch_uses_metadata_even_when_stat_all_is_off() -> Result<(), Box<dyn std::error::Error>>
{
    use std::os::unix::ffi::OsStrExt;
    let temp = tempfile::tempdir()?;
    let dir = std::fs::File::open(temp.path())?;
    let uri = Uri::from_absolute_bytes(temp.path().as_os_str().as_bytes())?;
    let mut rows = Vec::new();
    for i in 0..sys::stat_batch::WIDTH {
        let name = format!("unknown-{i}");
        std::fs::write(temp.path().join(&name), vec![1; i])?;
        rows.push(DirEntry::new(
            EntryId(i as u64),
            EntryName::new(name.into_bytes())?,
            sys::kind(libc::DT_UNKNOWN),
        ));
    }
    let options = ListOptions::default();
    let visible = observe_entries(
        &mut sys::stat_batch::Batch::default(),
        dir.as_raw_fd(),
        &mut rows,
        &uri,
        &options,
        None,
        &OpContext::new(hics_fm_core::DirGeneration(20)),
    )?;
    for (i, row) in rows.iter().enumerate() {
        assert_eq!(
            (visible[i], row.kind, row.size),
            (true, EntryKind::File, Some(i as u64)),
            "statx result for unknown-{i}"
        );
    }
    Ok(())
}

#[test]
fn streaming_dirents_retain_only_bounded_batches() -> Result<(), Box<dyn std::error::Error>> {
    use std::cell::Cell;
    fn high_water() -> std::io::Result<u64> {
        std::fs::read_to_string("/proc/self/status")?
            .lines()
            .find_map(|line| line.strip_prefix("VmHWM:")?.split_whitespace().next()?.parse().ok())
            .ok_or_else(|| std::io::Error::other("missing VmHWM"))
    }
    let full = std::env::var_os("HICS_FM_RSS_LISTING").is_some();
    let limit = if full { 5_000_000u64 } else { 10_001 };
    let root = tempfile::tempdir()?;
    let uri = Uri::from_absolute_bytes(root.path().as_os_str().as_bytes())?;
    let mut produced = 0u64;
    let consumed = Cell::new(0);
    let options = ListOptions::default();
    let before = high_water()?;
    list_directory(
        &uri,
        &options,
        &OpContext::new(hics_fm_core::DirGeneration(1)),
        &|item| {
            let batch = item?;
            assert!(
                batch.entries.len() <= options.batch_max,
                "batch of {} exceeds {}",
                batch.entries.len(),
                options.batch_max
            );
            assert!(
                batch.entries.iter().all(|e| e.kind == EntryKind::File && e.size.is_none()),
                "known DT_REG must not trigger eager stat for synthetic files after {} entries",
                consumed.get()
            );
            consumed.set(consumed.get() + batch.entries.len() as u64);
            Ok(())
        },
        None,
        None,
        (
            |_, buf: &mut [u8]| {
                let mut bytes = 0;
                for record in buf.chunks_exact_mut(32) {
                    if produced == limit {
                        break;
                    }
                    produced += 1;
                    record[..8].copy_from_slice(&produced.to_ne_bytes());
                    record[16..18].copy_from_slice(&32u16.to_ne_bytes());
                    record[18] = libc::DT_REG;
                    record[19..27].copy_from_slice(format!("{produced:08}").as_bytes());
                    record[27] = 0;
                    bytes += 32;
                }
                Ok(bytes)
            },
            |_| {},
        ),
    )?;
    assert_eq!(consumed.get(), limit, "synthetic stream must reach EOF without loss");
    if full {
        let delta = high_water()?.saturating_sub(before);
        eprintln!("synthetic {limit} dirents: peak RSS growth {delta} KiB");
        assert!(delta <= 8192, "{limit} dirents grew peak RSS by {delta} KiB, expected <=8192");
    }
    Ok(())
}
