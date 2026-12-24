use super::*;
use std::fs;

async fn input(paths: &[&Path]) -> TestResult<Vec<(Uri, LocalIdentity)>> {
    let mut entries = Vec::new();
    for p in paths {
        entries.push((uri(p)?, identity(p).await?));
    }
    Ok(entries)
}
fn dirs(p: &Path) -> TestResult<(PathBuf, PathBuf, PathBuf)> {
    let a = p.join("a");
    let b = p.join("b");
    let c = p.join("c");
    for d in [&a, &b, &c] {
        fs::create_dir(d)?;
    }
    Ok((a, b, c))
}
async fn open(p: &Path) -> TestResult<OperationEngine> {
    Ok(OperationEngine::open(p.join("state/journal"), Arc::new(LocalBackend), Limits::default())
        .await?)
}
#[tokio::test]
async fn multiple_parents_raw_name_hardlinks_restart_undo_redo() -> TestResult {
    let dir = tempfile::tempdir()?;
    let p = dir.path();
    let (a, b, c) = dirs(p)?;
    let raw = std::ffi::OsString::from_vec(vec![b'x', 0xff]);
    let x = a.join(&raw);
    let y = b.join("alias");
    fs::write(&x, b"payload")?;
    fs::hard_link(&x, &y)?;
    let link = a.join("link");
    std::os::unix::fs::symlink("../missing", &link)?;
    let folder = b.join("folder");
    fs::create_dir(&folder)?;
    fs::write(folder.join("child"), b"inside")?;
    let before = input(&[&x, &y, &link, &folder]).await?;
    let engine = open(p).await?;
    let receipt =
        engine.try_move_group(&before, &uri(&c)?, context()).await?.ok_or("missing move")?;
    assert_eq!(identity(&c.join(&raw)).await?, identity(&c.join("alias")).await?);
    assert_eq!(fs::read_link(c.join("link"))?, PathBuf::from("../missing"));
    assert_eq!(fs::read(c.join("folder/child"))?, b"inside");
    assert_eq!(fs::read_dir(&a)?.count() + fs::read_dir(&b)?.count(), 0);
    close(engine).await;
    let journal = p.join("state/journal");
    assert_eq!(Journal::latest_batch(&journal)?, Some(receipt.op));
    assert!(Journal::is_grouped_move(&journal, receipt.op)?, "lost move kind during replay");
    let engine = open(p).await?;
    assert_eq!(engine.latest_undo().await?, Some((receipt.op, true)));
    let active = engine.undo_state().await?;
    assert_eq!(active.kind, Some(hics_fm_ops::UndoKind::MoveGroup));
    let inverse = engine.undo_batch(receipt.op, context()).await?;
    assert_eq!(input(&[&x, &y, &link, &folder]).await?, before);
    assert_eq!(fs::read_dir(&c)?.count(), 0);
    assert!(engine.undo_batch(receipt.op, context()).await.is_err(), "duplicate undo succeeded");
    close(engine).await;
    let engine = open(p).await?;
    assert_eq!(engine.latest_redo().await?, Some(inverse.op));
    assert!(engine.undo_batch(inverse.op, context()).await.is_err(), "wrong direction accepted");
    let again = engine.redo_batch(inverse.op, context()).await?;
    assert_eq!(fs::read(c.join("alias"))?, b"payload");
    assert_eq!(fs::read_dir(c)?.count(), 4);
    close(engine).await;
    assert_eq!(Journal::undo_offers(&journal)?, (Some((again.op, true)), None, true));
    let engine = open(p).await?;
    assert!(engine.redo_batch(again.op, context()).await.is_err(), "redo accepted forward receipt");
    engine.undo_batch(again.op, context()).await?;
    assert_eq!(input(&[&x, &y, &link, &folder]).await?, before);
    close(engine).await;
    Ok(())
}

#[tokio::test]
async fn stale_parent_leaf_and_conflict_never_partially_undo() -> TestResult {
    for scenario in ["source_parent", "target_parent", "leaf", "conflict"] {
        let dir = tempfile::tempdir()?;
        let p = dir.path();
        let (a, b, c) = dirs(p)?;
        let x = a.join("first");
        let y = b.join("second");
        fs::write(&x, b"x")?;
        fs::write(&y, b"y")?;
        let engine = open(p).await?;
        let op = engine
            .try_move_group(&input(&[&x, &y]).await?, &uri(&c)?, context())
            .await?
            .ok_or("missing move")?
            .op;
        let old = p.join("retained");
        match scenario {
            "source_parent" => {
                fs::rename(&b, &old)?;
                fs::create_dir(&b)?;
            },
            "target_parent" => {
                fs::rename(&c, &old)?;
                fs::create_dir(&c)?;
                for name in ["first", "second"] {
                    fs::hard_link(old.join(name), c.join(name))?;
                }
            },
            "leaf" => {
                fs::rename(c.join("second"), &old)?;
                fs::write(c.join("second"), b"foreign")?;
            },
            _ => fs::write(&y, b"foreign")?,
        }
        assert!(engine.undo_batch(op, context()).await.is_err(), "unsafe undo: {scenario}");
        hics_fm_test_fs::assert_absent!(x);
        assert_eq!(fs::read(c.join("first"))?, b"x");
        assert_eq!(fs::read_dir(&c)?.count(), 2);
        assert_eq!(engine.latest_undo().await?, Some((op, true)));
        if scenario == "conflict" {
            assert_eq!(fs::read(&y)?, b"foreign");
            fs::rename(&y, &old)?;
            engine.undo_batch(op, context()).await?;
            assert_eq!(fs::read(y)?, b"y");
            assert_eq!(fs::read(old)?, b"foreign");
        } else if scenario == "leaf" {
            assert_eq!(fs::read(c.join("second"))?, b"foreign");
            assert_eq!(fs::read(old)?, b"y");
        }
        close(engine).await;
    }
    Ok(())
}

#[tokio::test]
async fn interrupted_cross_parent_publication_compensates_all_steps() -> TestResult {
    for cancel in [false, true] {
        let dir = tempfile::tempdir()?;
        let p = dir.path();
        let (a, b, c) = dirs(p)?;
        let x = a.join("first");
        let y = b.join("second");
        fs::write(&x, b"x")?;
        fs::write(&y, b"y")?;
        let original = input(&[&x, &y]).await?;
        let cx = context();
        let backend = Fault {
            calls: AtomicUsize::new(0),
            fail_at: 3,
            foreign: None,
            cancel_after_first: cancel.then(|| cx.clone()),
        };
        let engine =
            OperationEngine::open(p.join("state/journal"), Arc::new(backend), Limits::default())
                .await?;
        assert!(
            engine.try_move_group(&original, &uri(&c)?, cx).await.is_err(),
            "injected interruption did not stop publication"
        );
        assert_eq!(input(&[&x, &y]).await?, original);
        assert_eq!(fs::read_dir(c)?.count(), 0);
        assert_eq!(fs::read_dir(a)?.count(), 1);
        assert_eq!(fs::read_dir(b)?.count(), 1);
        assert_eq!(engine.latest_undo().await?, None);
        close(engine).await;
    }
    Ok(())
}
