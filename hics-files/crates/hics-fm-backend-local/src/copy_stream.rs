//! Bounded stream copy from a non-local VFS source into a local destination.
use crate::copy::{check_directory, nfs_stage, write_chunk};
use crate::namespace::opened;
use hics_fm_core::Uri;
use hics_fm_vfs::{
    CopyFileOptions, CopyMethod, CopyReceipt, OpContext, SourceIdentity, StreamDestination,
    StreamSource, VfsError,
};
use std::{
    fs::Permissions,
    os::{
        fd::AsRawFd,
        unix::fs::{FileExt, MetadataExt, PermissionsExt},
    },
};
const STREAM_READ: u32 = 1024 * 1024;

impl StreamDestination for crate::LocalBackend {
    fn copy_file_from_stream(
        &self,
        source: &Uri,
        stream: StreamSource,
        target: &Uri,
        options: CopyFileOptions,
        context: OpContext,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<CopyReceipt, VfsError>> + Send + Sync>,
    > {
        copy_stream(source.clone(), stream, target.clone(), options, context)
    }
}

fn copy_stream(
    from: Uri,
    stream: StreamSource,
    to: Uri,
    options: CopyFileOptions,
    context: OpContext,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<CopyReceipt, VfsError>> + Send + Sync>>
{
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
        if decision.mode == hics_fm_core::CopyMode::Direct {
            // Archive streams are never published directly: no final name may exist before
            // the stream reaches verified EOF. Refuse instead of downgrading to direct mode.
            return Err(VfsError::insufficient_space(&to, decision.needed_bytes));
        }
        let runtime = tokio::runtime::Handle::try_current().map_err(|_| {
            VfsError::InvalidInput("stream copy requires a running Tokio runtime".into())
        })?;
        let mut stream = stream;
        crate::blocking::run_mutation(context, move |context| {
            copy_stream_inner(&from, &mut stream, &to, options, context, &runtime)
        })
        .await
    })
}

fn copy_stream_inner(
    from: &Uri,
    stream: &mut StreamSource,
    to: &Uri,
    options: CopyFileOptions,
    context: &OpContext,
    runtime: &tokio::runtime::Handle,
) -> Result<CopyReceipt, VfsError> {
    context.blocking_copy_step()?;
    let identity = match &stream.identity {
        SourceIdentity::Archive(identity) => identity.clone(),
        _ => {
            return Err(VfsError::Unsupported { op: "stream source identity", scheme: "archive" });
        },
    };
    if identity.member_uri != from.as_str() || identity.member_size != stream.logical_bytes {
        return Err(VfsError::InvalidInput(
            "archive stream source identity does not match its URI or length".into(),
        ));
    }
    let logical_bytes = stream.logical_bytes;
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
    let map_target = |e| crate::name_policy::leaf_error(e, &target, target_name.as_bytes(), to);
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
    let mut named_stage = None;
    // Archive streams always use a private staging inode. Direct publication would expose the
    // final name before the stream reaches verified EOF and is refused before this point.
    let output = match opened(&target, c".", libc::O_TMPFILE | libc::O_RDWR, 0o600) {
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
    };
    let prepared = (|| -> Result<Option<hics_fm_vfs::LocalIdentity>, VfsError> {
        if let Some(progress) = &context.copy_progress {
            progress.begin(logical_bytes);
        }
        let mut offset = 0u64;
        while offset < logical_bytes {
            context.blocking_copy_step()?;
            let remaining = logical_bytes - offset;
            let want = u32::try_from(remaining.min(u64::from(STREAM_READ)))
                .map_err(|_| VfsError::InvalidInput("invalid stream read length".into()))?;
            let data = runtime.block_on(stream.reader.read_next(want, context.child()))?;
            if data.is_empty() {
                return Err(VfsError::SourceChanged { uri: from.clone() });
            }
            let written = u64::try_from(data.len())
                .map_err(|_| VfsError::InvalidInput("invalid stream read length".into()))?;
            if written > remaining {
                return Err(VfsError::SourceChanged { uri: from.clone() });
            }
            write_chunk(&data, offset, context, |data, at| output.write_at(data, at))
                .map_err(|e| e.at_write_target(to))?;
            offset = offset
                .checked_add(written)
                .ok_or_else(|| VfsError::InvalidInput("stream offset overflow".into()))?;
            if let Some(progress) = &context.copy_progress {
                progress.advance_extent(offset, written);
            }
        }
        // Finish the same pinned stream and its container before any target name can appear.
        // Evidence is published only by this verified finish, never by reaching the last byte.
        let verified = runtime.block_on(stream.reader.finish(context.child()))?;
        context.check()?;
        if !verified.confirms(&identity) {
            return Err(VfsError::SourceChanged { uri: from.clone() });
        }
        output.set_len(logical_bytes).map_err(map_target)?;
        if let Some(progress) = &context.copy_progress {
            progress.finalizing();
        }
        let actual = output.metadata().map_err(map_target)?;
        if actual.len() != logical_bytes {
            return Err(VfsError::InvalidInput("stream copy size verification failed".into()));
        }
        output.set_permissions(Permissions::from_mode(0o600)).map_err(map_target)?;
        let actual_mode = output.metadata().map_err(map_target)?.mode() & 0o7777;
        if actual_mode != 0o600 {
            return Err(VfsError::InvalidInput(format!(
                "stream copy mode verification failed: expected 600, got {actual_mode:o}"
            )));
        }
        context.check()?;
        if options.strict_durability {
            output.sync_all().map_err(map_target)?;
            context.check()?;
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
        Ok(published_identity)
    })();
    let published_identity = prepared?;
    let descriptor = crate::namespace::ProcPin::new(&output).map_err(map_target)?;
    context.check()?;
    if let Some((_, expected)) = shared {
        check_directory(target_parent, expected, to)?;
        context.check()?;
    }
    descriptor.publish(&target, &target_name).map_err(map_target)?;
    if let Some(stage) = named_stage {
        drop(output);
        stage.finish().map_err(|source| VfsError::Published { uri: to.clone(), source })?;
    }
    if let Some(directory) = sync_directory {
        directory.sync_all().map_err(|source| VfsError::Published { uri: to.clone(), source })?;
    }
    let mut receipt = CopyReceipt::new(logical_bytes, CopyMethod::ArchiveStream, false);
    receipt.published_identity = published_identity;
    Ok(receipt)
}

#[cfg(test)]
mod tests {
    mod stream {
        use super::super::*;
        use hics_fm_core::DirGeneration;
        use hics_fm_vfs::{
            ArchiveSourceIdentity, CopySafety, StreamCrcPolicy, StreamCursor, StreamDestination,
            StreamEvidence, StreamRead, VerifiedSourceIdentity,
        };
        use std::{
            future::Future,
            path::PathBuf,
            pin::Pin,
            sync::{
                Arc,
                atomic::{AtomicBool, Ordering},
            },
        };

        fn declared(from: &Uri, size: u64) -> ArchiveSourceIdentity {
            ArchiveSourceIdentity {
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
                member_crc32: None,
            }
        }

        fn verified(from: &Uri, size: u64) -> VerifiedSourceIdentity {
            VerifiedSourceIdentity {
                member_uri: from.as_str().to_owned(),
                verified_size: size,
                declared_crc32: None,
                verified_crc32: None,
                crc_policy: StreamCrcPolicy::NotDeclared,
                container_device_major: 1,
                container_device_minor: 2,
                container_inode: 3,
                container_size: 4,
                container_mtime_sec: 5,
                container_mtime_nsec: 6,
                container_ctime_sec: 7,
                container_ctime_nsec: 8,
                container_revalidated: true,
            }
        }

        struct TestStream {
            bytes: Arc<[u8]>,
            position: usize,
            stop: Option<OpContext>,
            verified: VerifiedSourceIdentity,
            finish_called: Arc<AtomicBool>,
            target_path: PathBuf,
            target_visible_at_finish: Arc<AtomicBool>,
        }

        impl StreamRead for TestStream {
            fn read_next<'a>(
                &'a mut self,
                max_length: u32,
                cx: OpContext,
            ) -> Pin<Box<dyn Future<Output = Result<Vec<u8>, VfsError>> + Send + Sync + 'a>>
            {
                let start = self.position;
                let max = usize::try_from(max_length).unwrap_or(0);
                let end = start.saturating_add(max).min(self.bytes.len());
                let data = self.bytes[start..end].to_vec();
                self.position = end;
                Box::pin(async move {
                    cx.check()?;
                    Ok(data)
                })
            }

            fn finish<'a>(
                &'a mut self,
                cx: OpContext,
            ) -> Pin<
                Box<
                    dyn Future<Output = Result<VerifiedSourceIdentity, VfsError>>
                        + Send
                        + Sync
                        + 'a,
                >,
            > {
                self.finish_called.store(true, Ordering::SeqCst);
                let visible = std::fs::symlink_metadata(&self.target_path).is_ok();
                self.target_visible_at_finish.store(visible, Ordering::SeqCst);
                let verified = self.verified.clone();
                let stop = self.stop.clone();
                Box::pin(async move {
                    cx.check()?;
                    if let Some(parent) = stop {
                        parent.cancellation.cancel();
                    }
                    Ok(verified)
                })
            }
        }

        struct Fixture {
            source: StreamSource,
            finish_called: Arc<AtomicBool>,
            target_visible_at_finish: Arc<AtomicBool>,
        }

        fn stream_source(
            from: &Uri,
            target_path: &std::path::Path,
            bytes: Vec<u8>,
            logical_size: u64,
            verified: VerifiedSourceIdentity,
        ) -> Fixture {
            let evidence = StreamEvidence::new();
            let finish_called = Arc::new(AtomicBool::new(false));
            let target_visible_at_finish = Arc::new(AtomicBool::new(false));
            let source = StreamSource {
                reader: StreamCursor::new(TestStream {
                    bytes: Arc::<[u8]>::from(bytes),
                    position: 0,
                    stop: None,
                    verified,
                    finish_called: Arc::clone(&finish_called),
                    target_path: target_path.to_path_buf(),
                    target_visible_at_finish: Arc::clone(&target_visible_at_finish),
                }),
                identity: SourceIdentity::Archive(declared(from, logical_size)),
                logical_bytes: logical_size,
                evidence,
            };
            Fixture { source, finish_called, target_visible_at_finish }
        }

        fn archive_source() -> Result<Uri, Box<dyn std::error::Error>> {
            Ok(Uri::parse("archive:///tmp/does-not-exist.zip!/member")?)
        }

        #[tokio::test]
        async fn cancelled_finish_never_starts_the_verifier()
        -> Result<(), Box<dyn std::error::Error>> {
            let root = tempfile::tempdir()?;
            let source = archive_source()?;
            let mut fixture = stream_source(
                &source,
                &root.path().join("output"),
                Vec::new(),
                0,
                verified(&source, 0),
            );
            let ctx = OpContext::new(DirGeneration(1));
            ctx.cancellation.cancel();
            let result = fixture.source.reader.finish(ctx).await;
            assert!(matches!(result, Err(VfsError::Cancelled)), "wrong result: {result:?}");
            assert!(
                !fixture.finish_called.load(Ordering::SeqCst),
                "cancelled request entered verification"
            );
            assert_eq!(
                std::fs::read_dir(root.path())?.count(),
                0,
                "unexpected output during stream verification"
            );
            Ok(())
        }

        #[tokio::test]
        async fn cancellation_inside_finish_rejects_late_verified_identity()
        -> Result<(), Box<dyn std::error::Error>> {
            let root = tempfile::tempdir()?;
            let source = archive_source()?;
            let ctx = OpContext::new(DirGeneration(1));
            let called = Arc::new(AtomicBool::new(false));
            let cursor = StreamCursor::new(TestStream {
                bytes: Arc::from([]),
                position: 0,
                stop: Some(ctx.clone()),
                verified: verified(&source, 0),
                finish_called: called.clone(),
                target_path: root.path().join("output"),
                target_visible_at_finish: Arc::new(AtomicBool::new(false)),
            });
            let stream = StreamSource {
                reader: cursor,
                identity: SourceIdentity::Archive(declared(&source, 0)),
                logical_bytes: 0,
                evidence: StreamEvidence::new(),
            };
            let path = root.path().join("output");
            let target = Uri::from_absolute_bytes(path.as_os_str().as_encoded_bytes())?;
            let result = crate::LocalBackend
                .copy_file_from_stream(
                    &source,
                    stream,
                    &target,
                    CopyFileOptions::private_data(),
                    ctx,
                )
                .await;
            assert!(called.load(Ordering::SeqCst), "fixture missed finish");
            assert!(
                matches!(result, Err(VfsError::Cancelled)),
                "late identity escaped: {result:?}"
            );
            assert_eq!(
                std::fs::read_dir(root.path())?.count(),
                0,
                "unexpected output during stream verification"
            );
            Ok(())
        }
        #[tokio::test]
        async fn archive_stream_copies_to_local_only_after_finish_verification()
        -> Result<(), Box<dyn std::error::Error>> {
            let root = tempfile::tempdir()?;
            let target_path = root.path().join("target");
            let target = Uri::from_absolute_bytes(target_path.as_os_str().as_encoded_bytes())?;
            let from = archive_source()?;
            let payload = b"archive stream payload".to_vec();
            let size = u64::try_from(payload.len())?;
            let fixture =
                stream_source(&from, &target_path, payload.clone(), size, verified(&from, size));
            let receipt = crate::LocalBackend
                .copy_file_from_stream(
                    &from,
                    fixture.source,
                    &target,
                    CopyFileOptions::private_data(),
                    OpContext::new(DirGeneration(1)),
                )
                .await?;
            assert!(
                fixture.finish_called.load(Ordering::SeqCst),
                "stream destination must finish verification before publication"
            );
            assert!(
                !fixture.target_visible_at_finish.load(Ordering::SeqCst),
                "target name was visible before finish verification completed"
            );
            assert_eq!(
                receipt.method,
                CopyMethod::ArchiveStream,
                "stream transfer must be recorded"
            );
            assert_eq!(receipt.safety, CopySafety::Staged, "archive streams always publish staged");
            assert_eq!(receipt.logical_bytes, size, "receipt logical length");
            assert!(receipt.published_identity.is_some(), "published identity is required");
            assert_eq!(std::fs::read(&target_path)?, payload, "destination bytes");
            Ok(())
        }

        #[tokio::test]
        async fn stream_destination_refuses_mismatched_verification_before_publication()
        -> Result<(), Box<dyn std::error::Error>> {
            let root = tempfile::tempdir()?;
            let target_path = root.path().join("target");
            let target = Uri::from_absolute_bytes(target_path.as_os_str().as_encoded_bytes())?;
            let from = archive_source()?;
            let payload = b"archive stream payload".to_vec();
            let size = u64::try_from(payload.len())?;
            let mut wrong = verified(&from, size);
            wrong.container_inode += 1;
            let fixture = stream_source(&from, &target_path, payload, size, wrong);
            let error = crate::LocalBackend
                .copy_file_from_stream(
                    &from,
                    fixture.source,
                    &target,
                    CopyFileOptions::private_data(),
                    OpContext::new(DirGeneration(1)),
                )
                .await;
            assert!(
                fixture.finish_called.load(Ordering::SeqCst),
                "finish must be called before verification can refuse publication"
            );
            assert!(
                !fixture.target_visible_at_finish.load(Ordering::SeqCst),
                "target name must not exist during finish verification"
            );
            assert!(
                matches!(error, Err(VfsError::SourceChanged { .. })),
                "mismatched EOF evidence must be refused, got {error:?}"
            );
            hics_fm_test_fs::assert_absent!(
                target_path,
                "mismatched verification must not publish a target"
            );
            assert_eq!(
                std::fs::read_dir(root.path())?.count(),
                0,
                "mismatched verification must not leave a staging name"
            );
            Ok(())
        }

        #[tokio::test]
        async fn stream_destination_refuses_short_stream_before_finish_and_publication()
        -> Result<(), Box<dyn std::error::Error>> {
            let root = tempfile::tempdir()?;
            let target_path = root.path().join("target");
            let target = Uri::from_absolute_bytes(target_path.as_os_str().as_encoded_bytes())?;
            let from = archive_source()?;
            let size = 5u64;
            let fixture =
                stream_source(&from, &target_path, Vec::new(), size, verified(&from, size));
            let error = crate::LocalBackend
                .copy_file_from_stream(
                    &from,
                    fixture.source,
                    &target,
                    CopyFileOptions::private_data(),
                    OpContext::new(DirGeneration(1)),
                )
                .await;
            assert!(
                matches!(error, Err(VfsError::SourceChanged { .. })),
                "short stream before declared size must be refused, got {error:?}"
            );
            assert!(
                !fixture.finish_called.load(Ordering::SeqCst),
                "short stream must fail before finish verification"
            );
            hics_fm_test_fs::assert_absent!(target_path, "short stream must not publish a target");
            assert_eq!(
                std::fs::read_dir(root.path())?.count(),
                0,
                "short stream must not leave a staging name"
            );
            Ok(())
        }

        #[tokio::test]
        async fn stream_destination_refuses_direct_mode_without_creating_a_target()
        -> Result<(), Box<dyn std::error::Error>> {
            let root = tempfile::tempdir()?;
            let target_path = root.path().join("target");
            let target = Uri::from_absolute_bytes(target_path.as_os_str().as_encoded_bytes())?;
            let from = archive_source()?;
            let huge = u64::MAX;
            let fixture =
                stream_source(&from, &target_path, Vec::new(), huge, verified(&from, huge));
            let error = crate::LocalBackend
                .copy_file_from_stream(
                    &from,
                    fixture.source,
                    &target,
                    CopyFileOptions::private_data(),
                    OpContext::new(DirGeneration(1)),
                )
                .await;
            assert!(
                matches!(
                    &error,
                    Err(VfsError::NoSpace { source, quota:false,needed:Some(bytes),uri }) if *bytes>=u128::from(huge) && uri==&target && source.raw_os_error() == Some(libc::ENOSPC)
                ),
                "direct-mode archive stream must be refused with ENOSPC, got {error:?}"
            );
            assert!(
                !fixture.finish_called.load(Ordering::SeqCst),
                "direct refusal must not read or finish the stream"
            );
            hics_fm_test_fs::assert_absent!(target_path, "direct refusal must not create a target");
            assert_eq!(
                std::fs::read_dir(root.path())?.count(),
                0,
                "direct refusal must not leave a staging name"
            );
            Ok(())
        }

        #[tokio::test]
        async fn stream_destination_refuses_archive_target_and_unavailable_metadata()
        -> Result<(), Box<dyn std::error::Error>> {
            let root = tempfile::tempdir()?;
            let local_target_path = root.path().join("local-target");
            let local_target =
                Uri::from_absolute_bytes(local_target_path.as_os_str().as_encoded_bytes())?;
            let from = archive_source()?;
            let payload = b"x".to_vec();
            let size = u64::try_from(payload.len())?;
            let fixture = stream_source(
                &from,
                &local_target_path,
                payload.clone(),
                size,
                verified(&from, size),
            );
            let archive_target = Uri::parse("archive:///tmp/x.zip!/y")?;
            let error = crate::LocalBackend
                .copy_file_from_stream(
                    &from,
                    fixture.source,
                    &archive_target,
                    CopyFileOptions::private_data(),
                    OpContext::new(DirGeneration(1)),
                )
                .await;
            assert!(
                matches!(error, Err(VfsError::Unsupported { op: "copy", scheme: "archive" })),
                "archive target must be a typed refusal, got {error:?}"
            );
            assert!(
                !fixture.finish_called.load(Ordering::SeqCst),
                "archive target refusal must not consume the stream"
            );

            let mut options = CopyFileOptions::private_data();
            options.preserve_owner = true;
            let fixture =
                stream_source(&from, &local_target_path, payload, size, verified(&from, size));
            let error = crate::LocalBackend
                .copy_file_from_stream(
                    &from,
                    fixture.source,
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
            assert!(
                !fixture.finish_called.load(Ordering::SeqCst),
                "metadata refusal must not consume the stream"
            );
            Ok(())
        }
    }
}
