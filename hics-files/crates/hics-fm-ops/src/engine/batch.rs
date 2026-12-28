//! One admitted, durable two-phase namespace operation, including its inverse.
use super::*;
use crate::batch_entry::PersistedEntry;
use folder_selection::NewFolder;
use group_move::Pair;
use hics_fm_vfs::LocalIdentity;
use std::collections::BTreeSet;

/// In-flight namespace changes. Watch receivers may skip intermediate values.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct BatchProgress {
    /// Journaled steps in the current direction.
    pub done: u64,
    /// Number of rename steps, excluding final sync and verification.
    pub total: u64,
    /// True during non-interruptible compensation.
    pub rollback: bool,
}
/// Ordered checked rename pair. Both names must have the same parent.
#[derive(Clone, Debug)]
pub struct BatchRenameEntry {
    /// Current exact name.
    pub source: Uri,
    /// Intended exact name.
    pub target: Uri,
    /// Captured leaf identity (no symlink following).
    pub expected_source: LocalIdentity,
    /// Captured common parent identity.
    pub expected_parent: LocalIdentity,
}
#[path = "folder_selection.rs"]
mod folder_selection;
#[path = "group_move.rs"]
mod group_move;
/// One journal operation and one ordered group for Undo.
#[derive(Clone, Debug)]
pub struct BatchRenameReceipt {
    /// Durable group identity.
    pub op: OpId,
    /// Pairs in caller order.
    pub entries: Vec<BatchRenameEntry>,
}
impl PersistedEntry {
    pub(crate) fn valid(&self, op: OpId, index: u64) -> bool {
        let Ok(entry) = self.entry() else {
            return false;
        };
        entry.source != entry.target
            && match &self.target_parent {
                None => parent_key(&entry.source).ok() == parent_key(&entry.target).ok(),
                Some(parent) => {
                    entry.valid_move()
                        && parent.object.birth.is_some_and(|(_, n)| n < 1_000_000_000)
                },
            }
            && stage(&entry.source, op, index).is_ok_and(|uri| uri.to_string() == self.staging)
            && [self.identity.object, self.parent.object]
                .iter()
                .all(|id| id.birth.is_none_or(|(_, n)| n < 1_000_000_000))
    }
    fn entry(&self) -> Result<Pair, VfsError> {
        let parse = |s: &str| Uri::parse(s).map_err(|e| VfsError::InvalidInput(e.to_string()));
        Ok(Pair {
            other: self.target_parent.as_ref().map(|p| p.local()),
            row: BatchRenameEntry {
                source: parse(&self.source)?,
                target: parse(&self.target)?,
                expected_source: self.identity.local(),
                expected_parent: self.parent.local(),
            },
        })
    }
}
impl OperationEngine {
    /// # Errors: returns an error when the operation fails.
    /// Execute all pairs as one no-clobber two-phase operation.
    pub async fn rename_batch(
        &self,
        entries: Vec<BatchRenameEntry>,
        context: OpContext,
    ) -> Result<BatchRenameReceipt, OperationError> {
        self.admit_batch(
            Some(entries.into_iter().map(|row| Pair { row, other: None }).collect()),
            None,
            context,
            None,
        )
        .await
    }
    /// # Errors: returns an error when the operation fails.
    /// Undo a committed group, refusing replaced objects and repeated Undo.
    pub async fn undo_batch(
        &self,
        op: OpId,
        context: OpContext,
    ) -> Result<BatchRenameReceipt, OperationError> {
        self.admit_batch(None, Some((op, false)), context, None).await
    }
    /// # Errors: returns an error when the operation fails.
    /// Redo a committed inverse group, refusing a replaced identity or repeated redo.
    pub async fn redo_batch(
        &self,
        op: OpId,
        context: OpContext,
    ) -> Result<BatchRenameReceipt, OperationError> {
        self.admit_batch(None, Some((op, true)), context, None).await
    }
    /// # Errors: returns an error when the operation fails.
    /// Same as redo_batch with progress observation.
    pub async fn redo_batch_observed(
        &self,
        op: OpId,
        context: OpContext,
        progress: tokio::sync::watch::Sender<BatchProgress>,
    ) -> Result<BatchRenameReceipt, OperationError> {
        self.admit_batch(None, Some((op, true)), context, Some(progress)).await
    }
    /// # Errors: returns an error when the operation fails.
    /// Report finished namespace steps and total steps. A rollback starts
    /// a separate count. Only the returned receipt means a durable commit.
    pub async fn undo_batch_observed(
        &self,
        op: OpId,
        context: OpContext,
        progress: tokio::sync::watch::Sender<BatchProgress>,
    ) -> Result<BatchRenameReceipt, OperationError> {
        self.admit_batch(None, Some((op, false)), context, Some(progress)).await
    }
    async fn admit_batch(
        &self,
        entries: Option<Vec<Pair>>,
        undo: Option<(OpId, bool)>,
        context: OpContext,
        progress: Option<tokio::sync::watch::Sender<BatchProgress>>,
    ) -> Result<BatchRenameReceipt, OperationError> {
        self.admit_selection(entries, undo, context, progress, None).await
    }
    async fn admit_selection(
        &self,
        entries: Option<Vec<Pair>>,
        undo: Option<(OpId, bool)>,
        context: OpContext,
        progress: Option<tokio::sync::watch::Sender<BatchProgress>>,
        folder: Option<NewFolder>,
    ) -> Result<BatchRenameReceipt, OperationError> {
        let context = context.child();
        let guard = CancelOnDrop(context.clone());
        self.ready()?;
        context.check()?;
        let queued = self.0.queue.clone().try_acquire_owned().map_err(|_| OperationError::Busy)?;
        // ponytail: one exclusive lease serializes groups with ordinary operations;
        // add ordered directory leases only if measured batch contention needs it.
        let running = wait(&context, self.0.running.clone().acquire_many_owned(RUNNING))
            .await?
            .map_err(|e| OperationError::worker_failure("operation", e))?;
        self.ready()?;
        let engine = self.clone();
        let (sender, receiver) = tokio::sync::oneshot::channel();
        let jobs = Arc::clone(&self.0.spawner);
        jobs.start(Box::pin(async move {
            let mut result = match folder {
                Some(folder) => engine.run_folder(folder, context).await,
                None => engine.run_batch(entries, undo, context, progress, None).await,
            };
            if let Err(OperationError::Uncertain { op, .. }) = &result {
                let op = *op;
                if let Err(error) = engine
                    .journal(|journal| {
                        journal.sync_for_recovery()?;
                        Ok(())
                    })
                    .await
                {
                    result = Err(engine.uncertain(op, error.to_string()));
                }
            }
            drop(engine);
            drop((queued, running));
            crate::deliver_terminal(sender, result);
        }));
        let result = receiver.await.map_err(|e| OperationError::worker_failure("operation", e))?;
        drop(guard);
        result
    }
    async fn run_batch(
        &self,
        supplied: Option<Vec<Pair>>,
        undo: Option<(OpId, bool)>,
        context: OpContext,
        progress: Option<tokio::sync::watch::Sender<BatchProgress>>,
        folder_of: Option<OpId>,
    ) -> Result<BatchRenameReceipt, OperationError> {
        self.ready()?;
        let direction = undo;
        let undo = direction.map(|pair| pair.0);
        let (entries, remove_folder) = if let Some(entries) = supplied {
            (entries, false)
        } else {
            let (original, redo) = direction.ok_or_else(|| invalid("missing undo operation"))?;
            self.journal(move |journal| {
                if journal.is_move_group(original)
                    && (if redo { journal.last_redo()? } else { journal.last_batch()? })
                        != Some(original)
                {
                    return Err(invalid("move group is no longer at the journal head"));
                }
                if !journal.batch_available(original)? {
                    return Err(invalid("batch undo already used or unavailable"));
                }
                let mut entries = Vec::new();
                for event in journal.events().iter().filter(|e| e.op == original) {
                    if let EventKind::BatchPlan { entry, .. } = &event.kind {
                        let mut inverse = entry.entry()?;
                        inverse.reverse();
                        entries.push(inverse);
                    }
                }
                if entries.is_empty() {
                    return Err(invalid("not a committed batch"));
                }
                Ok((entries, journal.folder_creation(original).is_some()))
            })
            .await?
        };
        if entries.is_empty() || entries.len() > 10_000 {
            return Err(invalid("batch requires 1..10000 changed pairs"));
        }
        // ponytail: URI-based backend calls cannot keep a renamed ancestor pinned for
        // descendant steps. Refuse before intent/mutation until stable parent handles
        // support nested groups; independent parents remain supported.
        let raw_sources: BTreeSet<Vec<u8>> =
            entries.iter().map(|entry| entry.source.local_bytes().to_vec()).collect();
        if raw_sources.iter().any(|path| {
            path.iter().enumerate().any(|(i, byte)| {
                *byte == b'/' && i > 0 && path.get(..i).is_some_and(|p| raw_sources.contains(p))
            })
        }) {
            return Err(invalid(
                "batch contains an ancestor and its descendant; stable parent handles are required",
            ));
        }
        let mut sources = BTreeSet::new();
        let mut targets = BTreeSet::new();
        for entry in &entries {
            if entry.source == entry.target
                || (if entry.other.is_some() {
                    !entry.valid_move()
                } else {
                    parent_key(&entry.source)? != parent_key(&entry.target)?
                })
                || !sources.insert(entry.source.to_string())
                || !targets.insert(entry.target.to_string())
            {
                return Err(invalid("unchanged, duplicate, or cross-parent batch pair"));
            }
            if let Some(expected) = entry.other {
                self.preflight_move(entry, expected, &raw_sources, &context).await?;
            }
            self.batch_observe(&entry.source, entry.expected_source, &context).await?;
            let parent =
                Uri::parse(&parent_key(&entry.source)?).map_err(|e| invalid(&e.to_string()))?;
            self.batch_observe(&parent, entry.expected_parent, &context).await?;
        }
        let cleanup = if remove_folder {
            Some(self.verify_folder_contents(&entries, &context).await?)
        } else {
            None
        };
        // Probe the exact durability operation before durable intent or mutations:
        // Unsupported/read permission errors must not strand an otherwise valid batch.
        self.batch_sync_parents(&entries, &context).await?;
        let op = OpId::new()?;
        let plan: Vec<_> = entries
            .iter()
            .enumerate()
            .map(|(i, entry)| {
                Ok(PersistedEntry {
                    source: entry.source.to_string(),
                    target: entry.target.to_string(),
                    staging: stage(&entry.source, op, i as u64)?.to_string(),
                    identity: entry.expected_source.into(),
                    parent: entry.expected_parent.into(),
                    target_parent: entry.other.map(|id| Box::new(id.into())),
                })
            })
            .collect::<Result<_, VfsError>>()?;
        if plan.iter().enumerate().any(|(i, entry)| !entry.valid(op, i as u64)) {
            return Err(invalid("invalid batch identity or plan"));
        }
        let stages: BTreeSet<_> = plan.iter().map(|e| e.staging.clone()).collect();
        if stages.iter().any(|name| sources.contains(name) || targets.contains(name)) {
            return Err(invalid("batch names overlap reserved staging"));
        }
        let durable = plan;
        self.journal(move |journal| {
            let mut records = vec![Event::new(
                op,
                EventKind::BatchBegin { count: durable.len() as u64, undo_of: undo, folder_of },
            )?];
            for (i, entry) in durable.into_iter().enumerate() {
                records.push(Event::new(op, EventKind::BatchPlan { index: i as u64, entry })?);
            }
            records.push(Event::new(op, EventKind::BatchReady)?);
            let encoded = records
                .iter()
                .map(|e| {
                    serde_json::to_vec(e)
                        .map(|v| v.len() + 1)
                        .map_err(|_| JournalError::Invalid("batch encoding"))
                })
                .collect::<Result<Vec<_>, _>>()?;
            // Forward + full rollback steps plus terminal. URI length dominates each step.
            let extra: usize = records
                .iter()
                .filter_map(|e| {
                    if let EventKind::BatchPlan { entry, .. } = &e.kind {
                        Some(
                            4 * (entry.source.len()
                                + entry.target.len()
                                + entry.staging.len()
                                + 1024),
                        )
                    } else {
                        None
                    }
                })
                .sum();
            journal.check_records(&records)?;
            journal.reserve_protecting(
                op,
                records.len() + 4 * plan_count(&records) + 1,
                encoded.iter().sum::<usize>() + extra + 4096,
                undo.or(folder_of),
            )?;
            for record in records {
                if let Err(e) = journal.append(record) {
                    journal.release_reservation(op);
                    return Err(e.into());
                }
            }
            Ok(())
        })
        .await?;
        let report = |done, total, rollback| {
            if let Some(tx) = &progress {
                tx.send_replace(BatchProgress { done, total, rollback });
            }
        };
        let total = 2 * entries.len() as u64;
        report(0, total, false);
        let mut locations = vec![0u8; entries.len()]; // 0 original, 1 staging, 2 final
        let mut step = 0;
        let mut failure = None;
        'forward: for phase in [1u8, 2] {
            for (i, (entry, location)) in entries.iter().zip(&mut locations).enumerate() {
                let staging = stage(&entry.source, op, i as u64)?;
                let (from, to) =
                    if phase == 1 { (&entry.source, &staging) } else { (&staging, &entry.target) };
                if let Err(e) = self.batch_move(from, to, entry, &context).await {
                    if ambiguous_backend_error(&e) {
                        return Err(self.uncertain(op, e.to_string()));
                    }
                    failure = Some(e);
                    break 'forward;
                }
                *location = phase;
                if let Err(e) = self.batch_step(op, step, to, entry.expected_source).await {
                    return Err(self.uncertain(op, e.to_string()));
                }
                step += 1;
                report(step, total, false);
            }
        }
        if let Some(error) = failure {
            let forward = step;
            report(0, forward, true);
            let mut rollback = OpContext::new(context.generation);
            rollback.deadline = Some(Instant::now() + Duration::from_secs(30));
            // Vacate all published targets before restoring original names (cycles).
            for phase in [2u8, 1] {
                for (i, (entry, location)) in entries.iter().zip(&mut locations).enumerate().rev() {
                    if *location != phase {
                        continue;
                    }
                    let staging = stage(&entry.source, op, i as u64)?;
                    let (from, to) = if phase == 2 {
                        (&entry.target, &staging)
                    } else {
                        (&staging, &entry.source)
                    };
                    if let Err(e) = self.batch_move(from, to, entry, &rollback).await {
                        return Err(self.uncertain(op, format!("{error}; rollback: {e}")));
                    }
                    *location = phase - 1;
                    if let Err(e) = self.batch_step(op, step, to, entry.expected_source).await {
                        return Err(self.uncertain(op, e.to_string()));
                    }
                    step += 1;
                    report(step - forward, forward, true);
                }
            }
            if let Err(e) = self.batch_sync_parents(&entries, &rollback).await {
                return Err(self.uncertain(op, format!("rollback directory sync: {e}")));
            }
            if let Err(e) = self.batch_verify_namespace(op, &entries, false, &rollback).await {
                return Err(self.uncertain(op, e.to_string()));
            }
            if let Err(e) = self
                .journal(move |journal| {
                    journal.append(Event::new(op, EventKind::BatchRolledBack)?)?;
                    Ok(())
                })
                .await
            {
                return Err(self.uncertain(op, e.to_string()));
            }
            return Err(error.into());
        }
        let mut observation = OpContext::new(context.generation);
        observation.deadline = Some(Instant::now() + Duration::from_secs(10));
        if let Err(e) = self.batch_sync_parents(&entries, &observation).await {
            return Err(self.uncertain(op, format!("batch directory sync: {e}")));
        }
        if let Err(e) = self.batch_verify_namespace(op, &entries, true, &observation).await {
            return Err(self.uncertain(op, e.to_string()));
        }
        let count = entries.len() as u64;
        if let Err(e) = self
            .journal(move |journal| {
                let mut event =
                    Event::new(op, EventKind::Commit { items: count, bytes: 0, warnings: None })?;
                event.v = 3;
                journal.append(event)?;
                Ok(())
            })
            .await
        {
            return Err(self.uncertain(op, e.to_string()));
        }
        if let Some(folder) = cleanup {
            self.clean_folder(folder, &context).await?;
        }
        Ok(BatchRenameReceipt { op, entries: entries.into_iter().map(|pair| pair.row).collect() })
    }
    async fn batch_sync_parents(
        &self,
        entries: &[Pair],
        context: &OpContext,
    ) -> Result<(), VfsError> {
        let mut synced = BTreeSet::new();
        for entry in entries {
            for (child, expected) in entry.parents() {
                let parent = parent_key(child)?;
                if !synced.insert(parent.clone()) {
                    continue;
                }
                let uri = Uri::parse(&parent).map_err(|e| VfsError::InvalidInput(e.to_string()))?;
                self.0.backend.sync_directory(&uri, expected, context.child()).await?;
            }
        }
        Ok(())
    }
    async fn batch_verify_namespace(
        &self,
        op: OpId,
        entries: &[Pair],
        committed: bool,
        context: &OpContext,
    ) -> Result<(), VfsError> {
        for (index, entry) in entries.iter().enumerate() {
            self.batch_observe(
                if committed { &entry.target } else { &entry.source },
                entry.expected_source,
                context,
            )
            .await?;
            for (child, expected) in entry.parents() {
                let parent = Uri::parse(&parent_key(child)?)
                    .map_err(|e| VfsError::InvalidInput(e.to_string()))?;
                self.batch_observe(&parent, expected, context).await?;
            }
            let staging = stage(&entry.source, op, index as u64)?;
            match self
                .0
                .backend
                .stat(&staging, Follow::NoFollow, StatSync::Refresh, context.child())
                .await
            {
                Err(VfsError::NotFound { .. }) => {},
                Err(VfsError::Io { source, .. })
                    if source.kind() == std::io::ErrorKind::NotFound => {},
                Err(e) => return Err(e),
                Ok(_) => {
                    return Err(VfsError::InvalidInput(
                        "batch staging name remains occupied; review required".into(),
                    ));
                },
            }
        }
        Ok(())
    }
    async fn batch_observe(
        &self,
        uri: &Uri,
        expected: LocalIdentity,
        context: &OpContext,
    ) -> Result<(), VfsError> {
        let observed =
            self.0.backend.stat(uri, Follow::NoFollow, StatSync::Refresh, context.child()).await?;
        if !observed.local_identity.is_some_and(|id| expected.matches_observation(id)) {
            return Err(VfsError::SourceChanged { uri: uri.clone() });
        }
        Ok(())
    }
    async fn batch_move(
        &self,
        from: &Uri,
        to: &Uri,
        entry: &Pair,
        context: &OpContext,
    ) -> Result<(), VfsError> {
        let mut checked = context.child();
        checked.rename_source_guard = Some(entry.guard(from)?);
        checked.destination_guard = Some(entry.guard(to)?);
        self.0
            .backend
            .rename(
                from,
                to,
                RenameFlags::NoReplaceChecked { expected_source: entry.expected_source },
                checked,
            )
            .await?;
        // Cancellation cannot hide a successful syscall's observation.
        let mut observation = OpContext::new(context.generation);
        observation.deadline = Some(Instant::now() + Duration::from_secs(5));
        self.batch_observe(to, entry.expected_source, &observation).await.map_err(|e| {
            VfsError::Io {
                uri: Some(to.clone()),
                source: std::io::Error::other(format!("rename observation uncertain: {e}")),
            }
        })
    }
    async fn batch_step(
        &self,
        op: OpId,
        step: u64,
        target: &Uri,
        expected: LocalIdentity,
    ) -> Result<(), OperationError> {
        let target = target.to_string();
        self.journal(move |journal| {
            let mut event = Event::new(
                op,
                EventKind::StepDone {
                    observed: Some(expected.into()),
                    step,
                    created: Some(target),
                    tmp: None,
                    unsafe_direct: false,
                },
            )?;
            event.v = 3;
            journal.append(event)?;
            Ok(())
        })
        .await
    }
}

fn stage(source: &Uri, op: OpId, index: u64) -> Result<Uri, VfsError> {
    let parent =
        Uri::parse(&parent_key(source)?).map_err(|e| VfsError::InvalidInput(e.to_string()))?;
    parent
        .join(format!(".hics-rn-{op}-{index}").as_bytes())
        .map_err(|e| VfsError::InvalidInput(e.to_string()))
}
fn invalid(message: &str) -> OperationError {
    VfsError::InvalidInput(message.into()).into()
}
fn plan_count(records: &[Event]) -> usize {
    records.iter().filter(|e| matches!(e.kind, EventKind::BatchPlan { .. })).count()
}

#[cfg(test)]
mod tests {
    //! batch tests module (tests).
    use super::*;
    use hics_fm_backend_local::LocalBackend;
    use hics_fm_core::{DirGeneration, Uri};
    use hics_fm_vfs::{Follow, OpContext, StatSync, VfsBackend};
    use std::{fs, sync::Arc};

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn context() -> OpContext {
        OpContext::new(DirGeneration(1))
    }

    fn uri(path: &std::path::Path) -> Result<Uri, hics_fm_core::UriError> {
        use std::os::unix::ffi::OsStrExt;
        Uri::from_absolute_bytes(path.as_os_str().as_bytes())
    }

    #[tokio::test]
    async fn batch_redo_reapplies_undo_and_refuses_a_second_redo() -> TestResult {
        let root = tempfile::tempdir()?;
        let first = root.path().join("first");
        let second = root.path().join("second");
        fs::write(&first, b"batch redo bytes")?;
        let backend = Arc::new(LocalBackend);
        let source = uri(&first)?;
        let target = uri(&second)?;
        let expected_source = backend
            .stat(&source, Follow::NoFollow, StatSync::Refresh, context())
            .await?
            .local_identity
            .ok_or("source identity unavailable")?;
        let expected_parent = backend
            .stat(&uri(root.path())?, Follow::NoFollow, StatSync::Refresh, context())
            .await?
            .local_identity
            .ok_or("parent identity unavailable")?;
        let engine = OperationEngine::open(
            root.path().join("state/journal.jsonl"),
            backend,
            Limits::default(),
        )
        .await?;
        let entry = BatchRenameEntry { source, target, expected_source, expected_parent };
        let original = engine.rename_batch(vec![entry], context()).await?;
        assert!(second.exists(), "forward batch rename must create the target");
        let undo = engine.undo_batch(original.op, context()).await?;
        assert!(first.exists(), "undo must restore the original name");
        hics_fm_test_fs::assert_absent!(&second, "undo must remove the target name");
        assert!(
            engine.latest_redo().await?.is_some(),
            "a committed undo group must be offered for redo"
        );
        let redo = engine.redo_batch(undo.op, context()).await?;
        assert_eq!(
            fs::read(&second)?,
            b"batch redo bytes",
            "redo must restore exact bytes at the target (op={})",
            redo.op
        );
        hics_fm_test_fs::assert_absent!(&first, "redo must remove the original name");
        assert!(engine.latest_redo().await?.is_none(), "a second redo must not be offered");
        Ok(())
    }
}
