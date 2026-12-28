//! Journaled permission changes from inspected properties.
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_ops::{EventKind, Journal, Limits, Mutation, MutationKind, OperationEngine, State};
use hics_fm_vfs::{Follow, OpContext, StatSync, VfsBackend};
use std::os::unix::fs::PermissionsExt;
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
    Ok(Mutation::Permissions { source, expected, previous: 0o600, mode: 0o640, keep_special: true })
}
fn fixture(file: &Path) -> Test {
    fs::write(file, b"fixture")?;
    fs::set_permissions(file, fs::Permissions::from_mode(0o600))?;
    Ok(())
}
#[tokio::test]
async fn reopen_preserves_permission_history_without_offering_removal() -> Test {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("file");
    fixture(&file)?;
    let path = dir.path().join("state/undo.jsonl");
    let engine =
        OperationEngine::open(path.clone(), Arc::new(LocalBackend), Limits::default()).await?;
    let receipt = engine.execute(capture(&file).await?, cx()).await?;
    assert_eq!(receipt.permissions.ok_or("no chmod receipt")?.0.applied, 0o640);
    assert_eq!(file.metadata()?.permissions().mode() & 0o7777, 0o640);
    assert_eq!(engine.latest_undo().await?, None);
    drop(engine);
    let j = Journal::open_existing(&path, Limits::default())?;
    assert_eq!(j.state(receipt.op), Some(State::Committed));
    assert_eq!(j.events().len(), 3);
    assert!(
        matches!(j.events()[0].kind, EventKind::Begin { kind: MutationKind::Permissions, .. }),
        "expected chmod for {file:?}, got {:?}",
        j.events()
    );
    assert_eq!(j.events()[0].permission_modes, Some([0o600, 0o640]));
    assert_eq!(j.events()[1].permission_modes, Some([0o640, 0o640]));
    let mut replay = Journal::open(&dir.path().join("state/replay"), Limits::default())?;
    let mut invalid = j.events()[0].clone();
    invalid.permission_modes = None;
    assert!(replay.append(invalid).is_err(), "accepted missing intent for {file:?}");
    replay.append(j.events()[0].clone())?;
    for bits in [None, Some([0o644, 0o640]), Some([0o640, 0o10000])] {
        let mut step = j.events()[1].clone();
        step.permission_modes = bits;
        assert!(replay.append(step).is_err(), "accepted malformed receipt {bits:?} for {file:?}");
    }
    let mut replaced = j.events()[1].clone();
    if let EventKind::StepDone { observed: Some(id), .. } = &mut replaced.kind {
        id.inode ^= 1;
    }
    assert!(replay.append(replaced).is_err(), "attributed chmod to replacement at {file:?}");
    replay.append(j.events()[1].clone())?;
    replay.append(j.events()[2].clone())?;
    assert_eq!(replay.state(receipt.op), Some(State::Committed));
    Ok(())
}
#[tokio::test]
async fn reject_replaced_name_link_changed_bits_cancel_and_full_journal() -> Test {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("file");
    fixture(&file)?;
    let path = dir.path().join("state/undo.jsonl");
    let engine = OperationEngine::open(path, Arc::new(LocalBackend), Limits::default()).await?;
    let stale = capture(&file).await?;
    fs::set_permissions(&file, fs::Permissions::from_mode(0o644))?;
    let r = engine.execute(stale.clone(), cx()).await;
    assert!(r.is_err(), "changed bits at {file:?} accepted: {r:?}");
    assert_eq!(file.metadata()?.permissions().mode() & 0o7777, 0o644);
    fs::rename(&file, dir.path().join("original"))?;
    fixture(&file)?;
    let link = dir.path().join("link");
    symlink(&file, &link)?;
    let cancelled = cx();
    cancelled.cancellation.cancel();
    for (mutation, ctx) in
        [(stale, cx()), (capture(&link).await?, cx()), (capture(&file).await?, cancelled)]
    {
        let r = engine.execute(mutation.clone(), ctx).await;
        assert!(r.is_err(), "unsafe chmod {mutation:?} accepted: {r:?}");
        assert_eq!(file.metadata()?.permissions().mode() & 0o7777, 0o600);
    }
    let small = OperationEngine::open(dir.path().join("state/small"), Arc::new(LocalBackend), {
        let mut limits = Limits::default();
        limits.record_bytes = 64;
        limits
    })
    .await?;
    let r = small.execute(capture(&file).await?, cx()).await;
    assert!(r.is_err(), "chmod without durable Begin at {file:?}: {r:?}");
    assert_eq!(file.metadata()?.permissions().mode() & 0o7777, 0o600);
    Ok(())
}
