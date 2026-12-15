//! Admission matrix for the local VFS, before any namespace or content change.
use hics_fm_backend_local::{LocalBackend, remove_checked};
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{
    CopyFileOptions, DirectoryMetadataOptions, Follow, ListOptions, OpContext, RenameFlags,
    StatSync, SymlinkCopyOptions, VfsBackend, VfsError, WatchMode,
};
use std::{fs, os::unix::fs::symlink, time::Instant};

#[tokio::test]
async fn cancellation_and_expiry_precede_every_local_request()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let file = root.path().join("selected");
    fs::write(&file, b"unchanged")?;
    let link = root.path().join("link");
    symlink("selected", &link)?;
    let target = root.path().join("occupied");
    fs::write(&target, b"keep")?;
    let uri = |p: &std::path::Path| Uri::from_absolute_bytes(p.as_os_str().as_encoded_bytes());
    let (dir, src, dst, ln) = (uri(root.path())?, uri(&file)?, uri(&target)?, uri(&link)?);
    let backend = LocalBackend;
    let online = OpContext::new(DirGeneration(1));
    let stat = |u: &Uri| backend.stat(u, Follow::NoFollow, StatSync::Refresh, online.child());
    let directory = stat(&dir).await?;
    let parent = directory.local_identity.ok_or("missing parent identity")?;
    let item = stat(&src).await?.local_identity.ok_or("missing identity")?;
    let options = CopyFileOptions::private_data();
    let link_options = SymlinkCopyOptions::from_source(&stat(&ln).await?, parent, options)?;
    let meta = DirectoryMetadataOptions::from_source(&directory, parent, options)?;
    for cancelled in [true, false] {
        let mut ctx = online.child();
        if cancelled {
            ctx.cancellation.cancel();
        } else {
            ctx.deadline = Some(Instant::now());
        }
        macro_rules! refused {
            ($op:expr) => {{
                let Err(error) = $op else {
                    return Err(format!("{} unexpectedly admitted", stringify!($op)).into());
                };
                assert!(
                    matches!(
                        (&error, cancelled),
                        (VfsError::Cancelled, true) | (VfsError::Timeout, false)
                    ),
                    "operation={} cancelled={cancelled} expected context rejection, got {error}",
                    stringify!($op)
                );
            }};
        }
        refused!(backend.list(&dir, ListOptions::default(), ctx.child()));
        refused!(backend.observe(&dir, WatchMode::Shallow, ctx.child()).await);
        refused!(backend.stat(&src, Follow::NoFollow, StatSync::Cached, ctx.child()).await);
        refused!(backend.filesystem_space(&dir, ctx.child()).await);
        refused!(backend.sync_directory(&dir, parent, ctx.child()).await);
        refused!(backend.check_tree_destination(&dir, parent, vec![parent], ctx.child()).await);
        refused!(backend.mkdir(&dst, 0o700, ctx.child()).await);
        refused!(backend.mkdir_checked(&dst, 0o700, parent, ctx.child()).await);
        refused!(backend.create_file_checked(&dst, 0o600, parent, ctx.child()).await);
        refused!(backend.copy_file(&src, &dst, options, ctx.child()).await);
        refused!(backend.copy_symlink(&ln, &dst, link_options, ctx.child()).await);
        refused!(backend.hard_link(&src, &dst, item, parent, ctx.child()).await);
        refused!(backend.set_directory_metadata(&dir, &dir, meta, ctx.child()).await);
        refused!(backend.set_mode(&src, 0o600, false, ctx.child()).await);
        refused!(backend.rename(&src, &dst, RenameFlags::NoReplace, ctx.child()).await);
        refused!(backend.move_entry(&src, &dst, ctx.child()).await);
        refused!(hics_fm_backend_local::trash::trash_with_context(&file, item, &ctx));
        refused!(remove_checked(&src, item, &ctx));
        assert_eq!(fs::read(&file)?, b"unchanged", "source after rejection");
        assert_eq!(fs::read(&target)?, b"keep", "destination after rejection");
    }
    Ok(())
}

#[tokio::test]
async fn mixed_refresh_preserves_each_slot_and_checks_listing_limits()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let uri = |p: &std::path::Path| Uri::from_absolute_bytes(p.as_os_str().as_encoded_bytes());
    let parent = uri(root.path())?;
    let context = OpContext::new(DirGeneration(2));
    for batch_max in [0, 255, 256, 4096, 4097, usize::MAX] {
        let mut options = ListOptions::default();
        options.batch_max = batch_max;
        let request = LocalBackend.list(&parent, options, context.child());
        if (256..=4096).contains(&batch_max) {
            drop(request?);
        } else {
            assert!(
                matches!(request, Err(VfsError::InvalidInput(_))),
                "invalid listing bound {batch_max} must fail before I/O"
            );
        }
    }
    let mut uris = Vec::new();
    for i in 0..100 {
        let path = root.path().join(i.to_string());
        if i % 10 != 0 {
            fs::write(&path, vec![1; i])?;
        }
        uris.push(uri(&path)?);
    }
    let batch = hics_fm_vfs::statx_batch(
        std::sync::Arc::new(LocalBackend),
        uris,
        Follow::NoFollow,
        StatSync::Refresh,
        context,
        8.try_into()?,
    )
    .await?;
    assert_eq!(batch.len(), 100, "missing entries must retain their result slot");
    for (i, row) in batch.into_iter().enumerate() {
        if i % 10 == 0 {
            assert!(
                matches!(row, Err(VfsError::NotFound { .. })),
                "missing slot {i} returned {row:?}"
            );
        } else {
            assert_eq!(row?.size, Some(u64::try_from(i)?), "slot {i} lost its identity");
        }
    }
    Ok(())
}
