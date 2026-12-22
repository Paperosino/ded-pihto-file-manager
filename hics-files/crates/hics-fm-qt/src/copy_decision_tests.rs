//! Mixed no-clobber policies are indexed by the original request, not the conflict list.
use super::*;

#[test]
fn malformed_policy_cannot_enable_keep_both() {
    for invalid in ["[-1]", "[10000]", "[true]", "null", "{}", "[1.2]"] {
        assert!(ConflictPolicy::decode(false, invalid).is_none(), "invalid policy {invalid}");
    }
    assert!(
        ConflictPolicy::decode(false, &" ".repeat(65537)).is_none(),
        "oversized policy accepted"
    );
}

#[tokio::test]
async fn hundred_conflicts_preserve_originals_and_undo_mixed_batch() -> Result<(), Box<dyn Error>> {
    let root = tempfile::tempdir()?;
    let target = root.path().join("target");
    std::fs::create_dir(&target)?;
    let mut input = Vec::new();
    for index in 0..=100 {
        let name = format!("entry-{index}.txt");
        let file = root.path().join(&name);
        std::fs::write(&file, format!("source-{index}"))?;
        input.push(uri(&file)?);
        if index != 0 {
            std::fs::write(target.join(name), format!("existing-{index}"))?;
        }
    }
    let engine = engine(root.path()).await?;
    let ctx = || OpContext::new(DirGeneration(1));
    let sources = capture_sources(input).await;
    let encoded = copy_sources::encode(&sources)?;
    assert_eq!(
        conflicts::conflicts(&encoded, uri(&target)?.as_str(), &ctx()).await,
        Some((1..=100).collect())
    );
    let report = run_batch(
        &engine,
        &LocalBackend,
        sources,
        uri(&target)?,
        ctx(),
        BatchOptions {
            keep_both: true,
            exceptions: (1..=100).step_by(2).collect(),
            ..BatchOptions::default()
        },
        &mut |_| {},
    )
    .await;
    assert_eq!(
        (report.processed, report.copied, report.skipped, report.created_targets.len()),
        (101, 51, 50, 51),
        "{}",
        report.error
    );
    assert_eq!(std::fs::read_dir(&target)?.count(), 151);
    for i in 1..=100 {
        let numbered = target.join(format!("entry-{i} (2).txt"));
        if i % 2 == 0 {
            assert_eq!(std::fs::read_to_string(numbered)?, format!("source-{i}"));
        } else {
            assert_eq!(
                std::fs::symlink_metadata(numbered).err().map(|e| e.kind()),
                Some(std::io::ErrorKind::NotFound)
            );
        }
    }
    let entries = report
        .created_targets
        .into_iter()
        .map(|(target, id)| hics_fm_ops::CopyBatchEntry { target, identity: id.into() })
        .collect();
    let op = engine.remember_copy_batch(entries, ctx()).await?;
    engine.undo_copy_batch(op, ctx()).await?;
    assert_eq!(std::fs::read_dir(&target)?.count(), 100);
    for i in 1..=100 {
        let name = format!("entry-{i}.txt");
        assert_eq!(std::fs::read_to_string(target.join(&name))?, format!("existing-{i}"));
        assert_eq!(std::fs::read_to_string(root.path().join(name))?, format!("source-{i}"));
    }
    Ok(())
}

#[tokio::test]
async fn pair_override_numbers_past_newcomer_and_skips_directory() -> Result<(), Box<dyn Error>> {
    let root = tempfile::tempdir()?;
    let target = root.path().join("target");
    let a = root.path().join("a.txt");
    let b = root.path().join("b");
    std::fs::create_dir(&target)?;
    std::fs::write(&a, b"first")?;
    std::fs::write(&b, b"second")?;
    std::fs::write(target.join("a.txt"), b"occupied")?;
    std::fs::create_dir(target.join("b"))?;
    std::fs::write(target.join("b/keep"), b"intact")?;
    let sources = capture_sources(vec![uri(&a)?, uri(&b)?]).await;
    let ctx = OpContext::new(DirGeneration(1));
    let conflicts =
        conflicts::conflicts(&copy_sources::encode(&sources)?, uri(&target)?.as_str(), &ctx).await;
    assert_eq!(conflicts, Some(vec![0, 1]));
    std::fs::write(target.join("a (2).txt"), b"newcomer")?;
    let policy = ConflictPolicy::decode(false, "[0]").ok_or("rejected policy")?;
    let report = run_batch(
        &engine(root.path()).await?,
        &LocalBackend,
        sources,
        uri(&target)?,
        ctx,
        BatchOptions {
            keep_both: policy.keep_both,
            exceptions: policy.exceptions,
            ..BatchOptions::default()
        },
        &mut |_| {},
    )
    .await;
    assert_eq!((report.copied, report.skipped), (1, 1), "{:?}", report.rows);
    assert_eq!(std::fs::read(target.join("a.txt"))?, b"occupied");
    assert_eq!(std::fs::read(target.join("a (2).txt"))?, b"newcomer");
    assert_eq!(std::fs::read(target.join("a (3).txt"))?, b"first");
    assert_eq!(std::fs::read(target.join("b/keep"))?, b"intact");
    Ok(())
}
