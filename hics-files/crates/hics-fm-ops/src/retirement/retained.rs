//! Retained for retirement.
use super::*;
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
    ) -> Result<super::super::Receipt, OperationError> {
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
            let running = wait(&context, self.0.running.clone().acquire_many_owned(super::super::RUNNING)).await?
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
        }.await.map_err(|error| RetirementExecutionError::WorkerFailure { op: "retirement", source: hics_fm_vfs::WorkerCause::new(error) })?;
        let (guard, request) = admit;
        let context = context.child();
        let cancellation = super::super::CancelOnDrop(context.clone());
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
                            Err(error) => Err(RetirementExecutionError::Journal {
                                outcome,
                                error: Box::new(error),
                            }),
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
            source: hics_fm_vfs::WorkerCause::new(e),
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
            let running =
                wait(&context, self.0.running.clone().acquire_many_owned(super::super::RUNNING))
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
            source: hics_fm_vfs::WorkerCause::new(error),
        })?;
        let (guard, request) = admit;
        let context = context.child();
        let cancellation = super::super::CancelOnDrop(context.clone());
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
                            Err(error) => Err(RetirementExecutionError::Journal {
                                outcome,
                                error: Box::new(error),
                            }),
                        }
                    }
                },
            };
            drop(guard);
            crate::deliver_terminal(sender, result);
        }));
        let result = receiver.await.map_err(|e| RetirementExecutionError::WorkerFailure {
            op: "retirement",
            source: hics_fm_vfs::WorkerCause::new(e),
        });
        drop(cancellation);
        result?
    }
}

pub(super) fn retained_source_page(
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
