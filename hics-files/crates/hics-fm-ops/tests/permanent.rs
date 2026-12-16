//! Permanent unlink is recorded but can never supply an Undo target.
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_ops::{EventKind, Journal, Limits, Mutation, MutationKind, OperationEngine, State};
use hics_fm_vfs::{Follow, OpContext, StatSync, VfsBackend};
use std::{fs, os::unix::fs::symlink, path::Path, sync::Arc};
type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;
fn cx() -> OpContext {
    OpContext::new(DirGeneration(1))
}
async fn capture(path: &Path) -> Test<Mutation> {
    let source = Uri::from_absolute_bytes(path.as_os_str().as_encoded_bytes())?;
    let expected = LocalBackend
        .stat(&source, Follow::NoFollow, StatSync::Refresh, cx())
        .await?
        .local_identity
        .ok_or("fixture identity")?;
    Ok(Mutation::DeletePermanent { source, expected })
}

#[tokio::test]
async fn unlink_never_becomes_an_inverse_even_after_reopening() -> Test {
    let dir = tempfile::tempdir()?;
    let leaf = dir.path().join("link");
    let file = dir.path().join("data");
    fs::write(&file, b"retained")?;
    symlink("data", &leaf)?;
    let path = dir.path().join("state/undo.jsonl");
    let engine =
        OperationEngine::open(path.clone(), Arc::new(LocalBackend), Limits::default()).await?;
    let op = engine.execute(capture(&leaf).await?, cx()).await?.op;
    assert!(!leaf.try_exists()?);
    assert_eq!(fs::read(&file)?, b"retained");
    assert_eq!(engine.latest_undo().await?, None);
    drop(engine);
    fs::write(&leaf, b"new owner")?;
    {
        let j = Journal::open_existing(&path, Limits::default())?;
        assert_eq!(j.state(op), Some(State::Committed));
        assert_eq!(j.events().len(), 3);
        assert!(matches!(
            j.events()[0].kind,
            EventKind::Begin { kind: MutationKind::DeletePermanent, observed: Some(_), .. }
        ));
        assert!(matches!(
            j.events()[1].kind,
            EventKind::StepDone { observed: None, created: None, .. }
        ));
    }
    let engine = OperationEngine::open(path, Arc::new(LocalBackend), Limits::default()).await?;
    assert_eq!(engine.latest_undo().await?, None);
    assert!(engine.undo_move(op, cx()).await.is_err());
    assert_eq!(fs::read(leaf)?, b"new owner");
    Ok(())
}

#[tokio::test]
async fn replacement_directory_cancellation_and_journal_capacity_prevent_unlink() -> Test {
    let dir = tempfile::tempdir()?;
    let leaf = dir.path().join("data");
    fs::write(&leaf, b"original")?;
    let old = capture(&leaf).await?;
    fs::rename(&leaf, dir.path().join("old"))?;
    fs::write(&leaf, b"replacement")?;
    let path = dir.path().join("state/undo.jsonl");
    let engine =
        OperationEngine::open(path.clone(), Arc::new(LocalBackend), Limits::default()).await?;
    assert!(engine.execute(old, cx()).await.is_err());
    assert!(engine.execute(capture(dir.path()).await?, cx()).await.is_err());
    let cancelled = cx();
    cancelled.cancellation.cancel();
    assert!(engine.execute(capture(&leaf).await?, cancelled).await.is_err());
    drop(engine);
    let engine = OperationEngine::open(
        path,
        Arc::new(LocalBackend),
        Limits { bytes: 64, record_bytes: 64, ..Limits::default() },
    )
    .await?;
    assert!(engine.execute(capture(&leaf).await?, cx()).await.is_err());
    assert_eq!(fs::read(leaf)?, b"replacement");
    assert_eq!(fs::read(dir.path().join("old"))?, b"original");
    Ok(())
}

#[tokio::test]
async fn incomplete_delete_history_blocks_replay_and_preserves_a_reused_name() -> Test {
    for completed in [1, 2] {
        let dir = tempfile::tempdir()?;
        let leaf = dir.path().join("item");
        let path = dir.path().join("state/undo.jsonl");
        fs::write(&leaf, b"original")?;
        let engine =
            OperationEngine::open(path.clone(), Arc::new(LocalBackend), Limits::default()).await?;
        let op = engine.execute(capture(&leaf).await?, cx()).await?.op;
        drop(engine);
        let history = fs::read_to_string(&path)?;
        let prefix: String = history.split_inclusive('\n').take(completed).collect();
        fs::write(&path, prefix)?;
        fs::write(&leaf, b"unrelated")?;
        assert!(
            matches!(
                OperationEngine::open(path.clone(), Arc::new(LocalBackend), Limits::default())
                    .await,
                Err(hics_fm_ops::OperationError::RecoveryRequired)
            ),
            "accepted incomplete journal of {completed} events"
        );
        let recovery =
            OperationEngine::open_for_recovery(path, Arc::new(LocalBackend), Limits::default())
                .await?;
        let entries = recovery.recovery_entries().await?;
        assert_eq!(entries.len(), 1, "unresolved irreversible operation {op:?}");
        assert_eq!(entries[0].kind, MutationKind::DeletePermanent);
        assert_eq!(entries[0].state, State::Pending);
        assert_eq!(recovery.latest_undo().await?, None);
        assert_eq!(fs::read(&leaf)?, b"unrelated", "recovery replayed a destructive operation");
    }
    Ok(())
}
