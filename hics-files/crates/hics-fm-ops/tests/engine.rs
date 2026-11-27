//! Journaled namespace execution with real filesystem and controlled post-commit gates.
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_ops::{
    Event, EventKind, Journal, JournalError, Limits, Mutation, MutationKind, OperationEngine,
    OperationError, State,
};
use hics_fm_vfs::{
    DirStream, Follow, ListOptions, OpContext, RenameFlags, StatSync, StatxLike, VfsBackend,
    VfsError,
};
use std::{
    future::Future,
    path::Path,
    pin::Pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
type ResultFuture<T> = Pin<Box<dyn Future<Output = Result<T, VfsError>> + Send>>;
fn uri(path: &Path) -> Result<Uri, Box<dyn std::error::Error>> {
    use std::os::unix::ffi::OsStrExt;
    Ok(Uri::from_absolute_bytes(path.as_os_str().as_bytes())?)
}
fn context() -> OpContext {
    OpContext::new(DirGeneration(1))
}
fn events(path: &Path) -> Result<Vec<Event>, Box<dyn std::error::Error>> {
    std::fs::read_to_string(path)?
        .lines()
        .map(|line| serde_json::from_str(line).map_err(Into::into))
        .collect()
}

#[tokio::test]
async fn actual_mutations_have_durable_begin_steps_commit_and_conflict_abort()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("state/hics-fm/undo.jsonl");
    let engine =
        OperationEngine::open(path.clone(), Arc::new(LocalBackend), Limits::default()).await?;
    let directory = root.path().join("created");
    let receipt = engine
        .execute(Mutation::Mkdir { target: uri(&directory)?, mode: 0o700 }, context())
        .await?;
    assert!(directory.is_dir());
    let rows = events(&path)?;
    assert_eq!(rows.len(), 3);
    assert!(matches!(
        rows[0].kind,
        EventKind::Begin { kind: MutationKind::Mkdir, observed: None, .. }
    ));
    assert!(
        matches!(rows[1].kind, EventKind::StepDone { observed: Some(value), .. } if value == receipt.observed)
    );
    assert!(matches!(rows[2].kind, EventKind::Commit { .. }));
    let renamed = root.path().join("renamed");
    engine
        .execute(
            Mutation::Rename {
                source: uri(&directory)?,
                target: uri(&renamed)?,
                expected_source: None,
            },
            context(),
        )
        .await?;
    let conflict =
        engine.execute(Mutation::Mkdir { target: uri(&renamed)?, mode: 0o700 }, context()).await;
    assert!(
        matches!(conflict, Err(OperationError::Backend(VfsError::Io { source, .. })) if source.kind() == std::io::ErrorKind::AlreadyExists)
    );
    assert!(renamed.is_dir());
    assert!(!directory.exists());
    assert!(engine.drain(Duration::from_secs(2)).await);
    drop(engine);
    let journal = Journal::open(&path, Limits::default())?;
    assert_eq!(journal.events().len(), 8);
    assert!(journal.unresolved().next().is_none());
    assert_eq!(journal.state(receipt.op), Some(State::Committed));
    assert!(journal.events().iter().any(|event| matches!(
        event.kind,
        EventKind::Begin { kind: MutationKind::Rename, observed: Some(_), .. }
    )));
    assert!(matches!(
        journal.events().last().map(|event| &event.kind),
        Some(EventKind::Abort { .. })
    ));
    Ok(())
}

struct ControlledBackend {
    path: std::path::PathBuf,
    committed: Arc<AtomicBool>,
    reject_observation: bool,
    fail_after_commit: bool,
    notify: Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
    release: Arc<tokio::sync::Semaphore>,
    entered: Arc<tokio::sync::Semaphore>,
}
impl VfsBackend for ControlledBackend {
    fn stat(
        &self,
        uri: &Uri,
        follow: Follow,
        sync: StatSync,
        context: OpContext,
    ) -> ResultFuture<StatxLike> {
        if self.reject_observation && self.committed.load(Ordering::Acquire) {
            return Box::pin(async {
                Err(VfsError::Worker("injected post-commit metadata failure".into()))
            });
        }
        LocalBackend.stat(uri, follow, sync, context)
    }
    fn list(
        &self,
        uri: &Uri,
        options: ListOptions,
        context: OpContext,
    ) -> Result<DirStream, VfsError> {
        LocalBackend.list(uri, options, context)
    }
    fn rename(
        &self,
        from: &Uri,
        to: &Uri,
        flags: RenameFlags,
        context: OpContext,
    ) -> ResultFuture<()> {
        LocalBackend.rename(from, to, flags, context)
    }
    fn mkdir(&self, uri: &Uri, mode: u32, context: OpContext) -> ResultFuture<()> {
        let operation = LocalBackend.mkdir(uri, mode, context);
        let path = self.path.clone();
        let signal = self.notify.lock().ok().and_then(|mut sender| sender.take());
        let release = self.release.clone();
        let entered = self.entered.clone();
        let committed = self.committed.clone();
        let fail_after_commit = self.fail_after_commit;
        Box::pin(async move {
            let begin = tokio::task::spawn_blocking(move || std::fs::read_to_string(path))
                .await
                .map_err(|error| VfsError::Worker(error.to_string()))?
                .map_err(|error| VfsError::Worker(error.to_string()))?;
            assert!(begin.contains("op.begin"));
            assert!(!begin.contains("op.commit"));
            operation.await?;
            committed.store(true, Ordering::Release);
            entered.add_permits(1);
            if let Some(signal) = signal {
                let _ = signal.send(());
            }
            let _permit =
                release.acquire().await.map_err(|error| VfsError::Worker(error.to_string()))?;
            if fail_after_commit {
                return Err(VfsError::Io {
                    source: std::io::Error::from_raw_os_error(libc::EIO),
                    uri: None,
                });
            }
            Ok(())
        })
    }
}
#[tokio::test]
async fn dropping_caller_after_commit_still_finishes_owned_journal_task()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("undo.jsonl");
    let (notify, committed) = tokio::sync::oneshot::channel();
    let release = Arc::new(tokio::sync::Semaphore::new(0));
    let backend = Arc::new(ControlledBackend {
        path: path.clone(),
        committed: Arc::new(AtomicBool::new(false)),
        reject_observation: false,
        fail_after_commit: false,
        notify: Mutex::new(Some(notify)),
        release: release.clone(),
        entered: Arc::new(tokio::sync::Semaphore::new(0)),
    });
    let engine = OperationEngine::open(path.clone(), backend, Limits::default()).await?;
    let target = root.path().join("created");
    let requested = uri(&target)?;
    let owned = engine.clone();
    let caller = tokio::spawn(async move {
        owned.execute(Mutation::Mkdir { target: requested, mode: 0o700 }, context()).await
    });
    committed.await?;
    caller.abort();
    let _ = caller.await;
    assert!(target.is_dir());
    release.add_permits(1);
    assert!(engine.drain(Duration::from_secs(2)).await);
    drop(engine);
    let journal = Journal::open(&path, Limits::default())?;
    assert!(journal.unresolved().next().is_none());
    assert!(matches!(
        journal.events().last().map(|event| &event.kind),
        Some(EventKind::Commit { .. })
    ));
    Ok(())
}
#[tokio::test]
async fn post_commit_failure_is_uncertain_and_blocks_new_mutations_and_restart()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("undo.jsonl");
    let backend = Arc::new(ControlledBackend {
        path: path.clone(),
        committed: Arc::new(AtomicBool::new(false)),
        reject_observation: true,
        fail_after_commit: false,
        notify: Mutex::new(None),
        release: Arc::new(tokio::sync::Semaphore::new(1)),
        entered: Arc::new(tokio::sync::Semaphore::new(0)),
    });
    let engine = OperationEngine::open(path.clone(), backend, Limits::default()).await?;
    let target = root.path().join("created");
    assert!(matches!(
        engine.execute(Mutation::Mkdir { target: uri(&target)?, mode: 0o700 }, context()).await,
        Err(OperationError::Uncertain { .. })
    ));
    assert!(target.is_dir());
    let untouched = root.path().join("untouched");
    assert!(matches!(
        engine.execute(Mutation::Mkdir { target: uri(&untouched)?, mode: 0o700 }, context()).await,
        Err(OperationError::RecoveryRequired)
    ));
    assert!(!untouched.exists());
    assert!(engine.drain(Duration::from_secs(2)).await);
    drop(engine);
    let before = std::fs::read(&path)?;
    assert!(matches!(
        OperationEngine::open(path.clone(), Arc::new(LocalBackend), Limits::default()).await,
        Err(OperationError::RecoveryRequired)
    ));
    assert_eq!(std::fs::read(&path)?, before);
    assert!(target.is_dir());
    Ok(())
}
#[tokio::test]
async fn capacity_and_precancel_prevent_mutation_before_begin()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("undo.jsonl");
    let engine = OperationEngine::open(
        path.clone(),
        Arc::new(LocalBackend),
        Limits { events: 2, ..Limits::default() },
    )
    .await?;
    let target = root.path().join("not-created");
    let cancelled = context();
    cancelled.cancellation.cancel();
    assert!(matches!(
        engine.execute(Mutation::Mkdir { target: uri(&target)?, mode: 0o700 }, cancelled).await,
        Err(OperationError::Backend(VfsError::Cancelled))
    ));
    assert!(matches!(
        engine.execute(Mutation::Mkdir { target: uri(&target)?, mode: 0o700 }, context()).await,
        Err(OperationError::Journal(JournalError::Capacity))
    ));
    let mut expired = context();
    expired.deadline = Some(std::time::Instant::now());
    assert!(matches!(
        engine.execute(Mutation::Mkdir { target: uri(&target)?, mode: 0o700 }, expired).await,
        Err(OperationError::Backend(VfsError::Timeout))
    ));
    assert!(!target.exists());
    assert!(std::fs::read(path)?.is_empty());
    Ok(())
}

#[tokio::test]
async fn four_running_jobs_and_sixty_waiters_bound_admission_without_losing_commits()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("undo.jsonl");
    let release = Arc::new(tokio::sync::Semaphore::new(0));
    let entered = Arc::new(tokio::sync::Semaphore::new(0));
    let backend = Arc::new(ControlledBackend {
        path: path.clone(),
        committed: Arc::new(AtomicBool::new(false)),
        reject_observation: false,
        fail_after_commit: false,
        notify: Mutex::new(None),
        release: release.clone(),
        entered: entered.clone(),
    });
    let engine = OperationEngine::open(path.clone(), backend, Limits::default()).await?;
    let mut running = Vec::new();
    for index in 0..4 {
        let parent = root.path().join(format!("parent-{index}"));
        std::fs::create_dir(&parent)?;
        let target = uri(&parent.join("created"))?;
        let engine = engine.clone();
        running.push(tokio::spawn(async move {
            engine.execute(Mutation::Mkdir { target, mode: 0o700 }, context()).await
        }));
    }
    entered.acquire_many(4).await?.forget(); // Four distinct-directory syscalls committed; all jobs are gated.
    let mut queued = Vec::new();
    for index in 0..60 {
        queued.push(Box::pin(engine.execute(
            Mutation::Mkdir {
                target: uri(&root.path().join(format!("queued-{index}")))?,
                mode: 0o700,
            },
            context(),
        )));
    }
    std::future::poll_fn(|cx| {
        for request in &mut queued {
            assert!(request.as_mut().poll(cx).is_pending());
        }
        std::task::Poll::Ready(())
    })
    .await;
    let overflow = root.path().join("overflow");
    assert!(matches!(
        engine.execute(Mutation::Mkdir { target: uri(&overflow)?, mode: 0o700 }, context()).await,
        Err(OperationError::Busy)
    ));
    assert!(!overflow.exists());
    assert!(matches!(
        engine.acknowledge_reviewed(hics_fm_ops::OpId::new()?, context()).await,
        Err(OperationError::Busy)
    ));
    drop(queued); // Dropping queued requests cancels admission without a begin or syscall.
    release.add_permits(4);
    for task in running {
        task.await??;
    }
    assert!(engine.drain(Duration::from_secs(2)).await);
    drop(engine);
    assert_eq!(events(&path)?.len(), 12);
    for index in 0..60 {
        assert!(!root.path().join(format!("queued-{index}")).exists());
    }
    Ok(())
}

#[tokio::test]
async fn backend_eio_after_actual_change_keeps_intent_pending_instead_of_false_abort()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("undo.jsonl");
    let backend = Arc::new(ControlledBackend {
        path: path.clone(),
        committed: Arc::new(AtomicBool::new(false)),
        reject_observation: false,
        fail_after_commit: true,
        notify: Mutex::new(None),
        release: Arc::new(tokio::sync::Semaphore::new(1)),
        entered: Arc::new(tokio::sync::Semaphore::new(0)),
    });
    let engine = OperationEngine::open(path.clone(), backend, Limits::default()).await?;
    let target = root.path().join("changed");
    assert!(matches!(
        engine.execute(Mutation::Mkdir { target: uri(&target)?, mode: 0o700 }, context()).await,
        Err(OperationError::Uncertain { .. })
    ));
    assert!(target.is_dir());
    assert!(engine.drain(Duration::from_secs(2)).await);
    drop(engine);
    let journal = Journal::open(&path, Limits::default())?;
    assert_eq!(journal.events().len(), 1);
    assert_eq!(journal.unresolved().count(), 1);
    assert!(!journal.events().iter().any(|event| matches!(event.kind, EventKind::Abort { .. })));
    Ok(())
}

#[tokio::test]
async fn explicit_review_preserves_uncertain_objects_and_resumes_only_after_all_are_reviewed()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("undo.jsonl");
    let release = Arc::new(tokio::sync::Semaphore::new(0));
    let entered = Arc::new(tokio::sync::Semaphore::new(0));
    let backend = Arc::new(ControlledBackend {
        path: path.clone(),
        committed: Arc::new(AtomicBool::new(false)),
        reject_observation: false,
        fail_after_commit: true,
        notify: Mutex::new(None),
        release: release.clone(),
        entered: entered.clone(),
    });
    let engine = OperationEngine::open(path.clone(), backend, Limits::default()).await?;
    let mut tasks = Vec::new();
    let mut targets = Vec::new();
    for name in ["a", "b"] {
        let parent = root.path().join(name);
        std::fs::create_dir(&parent)?;
        let target = parent.join("created");
        targets.push(target.clone());
        let mutation = Mutation::Mkdir { target: uri(&target)?, mode: 0o700 };
        let owned = engine.clone();
        tasks.push(tokio::spawn(async move { owned.execute(mutation, context()).await }));
    }
    entered.acquire_many(2).await?.forget();
    release.add_permits(2);
    let mut operations = Vec::new();
    for task in tasks {
        match task.await? {
            Err(OperationError::Uncertain { op, .. }) => operations.push(op),
            other => return Err(format!("expected uncertain outcome, got {other:?}").into()),
        }
    }
    std::fs::write(targets[0].join("sentinel"), b"retain across manual review")?;
    assert_eq!(engine.recovery_entries().await?.len(), 2);
    let before = std::fs::read(&path)?;
    let cancelled = context();
    cancelled.cancellation.cancel();
    assert!(matches!(
        engine.acknowledge_reviewed(operations[0], cancelled).await,
        Err(OperationError::Backend(VfsError::Cancelled))
    ));
    assert_eq!(std::fs::read(&path)?, before);
    engine.acknowledge_reviewed(operations[0], context()).await?;
    assert_eq!(engine.recovery_entries().await?.len(), 1);
    let untouched = root.path().join("still-blocked");
    assert!(matches!(
        engine.execute(Mutation::Mkdir { target: uri(&untouched)?, mode: 0o700 }, context()).await,
        Err(OperationError::RecoveryRequired)
    ));
    assert!(!untouched.exists());
    engine.acknowledge_reviewed(operations[1], context()).await?;
    assert!(engine.recovery_entries().await?.is_empty());
    assert!(targets.iter().all(|path| path.is_dir()));
    assert_eq!(std::fs::read(targets[0].join("sentinel"))?, b"retain across manual review");
    let moved = root.path().join("a/renamed");
    engine
        .execute(
            Mutation::Rename {
                source: uri(&targets[0])?,
                target: uri(&moved)?,
                expected_source: None,
            },
            context(),
        )
        .await?;
    assert!(engine.drain(Duration::from_secs(2)).await);
    drop(engine);
    let journal = Journal::open_existing(&path, Limits::default())?;
    for op in operations {
        assert_eq!(journal.state(op), Some(State::Reviewed));
    }
    assert!(journal.unresolved().next().is_none());
    assert_eq!(std::fs::read(moved.join("sentinel"))?, b"retain across manual review");
    Ok(())
}

#[tokio::test]
async fn recovery_query_rejects_torn_tail_instead_of_claiming_empty()
-> Result<(), Box<dyn std::error::Error>> {
    use std::os::unix::fs::PermissionsExt;
    let root = tempfile::tempdir()?;
    let path = root.path().join("undo.jsonl");
    let original = b"{\"v\":1";
    std::fs::write(&path, original)?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    let result =
        OperationEngine::open(path.clone(), Arc::new(LocalBackend), Limits::default()).await;
    assert!(matches!(result, Err(OperationError::RecoveryRequired)));
    let report = hics_fm_ops::inspect_recovery_file(&path, Limits::default())?;
    assert_eq!(report.torn_tail_offset, Some(0));
    assert_eq!(std::fs::read(path)?, original);
    Ok(())
}
