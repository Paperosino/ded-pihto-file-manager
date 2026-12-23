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
