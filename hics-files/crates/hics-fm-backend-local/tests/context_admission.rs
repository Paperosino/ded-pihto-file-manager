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

#[tokio::test]
async fn name_limit_matches_the_last_accepted_component() -> Result<(), Box<dyn std::error::Error>>
{
    let root = tempfile::tempdir()?;
    let uri = Uri::from_absolute_bytes(root.path().as_os_str().as_encoded_bytes())?;
    let space = LocalBackend.filesystem_space(&uri, OpContext::new(DirGeneration(1))).await?;
    let n = usize::try_from(space.max_name_bytes.ok_or("expected a finite local NAME_MAX")?)?;
    assert!((1..=4096).contains(&n), "unexpected component limit {n}");
    fs::write(root.path().join("a".repeat(n)), b"ok")?;
    let err = fs::write(root.path().join("b".repeat(n + 1)), b"no")
        .err()
        .ok_or("oversize component must be refused")?;
    assert_eq!(err.raw_os_error(), Some(libc::ENAMETOOLONG), "expected failure at {} bytes", n + 1);
    let cx = OpContext::new(DirGeneration(1));
    let parent = LocalBackend
        .stat(&uri, Follow::NoFollow, StatSync::Refresh, cx.child())
        .await?
        .local_identity
        .ok_or("missing parent identity")?;
    let uri_of = |p: &std::path::Path| Uri::from_absolute_bytes(p.as_os_str().as_encoded_bytes());
    let source_path = root.path().join("a".repeat(n));
    let source = uri_of(&source_path)?;
    let ascii_ok = uri_of(&root.path().join("c".repeat(n)))?;
    LocalBackend.mkdir(&ascii_ok, 0o700, cx.child()).await?;
    let multi = "я".repeat(n / 2) + &"a".repeat(n % 2);
    assert_eq!(multi.len(), n);
    assert!(
        multi.chars().count() < multi.len() || n == 1,
        "fixture must distinguish character and byte counts for limit {n}"
    );
    let multi_ok = uri_of(&root.path().join(&multi))?;
    LocalBackend.create_file_checked(&multi_ok, 0o600, parent, cx.child()).await?;
    let ascii_bad_path = root.path().join("b".repeat(n + 1));
    let multi_bad_path = root.path().join(multi + "x");
    for path in [&ascii_bad_path, &multi_bad_path] {
        let requested = uri_of(path)?;
        let oracle = fs::write(path, b"no").err().ok_or("native length refusal missing")?;
        assert_eq!(oracle.raw_os_error(), Some(libc::ENAMETOOLONG));
        let results = [
            LocalBackend.mkdir(&requested, 0o700, cx.child()).await,
            LocalBackend.mkdir_checked(&requested, 0o700, parent, cx.child()).await.map(|_| ()),
            LocalBackend
                .create_file_checked(&requested, 0o600, parent, cx.child())
                .await
                .map(|_| ()),
            LocalBackend.rename(&source, &requested, RenameFlags::NoReplace, cx.child()).await,
            LocalBackend
                .copy_file(&source, &requested, CopyFileOptions::private_data(), cx.child())
                .await
                .map(|_| ()),
        ];
        for (operation, result) in
            ["mkdir", "mkdir_checked", "create", "rename", "copy"].into_iter().zip(results)
        {
            assert!(
                matches!(&result, Err(VfsError::NameTooLong { uri, max: Some(limit), source }) if uri == &requested && *limit == n as u64 && source.raw_os_error() == Some(libc::ENAMETOOLONG)),
                "{operation} expected descriptor-derived NAME_MAX at the native refusal, got {result:?}"
            );
        }
        assert_eq!(fs::read(&source_path)?, b"ok");
        assert_eq!(fs::read_dir(root.path())?.count(), 3, "failed publication left an extra entry");
    }
    Ok(())
}

#[tokio::test]
async fn directory_listing_count_and_recursive_allocation_have_separate_semantics()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let dir = root.path().join("folder.png");
    fs::create_dir(&dir)?;
    for i in 0..5 {
        fs::create_dir(dir.join(i.to_string()))?;
    }
    let file = dir.join("data");
    fs::write(&file, vec![1; 1_000_000])?;
    for i in 1..100 {
        fs::hard_link(&file, dir.join(format!("alias-{i}")))?;
    }
    let uri =
        |path: &std::path::Path| Uri::from_absolute_bytes(path.as_os_str().as_encoded_bytes());
    let cx = || OpContext::new(DirGeneration(1));
    let mut options = ListOptions::default();
    options.stat_all = true;
    let mut stream = LocalBackend.list(&uri(root.path())?, options, cx())?;
    let mut rows = Vec::new();
    while let Some(batch) = stream.next().await {
        rows.extend(batch?.entries);
    }
    stream.close().await?;
    assert_eq!(rows.len(), 1, "listing must not expand nested files");
    assert_eq!(
        rows[0].size,
        Some(dir.metadata()?.len()),
        "directory stat must not include child bytes"
    );
    assert_eq!(
        LocalBackend.count_entries(&uri(&dir)?, cx()).await?,
        105,
        "count entries, not hardlink or subdirectory count"
    );
    let tally = LocalBackend.directory_size(&uri(&dir)?, cx()).await?;
    assert_eq!(
        tally.duplicates(),
        99,
        "each extra hardlink must be counted exactly once as duplicate"
    );
    let directory_bytes = (0..5)
        .map(|i| dir.join(i.to_string()).metadata().map(|m| m.len()))
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .sum::<u64>();
    assert_eq!(tally.logical(), 1_000_000 + directory_bytes, "one payload plus directory entries");
    Ok(())
}

#[tokio::test]
async fn link_loop_and_forty_hop_boundary_use_kernel_resolution()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let path = |i: usize| root.path().join(i.to_string());
    let stat = |i: usize| -> Result<_, Box<dyn std::error::Error>> {
        let u = Uri::from_absolute_bytes(path(i).as_os_str().as_encoded_bytes())?;
        Ok(LocalBackend.stat(
            &u,
            Follow::Follow,
            StatSync::Refresh,
            OpContext::new(DirGeneration(1)),
        ))
    };
    fs::write(path(41), b"end")?;
    for i in 0..41 {
        symlink(path(i + 1), path(i))?;
    }
    assert_eq!(stat(1)?.await?.size, Some(3), "exactly forty hops must succeed");
    symlink(path(43), path(42))?;
    symlink(path(42), path(43))?;
    for i in [0, 42] {
        let result = stat(i)?.await;
        assert!(
            matches!(&result,Err(VfsError::Io{source,..}) if source.raw_os_error()==Some(libc::ELOOP)),
            "expected ELOOP for chain {i}, got {result:?}"
        );
    }
    Ok(())
}
