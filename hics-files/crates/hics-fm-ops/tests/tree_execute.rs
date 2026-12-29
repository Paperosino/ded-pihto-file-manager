//! Real recursive execution, no-clobber and retained partial outcomes.
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_ops::{Limits, OperationEngine, TreeLimits, TreeStep, plan_tree};
use hics_fm_vfs::{CopyFileOptions, Follow, LocalIdentity, OpContext, StatSync, VfsBackend};
use std::{
    os::unix::{
        ffi::OsStrExt,
        fs::{MetadataExt, PermissionsExt, symlink},
    },
    path::Path,
    sync::Arc,
};
fn uri(path: &Path) -> Result<Uri, Box<dyn std::error::Error>> {
    Ok(Uri::from_absolute_bytes(path.as_os_str().as_bytes())?)
}
fn context() -> OpContext {
    OpContext::new(DirGeneration(8))
}
async fn id(path: &Path) -> Result<LocalIdentity, Box<dyn std::error::Error>> {
    Ok(LocalBackend
        .stat(&uri(path)?, Follow::NoFollow, StatSync::Refresh, context())
        .await?
        .local_identity
        .ok_or("identity")?)
}
fn policy() -> CopyFileOptions {
    let mut p = CopyFileOptions::private_data();
    p.preserve_mode = true;
    p.preserve_times = true;
    p.strict_durability = true;
    p
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PairCase {
    Ordinary,
    Edited,
    SwappedParents,
    Untracked,
}

async fn hardlink_pair(case: PairCase) -> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let source = root.path().join("source");
    let target = root.path().join("target");
    std::fs::create_dir_all(source.join("a"))?;
    std::fs::create_dir_all(source.join("b"))?;
    std::fs::write(source.join("a/file"), b"original")?;
    std::fs::hard_link(source.join("a/file"), source.join("b/file"))?;
    let backend = Arc::new(LocalBackend);
    let plan = plan_tree(
        backend.clone(),
        uri(&source)?,
        id(&source).await?,
        TreeLimits::default(),
        context(),
    )
    .await?;
    let path = root.path().join("state/log");
    let engine = OperationEngine::open(&path, backend.clone(), Limits::default()).await?;
    let mut job = context();
    job.copy_publications = Some(Arc::new(hics_fm_vfs::CopyPublications::default()));
    let results = engine
        .copy_tree(&plan, uri(&target)?, id(root.path()).await?, policy(), job.child())
        .await?;
    let mut entries = Vec::new();
    for receipt in results {
        if let Some(identity) =
            receipt.linked_file.or_else(|| receipt.copied.and_then(|r| r.published_identity))
        {
            entries.push(hics_fm_ops::CopyBatchEntry {
                target: receipt.target.to_string(),
                identity: identity.into(),
            });
        }
    }
    assert_eq!(entries.len(), 2, "expected two published regular names");
    assert_eq!(
        id(&target.join("a/file")).await?,
        id(&target.join("b/file")).await?,
        "copy lost alias"
    );
    let before = std::fs::read(&path)?;
    assert!(
        matches!(
            engine.remember_copy_batch(vec![entries[0].clone()], job.child()).await,
            Err(hics_fm_ops::OperationError::Backend(hics_fm_vfs::VfsError::InvalidInput(_)))
        ),
        "one member of the pair was accepted as an independent copy"
    );
    assert_eq!(std::fs::read(&path)?, before, "declined group appended an Undo offer");

    let other = target.join("other");
    let group = if case == PairCase::Untracked {
        std::fs::write(&other, b"keep")?;
        entries.insert(
            0,
            hics_fm_ops::CopyBatchEntry {
                target: uri(&other)?.to_string(),
                identity: id(&other).await?.into(),
            },
        );
        engine.remember_copy_batch(entries, context()).await?
    } else {
        engine.remember_copy_batch(entries, job).await?
    };
    match case {
        PairCase::Edited => std::fs::write(target.join("b/file"), b"edited")?,
        PairCase::SwappedParents => {
            let saved = target.join("saved");
            std::fs::rename(target.join("a"), &saved)?;
            std::fs::rename(target.join("b"), target.join("a"))?;
            std::fs::rename(saved, target.join("b"))?;
        },
        _ => {},
    }
    drop(engine);
    let reopened = OperationEngine::open(&path, backend, Limits::default()).await?;
    let recorded = std::fs::read(&path)?;
    let result = reopened.undo_copy_batch(group, context()).await;
    if case == PairCase::Ordinary {
        assert_eq!(result?.len(), 2, "both verified names must be removed after restart");
        hics_fm_test_fs::assert_absent!(target.join("a/file"), "first copy survived Undo");
        hics_fm_test_fs::assert_absent!(target.join("b/file"), "second copy survived Undo");
    } else {
        assert!(
            matches!(
                result,
                Err(hics_fm_ops::OperationError::Backend(
                    hics_fm_vfs::VfsError::SourceChanged { .. }
                ))
            ),
            "Undo accepted a changed or unverified group"
        );
        assert_eq!(std::fs::read(&path)?, recorded, "rejected plan started deleting");
        if case == PairCase::Untracked {
            assert_eq!(std::fs::read(other)?, b"keep", "Undo ran before checking the whole plan");
        }
        let expected: &[u8] = if case == PairCase::Edited { b"edited" } else { b"original" };
        for name in ["a/file", "b/file"] {
            assert_eq!(std::fs::read(target.join(name))?, expected, "lost copied name {name}");
        }
    }
    for name in ["a/file", "b/file"] {
        assert_eq!(std::fs::read(source.join(name))?, b"original", "lost source name {name}");
    }
    Ok(())
}

#[tokio::test]
async fn hardlink_copy_undo_removes_verified_pair_after_restart()
-> Result<(), Box<dyn std::error::Error>> {
    hardlink_pair(PairCase::Ordinary).await
}

#[tokio::test]
async fn hardlink_copy_undo_refuses_edited_pair() -> Result<(), Box<dyn std::error::Error>> {
    hardlink_pair(PairCase::Edited).await
}

#[tokio::test]
async fn hardlink_copy_undo_refuses_swapped_parents() -> Result<(), Box<dyn std::error::Error>> {
    hardlink_pair(PairCase::SwappedParents).await
}

#[tokio::test]
async fn hardlink_copy_undo_declines_before_removing_either_name()
-> Result<(), Box<dyn std::error::Error>> {
    hardlink_pair(PairCase::Untracked).await
}

#[tokio::test]
async fn nested_raw_links_metadata_and_journal_are_preserved()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let source = root.path().join("source");
    let target = root.path().join("target");
    std::fs::create_dir_all(source.join("sub/empty"))?;
    std::fs::write(source.join("a"), b"payload")?;
    std::fs::hard_link(source.join("a"), source.join("sub/b"))?;
    std::fs::write(source.join(std::ffi::OsStr::from_bytes(b"raw-\xff\n")), b"raw")?;
    symlink("../missing", source.join("sub/broken"))?;
    std::fs::set_permissions(&source, std::fs::Permissions::from_mode(0o750))?;
    let plan = plan_tree(
        Arc::new(LocalBackend),
        uri(&source)?,
        id(&source).await?,
        TreeLimits::default(),
        context(),
    )
    .await?;
    let engine = OperationEngine::open(
        root.path().join("state/log"),
        Arc::new(LocalBackend),
        Limits::default(),
    )
    .await?;
    let receipts =
        engine.copy_tree(&plan, uri(&target)?, id(root.path()).await?, policy(), context()).await?;
    assert_eq!(receipts.len(), plan.steps.len());
    assert_eq!(std::fs::read(target.join("a"))?, b"payload");
    let first = std::fs::metadata(target.join("a"))?;
    let alias = std::fs::metadata(target.join("sub/b"))?;
    assert_eq!((first.dev(), first.ino(), first.nlink()), (alias.dev(), alias.ino(), 2));
    assert_eq!(std::fs::read(target.join(std::ffi::OsStr::from_bytes(b"raw-\xff\n")))?, b"raw");
    assert_eq!(std::fs::read_link(target.join("sub/broken"))?, Path::new("../missing"));
    assert_eq!(
        std::fs::metadata(target.join("a"))?.ino(),
        std::fs::metadata(target.join("sub/b"))?.ino()
    );
    assert_ne!(
        std::fs::metadata(source.join("a"))?.ino(),
        std::fs::metadata(target.join("a"))?.ino()
    );
    assert_eq!(std::fs::metadata(&target)?.mode() & 0o777, 0o750);
    assert!(target.join("sub/empty").is_dir(), "empty subdirectory missing at {target:?}");
    drop(engine);
    OperationEngine::open(root.path().join("state/log"), Arc::new(LocalBackend), Limits::default())
        .await?;
    Ok(())
}
#[tokio::test]
async fn invalid_order_self_target_and_existing_target_publish_nothing()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let source = root.path().join("source");
    std::fs::create_dir(&source)?;
    std::fs::write(source.join("file"), b"keep")?;
    let mut plan = plan_tree(
        Arc::new(LocalBackend),
        uri(&source)?,
        id(&source).await?,
        TreeLimits::default(),
        context(),
    )
    .await?;
    let journal = root.path().join("state/log");
    let engine =
        OperationEngine::open(journal.clone(), Arc::new(LocalBackend), Limits::default()).await?;
    let error = engine
        .copy_tree(&plan, uri(&source.join("nested"))?, id(&source).await?, policy(), context())
        .await
        .err()
        .ok_or("self copy accepted")?;
    assert!(error.completed.is_empty(), "invalid plan order published tree entries");
    hics_fm_test_fs::assert_absent!(source.join("nested"));
    let existing = root.path().join("existing");
    std::fs::create_dir(&existing)?;
    std::fs::write(existing.join("victim"), b"untouched")?;
    let error = engine
        .copy_tree(&plan, uri(&existing)?, id(root.path()).await?, policy(), context())
        .await
        .err()
        .ok_or("existing target accepted")?;
    assert!(error.completed.is_empty(), "self-target published tree entries");
    assert_eq!(std::fs::read(existing.join("victim"))?, b"untouched");
    let cancelled = context();
    cancelled.cancellation.cancel();
    let cancelled_target = root.path().join("cancelled");
    let failure = engine
        .copy_tree(&plan, uri(&cancelled_target)?, id(root.path()).await?, policy(), cancelled)
        .await
        .err()
        .ok_or("cancel accepted")?;
    assert!(failure.completed.is_empty(), "rejected target published tree entries");
    hics_fm_test_fs::assert_absent!(cancelled_target);
    plan.steps.insert(0, TreeStep::FinalizeDirectory(0));
    let error = engine
        .copy_tree(
            &plan,
            uri(&root.path().join("invalid"))?,
            id(root.path()).await?,
            policy(),
            context(),
        )
        .await
        .err()
        .ok_or("invalid order accepted")?;
    assert!(error.completed.is_empty(), "refused plan reported completed changes");
    hics_fm_test_fs::assert_absent!(root.path().join("invalid"));
    Ok(())
}
#[tokio::test]
async fn source_replacement_stops_after_root_without_rollback()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let source = root.path().join("source");
    std::fs::create_dir(&source)?;
    std::fs::write(source.join("file"), b"selected")?;
    let plan = plan_tree(
        Arc::new(LocalBackend),
        uri(&source)?,
        id(&source).await?,
        TreeLimits::default(),
        context(),
    )
    .await?;
    std::fs::rename(source.join("file"), root.path().join("retained"))?;
    std::fs::write(source.join("file"), b"victim")?;
    let engine = OperationEngine::open(
        root.path().join("state/log"),
        Arc::new(LocalBackend),
        Limits::default(),
    )
    .await?;
    let target = root.path().join("partial");
    let failure = engine
        .copy_tree(&plan, uri(&target)?, id(root.path()).await?, policy(), context())
        .await
        .err()
        .ok_or("replacement accepted")?;
    assert_eq!(failure.completed.len(), 1);
    assert!(
        target.is_dir(),
        "published tree root disappeared after source replacement at {target:?}"
    );
    hics_fm_test_fs::assert_absent!(target.join("file"));
    assert_eq!(std::fs::read(source.join("file"))?, b"victim");
    Ok(())
}

#[tokio::test]
async fn merge_only_journals_new_children_and_preserves_existing_directory_modes()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let source = root.path().join("source");
    let target = root.path().join("target");
    std::fs::create_dir_all(source.join("shared/new"))?;
    std::fs::create_dir_all(target.join("shared"))?;
    std::fs::set_permissions(source.join("shared"), std::fs::Permissions::from_mode(0o750))?;
    std::fs::set_permissions(target.join("shared"), std::fs::Permissions::from_mode(0o700))?;
    std::fs::write(source.join("shared/new/item"), b"new")?;
    std::fs::write(target.join("shared/kept"), b"old")?;
    let plan = plan_tree(
        Arc::new(LocalBackend),
        uri(&source)?,
        id(&source).await?,
        TreeLimits::default(),
        context(),
    )
    .await?;
    let engine = OperationEngine::open(
        root.path().join("state/log"),
        Arc::new(LocalBackend),
        Limits::default(),
    )
    .await?;
    let shared = target.join("shared");
    let before = id(&shared).await?;
    let mut job = context();
    job.copy_publications = Some(Arc::new(hics_fm_vfs::CopyPublications::default()));
    let receipts = engine
        .merge_tree(
            &plan,
            uri(&target)?,
            id(root.path()).await?,
            id(&target).await?,
            policy(),
            job.child(),
        )
        .await?;
    assert_eq!(id(&shared).await?, before, "merge replaced the shared directory");
    assert_eq!(
        std::fs::metadata(&shared)?.mode() & 0o777,
        0o700,
        "merge chmod on shared directory"
    );
    assert_eq!(std::fs::read(shared.join("kept"))?, b"old", "unrelated target changed");
    assert_eq!(std::fs::read(shared.join("new/item"))?, b"new", "nested file not published");
    let published = receipts.iter().map(|r| r.target.clone()).collect::<Vec<_>>();
    assert_eq!(
        published,
        vec![uri(&shared.join("new"))?, uri(&shared.join("new/item"))?, uri(&shared.join("new"))?],
        "only creation, file copy and metadata on the new directory belong in the journal"
    );
    let entries = receipts
        .iter()
        .filter_map(|receipt| {
            let identity = receipt
                .created_directory
                .or_else(|| receipt.copied.and_then(|c| c.published_identity))?;
            Some(hics_fm_ops::CopyBatchEntry {
                target: receipt.target.to_string(),
                identity: identity.into(),
            })
        })
        .collect();
    let op = engine.remember_copy_batch(entries, job).await?;
    drop(engine);
    let reopened = OperationEngine::open(
        root.path().join("state/log"),
        Arc::new(LocalBackend),
        Limits::default(),
    )
    .await?;
    let undone = reopened.undo_copy_batch(op, context()).await?;
    assert_eq!(undone.len(), 2, "undo must remove only the new child and new directory");
    hics_fm_test_fs::assert_absent!(shared.join("new"));
    assert_eq!(id(&shared).await?, before, "undo removed a preexisting directory");
    assert_eq!(std::fs::read(shared.join("kept"))?, b"old", "undo damaged unrelated content");
    Ok(())
}

#[tokio::test]
async fn merge_rejects_replaced_root_and_skips_symlink_subtrees_and_colliding_files()
-> Result<(), Box<dyn std::error::Error>> {
    use hics_fm_ops::OperationError;
    use hics_fm_vfs::VfsError;
    let root = tempfile::tempdir()?;
    let source = root.path().join("source");
    let target = root.path().join("target");
    let outside = root.path().join("outside");
    std::fs::create_dir_all(source.join("link"))?;
    std::fs::create_dir(&target)?;
    let old = id(&target).await?;
    std::fs::rename(&target, &outside)?;
    std::fs::create_dir(&target)?;
    symlink(&outside, target.join("link"))?;
    std::fs::write(source.join("link/forbidden"), b"stop")?;
    std::fs::write(source.join("existing"), b"incoming")?;
    std::fs::write(target.join("existing"), b"retained")?;
    std::fs::write(source.join("fresh"), b"published")?;
    let plan = plan_tree(
        Arc::new(LocalBackend),
        uri(&source)?,
        id(&source).await?,
        TreeLimits::default(),
        context(),
    )
    .await?;
    let engine = OperationEngine::open(
        root.path().join("state/log"),
        Arc::new(LocalBackend),
        Limits::default(),
    )
    .await?;
    let parent = id(root.path()).await?;
    let rejected = engine
        .merge_tree(&plan, uri(&target)?, parent, old, policy(), context())
        .await
        .err()
        .ok_or("replaced target accepted")?;
    assert!(
        matches!(&rejected.error, OperationError::Backend(VfsError::DestinationChanged { .. })),
        "stale merge root should reject before mutation, got {rejected:?}"
    );
    assert!(rejected.completed.is_empty(), "unexpected stale-root receipts {rejected:?}");
    hics_fm_test_fs::assert_absent!(target.join("fresh"));
    let partial = engine
        .merge_tree(&plan, uri(&target)?, parent, id(&target).await?, policy(), context())
        .await
        .err()
        .ok_or("nested conflict silently accepted")?;
    assert!(
        matches!(&partial.error, OperationError::Backend(VfsError::Io{source,..}) if source.kind() == std::io::ErrorKind::AlreadyExists),
        "expected a visible conflict, got {partial:?}"
    );
    assert_eq!(partial.completed.len(), 1, "only the fresh sibling should have a receipt");
    assert_eq!(
        partial.completed.first().map(|r| r.target.clone()),
        Some(uri(&target.join("fresh"))?),
        "incorrect retained publication"
    );
    assert_eq!(std::fs::read(target.join("fresh"))?, b"published", "independent sibling skipped");
    assert_eq!(std::fs::read(target.join("existing"))?, b"retained", "file collision overwritten");
    assert_eq!(std::fs::read_link(target.join("link"))?, outside, "link collision overwritten");
    hics_fm_test_fs::assert_absent!(outside.join("forbidden"));
    Ok(())
}
