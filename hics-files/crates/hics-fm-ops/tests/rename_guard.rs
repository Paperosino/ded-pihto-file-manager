//! Captured source preconditions before and after durable admission, using real rename.
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_ops::{Event, EventKind, Limits, Mutation, OperationEngine, OperationError};
use hics_fm_vfs::{
    DirStream, Follow, ListOptions, OpContext, RenameFlags, StatSync, StatxLike, VfsBackend,
    VfsError,
};
use std::os::unix::ffi::OsStrExt;
use std::{
    future::Future,
    path::{Path, PathBuf},
    pin::Pin,
    sync::Arc,
    time::Duration,
};
type ResultFuture<T> = Pin<Box<dyn Future<Output = Result<T, VfsError>> + Send + Sync>>;
struct ReplaceAfterBegin {
    source: PathBuf,
    saved: PathBuf,
    journal: PathBuf,
}
impl VfsBackend for ReplaceAfterBegin {
    fn list(
        &self,
        uri: &Uri,
        options: ListOptions,
        context: OpContext,
    ) -> Result<DirStream, VfsError> {
        LocalBackend.list(uri, options, context)
    }
    fn stat(
        &self,
        uri: &Uri,
        follow: Follow,
        sync: StatSync,
        context: OpContext,
    ) -> ResultFuture<StatxLike> {
        LocalBackend.stat(uri, follow, sync, context)
    }
    fn rename(
        &self,
        from: &Uri,
        to: &Uri,
        flags: RenameFlags,
        context: OpContext,
    ) -> ResultFuture<()> {
        let from = from.clone();
        let to = to.clone();
        let source = self.source.clone();
        let saved = self.saved.clone();
        let journal = self.journal.clone();
        Box::pin(async move {
            assert!(
                matches!(flags, RenameFlags::NoReplaceChecked { .. }),
                "backend received unchecked rename flags"
            );
            tokio::task::spawn_blocking(move || -> Result<(), std::io::Error> {
                let records = std::fs::read_to_string(journal)?;
                assert_eq!(records.lines().count(), 1);
                assert!(records.contains("op.begin"), "backend ran without durable begin record");
                std::fs::rename(source.clone(), saved)?;
                std::fs::write(source, b"replacement")?;
                Ok(())
            })
            .await
            .map_err(|error| VfsError::Worker(error.to_string()))?
            .map_err(|source| VfsError::Io { source, uri: None })?;
            LocalBackend.rename(&from, &to, flags, context).await
        })
    }
}
fn context() -> OpContext {
    OpContext::new(DirGeneration(1))
}
fn uri(path: &Path) -> Result<Uri, hics_fm_core::UriError> {
    Uri::from_absolute_bytes(path.as_os_str().as_bytes())
}
async fn observed(path: &Path) -> Result<hics_fm_vfs::LocalIdentity, Box<dyn std::error::Error>> {
    Ok(LocalBackend
        .stat(&uri(path)?, Follow::NoFollow, StatSync::Refresh, context())
        .await?
        .local_identity
        .ok_or("missing identity")?)
}
#[tokio::test]
async fn stale_ui_observation_is_refused_before_begin_without_moving_replacement()
-> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let source = temp.path().join("source");
    let saved = temp.path().join("saved");
    let target = temp.path().join("target");
    let journal = temp.path().join("journal");
    std::fs::write(&source, b"original")?;
    let expected = observed(&source).await?;
    std::fs::rename(&source, &saved)?;
    std::fs::write(&source, b"replacement")?;
    let engine =
        OperationEngine::open(journal.clone(), Arc::new(LocalBackend), Limits::default()).await?;
    assert!(
        matches!(
            engine
                .execute(
                    Mutation::Rename {
                        source: uri(&source)?,
                        target: uri(&target)?,
                        expected_source: Some(expected)
                    },
                    context()
                )
                .await,
            Err(OperationError::Backend(VfsError::SourceChanged { .. }))
        ),
        "stale selection was not rejected as SourceChanged before admission"
    );
    assert!(
        engine.recovery_report().await?.pending.is_empty(),
        "preflight refusal left pending recovery"
    );
    assert!(
        engine.drain(Duration::from_secs(2)).await,
        "preflight worker did not drain within 2 s"
    );
    assert!(
        std::fs::read(&journal)?.is_empty(),
        "stale selection wrote journal data at {journal:?}"
    );
    assert_eq!(std::fs::read(&source)?, b"replacement");
    assert_eq!(std::fs::read(&saved)?, b"original");
    hics_fm_test_fs::assert_absent!(target);
    Ok(())
}
#[tokio::test]
async fn backend_rechecks_after_begin_and_logs_abort_instead_of_commit()
-> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let source = temp.path().join("source");
    let saved = temp.path().join("saved");
    let target = temp.path().join("target");
    let journal = temp.path().join("journal");
    std::fs::write(&source, b"original")?;
    let expected = observed(&source).await?;
    let backend = Arc::new(ReplaceAfterBegin {
        source: source.clone(),
        saved: saved.clone(),
        journal: journal.clone(),
    });
    let engine = OperationEngine::open(journal.clone(), backend, Limits::default()).await?;
    assert!(
        matches!(
            engine
                .execute(
                    Mutation::Rename {
                        source: uri(&source)?,
                        target: uri(&target)?,
                        expected_source: Some(expected)
                    },
                    context()
                )
                .await,
            Err(OperationError::Backend(VfsError::SourceChanged { .. }))
        ),
        "post-admission swap did not return SourceChanged"
    );
    assert!(
        engine.recovery_report().await?.pending.is_empty(),
        "aborted rename left a pending entry"
    );
    assert!(engine.drain(Duration::from_secs(2)).await, "rename worker did not drain within 2 s");
    let text = std::fs::read_to_string(&journal)?;
    let events = text.lines().map(serde_json::from_str::<Event>).collect::<Result<Vec<_>, _>>()?;
    assert_eq!(events.len(), 2);
    assert!(
        matches!(events[0].kind, EventKind::Begin { .. }),
        "rename history must start with Begin: {events:?}"
    );
    assert!(
        matches!(events[1].kind, EventKind::Abort { .. }),
        "source swap must end in Abort: {events:?}"
    );
    assert_eq!(events[0].op, events[1].op);
    assert_eq!(std::fs::read(&source)?, b"replacement");
    assert_eq!(std::fs::read(&saved)?, b"original");
    hics_fm_test_fs::assert_absent!(target);
    Ok(())
}

#[tokio::test]
async fn exchange_keeps_original_and_never_grants_move_undo()
-> Result<(), Box<dyn std::error::Error>> {
    use hics_fm_ops::{Journal, MutationKind};
    for directory in [false, true] {
        let temp = tempfile::tempdir()?;
        let staged = temp.path().join("backup");
        let target = temp.path().join("target");
        let journal = temp.path().join("journal");
        let content = |path: &Path| if directory { path.join("data") } else { path.to_owned() };
        if directory {
            std::fs::create_dir(&staged)?;
            std::fs::create_dir(&target)?;
        }
        std::fs::write(content(&staged), b"complete copy")?;
        std::fs::write(content(&target), b"previous")?;
        let new = observed(&staged).await?;
        let old = observed(&target).await?;
        let parent = observed(temp.path()).await?;
        let engine =
            OperationEngine::open(journal.clone(), Arc::new(LocalBackend), Limits::default())
                .await?;
        engine.exchange_checked(uri(&staged)?, uri(&target)?, new, old, parent, context()).await?;
        assert_eq!(observed(&target).await?, new, "published inode at {target:?}");
        assert_eq!(observed(&staged).await?, old, "displaced inode at {staged:?}");
        assert_eq!(std::fs::read(content(&target))?, b"complete copy", "copy at {target:?}");
        assert_eq!(std::fs::read(content(&staged))?, b"previous", "backup at {staged:?}");
        assert_eq!(engine.undo_state().await?.undo, None, "exchange offered live move Undo");
        assert!(engine.drain(Duration::from_secs(2)).await, "exchange did not drain");
        drop(engine);
        let text = std::fs::read_to_string(&journal)?;
        let events =
            text.lines().map(serde_json::from_str::<Event>).collect::<Result<Vec<_>, _>>()?;
        assert_eq!(events.len(), 3, "missing exchange events in {journal:?}");
        assert!(
            matches!(events[0].kind, EventKind::Begin { kind: MutationKind::Exchange, .. }),
            "missing exchange intent in {journal:?}"
        );
        assert_eq!(
            events[0].exchange.as_deref(),
            Some(&[old.into(), parent.into()]),
            "missing original identity or parent in {journal:?}"
        );
        assert!(
            matches!(events[2].kind, EventKind::Commit { items: 1, .. }),
            "missing exchange commit in {journal:?}"
        );
        assert_eq!(Journal::undo_state(&journal)?.undo, None, "exchange offered Undo on restart");
        let interrupted = temp.path().join("interrupted");
        Journal::open(&interrupted, Limits::default())?.append(events[0].clone())?;
        assert_eq!(
            Journal::undo_state(&interrupted)?.undo,
            None,
            "interrupted exchange granted Undo"
        );
    }
    Ok(())
}

#[tokio::test]
async fn exchange_rejects_stale_destination_and_keeps_staging()
-> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let staged = temp.path().join("backup");
    let target = temp.path().join("target");
    let saved = temp.path().join("retained");
    std::fs::write(&staged, b"copy")?;
    std::fs::write(&target, b"previous")?;
    let old = observed(&target).await?;
    std::fs::rename(&target, &saved)?;
    std::fs::write(&target, b"unexpected")?;
    let engine = OperationEngine::open(
        temp.path().join("journal"),
        Arc::new(LocalBackend),
        Limits::default(),
    )
    .await?;
    let outcome = engine
        .exchange_checked(
            uri(&staged)?,
            uri(&target)?,
            observed(&staged).await?,
            old,
            observed(temp.path()).await?,
            context(),
        )
        .await;
    assert!(
        matches!(outcome, Err(OperationError::Backend(VfsError::DestinationChanged { .. }))),
        "stale target not rejected before exchange: {outcome:?}"
    );
    assert_eq!(std::fs::read(&target)?, b"unexpected", "foreign object changed");
    assert_eq!(std::fs::read(&staged)?, b"copy", "staging object changed");
    assert_eq!(std::fs::read(&saved)?, b"previous", "previous object changed");
    assert!(engine.recovery_report().await?.pending.is_empty(), "refusal left pending intent");
    Ok(())
}
