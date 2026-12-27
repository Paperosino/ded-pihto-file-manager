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
        ctx.check()?;
        let Some(cutoff) = now
            .duration_since(UNIX_EPOCH)
            .ok()
            .and_then(|age| age.checked_sub(Duration::from_secs(86400)))
        else {
            return Ok(0);
        };
        let path = path.as_ref().to_owned();
        let opened = tokio::task::spawn_blocking(move || Journal::open_existing(&path, limits))
            .await
            .map_err(|error| OperationError::worker_failure("startup journal", error))?;
        let journal = match opened {
            Err(JournalError::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
            other => other?,
        };
        let engine = Self::from_locked_journal(
            journal,
            backend,
            Arc::new(hics_fm_vfs::spawner::TrackedSpawner::default()),
        )?;
        let candidates = engine
            .journal(move |journal| {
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
                            && target
                                .ends_with(&format!("/{}", extraction_undo::stage_leaf(event.op)))
                            && journal.state(event.op) == Some(crate::State::Committed)
                        {
                            paths.insert(target.clone(), event.op);
                        }
                    }
                }
                Ok(paths.into_values().collect::<Vec<_>>())
            })
            .await?;
        let mut cleaned = 0;
        for op in candidates {
            ctx.check()?;
            if engine.expired_stage(op, cutoff, &ctx).await? {
                engine.undo_extraction(op, ctx.child()).await?;
                cleaned += 1;
            }
        }
        Ok(cleaned)
    }
}
