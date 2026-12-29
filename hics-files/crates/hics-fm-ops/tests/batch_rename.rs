//! Real namespace oracles for grouped rename, rollback and conservative replay.
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_ops::{
    BatchRenameEntry, Event, EventKind, Journal, Limits, OpId, OperationEngine, OperationError,
    State, recovery_entries,
};
use hics_fm_vfs::{
    DirStream, Follow, ListOptions, LocalIdentity, OpContext, RenameFlags, StatSync, StatxLike,
    VfsBackend, VfsError,
};
use std::{
    future::Future,
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;
type ResultFuture<T> = Pin<Box<dyn Future<Output = Result<T, VfsError>> + Send + Sync>>;

struct Fault {
    calls: AtomicUsize,
    fail_at: usize,
    foreign: Option<PathBuf>,
    cancel_after_first: Option<OpContext>,
}

struct SyncFault {
    inner: Fault,
    sync_calls: AtomicUsize,
    fail_at: usize,
    unsupported: bool,
}
impl VfsBackend for Fault {
    fn mkdir_checked(
        &self,
        u: &Uri,
        mode: u32,
        parent: LocalIdentity,
        c: OpContext,
    ) -> ResultFuture<LocalIdentity> {
        LocalBackend.mkdir_checked(u, mode, parent, c)
    }
    fn rmdir_checked(&self, u: &Uri, expected: LocalIdentity, c: OpContext) -> ResultFuture<()> {
        LocalBackend.rmdir_checked(u, expected, c)
    }
    fn sync_directory(
        &self,
        uri: &Uri,
        expected: LocalIdentity,
        context: OpContext,
    ) -> ResultFuture<()> {
        LocalBackend.sync_directory(uri, expected, context)
    }

    fn list(&self, u: &Uri, o: ListOptions, c: OpContext) -> Result<DirStream, VfsError> {
        LocalBackend.list(u, o, c)
    }
    fn stat(&self, u: &Uri, f: Follow, s: StatSync, c: OpContext) -> ResultFuture<StatxLike> {
        LocalBackend.stat(u, f, s, c)
    }
    fn rename(&self, from: &Uri, to: &Uri, flags: RenameFlags, c: OpContext) -> ResultFuture<()> {
        assert!(
            matches!(flags, RenameFlags::NoReplaceChecked { .. }),
            "batch bypassed checked no-replace rename"
        );
        assert!(c.destination_guard.is_some(), "batch omitted destination guard");
        assert!(c.rename_source_guard.is_some(), "batch omitted source parent guard");
        let index = self.calls.fetch_add(1, Ordering::SeqCst);
        if index == self.fail_at {
            if let Some(path) = &self.foreign {
                assert!(std::fs::write(path, b"foreign").is_ok(), "inject conflict");
            }
            return Box::pin(async { Err(VfsError::InvalidInput("injected failure".into())) });
        }
        let future = LocalBackend.rename(from, to, flags, c.clone());
        let cancel = self.cancel_after_first.clone().filter(|_| index == 0);
        Box::pin(async move {
            future.await?;
            if let Some(scope) = cancel {
                scope.cancellation.cancel();
            }
            Ok(())
        })
    }
}
impl VfsBackend for SyncFault {
    fn list(&self, u: &Uri, o: ListOptions, c: OpContext) -> Result<DirStream, VfsError> {
        self.inner.list(u, o, c)
    }
    fn stat(&self, u: &Uri, f: Follow, s: StatSync, c: OpContext) -> ResultFuture<StatxLike> {
        self.inner.stat(u, f, s, c)
    }
    fn rename(&self, a: &Uri, b: &Uri, flags: RenameFlags, c: OpContext) -> ResultFuture<()> {
        self.inner.rename(a, b, flags, c)
    }
    fn sync_directory(&self, u: &Uri, expected: LocalIdentity, c: OpContext) -> ResultFuture<()> {
        if self.sync_calls.fetch_add(1, Ordering::SeqCst) == self.fail_at {
            let error = if self.unsupported {
                VfsError::Unsupported { op: "sync_directory", scheme: "fixture" }
            } else {
                VfsError::Io {
                    uri: Some(u.clone()),
                    source: std::io::Error::from_raw_os_error(libc::EIO),
                }
            };
            return Box::pin(async move { Err(error) });
        }
        LocalBackend.sync_directory(u, expected, c)
    }
}
fn context() -> OpContext {
    OpContext::new(DirGeneration(1))
}
fn uri(path: &Path) -> TestResult<Uri> {
    Ok(Uri::from_absolute_bytes(path.as_os_str().as_bytes())?)
}
async fn identity(path: &Path) -> TestResult<LocalIdentity> {
    LocalBackend
        .stat(&uri(path)?, Follow::NoFollow, StatSync::Refresh, context())
        .await?
        .local_identity
        .ok_or_else(|| "missing local identity".into())
}
async fn pair(source: &Path, target: &Path) -> TestResult<BatchRenameEntry> {
    Ok(BatchRenameEntry {
        source: uri(source)?,
        target: uri(target)?,
        expected_source: identity(source).await?,
        expected_parent: identity(source.parent().ok_or("missing parent")?).await?,
    })
}
async fn close(engine: OperationEngine) {
    assert!(engine.drain(Duration::from_secs(5)).await, "batch worker failed to drain in 5 s");
    drop(engine);
}

#[tokio::test]
async fn real_three_cycle_mixed_parents_raw_names_and_one_grouped_undo() -> TestResult {
    let dir = tempfile::tempdir()?;
    let p = dir.path();
    let names = [p.join("a"), p.join("b"), p.join("c")];
    for (i, name) in names.iter().enumerate() {
        std::fs::write(name, [u8::try_from(i)?])?;
    }
    let sub = p.join("sub");
    std::fs::create_dir(&sub)?;
    let raw = sub.join(std::ffi::OsString::from_vec(vec![b'x', 0xff]));
    let raw_target = sub.join(std::ffi::OsString::from_vec(vec![b'y', 0xfe]));
    std::fs::write(&raw, b"raw")?;
    let plan = vec![
        pair(&names[0], &names[1]).await?,
        pair(&names[1], &names[2]).await?,
        pair(&names[2], &names[0]).await?,
        pair(&raw, &raw_target).await?,
    ];
    let journal = p.join("state/journal");
    let engine =
        OperationEngine::open(journal.clone(), Arc::new(LocalBackend), Limits::default()).await?;
    let receipt = engine.rename_batch(plan, context()).await?;
    assert_eq!(receipt.entries[0].source, uri(&names[0])?);
    assert_eq!(std::fs::read(&names[0])?, [2]);
    assert_eq!(std::fs::read(&names[1])?, [0]);
    assert_eq!(std::fs::read(&raw_target)?, b"raw");
    close(engine).await;
    assert_eq!(Journal::latest_batch(&journal)?, Some(receipt.op));
    assert_eq!(Journal::undo_state(&journal)?.kind, Some(hics_fm_ops::UndoKind::RenameGroup));
    let engine =
        OperationEngine::open(journal.clone(), Arc::new(LocalBackend), Limits::default()).await?;
    let undo = engine.undo_batch(receipt.op, context()).await?;
    assert_ne!(undo.op, receipt.op);
    for (i, name) in names.iter().enumerate() {
        assert_eq!(std::fs::read(name)?, [u8::try_from(i)?]);
    }
    assert_eq!(std::fs::read(&raw)?, b"raw");
    assert!(
        engine.undo_batch(receipt.op, context()).await.is_err(),
        "unsafe batch inverse accepted"
    );
    close(engine).await;
    let replay = Journal::open(&journal, Limits::default())?;
    assert_eq!(
        replay.events().iter().filter(|e| matches!(e.kind, EventKind::Commit { .. })).count(),
        2
    );
    assert!(replay.unresolved().next().is_none(), "replayed batch unexpectedly pending");
    drop(replay);
    assert_eq!(Journal::latest_batch(&journal)?, None);
    let mut limited = Journal::open(&journal, {
        let mut limits = Limits::default();
        limits.operations = 2;
        limits
    })?;
    limited.reserve(OpId::new()?, 2, 4096)?;
    drop(limited);
    let compact = Journal::open(&journal, Limits::default())?;
    assert!(compact.events().is_empty(), "linked inverse must expire together with forward");

    Ok(())
}

#[tokio::test]
async fn occupied_destination_rolls_back_without_clobber_and_stale_undo_refuses() -> TestResult {
    let dir = tempfile::tempdir()?;
    let p = dir.path();
    let a = p.join("a");
    let b = p.join("b");
    let c = p.join("c");
    std::fs::write(&a, b"a")?;
    std::fs::write(&b, b"foreign")?;
    let engine =
        OperationEngine::open(p.join("state/journal"), Arc::new(LocalBackend), Limits::default())
            .await?;
    assert!(
        engine.rename_batch(vec![pair(&a, &b).await?], context()).await.is_err(),
        "invalid batch passed admission"
    );
    assert_eq!(std::fs::read(&a)?, b"a");
    assert_eq!(std::fs::read(&b)?, b"foreign");
    assert!(engine.recovery_entries().await?.is_empty(), "rejected batch left recovery work");
    let receipt = engine.rename_batch(vec![pair(&a, &c).await?], context()).await?;
    std::fs::rename(&c, p.join("saved"))?;
    std::fs::write(&c, b"replacement")?;
    assert!(
        engine.undo_batch(receipt.op, context()).await.is_err(),
        "unsafe inverse modified replacement"
    );
    assert_eq!(std::fs::read(&c)?, b"replacement");
    hics_fm_test_fs::assert_absent!(a);
    close(engine).await;
    Ok(())
}
#[tokio::test]
async fn phase_two_failure_and_cancellation_restore_entire_group() -> TestResult {
    for cancel in [false, true] {
        let dir = tempfile::tempdir()?;
        let p = dir.path();
        let a = p.join("a");
        let b = p.join("b");
        std::fs::write(&a, b"a")?;
        std::fs::write(&b, b"b")?;
        let caller = context();
        let backend = Fault {
            calls: AtomicUsize::new(0),
            fail_at: if cancel { usize::MAX } else { 3 },
            foreign: None,
            cancel_after_first: cancel.then(|| caller.clone()),
        };
        let journal = p.join("state/journal");
        let engine =
            OperationEngine::open(journal.clone(), Arc::new(backend), Limits::default()).await?;
        assert!(
            engine
                .rename_batch(vec![pair(&a, &b).await?, pair(&b, &a).await?], caller)
                .await
                .is_err(),
            "interrupted batch reported success"
        );
        assert_eq!(std::fs::read(&a)?, b"a");
        assert_eq!(std::fs::read(&b)?, b"b");
        assert!(
            engine.recovery_entries().await?.is_empty(),
            "rolled back batch left recovery work"
        );
        close(engine).await;
        let replay = Journal::open(&journal, Limits::default())?;
        assert!(
            replay.events().iter().any(|e| matches!(e.kind, EventKind::BatchRolledBack)),
            "reopen lost BatchRolledBack marker"
        );
    }
    Ok(())
}
#[tokio::test]
async fn occupied_rollback_target_retains_foreign_and_original_and_requires_review() -> TestResult {
    let dir = tempfile::tempdir()?;
    let p = dir.path();
    let a = p.join("a");
    let b = p.join("b");
    std::fs::write(&a, b"original")?;
    let backend = Fault {
        calls: AtomicUsize::new(0),
        fail_at: 1,
        foreign: Some(a.clone()),
        cancel_after_first: None,
    };
    let journal = p.join("state/journal");
    let engine =
        OperationEngine::open(journal.clone(), Arc::new(backend), Limits::default()).await?;
    let result = engine.rename_batch(vec![pair(&a, &b).await?], context()).await;
    let op = match result {
        Err(OperationError::Uncertain { op, .. }) => op,
        other => return Err(format!("expected uncertain, got {other:?}").into()),
    };
    assert_eq!(std::fs::read(&a)?, b"foreign");
    let review = engine.recovery_entries().await?;
    assert_eq!(review[0].op, op);
    assert_eq!(review[0].kind, hics_fm_ops::MutationKind::BatchRename);
    assert_eq!(review[0].batch.len(), 1);
    let staging = Uri::parse(&review[0].batch[0].staging)?;
    assert_eq!(std::fs::read(std::ffi::OsStr::from_bytes(staging.local_bytes()))?, b"original");
    hics_fm_test_fs::assert_absent!(b);
    close(engine).await;
    let replay = Journal::open(&journal, Limits::default())?;
    assert_eq!(replay.state(op), Some(State::Pending));
    Ok(())
}
#[test]
fn incomplete_plan_is_visible_and_cannot_be_ready_or_committed() -> TestResult {
    let dir = tempfile::tempdir()?;
    let journal = dir.path().join("journal");
    let mut log = Journal::open(&journal, Limits::default())?;
    let op = OpId::new()?;
    log.append(Event::new(
        op,
        EventKind::BatchBegin { count: 2, undo_of: None, folder_of: None },
    )?)?;
    assert!(
        log.append(Event::new(op, EventKind::BatchReady)?).is_err(),
        "out-of-order BatchReady accepted"
    );
    assert!(
        log.append(Event::new(op, EventKind::BatchRolledBack)?).is_err(),
        "out-of-order BatchRolledBack accepted"
    );
    assert!(
        log.append(Event::new(op, EventKind::Abort { reason: "not a verified rollback".into() })?)
            .is_err(),
        "unexpected batch Abort accepted"
    );
    let mut step = Event::new(
        op,
        EventKind::StepDone {
            observed: None,
            step: 0,
            created: Some("file:///target".into()),
            tmp: None,
            unsafe_direct: false,
        },
    )?;
    step.v = 3;
    assert!(log.append(step).is_err(), "unready batch accepted StepDone");
    let mut commit = Event::new(op, EventKind::Commit { items: 2, bytes: 0, warnings: None })?;
    commit.v = 3;
    assert!(log.append(commit).is_err(), "incomplete batch accepted Commit");
    assert_eq!(recovery_entries(&log).len(), 1);
    assert!(
        recovery_entries(&log)[0].batch.is_empty(),
        "unready plan exposed executable recovery rows"
    );
    drop(log);
    let replay = Journal::open(&journal, Limits::default())?;
    assert_eq!(recovery_entries(&replay)[0].op, op);
    Ok(())
}
#[tokio::test]
async fn thousand_entries_use_bounded_records_and_single_commit() -> TestResult {
    let dir = tempfile::tempdir()?;
    let p = dir.path();
    let mut entries = Vec::new();
    for i in 0..1000 {
        let a = p.join(format!("old-{i}"));
        let b = p.join(format!("new-{i}"));
        std::fs::write(&a, b"x")?;
        entries.push(pair(&a, &b).await?);
    }
    let journal = p.join("state/journal");
    let engine =
        OperationEngine::open(journal.clone(), Arc::new(LocalBackend), Limits::default()).await?;
    let receipt = engine.rename_batch(entries, context()).await?;
    assert_eq!(receipt.entries.len(), 1000);
    close(engine).await;
    let bytes = std::fs::read(&journal)?;
    assert!(
        bytes.split_inclusive(|b| *b == b'\n').all(|line| line.len() <= 64 * 1024),
        "serialized journal line exceeds 64 KiB"
    );
    let replay = Journal::open(&journal, Limits::default())?;
    assert_eq!(
        replay
            .events()
            .iter()
            .filter(|e| matches!(e.kind, EventKind::Commit { items: 1000, .. }))
            .count(),
        1
    );
    Ok(())
}

#[tokio::test]
async fn ancestor_overlap_is_refused_before_intent_and_preserves_namespace() -> TestResult {
    let dir = tempfile::tempdir()?;
    let p = dir.path();
    let ancestor = p.join(std::ffi::OsString::from_vec(vec![b'a', 0xff]));
    let renamed = p.join("renamed-parent");
    std::fs::create_dir(&ancestor)?;
    let child = ancestor.join("child");
    let child_target = ancestor.join("renamed-child");
    std::fs::write(&child, b"untouched")?;
    let parent_before = identity(&ancestor).await?;
    let child_before = identity(&child).await?;
    let journal = p.join("state/journal");
    let engine =
        OperationEngine::open(journal.clone(), Arc::new(LocalBackend), Limits::default()).await?;
    // Reverse order also refuses: detection follows canonical raw path components,
    // independently of display order or lossy Unicode presentation.
    for reversed in [false, true] {
        let mut plan = vec![pair(&ancestor, &renamed).await?, pair(&child, &child_target).await?];
        if reversed {
            plan.reverse();
        }
        assert!(
            matches!(
                engine.rename_batch(plan, context()).await,
                Err(OperationError::Backend(VfsError::InvalidInput(_)))
            ),
            "invalid batch did not return InvalidInput"
        );
        assert_eq!(identity(&ancestor).await?, parent_before);
        assert_eq!(identity(&child).await?, child_before);
        assert_eq!(std::fs::read(&child)?, b"untouched");
        hics_fm_test_fs::assert_absent!(renamed);
        hics_fm_test_fs::assert_absent!(child_target);
        assert!(std::fs::read(&journal)?.is_empty(), "invalid batch wrote journal bytes");
        assert_eq!(std::fs::read_dir(&ancestor)?.count(), 1);
    }
    close(engine).await;
    Ok(())
}
#[tokio::test]
async fn unsupported_directory_sync_refuses_before_begin_or_rename() -> TestResult {
    let dir = tempfile::tempdir()?;
    let p = dir.path();
    let a = p.join("a");
    let b = p.join("b");
    std::fs::write(&a, b"original")?;
    let backend = Arc::new(SyncFault {
        inner: Fault {
            calls: AtomicUsize::new(0),
            fail_at: usize::MAX,
            foreign: None,
            cancel_after_first: None,
        },
        sync_calls: AtomicUsize::new(0),
        fail_at: 0,
        unsupported: true,
    });
    let journal = p.join("state/journal");
    let engine = OperationEngine::open(journal.clone(), backend.clone(), Limits::default()).await?;
    assert!(
        matches!(
            engine.rename_batch(vec![pair(&a, &b).await?], context()).await,
            Err(OperationError::Backend(VfsError::Unsupported { op: "sync_directory", .. }))
        ),
        "missing sync_directory support misclassified"
    );
    assert_eq!(backend.inner.calls.load(Ordering::SeqCst), 0);
    assert_eq!(std::fs::read(&a)?, b"original");
    hics_fm_test_fs::assert_absent!(b);
    assert!(std::fs::read(&journal)?.is_empty(), "unsupported batch wrote begin record");
    close(engine).await;
    Ok(())
}
#[tokio::test]
async fn directory_sync_failure_after_forward_or_rollback_never_records_a_false_terminal()
-> TestResult {
    for rollback in [false, true] {
        let dir = tempfile::tempdir()?;
        let p = dir.path();
        let a = p.join("a");
        let b = p.join("b");
        std::fs::write(&a, b"original")?;
        let backend = Arc::new(SyncFault {
            inner: Fault {
                calls: AtomicUsize::new(0),
                fail_at: if rollback { 1 } else { usize::MAX },
                foreign: None,
                cancel_after_first: None,
            },
            sync_calls: AtomicUsize::new(0),
            fail_at: 1,
            unsupported: false,
        });
        let journal = p.join("state/journal");
        let engine =
            OperationEngine::open(journal.clone(), backend.clone(), Limits::default()).await?;
        assert!(
            matches!(
                engine.rename_batch(vec![pair(&a, &b).await?], context()).await,
                Err(OperationError::Uncertain { .. })
            ),
            "failed rollback not reported as Uncertain"
        );
        assert_eq!(backend.sync_calls.load(Ordering::SeqCst), 2);
        assert_eq!(std::fs::read(if rollback { &a } else { &b })?, b"original");
        assert_eq!(engine.recovery_entries().await?.len(), 1);
        close(engine).await;
        let log = Journal::open(&journal, Limits::default())?;
        assert!(
            !log.events().iter().any(|event| matches!(
                event.kind,
                EventKind::Commit { .. } | EventKind::BatchRolledBack
            )),
            "uncertain rollback gained terminal event"
        );
        assert_eq!(log.unresolved().count(), 1);
    }
    Ok(())
}
#[tokio::test]
async fn local_directory_sync_checks_captured_identity_and_current_path() -> TestResult {
    let dir = tempfile::tempdir()?;
    let p = dir.path();
    let original = p.join("original");
    std::fs::create_dir(&original)?;
    let expected = identity(&original).await?;
    LocalBackend.sync_directory(&uri(&original)?, expected, context()).await?;
    std::fs::rename(&original, p.join("saved"))?;
    std::fs::create_dir(&original)?;
    assert!(
        matches!(
            LocalBackend.sync_directory(&uri(&original)?, expected, context()).await,
            Err(VfsError::DestinationChanged { .. })
        ),
        "directory swap not reported as DestinationChanged"
    );
    assert!(p.join("saved").is_dir(), "saved parent directory disappeared");
    assert!(original.is_dir(), "original directory lost after swap");
    Ok(())
}

#[tokio::test]
async fn interrupted_inverse_replays_only_after_verified_compensation() -> TestResult {
    let root = tempfile::tempdir()?;
    let a = root.path().join("a");
    let b = root.path().join("b");
    let log = root.path().join("state/journal");
    std::fs::write(&a, b"original")?;
    let engine =
        OperationEngine::open(log.clone(), Arc::new(LocalBackend), Limits::default()).await?;
    let op = engine.rename_batch(vec![pair(&a, &b).await?], context()).await?.op;
    close(engine).await;
    for _ in 0..2 {
        let cx = context();
        let backend = Fault {
            calls: AtomicUsize::new(0),
            fail_at: usize::MAX,
            foreign: None,
            cancel_after_first: Some(cx.clone()),
        };
        let engine =
            OperationEngine::open(log.clone(), Arc::new(backend), Limits::default()).await?;
        let (tx, rx) = tokio::sync::watch::channel(Default::default());
        let outcome = engine.undo_batch_observed(op, cx, tx).await;
        assert!(outcome.is_err(), "cancelled inverse must not commit: {outcome:?}");
        assert_eq!(
            *rx.borrow(),
            hics_fm_ops::BatchProgress { done: 1, total: 1, rollback: true },
            "one staged item must return"
        );
        close(engine).await;
        assert_eq!(std::fs::read(&b)?, b"original", "cancelled undo must preserve renamed bytes");
        hics_fm_test_fs::assert_absent!(a, "cancelled inverse must not publish the old name");
        assert_eq!(
            Journal::latest_batch(&log)?,
            Some(op),
            "verified compensation must survive restart"
        );
    }
    let engine =
        OperationEngine::open(log.clone(), Arc::new(LocalBackend), Limits::default()).await?;
    let (tx, rx) = tokio::sync::watch::channel(Default::default());
    engine.undo_batch_observed(op, context(), tx).await?;
    assert_eq!(
        *rx.borrow(),
        hics_fm_ops::BatchProgress { done: 2, total: 2, rollback: false },
        "stage and publish"
    );
    close(engine).await;
    assert_eq!(std::fs::read(&a)?, b"original", "successful inverse restores bytes");
    assert_eq!(Journal::latest_batch(&log)?, None, "never undo the inverse");
    Ok(())
}

#[tokio::test]
async fn move_inverse_is_guarded_across_restart_conflict_and_parent_swap() -> TestResult {
    use std::os::unix::fs::symlink;
    let root = tempfile::tempdir()?;
    let left = root.path().join("left");
    let right = root.path().join("right");
    std::fs::create_dir(&left)?;
    std::fs::create_dir(&right)?;
    let name = std::ffi::OsString::from_vec(b"raw-\xff".to_vec());
    let a = left.join(&name);
    let b = right.join(&name);
    let log = root.path().join("state/journal");
    std::fs::write(&a, b"original")?;
    let expected = identity(&a).await?;
    let strong = expected.birth.is_some()
        && identity(&left).await?.birth.is_some()
        && identity(&right).await?.birth.is_some();
    let engine =
        OperationEngine::open(log.clone(), Arc::new(LocalBackend), Limits::default()).await?;
    let op = engine.move_checked(uri(&a)?, uri(&b)?, expected, context()).await?.op;
    assert_eq!(
        engine.latest_undo().await?,
        strong.then_some((op, true)),
        "active writer must see latest move"
    );
    let active = engine.undo_state().await?;
    assert_eq!(active.kind, strong.then_some(hics_fm_ops::UndoKind::Move));
    close(engine).await;
    assert_eq!(Journal::undo_state(&log)?, active);

    assert_eq!(
        Journal::latest_move(&log)?,
        strong.then_some(op),
        "only fully observed moves can be undone"
    );
    let engine =
        OperationEngine::open(log.clone(), Arc::new(LocalBackend), Limits::default()).await?;
    if !strong {
        assert!(engine.undo_move(op, context()).await.is_err(), "weak evidence must fail closed");
        close(engine).await;
        return Ok(());
    }
    symlink("dangling", &a)?;
    assert!(
        matches!(engine.undo_move(op,context()).await,Err(OperationError::Backend(VfsError::Io{source,..})) if source.kind()==std::io::ErrorKind::AlreadyExists),
        "dangling conflict must preserve both"
    );
    assert_eq!(std::fs::read_link(&a)?, Path::new("dangling"));
    std::fs::remove_file(&a)?;
    let saved = root.path().join("saved");
    std::fs::rename(&left, &saved)?;
    std::fs::create_dir(&left)?;
    assert!(engine.undo_move(op, context()).await.is_err(), "replacement parent must be rejected");
    hics_fm_test_fs::assert_absent!(a, "old batch name still present");
    std::fs::remove_dir(&left)?;
    std::fs::rename(&saved, &left)?;
    std::fs::rename(&b, &saved)?;
    std::fs::write(&b, b"foreign")?;
    assert!(engine.undo_move(op, context()).await.is_err(), "replacement source must be rejected");
    assert_eq!(std::fs::read(&b)?, b"foreign");
    std::fs::remove_file(&b)?;
    std::fs::rename(&saved, &b)?;
    engine.undo_move(op, context()).await?;
    assert_eq!(std::fs::read(&a)?, b"original");
    hics_fm_test_fs::assert_absent!(b, "undone batch name still present");
    assert!(engine.undo_move(op, context()).await.is_err(), "do not undo twice");
    close(engine).await;
    assert_eq!(Journal::latest_move(&log)?, None, "inverse must not present itself as a new move");
    Ok(())
}

#[path = "batch_rename/group_move.rs"]
mod group_move;

#[tokio::test]
async fn folder_with_selection_undo_and_conflicts() -> TestResult {
    use std::fs;
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let folder = root.join("group");
    let journal = root.join("state/journal");
    let mut sources = Vec::new();
    for index in 0..5 {
        let path = root.join(index.to_string());
        fs::write(&path, [index])?;
        sources.push((uri(&path)?, identity(&path).await?));
    }
    let engine =
        OperationEngine::open(journal.clone(), Arc::new(LocalBackend), Limits::default()).await?;
    fs::create_dir(&folder)?;
    fs::write(folder.join("mine"), b"keep")?;
    assert!(
        engine.folder_with_selection(&sources, &uri(&folder)?, context()).await.is_err(),
        "occupied folder reused"
    );
    assert_eq!(fs::read(folder.join("mine"))?, b"keep", "preexisting directory damaged");
    fs::rename(&folder, root.join("saved"))?;
    let op = engine.folder_with_selection(&sources, &uri(&folder)?, context()).await?.op;
    close(engine).await;
    assert_eq!(Journal::latest_batch(&journal)?, Some(op), "missing persisted undo offer");
    let engine = OperationEngine::open(journal, Arc::new(LocalBackend), Limits::default()).await?;
    for (index, (_, original)) in sources.iter().enumerate() {
        hics_fm_test_fs::assert_absent!(root.join(index.to_string()));
        assert_eq!(
            identity(&folder.join(index.to_string())).await?,
            *original,
            "entry copied instead of moved"
        );
    }
    fs::write(folder.join(".other"), b"outside")?;
    assert!(engine.undo_batch(op, context()).await.is_err(), "unexpected child ignored");
    assert_eq!(fs::read(folder.join(".other"))?, b"outside", "unexpected child changed");
    fs::rename(folder.join(".other"), root.join("4"))?;
    assert!(engine.undo_batch(op, context()).await.is_err(), "original name collision ignored");
    assert_eq!(fs::read(root.join("4"))?, b"outside", "conflict overwritten");
    fs::rename(root.join("4"), root.join("other"))?;
    let undone = engine.undo_batch(op, context()).await?;
    hics_fm_test_fs::assert_absent!(folder);
    for (index, (_, original)) in sources.iter().enumerate() {
        assert_eq!(
            identity(&root.join(index.to_string())).await?,
            *original,
            "original inode missing after undo"
        );
    }
    assert_eq!(engine.undo_state().await?.redo, None, "redo cannot restore a deleted inode");
    assert!(engine.redo_batch(undone.op, context()).await.is_err(), "stale redo accepted");
    close(engine).await;
    Ok(())
}

#[tokio::test]
async fn folder_with_selection_rollback_and_cancellation() -> TestResult {
    use std::fs;
    for cancel in [false, true] {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let folder = root.join("group");
        let ctx = context();
        let backend = Fault {
            calls: AtomicUsize::new(0),
            fail_at: 3,
            foreign: None,
            cancel_after_first: cancel.then(|| ctx.clone()),
        };
        let engine =
            OperationEngine::open(root.join("state/journal"), Arc::new(backend), Limits::default())
                .await?;
        let mut sources = Vec::new();
        for path in [root.join("a"), root.join("b")] {
            fs::write(&path, b"text")?;
            sources.push((uri(&path)?, identity(&path).await?));
        }
        let failure = engine.folder_with_selection(&sources, &uri(&folder)?, ctx).await;
        assert!(
            matches!(
                failure,
                Err(OperationError::Backend(VfsError::InvalidInput(_) | VfsError::Cancelled))
            ),
            "expected compensated error, got {failure:?}"
        );
        hics_fm_test_fs::assert_absent!(folder);
        assert_eq!(fs::read_dir(root)?.count(), 3, "unexpected staging artifact");
        for (index, name) in ["a", "b"].iter().enumerate() {
            assert_eq!(
                identity(&root.join(name)).await?,
                sources[index].1,
                "lost original during rollback"
            );
        }
        close(engine).await;
    }
    Ok(())
}

#[tokio::test]
async fn folder_with_selection_preserves_foreign_file_during_rollback() -> TestResult {
    use std::fs;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let folder = root.join("group");
    let foreign = folder.join(".mine");
    let backend = Fault {
        calls: AtomicUsize::new(0),
        fail_at: 3,
        foreign: Some(foreign.clone()),
        cancel_after_first: None,
    };
    let engine =
        OperationEngine::open(root.join("state/journal"), Arc::new(backend), Limits::default())
            .await?;
    let mut sources = Vec::new();
    for path in [root.join("a"), root.join("b")] {
        fs::write(&path, b"text")?;
        sources.push((uri(&path)?, identity(&path).await?));
    }
    let failure = engine.folder_with_selection(&sources, &uri(&folder)?, context()).await;
    assert!(
        matches!(failure, Err(OperationError::Backend(VfsError::Published { .. }))),
        "folder left on disk must be reported, got {failure:?}"
    );
    assert_eq!(fs::read(foreign)?, b"foreign", "cleanup lost foreign file");
    assert_eq!(fs::read_dir(folder)?.count(), 1, "rollback left extra entries");
    for (index, name) in ["a", "b"].iter().enumerate() {
        assert_eq!(identity(&root.join(name)).await?, sources[index].1, "lost original");
    }
    close(engine).await;
    Ok(())
}
