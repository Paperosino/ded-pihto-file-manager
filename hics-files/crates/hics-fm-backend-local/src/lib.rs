//! Linux local backend: bounded getdents64 listing and descriptor-relative statx.
#![deny(rustdoc::broken_intra_doc_links)]

mod acl;
mod acl_edit;
mod ancestry;
mod mime;
mod thumbnail_io;
mod thumbnails;
pub use mime::{
    MimeCache, ObjectKind, SNIFF_LIMIT, current_input as current_mime_input,
    matches_glob as matches_mime_glob, mime_by_name, open_input as open_mime_input,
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
mod tests {
    //! Interrupt real descriptor-relative operations at their syscall and validation boundaries.
    use super::*;
    use super::{ListStep, list_directory, rename, sys};
    use hics_fm_core::{DirGeneration, Uri};
    use hics_fm_vfs::{
        Follow, ListOptions, LocalIdentity, OpContext, RenameFlags, StatSync, VfsError,
    };
    use std::{cell::RefCell, fs, os::unix::fs::symlink, path::Path};
    type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

    fn uri(path: &Path) -> Test<Uri> {
        Ok(Uri::from_absolute_bytes(path.as_os_str().as_encoded_bytes())?)
    }

    fn identity(path: &Path) -> Test<LocalIdentity> {
        sys::stat_at(libc::AT_FDCWD, uri(path)?.local_bytes(), Follow::NoFollow, StatSync::Refresh)?
            .local_identity
            .ok_or_else(|| "fixture has no identity".into())
    }

    fn released(root: &Path) -> Test {
        for fd in fs::read_dir("/proc/self/fd")? {
            if let Ok(path) = fs::read_link(fd?.path()) {
                assert!(!path.starts_with(root), "request retained a fixture descriptor: {path:?}");
            }
        }
        Ok(())
    }

    #[test]
    fn guarded_directory_move_cancels_before_rename_and_reports_committed_name_afterwards() -> Test
    {
        use rename::Step::*;
        for step in [
            Admission,
            SourceParent,
            TargetParent,
            NamePolicy,
            SourceGuard,
            TargetGuard,
            SourceStat,
            Ancestry,
            Pinned,
            Descriptor,
            NameChecked,
            Committed,
        ] {
            let root = tempfile::tempdir()?;
            let source = root.path().join("src");
            let parent = root.path().join("other");
            let target = parent.join("dst");
            fs::create_dir(&source)?;
            fs::create_dir(&parent)?;
            fs::write(source.join("payload"), b"keep")?;
            let id = identity(&source)?;
            let mut cx = OpContext::new(DirGeneration(9));
            cx.rename_source_guard = Some((uri(root.path())?, identity(root.path())?));
            cx.destination_guard = Some((uri(&parent)?, identity(&parent)?));
            let result = rename::rename_inner(
                uri(&source)?,
                uri(&target)?,
                RenameFlags::NoReplaceChecked { expected_source: id },
                &cx,
                |at| {
                    if at == step {
                        cx.cancellation.cancel();
                    }
                },
            );
            assert!(cx.cancellation.is_cancelled(), "missed move stage {step:?}: {result:?}");
            let kept = if step == Committed {
                result?;
                hics_fm_test_fs::assert_absent!(source, "old name remained after commit");
                target
            } else {
                assert!(matches!(result, Err(VfsError::Cancelled)), "move {step:?}: {result:?}");
                hics_fm_test_fs::assert_absent!(target, "premature move at {step:?}");
                source
            };
            assert_eq!(identity(&kept)?, id, "changed inode at {step:?}");
            assert_eq!(fs::read(kept.join("payload"))?, b"keep");
            released(root.path())?;
        }
        Ok(())
    }

    #[test]
    fn guarded_unlink_and_rmdir_honour_cancellation_without_touching_referents() -> Test {
        use sys::removal::Step::*;
        for step in [
            Admission,
            Parent,
            Pinned,
            Descriptor,
            DescriptorIdentity,
            DescriptorFlags,
            DescriptorType,
            Name,
            NameIdentity,
            NameFlags,
            NameType,
            Committed,
        ] {
            for kind in ["file", "link", "directory"] {
                let root = tempfile::tempdir()?;
                let victim = root.path().join("victim");
                let other = root.path().join("keep");
                fs::write(&other, b"outside")?;
                match kind {
                    "file" => fs::write(&victim, b"original")?,
                    "link" => symlink("keep", &victim)?,
                    _ => fs::create_dir(&victim)?,
                }
                let id = identity(&victim)?;
                let cx = OpContext::new(DirGeneration(5));
                let result =
                    sys::removal::remove_one(&uri(&victim)?, id, &cx, kind == "directory", |at| {
                        if at == step {
                            cx.cancellation.cancel();
                        }
                    });
                assert!(cx.cancellation.is_cancelled(), "missed {kind} stage {step:?}: {result:?}");
                if step == Committed {
                    result?;
                    hics_fm_test_fs::assert_absent!(victim, "removed name remained after commit");
                } else {
                    assert!(
                        matches!(result, Err(VfsError::Cancelled)),
                        "remove {kind} at {step:?}: {result:?}"
                    );
                    assert_eq!(identity(&victim)?, id, "changed {kind} identity at {step:?}");
                    match kind {
                        "file" => assert_eq!(fs::read(&victim)?, b"original"),
                        "link" => assert_eq!(fs::read_link(&victim)?, Path::new("keep")),
                        _ => assert_eq!(fs::read_dir(&victim)?.count(), 0),
                    }
                }
                assert_eq!(fs::read(other)?, b"outside");
                released(root.path())?;
            }
        }
        Ok(())
    }

    #[test]
    fn cancelled_listing_never_sends_another_batch_or_false_completion() -> Test {
        use ListStep::*;
        for step in [
            Admission, Pinned, Opened, Volume, Identity, Read, Decoded, Names, Attributes, Link,
            Batch, End,
        ] {
            let root = tempfile::tempdir()?;
            let file = root.path().join("file");
            let link = root.path().join("link");
            fs::write(&file, b"keep")?;
            symlink("file", &link)?;
            let mut options = ListOptions::default();
            options.expected_directory = Some(identity(root.path())?);
            options.batch_max = 1;
            options.stat_all = true;
            let cx = OpContext::new(DirGeneration(3));
            let delivered = RefCell::new(Vec::new());
            let result = list_directory(
                &uri(root.path())?,
                &options,
                &cx,
                &|item| {
                    let batch = item?;
                    assert!(!cx.cancellation.is_cancelled(), "late batch after {step:?}");
                    assert!(!batch.complete, "cancelled listing completed at {step:?}");
                    delivered.borrow_mut().extend(batch.entries);
                    Ok(())
                },
                None,
                None,
                (sys::read_directory, |at| {
                    if at == step {
                        cx.cancellation.cancel();
                    }
                }),
            );
            assert!(cx.cancellation.is_cancelled(), "missed listing step {step:?}");
            assert!(matches!(result, Err(VfsError::Cancelled)), "listing {step:?}: {result:?}");
            if step == End {
                assert_eq!(delivered.borrow().len(), 2);
            }
            assert_eq!(fs::read(&file)?, b"keep");
            assert_eq!(fs::read_link(&link)?, Path::new("file"));
            assert_eq!(fs::read_dir(root.path())?.count(), 2);
            released(root.path())?;
        }
        Ok(())
    }
    pub(crate) mod protected {
        //! Inject only the two statx bits on a single fixture inode, never change real FS flags.
        use hics_fm_core::{DirGeneration, Uri};
        use hics_fm_vfs::{Follow, LocalIdentity, OpContext, RenameFlags, StatSync, VfsError};
        use std::{fs, os::unix::fs::MetadataExt, path::Path};
        pub(crate) type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;
        struct Reset;
        impl Drop for Reset {
            fn drop(&mut self) {
                crate::sys::test_flags::set(None);
            }
        }
        pub(crate) fn uri(path: &Path) -> Test<Uri> {
            Ok(Uri::from_absolute_bytes(path.as_os_str().as_encoded_bytes())?)
        }
        pub(crate) fn stat(path: &Path) -> Test<hics_fm_vfs::StatxLike> {
            Ok(crate::sys::stat_at(
                libc::AT_FDCWD,
                uri(path)?.local_bytes(),
                Follow::NoFollow,
                StatSync::Refresh,
            )?)
        }
        pub(crate) fn id(path: &Path) -> Test<LocalIdentity> {
            stat(path)?.local_identity.ok_or_else(|| "missing fixture identity".into())
        }
        pub(crate) fn refused<T>(
            path: &Path,
            mut attempt: impl FnMut() -> Result<T, VfsError>,
        ) -> Test {
            let before = fs::symlink_metadata(path)?;
            let expected = uri(path)?;
            let key = id(path)?;
            for (flag, code) in [
                (libc::STATX_ATTR_IMMUTABLE, "vfs.immutable"),
                (libc::STATX_ATTR_APPEND, "vfs.append_only"),
            ] {
                let _reset = Reset;
                crate::sys::test_flags::set(Some((
                    key.device_major,
                    key.device_minor,
                    key.inode,
                    u64::try_from(flag)?,
                )));
                let error = attempt().err().ok_or("protected mutation succeeded")?;
                assert_eq!(error.ui_error().guidance, code);
                assert!(
                    matches!(error,VfsError::Immutable{uri}|VfsError::AppendOnly{uri} if uri==expected),
                    "refusal must identify the protected inode's URI"
                );
                let after = fs::symlink_metadata(path)?;
                assert_eq!(
                    (after.ino(), after.mode(), after.nlink(), after.ctime(), after.ctime_nsec()),
                    (
                        before.ino(),
                        before.mode(),
                        before.nlink(),
                        before.ctime(),
                        before.ctime_nsec()
                    )
                );
            }
            Ok(())
        }
        pub(crate) fn fixture(
            directory: bool,
            check: impl FnOnce(&Path, &Uri, LocalIdentity, &OpContext) -> Test,
        ) -> Test {
            let root = tempfile::tempdir()?;
            let path = root.path().join("source");
            if directory {
                fs::create_dir(&path)?;
            } else {
                fs::write(&path, b"original")?;
            }
            check(&path, &uri(&path)?, id(&path)?, &OpContext::new(DirGeneration(1)))?;
            if !directory {
                assert_eq!(fs::read(path)?, b"original");
            }
            Ok(())
        }
        #[test]
        fn rename_protected_source() -> Test {
            fixture(false, |path, from, identity, cx| {
                let dest = path.with_file_name("new");
                let to = uri(&dest)?;
                for flags in [
                    RenameFlags::NoReplace,
                    RenameFlags::NoReplaceChecked { expected_source: identity },
                ] {
                    refused(path, || {
                        crate::rename::rename_inner(from.clone(), to.clone(), flags, cx, |_| {})
                    })?;
                }
                assert_eq!(
                    fs::symlink_metadata(dest).err().map(|e| e.kind()),
                    Some(std::io::ErrorKind::NotFound)
                );
                Ok(())
            })
        }
        #[test]
        fn trash_protected_source() -> Test {
            if std::env::var_os("HICS_PROTECTED_SOURCE_CHILD").is_none() {
                let root = tempfile::tempdir()?;
                let status = std::process::Command::new(std::env::current_exe()?)
                    .args(["--exact", "tests::protected::trash_protected_source"])
                    .env("HOME", root.path())
                    .env("XDG_DATA_HOME", root.path())
                    .env("HICS_PROTECTED_SOURCE_CHILD", "1")
                    .status()?;
                assert!(status.success(), "isolated trash probe failed");
                assert_eq!(fs::read_dir(root.path())?.count(), 0);
                return Ok(());
            }
            fixture(false, |path, _, identity, _| {
                refused(path, || crate::trash::trash(path))?;
                refused(path, || crate::trash::trash_checked(path, identity))
            })
        }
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
    fn unknown_batch_uses_metadata_even_when_stat_all_is_off()
    -> Result<(), Box<dyn std::error::Error>> {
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
                .find_map(|line| {
                    line.strip_prefix("VmHWM:")?.split_whitespace().next()?.parse().ok()
                })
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
}

mod poll;
mod prepare;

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
pub use sys::reactor::{ReactorFd, monitor_namespace};
pub use sys::removal::{purge_directory, remove_checked};
pub use sys::{inotify, linux, sealed};
/// Register the Linux syscall provider before the first VFS snapshot. No I/O here.
pub fn install_mount_reader() {
    hics_fm_vfs::mounts::install_reader(sys::mount_table::enumerate);
}

use std::{
    ffi::OsStr,
    os::{fd::AsRawFd, unix::ffi::OsStrExt},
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
mod listing;
#[cfg(test)]
use listing::ListStep;
use listing::join_child;
#[cfg(test)]
use listing::list_directory;
#[cfg(test)]
use listing::observe_entries;
use listing::start_listing;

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
                let file = namespace::entry(
                    bytes
                        .get(..len)
                        .ok_or_else(|| VfsError::InvalidInput("invalid root path".into()))?,
                    libc::O_PATH | libc::O_DIRECTORY | libc::O_NOFOLLOW,
                )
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

#[cfg(feature = "vfs-budget")]
pub use sys::stat_batch::budget;
