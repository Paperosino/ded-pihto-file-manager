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
}
impl<T: std::fmt::Debug> std::fmt::Display for RetirementExecutionError<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Backend(error) => write!(f, "retirement backend: {error}"),
            Self::Journal { outcome, error } => {
                write!(f, "retirement retained={outcome:?}; journal={error}")
            },
            Self::Worker(error) => write!(f, "retirement worker: {error}"),
        }
    }
}
impl RetirementReview {
    /// Own the admitted work until its actual result is journalled, even if the GUI
    /// awaiter is dropped. The guard retains engine permits, so drain also waits for it.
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
        let context = context.child();
        let cancellation = super::CancelOnDrop(context.clone());
        let (sender, receiver) = tokio::sync::oneshot::channel();
        tokio::spawn(async move {
            let result = match work(context).await {
                Ok((outcome, actual)) => match self.retained(actual).await {
                    Ok(_) => Ok(outcome),
                    Err(error) => Err(RetirementExecutionError::Journal { outcome, error }),
                },
                Err(error) => {
                    drop(self);
                    Err(RetirementExecutionError::Backend(error))
                },
            };
            let _ = sender.send(result);
        });
        let result =
            receiver.await.map_err(|error| RetirementExecutionError::Worker(error.to_string()));
        drop(cancellation);
        result?
    }
    /// Existing RecoveryDialog identifies this marker by the persisted operation ID.
    #[must_use]
    pub fn op(&self) -> OpId {
        self.op
    }
    /// Persist the actual retained observation, leaving the marker review-required.
    /// Missing identity remains unknown, never fabricated from the earlier expectation.
    pub async fn retained(
        self,
        actual: Option<(Uri, LocalIdentity)>,
    ) -> Result<OpId, OperationError> {
        let op = self.op;
        let (created, observed) = actual.map_or((None, None), |(uri, identity)| {
            (Some(uri.to_string()), Some(ObjectIdentity::from(identity)))
        });
        self.engine
            .journal(move |journal| {
                journal.append(Event::new(
                    op,
                    EventKind::StepDone { observed, step: 0, created, tmp: None },
                )?)?;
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
    /// Reserved for an explicitly correlated, anchored restore protocol.
    /// Always false until that protocol exists; an ordinary inverse rename is insufficient.
    pub restored: bool,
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
    for event in journal.events() {
        if let EventKind::StepDone { created, .. } = &event.kind {
            payloads.insert(event.op, created.as_ref());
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
        items.push(RetainedSourceReview {
            op: event.op,
            source: source.clone(),
            intended_payload: target.clone(),
            payload: payloads.get(&event.op).copied().flatten().cloned(),
            reviewed: journal.state(event.op) == Some(crate::State::Reviewed),
            restored: false,
        });
    }
    let truncated = offset.saturating_add(items.len()) < total;
    RetainedSourcePage { items, total, truncated }
}
impl OperationEngine {
    /// Bounded journal-derived retained-source history, including already reviewed
    /// records. No path lookup or filesystem mutation; expose this in Recovery UI.
    pub async fn retained_source_reviews(
        &self,
        offset: usize,
        limit: usize,
    ) -> Result<RetainedSourcePage, OperationError> {
        self.journal(move |journal| Ok(retained_source_page(journal, offset, limit))).await
    }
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
            .map_err(|error| OperationError::Worker(error.to_string()))?;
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
                    hardlink: None,
                    directory_metadata: None,
                    symlink: None,
                },
            )?;
            begin.v = 2;
            begin.retirement = Some(RetirementIntent::RetainedSource);
            let length = serde_json::to_vec(&begin)
                .map_err(|error| OperationError::Worker(error.to_string()))?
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
