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
impl RetirementReview {
    /// Own the admitted work until its actual result is journalled, even if the GUI
    /// awaiter is dropped. The guard retains engine permits, so drain also waits for it.
    async fn run_retirement_recorded<T, F, Fut>(
        self,
        context: OpContext,
        work: F,
    ) -> Result<T, RetirementExecutionError<T>>
    where
        T: Send + 'static,
        F: FnOnce(OpContext) -> Fut + Send + 'static,
        Fut: std::future::Future<
                Output = Result<
                    (T, Option<(Uri, LocalIdentity)>, Option<RetainedSourceAnchor>),
                    hics_fm_vfs::VfsError,
                >,
            > + Send
            + 'static,
    {
        let context = context.child();
        let cancellation = super::CancelOnDrop(context.clone());
        let (sender, receiver) = tokio::sync::oneshot::channel();
        let jobs = Arc::clone(&self.engine.0.spawner);
        jobs.start(Box::pin(async move {
            let result = match work(context).await {
                Ok((outcome, actual, anchor)) => match self.retained_recorded(actual, anchor).await
                {
                    Ok(_) => Ok(outcome),
                    Err(error) => Err(RetirementExecutionError::Journal { outcome, error }),
                },
                Err(error) => {
                    drop(self);
                    Err(RetirementExecutionError::Backend(error))
                },
            };
            crate::deliver_terminal(sender, result);
        }));
        let result = receiver.await.map_err(|error| RetirementExecutionError::WorkerFailure {
            op: "retirement",
            source: Box::new(error),
        });
        drop(cancellation);
        result?
    }
    /// # Errors: returns an error when the operation fails.
    /// Retain historical compatibility without fabricating missing anchors.
    pub async fn run_retirement<T, F, Fut>(
        self,
        context: OpContext,
        work: F,
    ) -> Result<T, RetirementExecutionError<T>>
    where
        T: Send + 'static,
        F: FnOnce(OpContext) -> Fut + Send + 'static,
        Fut: std::future::Future<
                Output = Result<(T, Option<(Uri, LocalIdentity)>), hics_fm_vfs::VfsError>,
            > + Send
            + 'static,
    {
        self.run_retirement_recorded(context, move |ctx| async move {
            work(ctx).await.map(|(outcome, actual)| (outcome, actual, None))
        })
        .await
    }
    /// # Errors: returns an error when the operation fails.
    /// Persist backend descriptor anchors alongside its actual observation.
    pub async fn run_retirement_anchored<T, F, Fut>(
        self,
        context: OpContext,
        work: F,
    ) -> Result<T, RetirementExecutionError<T>>
    where
        T: Send + 'static,
        F: FnOnce(OpContext) -> Fut + Send + 'static,
        Fut: std::future::Future<
                Output = Result<
                    (T, Option<(Uri, LocalIdentity)>, Option<RetainedSourceAnchor>),
                    hics_fm_vfs::VfsError,
                >,
            > + Send
            + 'static,
    {
        self.run_retirement_recorded(context, work).await
    }
    /// Existing RecoveryDialog identifies this marker by the persisted operation ID.
    #[must_use]
    pub fn op(&self) -> OpId {
        self.op
    }
    /// # Errors: returns an error when the operation fails.
    /// Persist the actual retained observation, leaving the marker review-required.
    /// Missing identity remains unknown, never fabricated from the earlier expectation.
    pub async fn retained(
        self,
        actual: Option<(Uri, LocalIdentity)>,
    ) -> Result<OpId, OperationError> {
        self.retained_recorded(actual, None).await
    }
    async fn retained_recorded(
        self,
        actual: Option<(Uri, LocalIdentity)>,
        anchor: Option<RetainedSourceAnchor>,
    ) -> Result<OpId, OperationError> {
        let op = self.op;
        let (created, observed) = actual.map_or((None, None), |(uri, identity)| {
            (Some(uri.to_string()), Some(ObjectIdentity::from(identity)))
        });
        self.engine
            .journal(move |journal| {
                let mut event = Event::new(
                    op,
                    EventKind::StepDone {
                        observed,
                        step: 0,
                        created,
                        tmp: None,
                        unsafe_direct: false,
                    },
                )?;
                if anchor.is_some() {
                    event.v = 2;
                    event.retained_anchor = anchor;
                }
                journal.append(event)?;
                journal.sync_for_recovery()?;
                Ok(())
            })
            .await?;
        Ok(op)
    }
}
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
fn retained_source_page(
    journal: &crate::Journal,
    offset: usize,
    limit: usize,
) -> RetainedSourcePage {
    // Index the last observation once. Borrow payloads and clone only returned rows.
    let mut payloads = std::collections::BTreeMap::new();
    let mut anchors = std::collections::BTreeMap::new();
    let mut correlations = std::collections::BTreeMap::new();
    let mut known_restores = std::collections::BTreeSet::new();
    let mut known_purges = std::collections::BTreeSet::new();
    for event in journal.events() {
        if let Some(original) = event.restore_of {
            correlations.insert(event.op, original);
        }
        if let EventKind::StepDone { created, .. } = &event.kind {
            payloads.insert(event.op, created.as_ref());
            if let Some(anchor) = event.retained_anchor {
                anchors.insert(event.op, anchor);
            }
            if matches!(event.restore_result, Some(RetainedSourceRestore::Restored { .. })) {
                known_restores.insert(event.op);
            }
            if matches!(event.restore_result, Some(RetainedSourceRestore::Purged { .. })) {
                known_purges.insert(event.op);
            }
        }
    }
    let mut restored = std::collections::BTreeSet::new();
    let mut purged = std::collections::BTreeSet::new();
    let mut attempted = std::collections::BTreeSet::new();
    for (restore, original) in correlations {
        let state = journal.state(restore);
        if state == Some(crate::State::Committed) && known_restores.contains(&restore) {
            restored.insert(original);
        }
        if state == Some(crate::State::Committed) && known_purges.contains(&restore) {
            purged.insert(original);
        }
        if state != Some(crate::State::Reviewed) {
            attempted.insert(original);
        }
    }
    let mut total = 0usize;
    let mut items = Vec::new();
    for event in journal.events() {
        let EventKind::Begin { source: Some(source), target, kind: MutationKind::Rename, .. } =
            &event.kind
        else {
            continue;
        };
        if event.retirement != Some(RetirementIntent::RetainedSource) {
            continue;
        }
        let index = total;
        total += 1;
        if index < offset || items.len() >= limit.min(200) {
            continue;
        }
        let payload = payloads.get(&event.op).copied().flatten().cloned();
        let reviewed = journal.state(event.op) == Some(crate::State::Reviewed);
        let restore_unavailable_reason = if restored.contains(&event.op) {
            Some("source already restored")
        } else if purged.contains(&event.op) {
            Some("retained payload already purged")
        } else if attempted.contains(&event.op) {
            Some("previous restore requires review")
        } else if payload.is_none() {
            Some("retained payload location is unconfirmed")
        } else if !anchors.get(&event.op).is_some_and(|anchor| {
            let selected = match &event.kind {
                EventKind::Begin { observed, .. } => *observed,
                _ => None,
            };
            selected == Some(anchor.payload)
                && [anchor.source_parent, anchor.quarantine, anchor.payload]
                    .into_iter()
                    .all(|id| id.birth.is_some())
        }) {
            Some("persisted source parent, quarantine and payload birth identities are required")
        } else {
            None
        };
        items.push(RetainedSourceReview {
            op: event.op,
            source: source.clone(),
            intended_payload: target.clone(),
            payload,
            reviewed,
            restored: restored.contains(&event.op),
            purged: purged.contains(&event.op),
            can_purge: reviewed
                && !restored.contains(&event.op)
                && !purged.contains(&event.op)
                && restore_unavailable_reason.is_none(),
            can_restore: restore_unavailable_reason.is_none(),
            restore_unavailable_reason: restore_unavailable_reason.map(str::to_owned),
        });
    }
    let truncated = offset.saturating_add(items.len()) < total;
    RetainedSourcePage { items, total, truncated }
}
impl OperationEngine {
    /// # Errors: returns an error when the operation fails.
    /// Bounded journal-derived retained-source history, including already reviewed
    /// records. No path lookup or filesystem mutation; expose this in Recovery UI.
    pub async fn retained_source_reviews(
        &self,
        offset: usize,
        limit: usize,
    ) -> Result<RetainedSourcePage, OperationError> {
        self.journal(move |journal| Ok(retained_source_page(journal, offset, limit))).await
    }
    /// # Errors: returns an error when the operation fails.
    /// Fail-closed until an identity-checked descriptor-anchored restore exists.
    /// Generic path-based rename cannot safely implement this operation.
    pub async fn restore_retained_source(
        &self,
        reviewed: OpId,
        context: OpContext,
    ) -> Result<super::Receipt, OperationError> {
        self.ready()?;
        context.check()?;
        let _ = reviewed;
        Err(hics_fm_vfs::VfsError::InvalidInput(
            "automatic restore unavailable: parent identities and an anchored no-clobber restore primitive are required; inspect retained data manually".into(),
        ).into())
    }
    /// # Errors: returns an error when the operation fails.
    /// Explicit correlated restore with an owned backend worker. Recovery remains
    /// available while ordinary admission is paused. Never uses generic VFS rename.
    pub async fn restore_retained_source_with<F, Fut>(
        &self,
        original: OpId,
        context: OpContext,
        work: F,
    ) -> Result<RetainedSourceRestore, RetirementExecutionError<RetainedSourceRestore>>
    where
        F: FnOnce(RetainedSourceRestoreRequest, OpContext) -> Fut + Send + 'static,
        Fut: std::future::Future<Output = Result<RetainedSourceRestore, hics_fm_vfs::VfsError>>
            + Send
            + 'static,
    {
        let admit = async {
            context.check()?;
            if self.0.closing.load(Ordering::Acquire) { return Err(OperationError::Backend(hics_fm_vfs::VfsError::Cancelled)); }
            let admission = self.0.queue.clone().try_acquire_owned().map_err(|_| OperationError::Busy)?;
            let running = wait(&context, self.0.running.clone().acquire_many_owned(super::RUNNING)).await?
                .map_err(|error| OperationError::worker_failure("operation", error))?;
            let op = OpId::new()?;
            let armed = Arc::new(AtomicBool::new(false));
            let dropped = Arc::new(AtomicBool::new(false));
            let guard = RetirementReview { engine: self.clone(), op, armed: armed.clone(), dropped: dropped.clone(), _admission: admission, _running: running };
            let shared = self.0.clone();
            let ctx = context.clone();
            let request = self.journal(move |journal| {
                ctx.check()?;
                if shared.closing.load(Ordering::Acquire) { return Err(hics_fm_vfs::VfsError::Cancelled.into()); }
                let refuse = || OperationError::Backend(hics_fm_vfs::VfsError::InvalidInput("retained source lacks confirmed identity anchors, or restore already exists".into()));
                let original_begin = journal.events().iter().find(|e| e.op == original && e.retirement == Some(RetirementIntent::RetainedSource)).ok_or_else(refuse)?;
                let EventKind::Begin { source: Some(source), observed: Some(selected), .. } = &original_begin.kind else { return Err(refuse()); };
                if journal.events().iter().any(|e| e.restore_of == Some(original)
                    && (e.retirement == Some(RetirementIntent::PurgeSource)
                        || journal.state(e.op) != Some(crate::State::Reviewed))) { return Err(refuse()); }
                let done = journal.events().iter().rev().find(|e| e.op == original && e.retained_anchor.is_some()).ok_or_else(refuse)?;
                let anchor = done.retained_anchor.ok_or_else(refuse)?;
                if [anchor.source_parent, anchor.quarantine, anchor.payload].into_iter().any(|id| id.birth.is_none()) { return Err(refuse()); }
                if *selected != anchor.payload { return Err(refuse()); }
                let EventKind::StepDone { created: Some(payload), observed: Some(observed), .. } = &done.kind else { return Err(refuse()); };
                if *observed != anchor.payload { return Err(refuse()); }
                let source = Uri::parse(source).map_err(|_| refuse())?;
                let payload = Uri::parse(payload).map_err(|_| refuse())?;
                let claim_name = format!(".hics-restore-{op}").into_bytes();
                let parent = payload.local_bytes().iter().rposition(|b| *b == b'/').ok_or_else(refuse)?;
                let mut raw = payload.local_bytes().get(..=parent).ok_or_else(refuse)?.to_vec(); raw.extend_from_slice(&claim_name); raw.extend_from_slice(b"/payload");
                let claim = Uri::from_absolute_bytes(&raw).map_err(|_| refuse())?;
                let mut begin = Event::new(op, EventKind::Begin {
                    source: Some(payload.to_string()), target: source.to_string(), kind: MutationKind::Rename,
                    observed: Some(anchor.payload), copy: None, mkdir: None, create_file: None, hardlink: None, directory_metadata: None, symlink: None,
                })?;
                begin.v = 2; begin.retirement = Some(RetirementIntent::RestoreSource);
                begin.restore_of = Some(original); begin.restore_claim = Some(claim.to_string());
                let length = serde_json::to_vec(&begin).map_err(|e| OperationError::worker_failure("operation", e))?.len();
                journal.reserve(op, 3, length.saturating_mul(3).saturating_add(16384))?;
                armed.store(true, Ordering::SeqCst);
                if dropped.load(Ordering::SeqCst) { shared.paused.store(true, Ordering::Release); }
                journal.append(begin)?; journal.sync_for_recovery()?;
                Ok(RetainedSourceRestoreRequest { source, payload, anchor, claim_name })
            }).await?;
            Ok::<_, OperationError>((guard, request))
        }.await.map_err(|error| RetirementExecutionError::WorkerFailure { op: "retirement", source: Box::new(error) })?;
        let (guard, request) = admit;
        let context = context.child();
        let cancellation = super::CancelOnDrop(context.clone());
        let (sender, receiver) = tokio::sync::oneshot::channel();
        let jobs = Arc::clone(&self.0.spawner);
        jobs.start(Box::pin(async move {
            let expected_source = request.source.to_string();
            let expected = request.anchor.payload;
            let result = match work(request, context).await {
                Err(error) => Err(RetirementExecutionError::Backend(error)),
                Ok(outcome) => {
                    let valid = outcome.valid()
                        && match &outcome {
                            RetainedSourceRestore::Restored { source, observed } => {
                                *source == expected_source && *observed == expected
                            },
                            RetainedSourceRestore::Unknown { .. } => true,
                            RetainedSourceRestore::Purged { .. } => false,
                        };
                    if !valid {
                        Err(RetirementExecutionError::Worker(
                            "backend returned invalid restore evidence".into(),
                        ))
                    } else {
                        let stored = outcome.clone();
                        let op = guard.op;
                        let armed = guard.armed.clone();
                        let shared = guard.engine.0.clone();
                        let persisted = guard
                            .engine
                            .journal(move |journal| {
                                let known =
                                    matches!(stored, RetainedSourceRestore::Restored { .. });
                                let (created, observed) = match &stored {
                                    RetainedSourceRestore::Restored { source, observed } => {
                                        (Some(source.clone()), Some(*observed))
                                    },
                                    RetainedSourceRestore::Unknown { confirmed, .. } => {
                                        (confirmed.clone(), None)
                                    },
                                    RetainedSourceRestore::Purged { .. } => (None, None),
                                };
                                let mut done = Event::new(
                                    op,
                                    EventKind::StepDone {
                                        step: 0,
                                        created,
                                        observed,
                                        tmp: None,
                                        unsafe_direct: false,
                                    },
                                )?;
                                done.v = 2;
                                done.restore_result = Some(stored);
                                journal.append(done)?;
                                if known {
                                    journal.append(Event::new(
                                        op,
                                        EventKind::Commit { items: 1, bytes: 0, warnings: None },
                                    )?)?;
                                }
                                journal.sync_for_recovery()?;
                                // Still under serialized journal access and the exclusive
                                // running permit: publish healthy admission only after sync.
                                if known
                                    && journal.tail_offset().is_none()
                                    && journal.unresolved().next().is_none()
                                {
                                    armed.store(false, Ordering::SeqCst);
                                    shared.paused.store(false, Ordering::Release);
                                }
                                Ok(())
                            })
                            .await;
                        match persisted {
                            Ok(()) => Ok(outcome),
                            Err(error) => Err(RetirementExecutionError::Journal { outcome, error }),
                        }
                    }
                },
            };
            // Unknown or remaining pending history keeps the guard armed for review.
            drop(guard);
            crate::deliver_terminal(sender, result);
        }));
        let result = receiver.await.map_err(|e| RetirementExecutionError::WorkerFailure {
            op: "retirement",
            source: Box::new(e),
        });
        drop(cancellation);
        result?
    }
    /// # Errors: returns an error when the operation fails.
    /// Explicit terminal purge of a reviewed retained payload with an owned worker.
    /// The original retained record must have been explicitly reviewed. Any existing
    /// purge or restore attempt is a conflict; only a committed Purged result clears
    /// the retained history obligation.
    pub async fn purge_retained_source_with<F, Fut>(
        &self,
        original: OpId,
        context: OpContext,
        work: F,
    ) -> Result<RetainedSourceRestore, RetirementExecutionError<RetainedSourceRestore>>
    where
        F: FnOnce(RetainedSourcePurgeRequest, OpContext) -> Fut + Send + 'static,
        Fut: std::future::Future<Output = Result<RetainedSourceRestore, hics_fm_vfs::VfsError>>
            + Send
            + 'static,
    {
        let admit = async {
            context.check()?;
            if self.0.closing.load(Ordering::Acquire) {
                return Err(OperationError::Backend(hics_fm_vfs::VfsError::Cancelled));
            }
            let admission =
                self.0.queue.clone().try_acquire_owned().map_err(|_| OperationError::Busy)?;
            let running = wait(&context, self.0.running.clone().acquire_many_owned(super::RUNNING))
                .await?
                .map_err(|error| OperationError::worker_failure("operation", error))?;
            let op = OpId::new()?;
            let armed = Arc::new(AtomicBool::new(false));
            let dropped = Arc::new(AtomicBool::new(false));
            let guard = RetirementReview {
                engine: self.clone(),
                op,
                armed: armed.clone(),
                dropped: dropped.clone(),
                _admission: admission,
                _running: running,
            };
            let shared = self.0.clone();
            let ctx = context.clone();
            let request = self
                .journal(move |journal| {
                    ctx.check()?;
                    if shared.closing.load(Ordering::Acquire) {
                        return Err(hics_fm_vfs::VfsError::Cancelled.into());
                    }
                    let refuse = || {
                        OperationError::Backend(hics_fm_vfs::VfsError::InvalidInput(
                            "retained source is not reviewed or has a purge/restore conflict"
                                .into(),
                        ))
                    };
                    let original_begin = journal
                        .events()
                        .iter()
                        .find(|e| {
                            e.op == original
                                && e.retirement == Some(RetirementIntent::RetainedSource)
                        })
                        .ok_or_else(refuse)?;
                    let EventKind::Begin { source: Some(source), observed: Some(selected), .. } =
                        &original_begin.kind
                    else {
                        return Err(refuse());
                    };
                    if journal.state(original) != Some(crate::State::Reviewed) {
                        return Err(refuse());
                    }
                    if journal.events().iter().any(|e| {
                        e.restore_of == Some(original)
                            && matches!(
                                e.retirement,
                                Some(
                                    RetirementIntent::PurgeSource | RetirementIntent::RestoreSource
                                )
                            )
                    }) {
                        return Err(refuse());
                    }
                    let done = journal
                        .events()
                        .iter()
                        .rev()
                        .find(|e| e.op == original && e.retained_anchor.is_some())
                        .ok_or_else(refuse)?;
                    let anchor = done.retained_anchor.ok_or_else(refuse)?;
                    if [anchor.source_parent, anchor.quarantine, anchor.payload]
                        .into_iter()
                        .any(|id| id.birth.is_none())
                    {
                        return Err(refuse());
                    }
                    if *selected != anchor.payload {
                        return Err(refuse());
                    }
                    let EventKind::StepDone {
                        created: Some(payload),
                        observed: Some(observed),
                        ..
                    } = &done.kind
                    else {
                        return Err(refuse());
                    };
                    if *observed != anchor.payload {
                        return Err(refuse());
                    }
                    let source = Uri::parse(source).map_err(|_| refuse())?;
                    let payload = Uri::parse(payload).map_err(|_| refuse())?;
                    let mut begin = Event::new(
                        op,
                        EventKind::Begin {
                            source: Some(payload.to_string()),
                            target: payload.to_string(),
                            kind: MutationKind::Rename,
                            observed: Some(anchor.payload),
                            copy: None,
                            mkdir: None,
                            create_file: None,
                            hardlink: None,
                            directory_metadata: None,
                            symlink: None,
                        },
                    )?;
                    begin.v = 2;
                    begin.retirement = Some(RetirementIntent::PurgeSource);
                    begin.restore_of = Some(original);
                    let length = serde_json::to_vec(&begin)
                        .map_err(|e| OperationError::worker_failure("operation", e))?
                        .len();
                    journal.reserve(op, 3, length.saturating_mul(3).saturating_add(16384))?;
                    armed.store(true, Ordering::SeqCst);
                    if dropped.load(Ordering::SeqCst) {
                        shared.paused.store(true, Ordering::Release);
                    }
                    journal.append(begin)?;
                    journal.sync_for_recovery()?;
                    Ok(RetainedSourcePurgeRequest { source, payload, anchor })
                })
                .await?;
            Ok::<_, OperationError>((guard, request))
        }
        .await
        .map_err(|error| RetirementExecutionError::WorkerFailure {
            op: "retirement",
            source: Box::new(error),
        })?;
        let (guard, request) = admit;
        let context = context.child();
        let cancellation = super::CancelOnDrop(context.clone());
        let (sender, receiver) = tokio::sync::oneshot::channel();
        let jobs = Arc::clone(&self.0.spawner);
        jobs.start(Box::pin(async move {
            let expected_payload = request.payload.to_string();
            let expected = request.anchor.payload;
            let result = match work(request, context).await {
                Err(error) => Err(RetirementExecutionError::Backend(error)),
                Ok(outcome) => {
                    let valid = outcome.valid()
                        && match &outcome {
                            RetainedSourceRestore::Purged { payload, observed } => {
                                *payload == expected_payload && *observed == expected
                            },
                            RetainedSourceRestore::Unknown { .. } => true,
                            RetainedSourceRestore::Restored { .. } => false,
                        };
                    if !valid {
                        Err(RetirementExecutionError::Worker(
                            "backend returned invalid purge evidence".into(),
                        ))
                    } else {
                        let stored = outcome.clone();
                        let op = guard.op;
                        let armed = guard.armed.clone();
                        let shared = guard.engine.0.clone();
                        let persisted = guard
                            .engine
                            .journal(move |journal| {
                                let known = matches!(stored, RetainedSourceRestore::Purged { .. });
                                let (created, observed) = match &stored {
                                    RetainedSourceRestore::Purged { payload, observed } => {
                                        (Some(payload.clone()), Some(*observed))
                                    },
                                    RetainedSourceRestore::Unknown { confirmed, .. } => {
                                        (confirmed.clone(), None)
                                    },
                                    RetainedSourceRestore::Restored { .. } => (None, None),
                                };
                                let mut done = Event::new(
                                    op,
                                    EventKind::StepDone {
                                        step: 0,
                                        created,
                                        observed,
                                        tmp: None,
                                        unsafe_direct: false,
                                    },
                                )?;
                                done.v = 2;
                                done.restore_result = Some(stored);
                                journal.append(done)?;
                                if known {
                                    journal.append(Event::new(
                                        op,
                                        EventKind::Commit { items: 1, bytes: 0, warnings: None },
                                    )?)?;
                                }
                                journal.sync_for_recovery()?;
                                if known
                                    && journal.tail_offset().is_none()
                                    && journal.unresolved().next().is_none()
                                {
                                    armed.store(false, Ordering::SeqCst);
                                    shared.paused.store(false, Ordering::Release);
                                }
                                Ok(())
                            })
                            .await;
                        match persisted {
                            Ok(()) => Ok(outcome),
                            Err(error) => Err(RetirementExecutionError::Journal { outcome, error }),
                        }
                    }
                },
            };
            drop(guard);
            crate::deliver_terminal(sender, result);
        }));
        let result = receiver.await.map_err(|e| RetirementExecutionError::WorkerFailure {
            op: "retirement",
            source: Box::new(e),
        });
        drop(cancellation);
        result?
    }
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
#[path = "retirement_tests.rs"]
mod tests;
