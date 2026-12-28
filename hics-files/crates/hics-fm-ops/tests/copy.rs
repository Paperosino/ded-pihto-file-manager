//! Journaled single-file copies, including controlled failures after real publication.
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_ops::{
    Event, EventKind, Journal, Limits, Mutation, MutationKind, OperationEngine, OperationError,
    State,
};
use hics_fm_vfs::{
    CopyFileOptions, CopyReceipt, DirStream, Follow, ListOptions, OpContext, StatSync, StatxLike,
    VfsBackend, VfsError,
};
use std::{
    future::Future,
    path::{Path, PathBuf},
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
type TestResult = Result<(), Box<dyn std::error::Error>>;
type Request<T> = Pin<Box<dyn Future<Output = Result<T, VfsError>> + Send + Sync>>;
#[derive(Clone, Copy)]
enum Fault {
    Published,
    ReplaceTarget,
    ReplaceSource,
    Gate,
    Hardlink,
    Warnings,
}
struct Backend {
    path: PathBuf,
    source: PathBuf,
    target: PathBuf,
    fault: Fault,
    published: Arc<AtomicBool>,
    entered: Arc<tokio::sync::Semaphore>,
    release: Arc<tokio::sync::Semaphore>,
}
impl VfsBackend for Backend {
    fn stat(
        &self,
        uri: &Uri,
        follow: Follow,
        sync: StatSync,
        context: OpContext,
    ) -> Request<StatxLike> {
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
    fn copy_file(
        &self,
        from: &Uri,
        to: &Uri,
        options: CopyFileOptions,
        context: OpContext,
    ) -> Request<CopyReceipt> {
        let operation = LocalBackend.copy_file(from, to, options, context);
        let (path, source, target, fault, published, entered, release) = (
            self.path.clone(),
            self.source.clone(),
            self.target.clone(),
            self.fault,
            self.published.clone(),
            self.entered.clone(),
            self.release.clone(),
        );
        Box::pin(async move {
            let rows =
                tokio::task::spawn_blocking(move || events(&path).map_err(|e| e.to_string()))
                    .await
                    .map_err(|e| VfsError::Worker(e.to_string()))?
                    .map_err(VfsError::Worker)?;
            assert_eq!(rows.len(), 1);
            assert!(
                matches!(
                    rows[0].kind,
                    EventKind::Begin { kind: MutationKind::CopyFile, copy: Some(_), .. }
                ),
                "the begin row is durable before the copy syscall: {:?}",
                rows[0]
            );
            let source_for_link = source.clone();
            if matches!(fault, Fault::ReplaceSource) {
                tokio::task::spawn_blocking(move || {
                    let saved = source.with_extension("saved");
                    std::fs::rename(&source, saved)?;
                    std::fs::write(source, b"substitute")
                })
                .await
                .map_err(|e| VfsError::Worker(e.to_string()))?
                .map_err(|source| VfsError::Io { source, uri: None })?;
            }
            if matches!(fault, Fault::Hardlink) {
                let output = target.clone();
                tokio::task::spawn_blocking(move || std::fs::hard_link(source_for_link, output))
                    .await
                    .map_err(|e| VfsError::Worker(e.to_string()))?
                    .map_err(|source| VfsError::Io { source, uri: None })?;
                let metadata = LocalBackend
                    .stat(
                        &uri(&target).map_err(|e| VfsError::Worker(e.to_string()))?,
                        Follow::NoFollow,
                        StatSync::Refresh,
                        OpContext::new(DirGeneration(1)),
                    )
                    .await?;
                let mut forged = CopyReceipt::new(
                    metadata.size.unwrap_or(0),
                    hics_fm_vfs::CopyMethod::Buffered,
                    false,
                );
                forged.published_identity = metadata.local_identity;
                return Ok(forged);
            }
            let mut receipt = operation.await?;
            if matches!(fault, Fault::Warnings) {
                receipt.warnings.xattrs_unsupported = true;
                receipt.warnings.selinux_denied = true;
                receipt.warnings.owner_denied = true;
                receipt.warnings.special_bits_cleared = true;
            }
            published.store(true, Ordering::Release);
            entered.add_permits(1);
            if matches!(fault, Fault::Gate) {
                let _permit =
                    release.acquire().await.map_err(|e| VfsError::Worker(e.to_string()))?;
            }
            if matches!(fault, Fault::Published) {
                return Err(VfsError::Published {
                    uri: uri(&target).map_err(|e| VfsError::Worker(e.to_string()))?,
                    source: std::io::Error::from_raw_os_error(libc::EINVAL),
                });
            }
            if matches!(fault, Fault::ReplaceTarget) {
                tokio::task::spawn_blocking(move || {
                    let replacement = target.with_extension("other");
                    std::fs::write(&replacement, b"different")?;
                    std::fs::rename(replacement, target)
                })
                .await
                .map_err(|e| VfsError::Worker(e.to_string()))?
                .map_err(|source| VfsError::Io { source, uri: None })?;
            }
            Ok(receipt)
        })
    }
}
fn uri(path: &Path) -> Result<Uri, hics_fm_core::UriError> {
    use std::os::unix::ffi::OsStrExt;
    Uri::from_absolute_bytes(path.as_os_str().as_bytes())
}
fn context() -> OpContext {
    OpContext::new(DirGeneration(1))
}
fn copy(source: &Path, target: &Path) -> Result<Mutation, hics_fm_core::UriError> {
    Ok(Mutation::CopyFile {
        source: uri(source)?,
        target: uri(target)?,
        options: CopyFileOptions::private_data(),
    })
}
/// REQ-TEST-006: a stalled drain must say what timed out and what that costs.
async fn assert_drain(engine: &OperationEngine) -> TestResult {
    assert!(
        engine.drain(Duration::from_secs(2)).await,
        "drain must finish the journal task within 2 s, otherwise the commit is not durable"
    );
    Ok(())
}
fn events(path: &Path) -> Result<Vec<Event>, Box<dyn std::error::Error>> {
    std::fs::read_to_string(path)?
        .lines()
        .map(|line| serde_json::from_str(line).map_err(Into::into))
        .collect()
}
#[tokio::test]
async fn actual_copy_records_policy_distinct_inodes_bytes_and_conflict_abort() -> TestResult {
    let root = tempfile::tempdir()?;
    let path = root.path().join("undo.jsonl");
    let source = root.path().join("source");
    let target = root.path().join("target");
    let bytes = vec![0xb9; 1024 * 1024 + 19];
    std::fs::write(&source, &bytes)?;
    let engine =
        OperationEngine::open(path.clone(), Arc::new(LocalBackend), Limits::default()).await?;
    let receipt = engine.execute(copy(&source, &target)?, context()).await?;
    assert_eq!(receipt.copied.map(|copy| copy.logical_bytes), Some(u64::try_from(bytes.len())?));
    assert_eq!(std::fs::read(&target)?, bytes);
    let rows = events(&path)?;
    assert_eq!(rows.len(), 3);
    assert_eq!(
        rows[2].copy_method,
        receipt.copied.map(|copy| copy.method),
        "persisted transfer path must match actual backend receipt for {target:?}"
    );
    let mut legacy = serde_json::to_value(&rows[2])?;
    legacy.as_object_mut().ok_or("commit object")?.remove("copy_method").ok_or("missing method")?;
    assert_eq!(
        serde_json::from_value::<Event>(legacy)?.copy_method,
        None,
        "an old commit must not invent a transfer path"
    );
    match &rows[0].kind {
        EventKind::Begin {
            symlink: None,
            directory_metadata: None,
            hardlink: None,
            mkdir: None,
            create_file: None,
            kind: MutationKind::CopyFile,
            source: Some(from),
            target: to,
            observed: Some(source_id),
            copy: Some(policy),
        } => {
            assert_eq!(from, &uri(&source)?.to_string());
            assert_eq!(to, &uri(&target)?.to_string());
            assert_ne!(source_id.inode, receipt.observed.inode);
            assert!(
                policy.reflink && policy.preserve_sparse,
                "same-filesystem copy keeps reflink and sparse holes: {policy:?}"
            );
            assert!(
                !policy.preserve_xattrs && !policy.preserve_mode,
                "a plain copy must not claim to preserve xattrs or mode: {policy:?}"
            );
        },
        other => return Err(format!("unexpected begin: {other:?}").into()),
    }
    assert!(
        matches!(rows[2].kind,EventKind::Commit { warnings: None,items:1,bytes: n} if n == u64::try_from(bytes.len())?),
        "the commit reports one item and the exact byte count: {:?}",
        rows[2]
    );
    assert!(
        matches!(engine.execute(copy(&source,&target)?,context()).await,Err(OperationError::Backend(VfsError::Io {source,..})) if source.raw_os_error()==Some(libc::EEXIST)),
        "copying onto an existing target must fail EEXIST instead of replacing it"
    );
    assert_eq!(std::fs::read(&target)?, bytes);
    let rows = events(&path)?;
    assert_eq!(rows.len(), 5, "the EEXIST copy adds begin and abort rows: {rows:?}");
    assert!(
        matches!(rows[4].kind, EventKind::Abort { .. }),
        "the refused copy is closed by an abort: {rows:?}"
    );
    drop(engine);
    let journal = Journal::open_existing(&path, Limits::default())?;
    assert_eq!(journal.state(receipt.op), Some(State::Committed));
    assert!(
        journal.unresolved().next().is_none(),
        "the copy committed and the refused one aborted: {:?}",
        journal.events()
    );
    Ok(())
}
fn backend(path: PathBuf, source: PathBuf, target: PathBuf, fault: Fault) -> Backend {
    Backend {
        path,
        source,
        target,
        fault,
        published: Arc::new(AtomicBool::new(false)),
        entered: Arc::new(tokio::sync::Semaphore::new(0)),
        release: Arc::new(tokio::sync::Semaphore::new(0)),
    }
}
#[tokio::test]
async fn source_replacement_after_begin_aborts_without_publication() -> TestResult {
    let root = tempfile::tempdir()?;
    let path = root.path().join("undo.jsonl");
    let source = root.path().join("source");
    let target = root.path().join("target");
    std::fs::write(&source, b"original")?;
    let engine = OperationEngine::open(
        path.clone(),
        Arc::new(backend(path.clone(), source.clone(), target.clone(), Fault::ReplaceSource)),
        Limits::default(),
    )
    .await?;
    assert!(
        matches!(
            engine.execute(copy(&source, &target)?, context()).await,
            Err(OperationError::Backend(VfsError::SourceChanged { .. }))
        ),
        "a source replaced after begin must fail SourceChanged, not copy the substitute"
    );
    hics_fm_test_fs::assert_absent!(target, "an aborted copy must not publish a target");
    assert_eq!(std::fs::read(source)?, b"substitute");
    let rows = events(&path)?;
    assert_eq!(rows.len(), 2, "a refused copy journals begin and abort only: {rows:?}");
    assert!(
        matches!(rows[1].kind, EventKind::Abort { .. }),
        "the refused copy is aborted: {rows:?}"
    );
    Ok(())
}
#[tokio::test]
async fn postpublication_sync_error_is_uncertain_even_for_usually_definite_errno() -> TestResult {
    let root = tempfile::tempdir()?;
    let path = root.path().join("undo.jsonl");
    let source = root.path().join("source");
    let target = root.path().join("target");
    std::fs::write(&source, b"original")?;
    let engine = OperationEngine::open(
        path.clone(),
        Arc::new(backend(path.clone(), source.clone(), target.clone(), Fault::Published)),
        Limits::default(),
    )
    .await?;
    let op = match engine.execute(copy(&source, &target)?, context()).await {
        Err(OperationError::Uncertain { op, .. }) => op,
        other => return Err(format!("unexpected {other:?}").into()),
    };
    assert_eq!(std::fs::read(target)?, b"original");
    let rows = events(&path)?;
    assert_eq!(rows.len(), 1);
    let pending = engine.recovery_entries().await?;
    assert_eq!(pending[0].op, op);
    assert!(pending[0].copy.is_some(), "a pending copy keeps its policy for review: {pending:?}");
    assert_eq!(pending[0].kind, MutationKind::CopyFile);
    let untouched = root.path().join("untouched");
    assert!(
        matches!(
            engine.execute(copy(&source, &untouched)?, context()).await,
            Err(OperationError::RecoveryRequired)
        ),
        "an unresolved copy must block new mutations"
    );
    hics_fm_test_fs::assert_absent!(untouched, "the blocked mutation must not publish");
    drop(engine);
    assert!(
        matches!(
            OperationEngine::open(path, Arc::new(LocalBackend), Limits::default()).await,
            Err(OperationError::RecoveryRequired)
        ),
        "a restart with an unresolved copy must refuse to open"
    );
    Ok(())
}
#[tokio::test]
async fn replaced_copy_target_is_not_committed_as_our_inode() -> TestResult {
    let root = tempfile::tempdir()?;
    let path = root.path().join("undo.jsonl");
    let source = root.path().join("source");
    let target = root.path().join("target");
    std::fs::write(&source, b"original!")?;
    let engine = OperationEngine::open(
        path.clone(),
        Arc::new(backend(path.clone(), source.clone(), target.clone(), Fault::ReplaceTarget)),
        Limits::default(),
    )
    .await?;
    assert!(
        matches!(
            engine.execute(copy(&source, &target)?, context()).await,
            Err(OperationError::Uncertain { .. })
        ),
        "a target replaced after publication is uncertain, never committed as ours"
    );
    assert_eq!(std::fs::read(target)?, b"different", "the foreign replacement must be left alone");
    let rows = events(&path)?;
    assert_eq!(rows.len(), 2, "uncertain copy journals begin and step-done: {rows:?}");
    assert!(
        matches!(rows[1].kind, EventKind::StepDone { observed: None, .. }),
        "no identity is recorded for a target we no longer own: {rows:?}"
    );
    Ok(())
}
#[tokio::test]
async fn dropped_copy_caller_still_gets_durable_terminal_after_publication() -> TestResult {
    let root = tempfile::tempdir()?;
    let path = root.path().join("undo.jsonl");
    let source = root.path().join("source");
    let target = root.path().join("target");
    std::fs::write(&source, b"original")?;
    let backend = backend(path.clone(), source.clone(), target.clone(), Fault::Gate);
    let entered = backend.entered.clone();
    let release = backend.release.clone();
    let published = backend.published.clone();
    let engine = OperationEngine::open(path.clone(), Arc::new(backend), Limits::default()).await?;
    let owned = engine.clone();
    let mutation = copy(&source, &target)?;
    let caller = tokio::spawn(async move { owned.execute(mutation, context()).await });
    let _permit = entered.acquire().await?;
    assert!(
        published.load(Ordering::Acquire),
        "the copy must be published before the caller drops"
    );
    caller.abort();
    assert!(caller.await.is_err(), "the gated copy caller must be aborted");
    release.add_permits(1);
    assert_drain(&engine).await?;
    drop(engine);
    let journal = Journal::open_existing(&path, Limits::default())?;
    assert!(
        journal.unresolved().next().is_none(),
        "the owned task wrote the commit: {:?}",
        journal.events()
    );
    assert!(
        matches!(
            journal.events()[2].kind,
            EventKind::Commit { warnings: None, items: 1, bytes: 8 }
        ),
        "dropping the caller must still commit exactly 8 bytes: {:?}",
        journal.events()
    );
    assert_eq!(std::fs::read(target)?, b"original");
    Ok(())
}

#[tokio::test]
async fn copy_preconditions_capacity_and_cancel_do_not_publish() -> TestResult {
    let root = tempfile::tempdir()?;
    let path = root.path().join("undo.jsonl");
    let source = root.path().join("source");
    let target = root.path().join("target");
    let other = root.path().join("other");
    std::fs::write(&source, b"original")?;
    std::fs::write(&other, b"other")?;
    let engine =
        OperationEngine::open(path.clone(), Arc::new(LocalBackend), Limits::default()).await?;
    let cancelled = context();
    cancelled.cancellation.cancel();
    assert!(
        matches!(
            engine.execute(copy(&source, &target)?, cancelled).await,
            Err(OperationError::Backend(VfsError::Cancelled))
        ),
        "a pre-cancelled copy must stop before publishing"
    );
    let mut options = CopyFileOptions::private_data();
    options.expected_source = LocalBackend
        .stat(&uri(&other)?, Follow::NoFollow, StatSync::Refresh, context())
        .await?
        .local_identity;
    assert!(
        matches!(
            engine
                .execute(
                    Mutation::CopyFile { source: uri(&source)?, target: uri(&target)?, options },
                    context()
                )
                .await,
            Err(OperationError::Backend(VfsError::SourceChanged { .. }))
        ),
        "an expected_source from another inode must be refused before any write"
    );
    assert!(events(&path)?.is_empty(), "a refused copy must journal nothing");
    hics_fm_test_fs::assert_absent!(target, "a refused copy must not publish");
    drop(engine);
    let limits = {
        let mut limits = Limits::default();
        limits.events = 2;
        limits
    };
    let engine = OperationEngine::open(path.clone(), Arc::new(LocalBackend), limits).await?;
    assert!(
        matches!(
            engine.execute(copy(&source, &target)?, context()).await,
            Err(OperationError::Journal(_))
        ),
        "a two-event journal cannot hold begin, step-done and commit, so it must refuse"
    );
    assert!(events(&path)?.is_empty(), "the over-capacity copy must journal nothing");
    hics_fm_test_fs::assert_absent!(target, "the over-capacity copy must not publish");
    Ok(())
}

#[test]
fn copy_journal_requires_matching_source_and_complete_policy() -> TestResult {
    let root = tempfile::tempdir()?;
    let path = root.path().join("undo.jsonl");
    let mut journal = Journal::open(&path, Limits::default())?;
    let op = hics_fm_ops::OpId::new()?;
    let from = uri(&root.path().join("source"))?.to_string();
    let target = uri(&root.path().join("target"))?.to_string();
    for (kind, source, copy) in [
        (MutationKind::CopyFile, Some(from.clone()), None),
        (MutationKind::CopyFile, None, Some(CopyFileOptions::private_data().into())),
        (MutationKind::Mkdir, None, Some(CopyFileOptions::private_data().into())),
    ] {
        assert!(
            journal
                .append(Event::new(
                    op,
                    EventKind::Begin {
                        symlink: None,
                        directory_metadata: None,
                        hardlink: None,
                        mkdir: None,
                        create_file: None,
                        kind,
                        source: source.clone(),
                        target: target.clone(),
                        observed: None,
                        copy
                    }
                )?)
                .is_err(),
            "an incomplete begin ({kind:?}, source {source:?}) must be rejected"
        );
        assert!(
            journal.events().is_empty(),
            "a rejected begin ({kind:?}) must not leave an event behind"
        );
    }
    let valid = Event::new(
        op,
        EventKind::Begin {
            symlink: None,
            directory_metadata: None,
            hardlink: None,
            mkdir: None,
            create_file: None,
            kind: MutationKind::CopyFile,
            source: Some(from),
            target,
            observed: None,
            copy: Some(CopyFileOptions::private_data().into()),
        },
    )?;
    let text = serde_json::to_string(&valid)?;
    assert!(
        text.contains("\"kind\":\"copy\""),
        "the journal kind string stays stable for older readers: {text}"
    );
    journal.append(valid)?;
    drop(journal);
    assert_eq!(Journal::open_existing(&path, Limits::default())?.state(op), Some(State::Pending));
    Ok(())
}

#[tokio::test]
async fn backend_hardlink_is_not_accepted_as_an_independent_copy() -> TestResult {
    let root = tempfile::tempdir()?;
    let path = root.path().join("undo.jsonl");
    let source = root.path().join("source");
    let target = root.path().join("target");
    std::fs::write(&source, b"original")?;
    let engine = OperationEngine::open(
        path.clone(),
        Arc::new(backend(path.clone(), source.clone(), target.clone(), Fault::Hardlink)),
        Limits::default(),
    )
    .await?;
    assert!(
        matches!(
            engine.execute(copy(&source, &target)?, context()).await,
            Err(OperationError::Uncertain { .. })
        ),
        "a backend that only hardlinked must not be reported as a copy"
    );
    assert_eq!(std::fs::read(target)?, b"original");
    let rows = events(&path)?;
    assert_eq!(rows.len(), 2, "the rejected hardlink journals begin and step-done: {rows:?}");
    assert!(
        matches!(rows[1].kind, EventKind::StepDone { .. }),
        "step-done records the outcome: {rows:?}"
    );
    assert_eq!(std::fs::read(source)?, b"original");
    Ok(())
}

#[tokio::test]
async fn acl_policy_is_journaled_and_old_copy_policy_remains_readable() -> TestResult {
    let root = tempfile::tempdir()?;
    let path = root.path().join("undo.jsonl");
    let source = root.path().join("source");
    let target = root.path().join("target");
    std::fs::write(&source, b"metadata")?;
    let mut options = CopyFileOptions::private_data();
    options.preserve_mode = true;
    options.preserve_owner = true;
    options.preserve_acl = true;
    options.preserve_xattrs = true;
    let engine =
        OperationEngine::open(path.clone(), Arc::new(LocalBackend), Limits::default()).await?;
    engine
        .execute(
            Mutation::CopyFile { source: uri(&source)?, target: uri(&target)?, options },
            context(),
        )
        .await?;
    let rows = events(&path)?;
    assert!(
        matches!(rows[0].kind,EventKind::Begin{copy:Some(policy),..} if policy.preserve_owner && policy.preserve_acl && policy.preserve_xattrs),
        "the journal keeps the requested owner/ACL/xattr policy: {:?}",
        rows[0]
    );
    let mut legacy = serde_json::to_value(&rows[0])?;
    let policy = legacy["copy"].as_object_mut().ok_or("policy object missing")?;
    policy.remove("preserve_acl");
    policy.remove("preserve_owner");
    let restored: Event = serde_json::from_value(legacy)?;
    assert!(
        matches!(restored.kind,EventKind::Begin{copy:Some(policy),..} if !policy.preserve_acl && !policy.preserve_owner && policy.preserve_xattrs),
        "an older journal without new preserve fields reads them as false: {:?}",
        restored
    );
    assert_eq!(std::fs::read(target)?, b"metadata");
    Ok(())
}

#[tokio::test]
async fn completed_metadata_warnings_are_durable_visible_and_do_not_require_review() -> TestResult {
    let root = tempfile::tempdir()?;
    let path = root.path().join("undo.jsonl");
    let source = root.path().join("source");
    let target = root.path().join("target");
    std::fs::write(&source, b"warning data")?;
    let engine = OperationEngine::open(
        path.clone(),
        Arc::new(backend(path.clone(), source.clone(), target.clone(), Fault::Warnings)),
        Limits::default(),
    )
    .await?;
    let mut options = CopyFileOptions::private_data();
    options.allow_metadata_warnings = true;
    options.preserve_xattrs = true;
    let receipt = engine
        .execute(
            Mutation::CopyFile { source: uri(&source)?, target: uri(&target)?, options },
            context(),
        )
        .await?;
    assert!(
        receipt.copied.is_some_and(|copy| {
            copy.warnings.xattrs_unsupported
                && copy.warnings.selinux_denied
                && copy.warnings.owner_denied
                && copy.warnings.special_bits_cleared
        }),
        "with allow_metadata_warnings the copy completes and reports every warning: {receipt:?}"
    );
    let report = engine.recovery_report().await?;
    assert!(report.pending.is_empty(), "a warned completion is committed, not pending: {report:?}");
    assert_eq!(report.warnings.len(), 1);
    assert_eq!(report.warnings[0].bytes, 12);
    assert!(
        report.warnings[0].warnings.owner_denied
            && report.warnings[0].warnings.special_bits_cleared,
        "new warning categories must survive journal reopen: {:?}",
        report.warnings
    );
    assert_eq!(std::fs::read(&target)?, b"warning data");
    drop(engine);
    let report = hics_fm_ops::inspect_recovery_file(&path, Limits::default())?;
    assert!(report.pending.is_empty(), "warnings never require review after restart: {report:?}");
    assert_eq!(report.warnings[0].op, receipt.op);
    let mut journal = Journal::open_existing(&path, Limits::default())?;
    assert_eq!(journal.state(receipt.op), Some(State::Committed));
    assert!(
        hics_fm_ops::acknowledge_reviewed(&mut journal, receipt.op).is_err(),
        "a committed operation with warnings is not a review case"
    );
    Ok(())
}

#[tokio::test]
async fn backend_cannot_hide_metadata_loss_under_a_strict_intent() -> TestResult {
    let root = tempfile::tempdir()?;
    let path = root.path().join("undo.jsonl");
    let source = root.path().join("source");
    let target = root.path().join("target");
    std::fs::write(&source, b"warning data")?;
    let engine = OperationEngine::open(
        path.clone(),
        Arc::new(backend(path.clone(), source.clone(), target.clone(), Fault::Warnings)),
        Limits::default(),
    )
    .await?;
    assert!(
        matches!(
            engine.execute(copy(&source, &target)?, context()).await,
            Err(OperationError::Uncertain { .. })
        ),
        "warnings under a strict intent must surface as uncertain, not as success"
    );
    assert!(
        events(&path)?.iter().all(|event| !matches!(event.kind, EventKind::Commit { .. })),
        "a hidden metadata loss must not produce a commit row"
    );
    assert_eq!(std::fs::read(target)?, b"warning data");
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn paused_copy_allows_unrelated_work_and_cancels_within_one_second() -> TestResult {
    let folder = tempfile::tempdir()?;
    let left = folder.path().join("left");
    let right = folder.path().join("right");
    std::fs::create_dir(&left)?;
    std::fs::create_dir(&right)?;
    let source = left.join("source");
    let target = left.join("target");
    let unrelated = right.join("unrelated");
    std::fs::write(&source, b"retained")?;
    let engine = OperationEngine::open(
        folder.path().join("journal"),
        Arc::new(LocalBackend),
        Limits::default(),
    )
    .await?;
    let pause = Arc::new(hics_fm_vfs::CopyPause::default());
    let mut events = pause.subscribe();
    pause.request(true);
    let mut ctx = context();
    ctx.copy_pause = Some(pause.clone());
    let stop = ctx.cancellation.clone();
    let worker = engine.clone();
    let mutation = copy(&source, &target)?;
    let task = tokio::spawn(async move { worker.execute(mutation, ctx).await });
    hics_fm_test_fs::disk_guard!(
        Duration::from_secs(5),
        events.wait_for(|state| state.status() == hics_fm_vfs::PauseStatus::Paused),
    )
    .await??;
    hics_fm_test_fs::disk_guard!(
        Duration::from_secs(2),
        engine.execute(Mutation::Mkdir { target: uri(&unrelated)?, mode: 0o700 }, context()),
    )
    .await??;
    assert!(
        unrelated.is_dir() && !task.is_finished(),
        "unrelated mkdir must commit before resuming the first job"
    );
    let start = std::time::Instant::now();
    stop.cancel();
    let result = hics_fm_test_fs::disk_guard!(Duration::from_secs(1), task).await??;
    assert!(
        matches!(result, Err(OperationError::Backend(VfsError::Cancelled))),
        "expected acknowledged cancellation, got {result:?}"
    );
    let elapsed = start.elapsed();
    assert!(elapsed <= Duration::from_secs(1), "late cancellation after {elapsed:?}");
    eprintln!("COPY_CANCEL_LATENCY_US={}", elapsed.as_micros());
    assert_eq!(std::fs::read(source)?, b"retained", "cancellation must preserve source");
    hics_fm_test_fs::assert_absent!(
        target,
        "cancelled copy must not leave a published destination"
    );
    assert_eq!(
        std::fs::read_dir(&left)?.count(),
        1,
        "cancelled copy must remove staging files and leave only the source"
    );
    assert_drain(&engine).await?;
    drop(engine);
    let rows = self::events(&folder.path().join("journal"))?;
    let op = rows
        .iter()
        .find(|row| matches!(row.kind, EventKind::Begin { kind: MutationKind::CopyFile, .. }))
        .ok_or("cancelled copy missing Begin")?
        .op;
    let copy_rows: Vec<_> = rows.iter().filter(|row| row.op == op).collect();
    assert_eq!(copy_rows.len(), 2, "unexpected entries for cancelled copy: {copy_rows:?}");
    assert!(
        matches!(copy_rows[1].kind, EventKind::Abort { .. }),
        "cancel was not journalled: {copy_rows:?}"
    );
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn explicit_cancel_after_publication_keeps_one_durable_commit() -> TestResult {
    let root = tempfile::tempdir()?;
    let path = root.path().join("undo.jsonl");
    let source = root.path().join("source");
    let target = root.path().join("target");
    std::fs::write(&source, b"original")?;
    let backend = backend(path.clone(), source.clone(), target.clone(), Fault::Gate);
    let entered = backend.entered.clone();
    let release = backend.release.clone();
    let published = backend.published.clone();
    let engine = OperationEngine::open(path.clone(), Arc::new(backend), Limits::default()).await?;
    let owned = engine.clone();
    let mutation = copy(&source, &target)?;
    let ctx = context();
    let token = ctx.cancellation.clone();
    let mut caller = tokio::spawn(async move { owned.execute(mutation, ctx).await });
    let _ready = tokio::select! {
        result = &mut caller => return Err(format!("copy ended before publication gate: {result:?}").into()),
        permit = hics_fm_test_fs::disk_guard!(Duration::from_secs(5), entered.acquire()) => permit??,
    };
    assert!(published.load(Ordering::Acquire), "fixture did not reach publication");
    token.cancel();
    release.add_permits(1);
    hics_fm_test_fs::disk_guard!(Duration::from_secs(5), caller).await???;
    assert_drain(&engine).await?;
    drop(engine);
    let journal = Journal::open_existing(&path, Limits::default())?;
    let rows = journal.events();
    assert_eq!(rows.len(), 3, "unexpected journal after late cancellation: {rows:?}");
    assert!(
        matches!(rows[0].kind, EventKind::Begin { .. })
            && matches!(rows[1].kind, EventKind::StepDone { .. })
            && matches!(rows[2].kind, EventKind::Commit { items: 1, bytes: 8, .. }),
        "late cancellation lost publication: {rows:?}"
    );
    assert!(rows.iter().all(|row| row.op == rows[0].op), "terminal belongs to another operation");
    assert_eq!(std::fs::read(&source)?, b"original");
    assert_eq!(std::fs::read(&target)?, b"original");
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn disk_guard_ignores_virtual_jumps_and_expires_on_stalled_work() -> TestResult {
    let value = hics_fm_test_fs::disk_guard!(Duration::from_secs(5), async {
        tokio::time::advance(Duration::from_secs(60)).await;
        42
    })
    .await?;
    assert_eq!(value, 42);
    let expired = hics_fm_test_fs::disk_guard!(Duration::ZERO, std::future::pending::<()>()).await;
    assert_eq!(expired.err().map(|error| error.kind()), Some(std::io::ErrorKind::TimedOut));
    Ok(())
}
