//! copy link tests module (tests).
use super::*;

#[tokio::test]
async fn paste_links_uses_literal_bytes_preserves_existing_and_undoes_only_created()
-> Result<(), Box<dyn Error>> {
    let temp = tempfile::tempdir()?;
    let target = temp.path().join("target");
    let file = temp.path().join(std::ffi::OsStr::from_bytes(b"raw-\xff"));
    let folder = temp.path().join("folder");
    let existing = temp.path().join("existing");
    std::fs::create_dir(&target)?;
    std::fs::create_dir(&folder)?;
    std::fs::write(&file, b"data")?;
    std::fs::write(&existing, b"source")?;
    std::fs::write(target.join("existing"), b"keep")?;
    let sources = capture_sources(vec![uri(&file)?, uri(&folder)?, uri(&existing)?]).await;
    let engine = engine(temp.path()).await?;
    let ctx = || OpContext::new(DirGeneration(1));
    let report = link_batch::run(
        &engine,
        sources,
        uri(&target)?,
        ctx(),
        BatchOptions::default(),
        &mut |_| {},
    )
    .await;
    assert_eq!(
        (report.copied, report.skipped, report.failed),
        (2, 1, 1),
        "{:?} {}",
        report.rows,
        report.error
    );
    assert_eq!(report.snapshot_value(false)["symbolicLinks"], true);
    assert_eq!(report.presentation().snapshot_value(true)["symbolicLinks"], true);
    assert_eq!(report.snapshot_value(false)["hardlinks"], false);
    assert_eq!(report.rows[0]["uri"], uri(&file)?.to_string());
    assert_eq!(report.snapshot_value(true)["errors"], 0);
    assert_eq!(std::fs::read_link(target.join(file.file_name().ok_or("name")?))?, file);
    assert_eq!(std::fs::read_link(target.join("folder"))?, folder);
    let entries = report
        .created_targets
        .iter()
        .map(|(target, id)| hics_fm_ops::CopyBatchEntry {
            target: target.clone(),
            identity: (*id).into(),
        })
        .collect();
    let op = engine.remember_copy_batch(entries, ctx()).await?;
    engine.undo_copy_batch(op, ctx()).await?;
    assert_eq!(std::fs::read_dir(&target)?.count(), 1);
    assert_eq!(std::fs::read(target.join("existing"))?, b"keep");
    assert_eq!(std::fs::read(file)?, b"data");
    Ok(())
}

fn hard_options(keep_both: bool) -> BatchOptions {
    BatchOptions { hardlinks: true, keep_both, ..BatchOptions::default() }
}

#[tokio::test]
async fn explicit_links_share_bytes_preserve_conflicts_and_undo_only_new_names()
-> Result<(), Box<dyn Error>> {
    use std::os::unix::fs::MetadataExt;
    let root = tempfile::tempdir()?;
    let target = root.path().join("target");
    std::fs::create_dir(&target)?;
    let raw = std::ffi::OsStr::from_bytes(b"raw-\xff");
    let file = root.path().join(raw);
    let sibling = root.path().join("other");
    std::fs::write(&file, b"original")?;
    std::fs::hard_link(&file, &sibling)?;
    std::fs::write(target.join("other"), b"occupied")?;
    let sources = capture_sources(vec![uri(&file)?, uri(&sibling)?]).await;
    let engine = engine(root.path()).await?;
    let ctx = || OpContext::new(DirGeneration(1));
    let encoded = copy_sources::encode(&sources)?;
    let guard = conflicts::hardlink_destination(&encoded, uri(&target)?.as_str(), &ctx())
        .await
        .ok_or("link disabled")?;
    let mut context = ctx();
    context.destination_guard = Some(guard);
    let report = run_batch(
        &engine,
        &LocalBackend,
        sources,
        uri(&target)?,
        context,
        hard_options(true),
        &mut |_| {},
    )
    .await;
    assert_eq!(
        (report.copied, report.failed, report.bytes),
        (2, 0, 0),
        "{:?} {}",
        report.rows,
        report.error
    );
    assert_eq!(report.created_targets.len(), 2);
    let original = std::fs::metadata(&file)?;
    for (name, _) in &report.created_targets {
        let meta = std::fs::symlink_metadata(Path::new(std::ffi::OsStr::from_bytes(
            Uri::parse(name)?.local_bytes(),
        )))?;
        assert_eq!((meta.dev(), meta.ino(), meta.nlink()), (original.dev(), original.ino(), 4));
    }
    std::fs::write(target.join(raw), b"shared")?;
    assert_eq!(std::fs::read(&sibling)?, b"shared");
    let entries = report
        .created_targets
        .iter()
        .map(|(target, id)| hics_fm_ops::CopyBatchEntry {
            target: target.clone(),
            identity: (*id).into(),
        })
        .collect();
    let op = engine.remember_copy_batch(entries, ctx()).await?;
    engine.undo_copy_batch(op, ctx()).await?;
    assert_eq!(std::fs::read_dir(&target)?.count(), 1);
    assert_eq!(std::fs::read(target.join("other"))?, b"occupied");
    assert_eq!(std::fs::metadata(&file)?.nlink(), 2);
    assert_eq!(std::fs::read(file)?, b"shared");
    Ok(())
}

#[tokio::test]
async fn explicit_links_reject_mixed_selection_and_replaced_source_before_publication()
-> Result<(), Box<dyn Error>> {
    let root = tempfile::tempdir()?;
    let target = root.path().join("target");
    let file = root.path().join("file");
    let link = root.path().join("link");
    let other = root.path().join("other");
    std::fs::create_dir(&target)?;
    std::fs::write(&file, b"original")?;
    std::fs::write(&other, b"other")?;
    std::os::unix::fs::symlink(&file, &link)?;
    let engine = engine(root.path()).await?;
    for bad in [&target, &link, &other] {
        let sources = capture_sources(vec![uri(&file)?, uri(bad)?]).await;
        if bad == &other {
            std::fs::rename(&other, root.path().join("saved"))?;
            std::fs::write(&other, b"replaced")?;
        }
        let ctx = OpContext::new(DirGeneration(1));
        assert!(
            conflicts::hardlink_destination(
                &copy_sources::encode(&sources)?,
                uri(&target)?.as_str(),
                &ctx
            )
            .await
            .is_none(),
            "invalid selection must disable the action"
        );
        let report = run_batch(
            &engine,
            &LocalBackend,
            sources,
            uri(&target)?,
            ctx,
            hard_options(false),
            &mut |_| {},
        )
        .await;
        assert_eq!(report.copied, 0);
        assert!(report.failed > 0, "invalid source must be reported");
        assert_eq!(std::fs::read_dir(&target)?.count(), 0);
    }
    Ok(())
}
