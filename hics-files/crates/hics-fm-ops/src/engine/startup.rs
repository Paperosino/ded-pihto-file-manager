//! Exclusive startup pass over the existing operation journal.
use super::*;
use std::time::{SystemTime, UNIX_EPOCH};

impl OperationEngine {
    pub(super) fn from_locked_journal(
        journal: Journal,
        backend: Arc<dyn VfsBackend>,
        spawner: Arc<dyn hics_fm_vfs::spawner::Spawner>,
    ) -> Result<Self, OperationError> {
        if journal.tail_offset().is_some() || journal.unresolved().next().is_some() {
            return Err(OperationError::RecoveryRequired);
        }
        Ok(Self(Arc::new(Inner {
            spawner,
            backend,
            sources: Arc::new(BackendRegistry::default()),
            stream_destination: None,
            // LOCK: All engines sharing a journal serialize append and state transitions.
            journal: Arc::new(Mutex::new(journal)),
            queue: Arc::new(Semaphore::new(64)),
            running: Arc::new(Semaphore::new(RUNNING as usize)),
            directories: StdMutex::new(BTreeMap::new()),
            paused: AtomicBool::new(false),
            closing: AtomicBool::new(false),
        })))
    }

    /// Move expired, journal-owned extraction stages to the regular trash.
    /// No scan of user folders and no permanent deletion, even on trashless mounts.
    /// # Errors
    /// A busy or damaged journal, cancellation or failed trash operation stops the pass.
    pub async fn open_for_startup_cleanup(
        path: impl AsRef<std::path::Path>,
        backend: Arc<dyn VfsBackend>,
        limits: Limits,
        now: SystemTime,
        ctx: OpContext,
    ) -> Result<usize, OperationError> {
        let (cleaned, _) =
            Self::startup_pass(path.as_ref(), backend, limits, now, ctx, false).await?;
        Ok(cleaned)
    }

    /// Restore the first Undo offer from the same locked replay as startup cleanup.
    /// A missing journal stays absent. No writer is kept alive for the offer.
    /// # Errors
    /// Returns cleanup, validation or Undo lookup failures.
    pub async fn startup_cleanup_and_undo(
        path: impl AsRef<std::path::Path>,
        backend: Arc<dyn VfsBackend>,
        limits: Limits,
        now: SystemTime,
        ctx: OpContext,
    ) -> Result<(usize, Option<UndoState>), OperationError> {
        Self::startup_pass(path.as_ref(), backend, limits, now, ctx, true).await
    }

    async fn startup_pass(
        path: &std::path::Path,
        backend: Arc<dyn VfsBackend>,
        limits: Limits,
        now: SystemTime,
        ctx: OpContext,
        want_undo: bool,
    ) -> Result<(usize, Option<UndoState>), OperationError> {
        ctx.check()?;
        let cutoff = now
            .duration_since(UNIX_EPOCH)
            .ok()
            .and_then(|age| age.checked_sub(Duration::from_secs(86400)));
        if !want_undo && cutoff.is_none() {
            return Ok((0, None));
        }
        let path = path.to_owned();
        let startup = tokio::task::spawn_blocking(move || -> Result<_, OperationError> {
            let opened = Journal::open_startup(&path, limits, |journal| {
                if journal.tail_offset().is_some() || journal.unresolved().next().is_some() {
                    return Vec::new();
                }
                cutoff.map(|age| expired_candidates(journal, age)).unwrap_or_default()
            });
            let (journal, candidates) = match opened {
                Err(JournalError::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => {
                    return Ok(Startup::Idle(None));
                },
                other => other?,
            };
            if journal.tail_offset().is_some() || journal.unresolved().next().is_some() {
                return Err(OperationError::RecoveryRequired);
            }
            if candidates.is_empty() {
                let offer = want_undo.then(|| journal.read_undo_state()).transpose()?;
                return Ok(Startup::Idle(offer));
            }
            let engine = Self::from_locked_journal(
                journal,
                backend,
                Arc::new(hics_fm_vfs::spawner::TrackedSpawner::default()),
            )?;
            Ok(Startup::Cleanup(engine, candidates))
        })
        .await
        .map_err(|error| OperationError::worker_failure("startup journal", error))??;
        let (engine, candidates) = match startup {
            Startup::Idle(offer) => return Ok((0, offer)),
            Startup::Cleanup(engine, candidates) => (engine, candidates),
        };
        let Some(cutoff) = cutoff else { return Ok((0, None)) };
        let mut cleaned = 0;
        for op in candidates {
            ctx.check()?;
            if engine.expired_stage(op, cutoff, &ctx).await? {
                engine.undo_extraction(op, ctx.child()).await?;
                cleaned += 1;
            }
        }
        let offer = if want_undo { Some(engine.undo_state().await?) } else { None };
        Ok((cleaned, offer))
    }
}

enum Startup {
    Idle(Option<UndoState>),
    Cleanup(OperationEngine, Vec<OpId>),
}

fn expired_candidates(journal: &Journal, cutoff: Duration) -> Vec<OpId> {
    let mut paths = BTreeMap::new();
    for event in journal.events() {
        if let EventKind::Begin { kind, target, source, .. } = &event.kind {
            if let Some(source) = source {
                if journal.state(event.op) != Some(crate::State::Aborted) {
                    paths.remove(source);
                }
            }
            if *kind == MutationKind::Mkdir
                && Duration::from_millis(event.op.0.timestamp_ms()) < cutoff
                && target.ends_with(&format!("/{}", extraction_undo::stage_leaf(event.op)))
                && journal.state(event.op) == Some(crate::State::Committed)
            {
                paths.insert(target.clone(), event.op);
            }
        }
    }
    paths.into_values().collect()
}
