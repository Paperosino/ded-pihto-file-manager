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
