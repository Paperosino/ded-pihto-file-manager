//! Bounded stream copy from a non-local VFS source into a local destination.
use crate::copy::{check_directory, nfs_stage, write_chunk};
use crate::namespace::opened;
use hics_fm_core::Uri;
use hics_fm_vfs::{
    CopyFileOptions, CopyMethod, CopyReceipt, CopySafety, Follow, OpContext, SourceIdentity,
    StatSync, StreamDestination, StreamSource, VfsError,
};
use std::{
    ffi::CString,
    fs::Permissions,
    io,
    os::{
        fd::AsRawFd,
        unix::fs::{FileExt, MetadataExt, PermissionsExt},
    },
};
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
        // EOF verification boundary: a source that checks CRC/size during streaming must
        // reject a mismatch here, before any local publication can claim success.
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
