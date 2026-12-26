//! Review-required retirement marker, included as a CHILD of engine.rs.
//! Version-two explicit intent is evidence for review, never a purge capability.
use super::{OperationEngine, OperationError, wait};
use crate::{Event, EventKind, MutationKind, ObjectIdentity, OpId, RetirementIntent};
use hics_fm_core::Uri;
use hics_fm_vfs::{LocalIdentity, OpContext};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use tokio::sync::OwnedSemaphorePermit;

/// Persisted identities omit session-local mount IDs: those are not stable across reboot.
/// Birth time, when available, strengthens device/inode checks but cannot grant ownership.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RetainedSourceAnchor {
    /// Original source parent.
    pub source_parent: ObjectIdentity,
    /// Private quarantine directory.
    pub quarantine: ObjectIdentity,
    /// Actual retained payload.
    pub payload: ObjectIdentity,
}
impl RetainedSourceAnchor {
    pub(crate) fn valid(self) -> bool {
        [self.source_parent, self.quarantine, self.payload]
            .into_iter()
            .all(|id| id.birth.is_none_or(|(_, ns)| ns < 1_000_000_000))
    }
}
/// Explicit anchored restore outcome. Unknown requires review and never claims rollback.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
#[non_exhaustive]
pub enum RetainedSourceRestore {
    /// Backend observed the selected inode at its original URI after directory sync.
    Restored {
        /// Confirmed original source URI.
        source: String,
        /// Post-publication selected identity observation.
        observed: ObjectIdentity,
    },
    /// Data is preserved; current locations may be unconfirmed after an external race.
    Unknown {
        /// Intended claim location, never a confirmed-path fallback.
        claim: String,
        /// Confirmed selected payload location, if known.
        confirmed: Option<String>,
        /// Bounded reason requiring explicit review.
        detail: String,
    },
    /// Reviewed retained payload was durably removed. Never restores a source.
    Purged {
        /// Confirmed retained payload URI that was removed.
        payload: String,
        /// Identity observed before removal.
        observed: ObjectIdentity,
    },
}
impl RetainedSourceRestore {
    pub(crate) fn valid(&self) -> bool {
        match self {
            Self::Restored { source, observed } => {
                Uri::parse(source).is_ok()
                    && observed.birth.is_none_or(|(_, ns)| ns < 1_000_000_000)
            },
            Self::Unknown { claim, confirmed, detail } => {
                Uri::parse(claim).is_ok()
                    && confirmed.as_ref().is_none_or(|s| Uri::parse(s).is_ok())
                    && detail.len() <= 4096
            },
            Self::Purged { payload, observed } => {
                Uri::parse(payload).is_ok()
                    && observed.birth.is_none_or(|(_, ns)| ns < 1_000_000_000)
            },
        }
    }
}
/// Journal-derived restore inputs. Exact URI encoding preserves arbitrary filename bytes.
#[derive(Clone, Debug)]
pub struct RetainedSourceRestoreRequest {
    /// Selected original URI, not proof of its current occupant.
    pub source: Uri,
    /// Previously confirmed retained payload location.
    pub payload: Uri,
    /// Persisted identities; backend must reopen and validate all of them.
    pub anchor: RetainedSourceAnchor,
    /// Fresh no-clobber private claim component; its full URI is journalled before work.
    pub claim_name: Vec<u8>,
}
/// Journal-derived purge inputs. The backend validates exact pinned anchors.
#[derive(Clone, Debug)]
pub struct RetainedSourcePurgeRequest {
    /// Originally intended source URI, not proof of its current namespace occupant.
    pub source: Uri,
    /// Confirmed retained payload URI to remove.
    pub payload: Uri,
    /// Persisted identities; backend must reopen and validate all of them.
    pub anchor: RetainedSourceAnchor,
}
/// Durable intent guard. Dropping/cancelling it always requires explicit recovery review.
/// This does not auto-undo, auto-delete or assert that the source was actually claimed.
pub struct RetirementReview {
    engine: OperationEngine,
    op: OpId,
    armed: Arc<AtomicBool>,
    dropped: Arc<AtomicBool>,
    _admission: OwnedSemaphorePermit,
    _running: OwnedSemaphorePermit,
}
impl Drop for RetirementReview {
    fn drop(&mut self) {
        self.dropped.store(true, Ordering::SeqCst);
        if self.armed.load(Ordering::SeqCst) {
            self.engine.0.paused.store(true, Ordering::Release);
        }
    }
}
/// The mutation result remains available even when persisting its retained observation fails.
#[derive(Debug)]
#[non_exhaustive]
pub enum RetirementExecutionError<T> {
    /// Backend refusal; the review marker remains pending, without automatic rollback claims.
    Backend(hics_fm_vfs::VfsError),
    /// Source was processed; caller must preserve/report its actual outcome and recovery path.
    Journal {
        /// Actual partial backend result, including any confirmed retained location.
        /// A journal failure must not erase this result or imply source rollback.
        outcome: T,
        /// Error persisting the observation; the durable intent remains review-required.
        error: OperationError,
    },
    /// Owned supervisor failed; marker remains review-required.
    Worker(String),
    /// Owned supervisor failed with its original cause preserved.
    WorkerFailure {
        /// Stable operation stage; never user-controlled text.
        op: &'static str,
        /// Original supervisor or channel failure.
        source: Box<dyn std::error::Error + Send + Sync>,
    },
}
impl<T: std::fmt::Debug + 'static> std::error::Error for RetirementExecutionError<T> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Backend(error) => Some(error),
            Self::Journal { error, .. } => Some(error),
            Self::WorkerFailure { source, .. } => Some(source.as_ref()),
            Self::Worker(_) => None,
        }
    }
}
impl<T: std::fmt::Debug> std::fmt::Display for RetirementExecutionError<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Backend(error) => write!(f, "retirement backend: {error}"),
            Self::Journal { outcome, error } => {
                write!(f, "retirement retained={outcome:?}; journal={error}")
            },
            Self::Worker(error) => write!(f, "retirement worker: {error}"),
            Self::WorkerFailure { op, source } => {
                write!(f, "retirement worker at {op}: {source}")
            },
        }
    }
}
#[path = "retirement/review.rs"]
mod review;
/// Persistent retained-source history. Explicit review does not hide it or authorize purge.
#[derive(Clone, Debug, serde::Serialize)]
pub struct RetainedSourceReview {
    /// Durable review marker identifier; it does not identify a committed full move.
    pub op: OpId,
    /// Originally intended source URI, not proof of the current namespace occupant.
    pub source: String,
    /// Planned quarantine payload URI from Begin; never a confirmed-location fallback.
    pub intended_payload: String,
    /// Location confirmed by the backend when StepDone was written, if available.
    /// This historical observation grants no authority for a later path-based mutation.
    pub payload: Option<String>,
    /// Whether the user acknowledged review; acknowledgement never purges retained data.
    pub reviewed: bool,
    /// True only for an explicitly correlated, anchored confirmed restore commit.
    /// An ordinary inverse rename is insufficient.
    pub restored: bool,
    /// True only for a committed, explicitly correlated reviewed purge.
    pub purged: bool,
    /// Journal evidence permits an explicit purge attempt after review; backend validates live descriptors.
    pub can_purge: bool,
    /// Journal evidence permits an explicit attempt; backend still validates live descriptors.
    pub can_restore: bool,
    /// Capability boundary explanation; review/manual navigation remain available.
    pub restore_unavailable_reason: Option<String>,
}
/// Bounded history transport; total includes records outside this page.
#[derive(Clone, Debug, serde::Serialize)]
pub struct RetainedSourcePage {
    /// Requested slice of retained-source history, containing at most 200 records.
    pub items: Vec<RetainedSourceReview>,
    /// Total matching history records, including those outside the returned slice.
    pub total: usize,
    /// Whether records remain after the returned slice; request the next offset to read them.
    pub truncated: bool,
}
/// # Errors: returns an error when the operation fails.
/// Inspect retained-source history from an existing journal using a read-only snapshot.
/// Does not create files or directories, repair a torn tail, or initialize an engine.
/// This blocking read belongs on a worker or CLI thread, never the UI thread.
pub fn inspect_retained_source_file(
    path: &std::path::Path,
    limits: crate::Limits,
    offset: usize,
    limit: usize,
) -> Result<RetainedSourcePage, crate::JournalError> {
    let journal = crate::Journal::open_snapshot(path, limits)?;
    Ok(retained_source_page(&journal, offset, limit))
}
#[path = "retirement/retained.rs"]
mod retained;
use retained::retained_source_page;
impl OperationEngine {
    /// # Errors: returns an error when the operation fails.
    /// Admit a durable source→quarantine review marker before any source claim.
    /// Caller must use a descriptor-anchored backend, then call retained(). A successful
    /// return is only permission to ATTEMPT the claim, not permission to unlink data.
    pub async fn begin_retirement_review(
        &self,
        source: Uri,
        quarantine_payload: Uri,
        selected: LocalIdentity,
        context: OpContext,
    ) -> Result<RetirementReview, OperationError> {
        self.ready()?;
        context.check()?;
        let admission =
            self.0.queue.clone().try_acquire_owned().map_err(|_| OperationError::Busy)?;
        let running = wait(&context, self.0.running.clone().acquire_owned())
            .await?
            .map_err(|error| OperationError::worker_failure("operation", error))?;
        self.ready()?;
        context.check()?;
        let op = OpId::new()?;
        let source = source.to_string();
        let target = quarantine_payload.to_string();
        let armed = Arc::new(AtomicBool::new(false));
        let dropped = Arc::new(AtomicBool::new(false));
        let shared = self.0.clone();
        let guard = RetirementReview {
            engine: self.clone(),
            op,
            armed: armed.clone(),
            dropped: dropped.clone(),
            _admission: admission,
            _running: running,
        };
        self.journal(move |journal| {
            context.check()?;
            let mut begin = Event::new(
                op,
                EventKind::Begin {
                    source: Some(source),
                    target,
                    kind: MutationKind::Rename,
                    observed: Some(ObjectIdentity::from(selected)),
                    copy: None,
                    mkdir: None,
                    create_file: None,
                    hardlink: None,
                    directory_metadata: None,
                    symlink: None,
                },
            )?;
            begin.v = 2;
            begin.retirement = Some(RetirementIntent::RetainedSource);
            let length = serde_json::to_vec(&begin)
                .map_err(|error| OperationError::worker_failure("operation", error))?
                .len();
            // Begin, retained observation and later explicit Reviewed record. Refusal
            // here precedes all namespace changes. Existing journal limits still apply.
            journal.reserve(op, 3, length.saturating_mul(3).saturating_add(2048))?;
            // Arm before the first write: dropping the awaiter while the disk worker
            // persists Begin must still pause admission and expose recovery work.
            armed.store(true, Ordering::SeqCst);
            if dropped.load(Ordering::SeqCst) {
                shared.paused.store(true, Ordering::Release);
            }
            if let Err(error) = journal.append(begin).and_then(|()| journal.sync_for_recovery()) {
                journal.release_reservation(op);
                return Err(error.into());
            }
            Ok(())
        })
        .await?;
        Ok(guard)
    }
}

#[cfg(test)]
mod tests {
    //! retirement tests module (tests).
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
        let engine = OperationEngine::open(
            root.path().join("state/journal.jsonl"),
            backend,
            Limits::default(),
        )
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
        assert!(
            matches!(
                engine
                    .execute(
                        Mutation::Mkdir {
                            target: uri(&root.path().join("must-not-create"))?,
                            mode: 0o700
                        },
                        context()
                    )
                    .await,
                Err(OperationError::RecoveryRequired)
            ),
            "pending review did not block mutation with RecoveryRequired"
        );
        assert_eq!(fs::read(source.join("file"))?, b"kept");
        engine.acknowledge_reviewed(op, context()).await?;
        assert!(
            engine.recovery_report().await?.pending.is_empty(),
            "completed review left pending work"
        );
        assert_eq!(fs::read(source.join("file"))?, b"kept");
        Ok(())
    }
    #[tokio::test]
    async fn retained_observation_requires_review_and_review_does_not_purge_payload() -> TestResult
    {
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
        let engine = OperationEngine::open(
            root.path().join("state/journal.jsonl"),
            backend,
            Limits::default(),
        )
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
        assert!(history.items[0].reviewed, "reviewed retention lost its review flag");
        assert!(!history.items[0].restored, "review must not hide or purge retained data");
        assert_eq!(fs::read(private.join("payload/file"))?, b"recover me");
        assert!(
            engine.recovery_report().await?.pending.is_empty(),
            "retained observation still pending after review"
        );
        Ok(())
    }

    #[tokio::test]
    async fn explicit_restore_requires_review_and_never_replaces_original_name_occupant()
    -> TestResult {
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
        let engine = OperationEngine::open(
            root.path().join("state/journal.jsonl"),
            backend,
            Limits::default(),
        )
        .await?;
        let review =
            engine.begin_retirement_review(original, payload.clone(), selected, context()).await?;
        fs::rename(&source, private.join("payload"))?;
        let op = review.retained(Some((payload.clone(), selected))).await?;
        assert!(
            matches!(
                engine.restore_retained_source(op, context()).await,
                Err(OperationError::RecoveryRequired)
            ),
            "unreviewed restore admitted without RecoveryRequired"
        );
        engine.acknowledge_reviewed(op, context()).await?;
        fs::create_dir(&source)?;
        fs::write(source.join("new"), b"keep occupant")?;
        assert!(
            engine.restore_retained_source(op, context()).await.is_err(),
            "unsafe restore accepted occupied original"
        );
        assert_eq!(fs::read(source.join("new"))?, b"keep occupant");
        assert_eq!(fs::read(private.join("payload/file"))?, b"retained");
        fs::rename(&source, root.path().join("occupant-saved"))?;
        assert!(
            engine.restore_retained_source(op, context()).await.is_err(),
            "duplicate restore unexpectedly allowed"
        );
        assert_eq!(fs::read(private.join("payload/file"))?, b"retained");
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn dropped_gui_awaiter_keeps_owned_admission_until_worker_result_is_recorded()
    -> TestResult {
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
        let engine = OperationEngine::open(
            root.path().join("state/journal.jsonl"),
            backend,
            Limits::default(),
        )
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
        let mut callers = tokio::task::JoinSet::new();
        let caller = callers.spawn(review.run_retirement(context(), move |ctx| async move {
            let _ = started.send(());
            wait.await.map_err(|error| hics_fm_vfs::VfsError::Worker(error.to_string()))?;
            assert!(ctx.cancellation.is_cancelled(), "dropping GUI must cancel admitted work");
            Ok((42u32, None))
        }));
        entered.await?;
        caller.abort();
        assert!(
            matches!(callers.join_next().await, Some(Err(error)) if error.is_cancelled()),
            "awaiter must be cancelled, not panicked or completed"
        );
        assert_eq!(
            engine.0.running.available_permits(),
            super::super::RUNNING as usize - 1,
            "engine drain must still observe the owned retirement worker"
        );
        release.send(()).map_err(|_| "worker disappeared")?;
        // Wait for the supervisor to release admission without spinning or closing the engine.
        let permits = tokio::time::timeout(
            std::time::Duration::from_secs(3),
            engine.0.running.acquire_many(super::super::RUNNING),
        )
        .await??;
        drop(permits);
        let report = engine.recovery_report().await?;
        assert_eq!(report.pending.len(), 1);
        assert_eq!(report.pending[0].completed_steps, 1);
        assert!(source.exists(), "dropped GUI awaiter removed source {source:?}");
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
        let engine = OperationEngine::open(
            root.path().join("state/journal.jsonl"),
            backend,
            Limits::default(),
        )
        .await?;
        let intended = uri(&root.path().join(".hics-retained-unknown/payload"))?;
        let review =
            engine.begin_retirement_review(original, intended.clone(), selected, context()).await?;
        review.retained(None).await?;
        let page = engine.retained_source_reviews(0, 500).await?;
        assert_eq!(page.total, 1);
        assert_eq!(page.items[0].intended_payload, intended.to_string());
        assert_eq!(page.items[0].payload, None);
        assert!(!page.truncated, "complete claim page marked truncated");
        let empty = engine.retained_source_reviews(0, 0).await?;
        assert_eq!(empty.total, 1);
        assert!(
            empty.items.is_empty() && empty.truncated,
            "zero limit must give empty truncated claim page"
        );
        Ok(())
    }

    #[test]
    fn snapshot_history_is_read_only_preserves_torn_bytes_and_never_creates_missing_paths()
    -> TestResult {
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
                    create_file: None,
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
                    unsafe_direct: false,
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
        assert!(!page.truncated, "complete history marked truncated");
        let empty = inspect_retained_source_file(&path, Limits::default(), 0, 0)?;
        assert!(
            empty.items.is_empty() && empty.truncated,
            "zero limit must give empty truncated snapshot"
        );
        let after = fs::metadata(&path)?;
        assert_eq!(fs::read(&path)?, bytes);
        assert_eq!((before.mtime(), before.mtime_nsec()), (after.mtime(), after.mtime_nsec()));
        assert_eq!(after.mode() & 0o777, 0o400);
        let missing = root.path().join("missing.jsonl");
        assert!(
            inspect_retained_source_file(&missing, Limits::default(), 0, 200).is_err(),
            "inspection created a missing log"
        );
        hics_fm_test_fs::assert_absent!(missing);
        let missing_parent = root.path().join("missing-parent/undo.jsonl");
        assert!(
            inspect_retained_source_file(&missing_parent, Limits::default(), 0, 200).is_err(),
            "inspection created a missing parent"
        );
        hics_fm_test_fs::assert_absent!(root.path().join("missing-parent"));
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
                    create_file: None,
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
                    unsafe_direct: false,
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
                    EventKind::StepDone {
                        observed: None,
                        step: 0,
                        created,
                        tmp: None,
                        unsafe_direct: false,
                    },
                )?)?;
                journal.append(Event::new(op, EventKind::Reviewed)?)?;
            }
            let inverse = OpId::new()?;
            journal.append(make_begin(inverse, target, source)?)?;
            journal.append(Event::new(
                inverse,
                EventKind::Commit { warnings: None, items: 1, bytes: 0 },
            )?)?;
            assert!(
                fs::read(&path)?.starts_with(&prefix),
                "history append rewrote prefix at {path:?}"
            );
            let recovery = crate::recovery_entries(&journal);
            let legacy_row =
                recovery.iter().find(|entry| entry.op == legacy).ok_or("legacy recovery")?;
            assert_eq!(legacy_row.retirement, None);
            assert!(
                serde_json::to_value(legacy_row)?.get("retirement").is_none(),
                "ordinary rename acquired retirement intent"
            );
        }
        let bytes = fs::read(&path)?;
        let page = inspect_retained_source_file(&path, Limits::default(), 0, 200)?;
        assert_eq!(page.total, 2, "path-shaped v1 Rename must remain ordinary history");
        assert_eq!(page.items[0].op, known);
        assert_eq!(page.items[0].payload.as_deref(), Some(target));
        assert_eq!(page.items[1].op, unknown);
        assert_eq!(page.items[1].payload, None, "intent is never a confirmed-location fallback");
        assert!(
            page.items.iter().all(|item| item.reviewed && !item.restored),
            "history conflated reviewed and restored items"
        );
        let second = inspect_retained_source_file(&path, Limits::default(), 1, 1)?;
        assert_eq!(second.total, 2);
        assert_eq!(second.items.len(), 1);
        assert_eq!(second.items[0].op, unknown);
        assert!(second.items[0].reviewed, "second page lost review flag");
        assert_eq!(second.items[0].payload, None);
        assert!(!second.truncated, "last history page marked truncated");
        let first = inspect_retained_source_file(&path, Limits::default(), 0, 1)?;
        assert_eq!(first.items[0].op, known);
        assert!(first.truncated, "first history page failed to advertise continuation");
        let beyond = inspect_retained_source_file(&path, Limits::default(), usize::MAX, 1)?;
        assert_eq!(beyond.total, 2);
        assert!(
            beyond.items.is_empty() && !beyond.truncated,
            "past-end request returned data or continuation"
        );
        assert_eq!(fs::read(path)?, bytes);
        Ok(())
    }

    async fn anchored_review(
        engine: &OperationEngine,
        source: &Uri,
        payload: &Uri,
        selected: LocalIdentity,
    ) -> Result<OpId, Box<dyn std::error::Error>> {
        // Controlled journal fixture: the actual backend restore tests cover descriptor mutations.
        let anchor = RetainedSourceAnchor {
            source_parent: selected.into(),
            quarantine: selected.into(),
            payload: selected.into(),
        };
        let review = engine
            .begin_retirement_review(source.clone(), payload.clone(), selected, context())
            .await?;
        let op = review.op();
        review
            .run_retirement_anchored(context(), {
                let payload = payload.clone();
                move |_| async move { Ok(((), Some((payload, selected)), Some(anchor))) }
            })
            .await
            .map_err(|e| e.to_string())?;
        Ok(op)
    }
    #[tokio::test]
    async fn correlated_restore_persists_begin_before_worker_and_only_known_commit_marks_restored()
    -> TestResult {
        let root = tempfile::tempdir()?;
        let path = root.path().join("state/journal.jsonl");
        let source = uri(&root.path().join("source"))?;
        fs::create_dir(root.path().join("source"))?;
        let backend = Arc::new(LocalBackend);
        let selected = backend
            .stat(&source, Follow::NoFollow, StatSync::Refresh, context())
            .await?
            .local_identity
            .ok_or("identity")?;
        let engine = OperationEngine::open(path.clone(), backend, Limits::default()).await?;
        let payload = uri(&root.path().join(".hics-retained-test/payload"))?;
        let original = anchored_review(&engine, &source, &payload, selected).await?;
        let bytes_before = fs::read(&path)?;
        let expected_source = source.to_string();
        let result = engine
            .restore_retained_source_with(original, context(), move |request, _| async move {
                let persisted = fs::read_to_string(path)
                    .map_err(|e| hics_fm_vfs::VfsError::InvalidInput(e.to_string()))?;
                assert!(
                    persisted.contains("restore_source"),
                    "restore intent missing from persisted journal"
                );
                assert!(
                    persisted.contains("restore_claim"),
                    "claim missing from persisted restore record"
                );
                assert_eq!(request.source.to_string(), expected_source);
                assert!(
                    request.claim_name.starts_with(b".hics-restore-"),
                    "private claim lacks reserved restore prefix"
                );
                Ok(RetainedSourceRestore::Restored {
                    source: request.source.to_string(),
                    observed: selected.into(),
                })
            })
            .await
            .map_err(|e| e.to_string())?;
        assert!(
            matches!(result, RetainedSourceRestore::Restored { .. }),
            "verified payload did not return Restored"
        );
        let page = engine.retained_source_reviews(0, 200).await?;
        assert!(page.items[0].restored, "confirmed restore missing from history");
        assert!(!page.items[0].reviewed, "restore unexpectedly marked reviewed");
        assert!(
            fs::read(root.path().join("state/journal.jsonl"))?.starts_with(&bytes_before),
            "restore rewrote original journal bytes"
        );
        Ok(())
    }
    #[tokio::test]
    async fn correlated_unknown_restore_survives_reopen_and_blocks_duplicate_attempt() -> TestResult
    {
        let root = tempfile::tempdir()?;
        let path = root.path().join("state/journal.jsonl");
        fs::create_dir(root.path().join("source"))?;
        let source = uri(&root.path().join("source"))?;
        let backend = Arc::new(LocalBackend);
        let selected = backend
            .stat(&source, Follow::NoFollow, StatSync::Refresh, context())
            .await?
            .local_identity
            .ok_or("identity")?;
        let engine =
            OperationEngine::open(path.clone(), backend.clone(), Limits::default()).await?;
        let payload = uri(&root.path().join(".hics-retained-test/payload"))?;
        let original = anchored_review(&engine, &source, &payload, selected).await?;
        engine
            .restore_retained_source_with(original, context(), |request, _| async move {
                Ok(RetainedSourceRestore::Unknown {
                    claim: request.payload.to_string(),
                    confirmed: None,
                    detail: "injected cancellation after claim".into(),
                })
            })
            .await
            .map_err(|e| e.to_string())?;
        assert!(
            !engine.retained_source_reviews(0, 200).await?.items[0].restored,
            "unknown outcome marked restored"
        );
        let report = engine.recovery_report().await?;
        assert!(
            report
                .pending
                .iter()
                .any(|row| row.retirement == Some(RetirementIntent::RestoreSource)),
            "pending restore intent lost after reopen"
        );
        let called = Arc::new(AtomicBool::new(false));
        let observed_call = called.clone();
        assert!(
            engine
                .restore_retained_source_with(original, context(), move |_, _| async move {
                    observed_call.store(true, Ordering::SeqCst);
                    Err(hics_fm_vfs::VfsError::InvalidInput("duplicate reached backend".into()))
                })
                .await
                .is_err(),
            "duplicate restore worker allowed while pending"
        );
        assert!(!called.load(Ordering::SeqCst), "duplicate must not reach backend");
        assert!(
            matches!(
                engine
                    .execute(
                        Mutation::Mkdir {
                            target: uri(&root.path().join("unknown-must-not-unpause"))?,
                            mode: 0o700
                        },
                        context()
                    )
                    .await,
                Err(OperationError::RecoveryRequired)
            ),
            "pending restore did not block ordinary mutation"
        );
        hics_fm_test_fs::assert_absent!(root.path().join("unknown-must-not-unpause"));
        assert!(
            engine.drain(std::time::Duration::from_secs(2)).await,
            "restore worker failed to drain within 2 s"
        );
        drop(engine);
        // Existing open contract deliberately refuses pending history after restart.
        // Read-only recovery must preserve both intents and the unknown outcome.
        assert!(
            matches!(
                OperationEngine::open(path.clone(), backend, Limits::default()).await,
                Err(OperationError::RecoveryRequired)
            ),
            "ordinary reopen bypassed pending restore"
        );
        let history = inspect_retained_source_file(&path, Limits::default(), 0, 200)?;
        assert!(
            !history.items[0].restored && !history.items[0].can_restore,
            "unknown restore marked complete or retryable"
        );
        let reopened = crate::inspect_recovery_file(&path, Limits::default())?;
        assert_eq!(reopened.pending.len(), 2);
        let restore = reopened
            .pending
            .iter()
            .find(|row| row.retirement == Some(RetirementIntent::RestoreSource))
            .ok_or("missing reopened restore")?;
        assert_eq!(restore.restore_of, Some(original));
        assert!(restore.restore_claim.is_some(), "pending entry missing restore claim");
        assert!(
            matches!(restore.restore_result, Some(RetainedSourceRestore::Unknown { .. })),
            "unconfirmed result not reported as Unknown"
        );
        Ok(())
    }
    #[tokio::test(start_paused = true)]
    async fn dropped_restore_awaiter_cancels_but_supervisor_persists_unknown() -> TestResult {
        let root = tempfile::tempdir()?;
        let source = uri(&root.path().join("source"))?;
        fs::create_dir(root.path().join("source"))?;
        let backend = Arc::new(LocalBackend);
        let selected = backend
            .stat(&source, Follow::NoFollow, StatSync::Refresh, context())
            .await?
            .local_identity
            .ok_or("identity")?;
        let engine = OperationEngine::open(
            root.path().join("state/journal.jsonl"),
            backend,
            Limits::default(),
        )
        .await?;
        let original = anchored_review(
            &engine,
            &source,
            &uri(&root.path().join(".hics-retained-test/payload"))?,
            selected,
        )
        .await?;
        let (started, entered) = tokio::sync::oneshot::channel();
        let (release, wait) = tokio::sync::oneshot::channel();
        let owned = engine.clone();
        let mut callers = tokio::task::JoinSet::new();
        let caller = callers.spawn(async move {
            owned
                .restore_retained_source_with(original, context(), move |request, ctx| async move {
                    let _ = started.send(());
                    let _ = wait.await;
                    assert!(
                        ctx.cancellation.is_cancelled(),
                        "aborting awaiter did not cancel worker context"
                    );
                    Ok(RetainedSourceRestore::Unknown {
                        claim: request.payload.to_string(),
                        confirmed: None,
                        detail: "cancelled".into(),
                    })
                })
                .await
        });
        entered.await?;
        caller.abort();
        assert!(
            matches!(callers.join_next().await, Some(Err(error)) if error.is_cancelled()),
            "awaiter must be cancelled, not panicked or completed"
        );
        assert_eq!(engine.0.running.available_permits(), 0);
        release.send(()).map_err(|_| "supervisor disappeared")?;
        // Wait for the supervisor to release admission without spinning or closing the engine.
        let permits = tokio::time::timeout(
            std::time::Duration::from_secs(3),
            engine.0.running.acquire_many(super::super::RUNNING),
        )
        .await??;
        drop(permits);
        assert!(
            !engine.retained_source_reviews(0, 200).await?.items[0].restored,
            "cancelled restore marked restored"
        );
        assert!(
            engine
                .recovery_report()
                .await?
                .pending
                .iter()
                .any(|row| row.retirement == Some(RetirementIntent::RestoreSource)
                    && row.completed_steps == 1),
            "supervisor lost completed restore step"
        );
        Ok(())
    }

    #[tokio::test]
    async fn correlated_restore_backend_wrong_identity_cannot_mark_history_restored() -> TestResult
    {
        let root = tempfile::tempdir()?;
        let source = uri(&root.path().join("source"))?;
        fs::create_dir(root.path().join("source"))?;
        let backend = Arc::new(LocalBackend);
        let selected = backend
            .stat(&source, Follow::NoFollow, StatSync::Refresh, context())
            .await?
            .local_identity
            .ok_or("identity")?;
        let engine = OperationEngine::open(
            root.path().join("state/journal.jsonl"),
            backend,
            Limits::default(),
        )
        .await?;
        let original = anchored_review(
            &engine,
            &source,
            &uri(&root.path().join(".hics-retained-test/payload"))?,
            selected,
        )
        .await?;
        let result = engine
            .restore_retained_source_with(original, context(), |request, _| async move {
                let mut wrong = request.anchor.payload;
                wrong.inode += 1;
                Ok(RetainedSourceRestore::Restored {
                    source: request.source.to_string(),
                    observed: wrong,
                })
            })
            .await;
        assert!(result.is_err(), "wrong identity reported successful restore");
        let history = engine.retained_source_reviews(0, 200).await?;
        assert!(
            !history.items[0].restored && !history.items[0].can_restore,
            "mismatched identity marked restored or retryable"
        );
        let report = engine.recovery_report().await?;
        let pending = report
            .pending
            .iter()
            .find(|row| row.retirement == Some(RetirementIntent::RestoreSource))
            .ok_or("missing pending restore")?;
        assert_eq!(pending.restore_of, Some(original));
        assert!(
            pending.restore_claim.as_ref().is_some_and(|uri| uri.ends_with("/payload")),
            "recovery lost payload URI"
        );
        assert!(pending.restore_result.is_none(), "unverified restoration published a result");
        Ok(())
    }

    #[tokio::test]
    async fn explicit_recovery_open_restores_real_retained_tree_after_restart_and_blocks_execute()
    -> TestResult {
        use hics_fm_backend_local::{
            RetainedSourceAnchor as NativeAnchor, RetainedSourceRestore as NativeRestore,
            RetirementNode,
        };
        use hics_fm_vfs::EntryKind;
        let root = tempfile::tempdir()?;
        let source_path = root.path().join("source");
        let target_path = root.path().join("target");
        fs::create_dir(&source_path)?;
        fs::create_dir(&target_path)?;
        fs::write(source_path.join("file"), b"real restart restore bytes")?;
        fs::write(target_path.join("file"), b"real restart restore bytes")?;
        let source = uri(&source_path)?;
        let target = uri(&target_path)?;
        let backend = Arc::new(LocalBackend);
        let identity = |uri: Uri| {
            let backend = backend.clone();
            async move {
                backend
                    .stat(&uri, Follow::NoFollow, StatSync::Refresh, context())
                    .await?
                    .local_identity
                    .ok_or_else(|| {
                        hics_fm_vfs::VfsError::InvalidInput("identity unavailable".into())
                    })
            }
        };
        let selected = identity(source.clone()).await?;
        let nodes = vec![
            RetirementNode {
                relative: vec![],
                kind: EntryKind::Directory,
                source: selected,
                target: identity(target.clone()).await?,
            },
            RetirementNode {
                relative: b"file".to_vec(),
                kind: EntryKind::File,
                source: identity(uri(&source_path.join("file"))?).await?,
                target: identity(uri(&target_path.join("file"))?).await?,
            },
        ];
        let prepared = backend.prepare_retirement(source.clone(), target, nodes, context()).await?;
        let path = root.path().join("state/journal.jsonl");
        let engine =
            OperationEngine::open(path.clone(), backend.clone(), Limits::default()).await?;
        let review = engine
            .begin_retirement_review(
                source.clone(),
                uri(&root.path().join(".hics-retained-restart/payload"))?,
                selected,
                context(),
            )
            .await?;
        let original = review.op();
        review
            .run_retirement_anchored(context(), move |ctx| async move {
                let claim = LocalBackend
                    .claim_retirement(prepared, b".hics-retained-restart".to_vec(), ctx)
                    .await?;
                let actual = claim.payload.clone().zip(claim.observed);
                let anchor = claim.anchor.map(|a| RetainedSourceAnchor {
                    source_parent: a.source_parent.into(),
                    quarantine: a.quarantine.into(),
                    payload: a.payload.into(),
                });
                Ok((claim, actual, anchor))
            })
            .await
            .map_err(|e| e.to_string())?;
        hics_fm_test_fs::assert_absent!(source_path);
        engine.acknowledge_reviewed(original, context()).await?;
        assert!(
            engine.drain(std::time::Duration::from_secs(2)).await,
            "worker failed to drain before recovery reopen"
        );
        drop(engine);
        let recovered =
            OperationEngine::open_for_recovery(path, backend, Limits::default()).await?;
        recovered
            .execute(
                Mutation::Mkdir {
                    target: uri(&root.path().join("ordinary-before-restore"))?,
                    mode: 0o700,
                },
                context(),
            )
            .await?;
        assert!(
            root.path().join("ordinary-before-restore").is_dir(),
            "ordinary pre-restore directory missing"
        );
        let outcome = recovered
            .restore_retained_source_with(original, context(), |request, ctx| async move {
                let local = |id: ObjectIdentity| LocalIdentity {
                    device_major: id.device_major,
                    device_minor: id.device_minor,
                    inode: id.inode,
                    birth: id.birth,
                    mount_id: None,
                };
                let anchor = NativeAnchor {
                    source_parent: local(request.anchor.source_parent),
                    quarantine: local(request.anchor.quarantine),
                    payload: local(request.anchor.payload),
                };
                Ok(
                    match LocalBackend
                        .restore_retained_source(
                            request.source,
                            request.payload,
                            anchor,
                            request.claim_name,
                            ctx,
                        )
                        .await?
                    {
                        NativeRestore::Restored { source, observed } => {
                            RetainedSourceRestore::Restored {
                                source: source.to_string(),
                                observed: observed.into(),
                            }
                        },
                        NativeRestore::Unknown { claim, confirmed, detail } => {
                            RetainedSourceRestore::Unknown {
                                claim: claim.to_string(),
                                confirmed: confirmed.map(|uri| uri.to_string()),
                                detail,
                            }
                        },
                        _ => {
                            return Err(hics_fm_vfs::VfsError::Unsupported {
                                op: "restore",
                                scheme: "file",
                            });
                        },
                    },
                )
            })
            .await
            .map_err(|e| e.to_string())?;
        assert!(
            matches!(outcome, RetainedSourceRestore::Restored { .. }),
            "verified retained tree did not return Restored"
        );
        assert_eq!(fs::read(source_path.join("file"))?, b"real restart restore bytes");
        assert_eq!(fs::read(target_path.join("file"))?, b"real restart restore bytes");
        assert!(
            recovered.retained_source_reviews(0, 200).await?.items[0].restored,
            "restored state missing after recovery reopen"
        );
        recovered
            .execute(
                Mutation::Mkdir {
                    target: uri(&root.path().join("ordinary-after-restore"))?,
                    mode: 0o700,
                },
                context(),
            )
            .await?;
        assert!(
            root.path().join("ordinary-after-restore").is_dir(),
            "ordinary post-restore directory missing"
        );

        Ok(())
    }
    #[tokio::test]
    async fn explicit_recovery_open_never_creates_missing_paths_or_repairs_torn_tail() -> TestResult
    {
        use std::io::Write;
        let root = tempfile::tempdir()?;
        let missing = root.path().join("missing-parent/journal.jsonl");
        assert!(
            OperationEngine::open_for_recovery(missing, Arc::new(LocalBackend), Limits::default())
                .await
                .is_err(),
            "recovery created missing journal"
        );
        hics_fm_test_fs::assert_absent!(root.path().join("missing-parent"));
        let path = root.path().join("journal.jsonl");
        drop(crate::Journal::open(&path, Limits::default())?);
        fs::OpenOptions::new().append(true).open(&path)?.write_all(b"{\"torn\":")?;
        let before = fs::read(&path)?;
        assert!(
            matches!(
                OperationEngine::open_for_recovery(
                    path.clone(),
                    Arc::new(LocalBackend),
                    Limits::default()
                )
                .await,
                Err(OperationError::Journal(crate::JournalError::TornTail))
            ),
            "recovery did not reject TornTail"
        );
        assert_eq!(fs::read(path)?, before);
        Ok(())
    }

    #[tokio::test]
    async fn clean_recovery_open_refused_restore_before_begin_does_not_pause_ordinary_work()
    -> TestResult {
        let root = tempfile::tempdir()?;
        fs::create_dir(root.path().join("source"))?;
        let source = uri(&root.path().join("source"))?;
        let backend = Arc::new(LocalBackend);
        let selected = backend
            .stat(&source, Follow::NoFollow, StatSync::Refresh, context())
            .await?
            .local_identity
            .ok_or("identity")?;
        let path = root.path().join("state/journal.jsonl");
        let engine =
            OperationEngine::open(path.clone(), backend.clone(), Limits::default()).await?;
        let original = anchored_review(
            &engine,
            &source,
            &uri(&root.path().join(".hics-retained-test/payload"))?,
            selected,
        )
        .await?;
        engine.acknowledge_reviewed(original, context()).await?;
        assert!(
            engine.drain(std::time::Duration::from_secs(2)).await,
            "engine failed to drain before refusal test"
        );
        drop(engine);
        let recovered =
            OperationEngine::open_for_recovery(path, backend, Limits::default()).await?;
        let called = Arc::new(AtomicBool::new(false));
        let observed = called.clone();
        assert!(
            recovered
                .restore_retained_source_with(OpId::new()?, context(), move |_, _| async move {
                    observed.store(true, Ordering::SeqCst);
                    Err(hics_fm_vfs::VfsError::InvalidInput("stale restore reached backend".into()))
                })
                .await
                .is_err(),
            "invalid pre-begin restore admitted"
        );
        assert!(!called.load(Ordering::SeqCst), "refused restore called backend");
        assert!(
            recovered.recovery_report().await?.pending.is_empty(),
            "pre-begin refusal left pending recovery"
        );
        recovered
            .execute(
                Mutation::Mkdir {
                    target: uri(&root.path().join("ordinary-after-refusal"))?,
                    mode: 0o700,
                },
                context(),
            )
            .await?;
        assert!(
            root.path().join("ordinary-after-refusal").is_dir(),
            "ordinary mkdir blocked after clean refusal"
        );
        Ok(())
    }
    #[tokio::test]
    async fn pending_recovery_open_keeps_ordinary_work_blocked() -> TestResult {
        let root = tempfile::tempdir()?;
        fs::create_dir(root.path().join("source"))?;
        let source = uri(&root.path().join("source"))?;
        let backend = Arc::new(LocalBackend);
        let selected = backend
            .stat(&source, Follow::NoFollow, StatSync::Refresh, context())
            .await?
            .local_identity
            .ok_or("identity")?;
        let path = root.path().join("state/journal.jsonl");
        let engine =
            OperationEngine::open(path.clone(), backend.clone(), Limits::default()).await?;
        anchored_review(
            &engine,
            &source,
            &uri(&root.path().join(".hics-retained-test/payload"))?,
            selected,
        )
        .await?;
        assert!(
            engine.drain(std::time::Duration::from_secs(2)).await,
            "pending engine failed to drain"
        );
        drop(engine);
        let recovered =
            OperationEngine::open_for_recovery(path, backend, Limits::default()).await?;
        assert!(
            matches!(
                recovered
                    .execute(
                        Mutation::Mkdir {
                            target: uri(&root.path().join("must-not-create"))?,
                            mode: 0o700
                        },
                        context()
                    )
                    .await,
                Err(OperationError::RecoveryRequired)
            ),
            "recovery allowed mkdir while pending"
        );
        hics_fm_test_fs::assert_absent!(root.path().join("must-not-create"));
        assert_eq!(recovered.recovery_report().await?.pending.len(), 1);
        Ok(())
    }

    #[tokio::test]
    async fn purge_requires_review_commits_history_and_blocks_restore() -> TestResult {
        let root = tempfile::tempdir()?;
        let path = root.path().join("state/journal.jsonl");
        let source = uri(&root.path().join("source"))?;
        fs::create_dir(root.path().join("source"))?;
        let backend = Arc::new(LocalBackend);
        let selected = backend
            .stat(&source, Follow::NoFollow, StatSync::Refresh, context())
            .await?
            .local_identity
            .ok_or("identity")?;
        let engine = OperationEngine::open(path.clone(), backend, Limits::default()).await?;
        let payload = uri(&root.path().join(".hics-retained-test/payload"))?;
        let original = anchored_review(&engine, &source, &payload, selected).await?;
        let expected_payload = payload.to_string();
        let unreviewed = engine
            .purge_retained_source_with(original, context(), move |request, _| async move {
                Ok(RetainedSourceRestore::Purged {
                    payload: request.payload.to_string(),
                    observed: selected.into(),
                })
            })
            .await;
        assert!(unreviewed.is_err(), "purge admitted without explicit review: {unreviewed:?}");
        engine.acknowledge_reviewed(original, context()).await?;
        let result = engine
            .purge_retained_source_with(original, context(), {
                let expected_payload = expected_payload.clone();
                move |request, _| async move {
                    assert_eq!(
                        request.payload.to_string(),
                        expected_payload,
                        "purge closure received a different payload"
                    );
                    assert_eq!(request.source.to_string(), source_text(&request.source, &source));
                    Ok(RetainedSourceRestore::Purged {
                        payload: request.payload.to_string(),
                        observed: selected.into(),
                    })
                }
            })
            .await
            .map_err(|e| e.to_string())?;
        assert!(
            matches!(result, RetainedSourceRestore::Purged { .. }),
            "purge must return confirmed Purged outcome, got {result:?}"
        );
        let page = engine.retained_source_reviews(0, 200).await?;
        assert!(page.items[0].purged, "confirmed purge missing from history");
        assert!(!page.items[0].can_restore, "purged record still offers restore");
        let path_text = path.clone();
        let refused = engine
            .restore_retained_source_with(original, context(), move |_, _| async move {
                Ok(RetainedSourceRestore::Unknown {
                    claim: path_text.to_string_lossy().into_owned(),
                    confirmed: None,
                    detail: "must not run".into(),
                })
            })
            .await;
        assert!(refused.is_err(), "restore admitted after purge: {refused:?}");
        Ok(())
    }

    fn source_text(request: &Uri, fallback: &Uri) -> String {
        if request.to_string().is_empty() { fallback.to_string() } else { request.to_string() }
    }
}
