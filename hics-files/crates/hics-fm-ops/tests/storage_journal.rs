//! Durable remote adapter admission and redaction, including restart.
use hics_fm_backend_local::LocalBackend;
use hics_fm_ops::{EventKind, Journal, Limits, OperationEngine, StorageOutcome};
use std::sync::Arc;
type Result = std::result::Result<(), Box<dyn std::error::Error>>;

#[tokio::test]
async fn remote_attempts_share_an_id_and_never_grant_a_local_inverse() -> Result {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("undo.jsonl");
    let engine =
        OperationEngine::open(path.clone(), Arc::new(LocalBackend), Limits::default()).await?;
    assert!(
        engine.begin_storage("upload?secret").await.is_err(),
        "arbitrary labels must be refused"
    );
    assert_eq!(std::fs::metadata(&path)?.len(), 0);
    for action in [
        "folder",
        "copy",
        "rename",
        "renameReplace",
        "upload",
        "replace",
        "delete",
        "download",
        "importJpeg",
        "sendCamera",
    ] {
        let attempt = engine.begin_storage(action).await?;
        let id = attempt.id();
        let data = std::fs::read_to_string(&path)?;
        assert!(
            data.lines().last().is_some_and(|s| s.contains(&id.to_string()) && s.contains(action)),
            "intent missing before {action}"
        );
        attempt.finish(StorageOutcome::Confirmed).await?;
    }
    for outcome in
        [StorageOutcome::Cancelled, StorageOutcome::Unconfirmed, StorageOutcome::TimedOut]
    {
        engine.begin_storage("upload").await?.finish(outcome).await?;
    }
    drop(engine);
    let journal = Journal::open(&path, Limits::default())?;
    assert_eq!(journal.events().len(), 36);
    assert_eq!(journal.unresolved().count(), 0);
    for group in journal.events()[..30].as_chunks::<3>().0 {
        assert!(
            group.iter().all(|e| e.op == group[0].op),
            "checkpoint and commit must share the ULID"
        );
        assert!(
            matches!(
                group[1].kind,
                EventKind::StepDone { created: None, tmp: None, observed: None, .. }
            ),
            "storage record must never name a local inverse"
        );
    }
    Ok(())
}

#[tokio::test]
async fn interrupted_storage_requires_review_after_restart() -> Result {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("undo.jsonl");
    let engine =
        OperationEngine::open(path.clone(), Arc::new(LocalBackend), Limits::default()).await?;
    let intent = engine.begin_storage("delete").await?;
    let id = intent.id();
    drop(intent);
    assert!(
        engine.begin_storage("upload").await.is_err(),
        "interrupted journal must block new mutations"
    );
    drop(engine);
    let journal = Journal::open(&path, Limits::default())?;
    assert_eq!(journal.unresolved().collect::<Vec<_>>(), vec![id]);
    Ok(())
}

#[tokio::test]
async fn forged_storage_history_cannot_name_an_object_or_skip_confirmation() -> Result {
    use hics_fm_ops::Event;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("undo.jsonl");
    let engine =
        OperationEngine::open(path.clone(), Arc::new(LocalBackend), Limits::default()).await?;
    let intent = engine.begin_storage("replace").await?;
    let id = intent.id();
    drop(intent);
    drop(engine);
    let mut journal = Journal::open(&path, Limits::default())?;
    let original = std::fs::read(&path)?;
    for invalid in [
        EventKind::StepDone {
            observed: None,
            created: Some("file:///other".into()),
            tmp: None,
            step: 0,
            unsafe_direct: false,
        },
        EventKind::StepDone {
            observed: None,
            created: None,
            tmp: None,
            step: 1,
            unsafe_direct: false,
        },
        EventKind::Commit { items: 1, bytes: 0, warnings: None },
        EventKind::Abort { reason: "raw server diagnostic".into() },
    ] {
        let event = Event::new(id, invalid)?;
        assert!(journal.append(event).is_err(), "unexpected storage transition was accepted");
        assert_eq!(std::fs::read(&path)?, original, "rejected transition changed history");
    }
    drop(journal);
    let engine =
        OperationEngine::open_for_recovery(path.clone(), Arc::new(LocalBackend), Limits::default())
            .await?;
    let entries = engine.recovery_entries().await?;
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].op, id);
    assert_eq!(entries[0].target, "replace");
    assert_eq!(entries[0].source, None);
    Ok(())
}
