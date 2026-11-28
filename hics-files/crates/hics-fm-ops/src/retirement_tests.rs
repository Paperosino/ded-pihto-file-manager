use super::*;
use crate::{Limits, Mutation};
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::DirGeneration;
use hics_fm_vfs::{Follow, StatSync, VfsBackend};
use std::{fs, sync::Arc};
type TestResult = Result<(), Box<dyn std::error::Error>>;
fn context() -> OpContext {
    OpContext::new(DirGeneration(1))
}
fn uri(path: &std::path::Path) -> Result<Uri, Box<dyn std::error::Error>> {
    use std::os::unix::ffi::OsStrExt;
    Ok(Uri::from_absolute_bytes(path.as_os_str().as_bytes())?)
}
#[tokio::test]
async fn dropped_review_is_durable_visible_and_blocks_new_mutations_without_deleting_data()
-> TestResult {
    let root = tempfile::tempdir()?;
    let source = root.path().join("source");
    fs::create_dir(&source)?;
    fs::write(source.join("file"), b"kept")?;
    let original = uri(&source)?;
    let retained = uri(&root.path().join("quarantine/payload"))?;
    let backend = Arc::new(LocalBackend);
    let selected = backend
        .stat(&original, Follow::NoFollow, StatSync::Refresh, context())
        .await?
        .local_identity
        .ok_or("fixture identity")?;
    let engine =
        OperationEngine::open(root.path().join("state/journal.jsonl"), backend, Limits::default())
            .await?;
    let review = engine
        .begin_retirement_review(original.clone(), retained.clone(), selected, context())
        .await?;
    let op = review.op();
    drop(review);
    let report = engine.recovery_report().await?;
    assert_eq!(report.pending.len(), 1);
    assert_eq!(report.pending[0].op, op);
    assert_eq!(report.pending[0].retirement, Some(RetirementIntent::RetainedSource));
    assert_eq!(serde_json::to_value(&report.pending[0])?["retirement"], "retained_source");
    assert_eq!(report.pending[0].source.as_deref(), Some(original.as_str()));
    assert_eq!(report.pending[0].target, retained.to_string());
    assert!(matches!(
        engine
            .execute(
                Mutation::Mkdir { target: uri(&root.path().join("must-not-create"))?, mode: 0o700 },
                context()
            )
            .await,
        Err(OperationError::RecoveryRequired)
    ));
    assert_eq!(fs::read(source.join("file"))?, b"kept");
    engine.acknowledge_reviewed(op, context()).await?;
    assert!(engine.recovery_report().await?.pending.is_empty());
    assert_eq!(fs::read(source.join("file"))?, b"kept");
    Ok(())
}
#[tokio::test]
async fn retained_observation_requires_review_and_review_does_not_purge_payload() -> TestResult {
    let root = tempfile::tempdir()?;
    let source = root.path().join("source");
    let private = root.path().join(".hics-retained-review");
    fs::create_dir(&source)?;
    fs::create_dir(&private)?;
    fs::write(source.join("file"), b"recover me")?;
    let backend = Arc::new(LocalBackend);
    let original = uri(&source)?;
    let target = uri(&private.join("payload"))?;
    let selected = backend
        .stat(&original, Follow::NoFollow, StatSync::Refresh, context())
        .await?
        .local_identity
        .ok_or("fixture identity")?;
    let engine =
        OperationEngine::open(root.path().join("state/journal.jsonl"), backend, Limits::default())
            .await?;
    let review =
        engine.begin_retirement_review(original, target.clone(), selected, context()).await?;
    fs::rename(&source, private.join("payload"))?; // explicit controlled claim boundary
    let op = review.retained(Some((target.clone(), selected))).await?;
    let report = engine.recovery_report().await?;
    assert_eq!(report.pending.len(), 1);
    assert_eq!(report.pending[0].completed_steps, 1);
    engine.acknowledge_reviewed(op, context()).await?;
    let history = engine.retained_source_reviews(0, 200).await?;
    assert_eq!(history.items.len(), 1);
    assert!(history.items[0].reviewed);
    assert!(!history.items[0].restored, "review must not hide or purge retained data");
    assert_eq!(fs::read(private.join("payload/file"))?, b"recover me");
    assert!(engine.recovery_report().await?.pending.is_empty());
    Ok(())
}

#[tokio::test]
async fn explicit_restore_requires_review_and_never_replaces_original_name_occupant() -> TestResult
{
    let root = tempfile::tempdir()?;
    let source = root.path().join("source");
    let private = root.path().join(".hics-retained-review");
    fs::create_dir(&source)?;
    fs::create_dir(&private)?;
    fs::write(source.join("file"), b"retained")?;
    let backend = Arc::new(LocalBackend);
    let original = uri(&source)?;
    let payload = uri(&private.join("payload"))?;
    let selected = backend
        .stat(&original, Follow::NoFollow, StatSync::Refresh, context())
        .await?
        .local_identity
        .ok_or("fixture identity")?;
    let engine =
        OperationEngine::open(root.path().join("state/journal.jsonl"), backend, Limits::default())
            .await?;
    let review =
        engine.begin_retirement_review(original, payload.clone(), selected, context()).await?;
    fs::rename(&source, private.join("payload"))?;
    let op = review.retained(Some((payload.clone(), selected))).await?;
    assert!(matches!(
        engine.restore_retained_source(op, context()).await,
        Err(OperationError::RecoveryRequired)
    ));
    engine.acknowledge_reviewed(op, context()).await?;
    fs::create_dir(&source)?;
    fs::write(source.join("new"), b"keep occupant")?;
    assert!(engine.restore_retained_source(op, context()).await.is_err());
    assert_eq!(fs::read(source.join("new"))?, b"keep occupant");
    assert_eq!(fs::read(private.join("payload/file"))?, b"retained");
    fs::rename(&source, root.path().join("occupant-saved"))?;
    assert!(engine.restore_retained_source(op, context()).await.is_err());
    assert_eq!(fs::read(private.join("payload/file"))?, b"retained");
    Ok(())
}

#[tokio::test]
async fn dropped_gui_awaiter_keeps_owned_admission_until_worker_result_is_recorded() -> TestResult {
    let root = tempfile::tempdir()?;
    let source = root.path().join("source");
    fs::create_dir(&source)?;
    let backend = Arc::new(LocalBackend);
    let original = uri(&source)?;
    let selected = backend
        .stat(&original, Follow::NoFollow, StatSync::Refresh, context())
        .await?
        .local_identity
        .ok_or("fixture identity")?;
    let engine =
        OperationEngine::open(root.path().join("state/journal.jsonl"), backend, Limits::default())
            .await?;
    let review = engine
        .begin_retirement_review(
            original,
            uri(&root.path().join(".hics-retained-test/payload"))?,
            selected,
            context(),
        )
        .await?;
    let (started, entered) = tokio::sync::oneshot::channel();
    let (release, wait) = tokio::sync::oneshot::channel();
    let caller = tokio::spawn(review.run_retirement(context(), move |ctx| async move {
        let _ = started.send(());
        wait.await.map_err(|error| hics_fm_vfs::VfsError::Worker(error.to_string()))?;
        assert!(ctx.cancellation.is_cancelled(), "dropping GUI must cancel admitted work");
        Ok((42u32, None))
    }));
    entered.await?;
    caller.abort();
    assert!(caller.await.is_err());
    assert_eq!(
        engine.0.running.available_permits(),
        super::super::RUNNING as usize - 1,
        "engine drain must still observe the owned retirement worker"
    );
    release.send(()).map_err(|_| "worker disappeared")?;
    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        while engine.0.running.available_permits() != super::super::RUNNING as usize {
            tokio::task::yield_now().await;
        }
    })
    .await?;
    let report = engine.recovery_report().await?;
    assert_eq!(report.pending.len(), 1);
    assert_eq!(report.pending[0].completed_steps, 1);
    assert!(source.exists());
    Ok(())
}

#[tokio::test]
async fn unknown_claim_never_fabricates_created_from_begin_target() -> TestResult {
    let root = tempfile::tempdir()?;
    let source = root.path().join("source");
    fs::create_dir(&source)?;
    let backend = Arc::new(LocalBackend);
    let original = uri(&source)?;
    let selected = backend
        .stat(&original, Follow::NoFollow, StatSync::Refresh, context())
        .await?
        .local_identity
        .ok_or("fixture identity")?;
    let engine =
        OperationEngine::open(root.path().join("state/journal.jsonl"), backend, Limits::default())
            .await?;
    let intended = uri(&root.path().join(".hics-retained-unknown/payload"))?;
    let review =
        engine.begin_retirement_review(original, intended.clone(), selected, context()).await?;
    review.retained(None).await?;
    let page = engine.retained_source_reviews(0, 500).await?;
    assert_eq!(page.total, 1);
    assert_eq!(page.items[0].intended_payload, intended.to_string());
    assert_eq!(page.items[0].payload, None);
    assert!(!page.truncated);
    let empty = engine.retained_source_reviews(0, 0).await?;
    assert_eq!(empty.total, 1);
    assert!(empty.items.is_empty() && empty.truncated);
    Ok(())
}

#[test]
fn snapshot_history_is_read_only_preserves_torn_bytes_and_never_creates_missing_paths() -> TestResult
{
    use std::io::Write;
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let root = tempfile::tempdir()?;
    let path = root.path().join("undo.jsonl");
    let op = OpId::new()?;
    let intended = "file:///original/.hics-retained-test/payload";
    let actual = "file:///renamed/.hics-retained-test/payload";
    {
        let mut journal = crate::Journal::open(&path, Limits::default())?;
        let mut begin = Event::new(
            op,
            EventKind::Begin {
                source: Some("file:///original/source".to_owned()),
                target: intended.to_owned(),
                kind: MutationKind::Rename,
                observed: None,
                copy: None,
                mkdir: None,
                hardlink: None,
                directory_metadata: None,
                symlink: None,
            },
        )?;
        begin.v = 2;
        begin.retirement = Some(RetirementIntent::RetainedSource);
        journal.append(begin)?;
        journal.append(Event::new(
            op,
            EventKind::StepDone {
                observed: None,
                step: 0,
                created: Some(actual.to_owned()),
                tmp: None,
            },
        )?)?;
        journal.sync_for_recovery()?;
    }
    // An incomplete final record must be observed, never repaired by history inspection.
    fs::OpenOptions::new().append(true).open(&path)?.write_all(b"{\"torn\":")?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o400))?;
    let before = fs::metadata(&path)?;
    let bytes = fs::read(&path)?;
    let page = inspect_retained_source_file(&path, Limits::default(), 0, 500)?;
    assert_eq!(page.total, 1);
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].intended_payload, intended);
    assert_eq!(page.items[0].payload.as_deref(), Some(actual));
    assert!(!page.truncated);
    let empty = inspect_retained_source_file(&path, Limits::default(), 0, 0)?;
    assert!(empty.items.is_empty() && empty.truncated);
    let after = fs::metadata(&path)?;
    assert_eq!(fs::read(&path)?, bytes);
    assert_eq!((before.mtime(), before.mtime_nsec()), (after.mtime(), after.mtime_nsec()));
    assert_eq!(after.mode() & 0o777, 0o400);
    let missing = root.path().join("missing.jsonl");
    assert!(inspect_retained_source_file(&missing, Limits::default(), 0, 200).is_err());
    assert!(!missing.exists());
    let missing_parent = root.path().join("missing-parent/undo.jsonl");
    assert!(inspect_retained_source_file(&missing_parent, Limits::default(), 0, 200).is_err());
    assert!(!root.path().join("missing-parent").exists());
    Ok(())
}

#[test]
fn only_explicit_intent_is_retained_and_reverse_rename_cannot_claim_restore() -> TestResult {
    let root = tempfile::tempdir()?;
    let path = root.path().join("undo.jsonl");
    let source = "file:///original/source";
    // The explicit marker works independently of a naming convention.
    let target = "file:///somewhere/ordinary-name";
    let make_begin = |op, source: &str, target: &str| {
        Event::new(
            op,
            EventKind::Begin {
                source: Some(source.to_owned()),
                target: target.to_owned(),
                kind: MutationKind::Rename,
                observed: None,
                copy: None,
                mkdir: None,
                hardlink: None,
                directory_metadata: None,
                symlink: None,
            },
        )
    };
    let known = OpId::new()?;
    let unknown = OpId::new()?;
    let legacy = OpId::new()?;
    {
        let mut journal = crate::Journal::open(&path, Limits::default())?;
        journal.append(make_begin(
            legacy,
            source,
            "file:///x/.hics-retained-lookalike/payload",
        )?)?;
        journal.append(Event::new(
            legacy,
            EventKind::StepDone {
                observed: None,
                step: 0,
                created: Some("file:///x/.hics-retained-lookalike/payload".into()),
                tmp: None,
            },
        )?)?;
        let prefix = fs::read(&path)?;
        for (op, created) in [(known, Some(target.to_owned())), (unknown, None)] {
            let mut begin = make_begin(op, source, target)?;
            begin.v = 2;
            begin.retirement = Some(RetirementIntent::RetainedSource);
            journal.append(begin)?;
            journal.append(Event::new(
                op,
                EventKind::StepDone { observed: None, step: 0, created, tmp: None },
            )?)?;
            journal.append(Event::new(op, EventKind::Reviewed)?)?;
        }
        let inverse = OpId::new()?;
        journal.append(make_begin(inverse, target, source)?)?;
        journal.append(Event::new(
            inverse,
            EventKind::Commit { warnings: None, items: 1, bytes: 0 },
        )?)?;
        assert!(fs::read(&path)?.starts_with(&prefix));
        let recovery = crate::recovery_entries(&journal);
        let legacy_row =
            recovery.iter().find(|entry| entry.op == legacy).ok_or("legacy recovery")?;
        assert_eq!(legacy_row.retirement, None);
        assert!(serde_json::to_value(legacy_row)?.get("retirement").is_none());
    }
    let bytes = fs::read(&path)?;
    let page = inspect_retained_source_file(&path, Limits::default(), 0, 200)?;
    assert_eq!(page.total, 2, "path-shaped v1 Rename must remain ordinary history");
    assert_eq!(page.items[0].op, known);
    assert_eq!(page.items[0].payload.as_deref(), Some(target));
    assert_eq!(page.items[1].op, unknown);
    assert_eq!(page.items[1].payload, None, "intent is never a confirmed-location fallback");
    assert!(page.items.iter().all(|item| item.reviewed && !item.restored));
    let second = inspect_retained_source_file(&path, Limits::default(), 1, 1)?;
    assert_eq!(second.total, 2);
    assert_eq!(second.items.len(), 1);
    assert_eq!(second.items[0].op, unknown);
    assert!(second.items[0].reviewed);
    assert_eq!(second.items[0].payload, None);
    assert!(!second.truncated);
    let first = inspect_retained_source_file(&path, Limits::default(), 0, 1)?;
    assert_eq!(first.items[0].op, known);
    assert!(first.truncated);
    let beyond = inspect_retained_source_file(&path, Limits::default(), usize::MAX, 1)?;
    assert_eq!(beyond.total, 2);
    assert!(beyond.items.is_empty() && !beyond.truncated);
    assert_eq!(fs::read(path)?, bytes);
    Ok(())
}
