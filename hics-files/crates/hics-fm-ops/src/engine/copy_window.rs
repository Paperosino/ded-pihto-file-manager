//! One bounded admission for independent local regular files. Retain the
//! ordinary mutation path for its checks, namespace locks and durable receipts.
use super::*;
use std::collections::VecDeque;

// Scoped to the dedicated window driver. Tokio does not propagate task
// locals into separately spawned tasks, including backend workers.
tokio::task_local! { pub(super) static DRIVER: (); }

// admitted() holds one of RUNNING slots until the result is delivered.
// Never occupy a Tokio blocking slot while awaiting a backend using that pool.
// Start before journal admission so a spawn failure leaves no reserved intents.
async fn drive<T: Send + 'static>(
    engine: OperationEngine,
    grouped: bool,
    work: impl Future<Output = Result<T, OperationError>> + Send + 'static,
) -> Result<T, OperationError> {
    if !grouped {
        return work.await;
    }
    let runtime = tokio::runtime::Handle::current();
    let (sender, receiver) = tokio::sync::oneshot::channel();
    std::thread::Builder::new()
        .name("copy-window".into())
        .spawn(move || {
            let result = runtime.block_on(DRIVER.scope((), work));
            crate::deliver_terminal(sender, result);
        })
        .map_err(|error| OperationError::worker_failure("copy-window", error))?;
    receiver.await.map_err(|error| {
        // A lost driver may have published a prefix without its final fence.
        engine.0.paused.store(true, Ordering::Release);
        OperationError::worker_failure("copy-window", error)
    })?
}

#[derive(Default)]
pub(super) struct WindowLog {
    pub grouped: bool,
    pub staged: VecDeque<hics_fm_vfs::ObservedCopyRequest>,
    gates: Option<DirectoryGates>,
    remaining: VecDeque<(OpId, ObjectIdentity)>,
    pub deferred: Vec<OpId>,
    sources: VecDeque<(Uri, hics_fm_vfs::StatxLike)>,
}

// Keep only the last pair of gate handles, never their guards. The registry
// retains its Weak entries while these handles live. Each mutation still
// takes the same sorted, deduplicated locks and releases them before the next.
struct DirectoryGates {
    source: Vec<u8>,
    target: Vec<u8>,
    locks: Vec<Arc<Mutex<()>>>,
}

pub(super) fn directory_gates(
    directories: &DirectoryRegistry,
    source: Option<&Uri>,
    target: &Uri,
    window: Option<&mut WindowLog>,
) -> Result<Vec<Arc<Mutex<()>>>, VfsError> {
    let target = validated_parent(target)?;
    let source = source.map(validated_parent).transpose()?;
    if let Some(pair) = window
        .as_ref()
        .and_then(|w| w.gates.as_ref())
        .filter(|pair| source == Some(pair.source.as_slice()) && target == pair.target.as_slice())
    {
        return Ok(pair.locks.clone());
    }
    let mut keys = vec![directory_key(target)?];
    if let Some(parent) = source {
        keys.push(directory_key(parent)?);
    }
    keys.sort();
    keys.dedup();
    let locks = {
        let mut registry = directories.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        registry.retain(|_, lock| lock.strong_count() > 0);
        keys.into_iter()
            .map(|key| {
                let lock = registry
                    .get(&key)
                    .and_then(Weak::upgrade)
                    // LOCK: Concurrent operations on this directory must share its exclusive transaction gate.
                    .unwrap_or_else(|| Arc::new(Mutex::new(())));
                registry.insert(key, Arc::downgrade(&lock));
                lock
            })
            .collect::<Vec<_>>()
    };
    if let (Some(window), Some(source)) = (window, source) {
        window.gates = Some(DirectoryGates {
            source: source.to_vec(),
            target: target.to_vec(),
            locks: locks.clone(),
        });
    }
    Ok(locks)
}

impl WindowLog {
    // A snapshot is advisory, never the publication authority. The VFS
    // must verify expected_source on the pinned inode. For strict copies,
    // a declined group or a mismatched request keep the individual stat.
    pub fn source(&mut self, uri: &Uri) -> Option<hics_fm_vfs::StatxLike> {
        if self.grouped && self.sources.front().is_some_and(|(key, _)| key == uri) {
            return self.sources.pop_front().map(|(_, row)| row);
        }
        self.sources.clear();
        None
    }

    // Only consume an intent once run() has completed its normal preflight.
    // The request order is fixed by the same owned vector used to prepare it.
    pub fn claim(&mut self, before: Option<ObjectIdentity>) -> Result<OpId, OperationError> {
        if before.is_none() || self.remaining.front().map(|pair| pair.1) != before {
            return Err(JournalError::Invalid("copy window identity mismatch").into());
        }
        Ok(self.remaining.pop_front().ok_or(JournalError::Invalid("empty window"))?.0)
    }
}

impl OperationEngine {
    /// Maximum number of files per local access probe and strict copy window.
    pub const COPY_PROBE_FILES: usize = 64;
    /// Coalesce up to four probes when rotating a normal copy journal.
    pub const COPY_ROTATION_FILES: usize = 4 * Self::COPY_PROBE_FILES;

    /// # Errors: returns an error when the operation fails.
    /// Submit captured files sharing one pinned destination. Extended windows
    /// require normal policy, a full history and successful group admission.
    /// Results are an ordered prefix, including the first attempted error.
    /// A short prefix means that the untouched suffix requires fresh per-item
    /// decisions. Never replay a returned result, even on cancellation.
    /// Pass only receipts from the current job that are still held for Undo,
    /// or an empty list to use per-operation journal rotation.
    pub async fn copy_regular_window(
        &self,
        requests: Vec<(Uri, Uri, CopyFileOptions, u64)>,
        recent: Vec<OpId>,
        context: OpContext,
    ) -> Result<Vec<Result<Receipt, OperationError>>, OperationError> {
        let started = std::time::Instant::now();
        let count = requests.len();
        let declined = move |reason: &'static str| {
            tracing::debug!(target:"hics_files", component="ops/copy", reason, count, elapsed_us = started.elapsed().as_micros(), "window declined");
            Vec::new()
        };
        let Some((directory, _)) = &context.batch_directory else {
            return Ok(declined("missing_directory"));
        };
        let mut bytes = 0u64;
        let extended = count > Self::COPY_PROBE_FILES;
        let mut targets =
            std::collections::HashSet::with_capacity(count.min(Self::COPY_ROTATION_FILES));
        if !(2..=Self::COPY_ROTATION_FILES).contains(&count)
            || (extended && requests.iter().any(|r| r.2.strict_durability))
            || !directory.is_local()
            || !requests.iter().all(|(source, target, options, size)| {
                bytes = bytes.saturating_add(*size);
                source.is_local()
                    && target.is_local()
                    && source != target
                    && options.expected_source.is_some()
                    && options.expected_target_parent.is_some()
                    && targets.insert(target.as_str())
                    && bytes <= 256 * 1024 * 1024
                    && target.local_bytes().iter().rposition(|b| *b == b'/').is_some_and(|index| {
                        let Some((parent, tail)) = target.local_bytes().split_at_checked(index)
                        else {
                            return false;
                        };
                        let Some(leaf) = tail.strip_prefix(b"/") else { return false };
                        !leaf.is_empty()
                            && (if parent.is_empty() { b"/".as_slice() } else { parent })
                                == directory.local_bytes()
                    })
            })
        {
            return Ok(declined("invalid_window"));
        }
        let directory = directory.clone();
        let grouped = requests.iter().all(|r| !r.2.strict_durability);
        self.admitted(context, move |engine, mut ctx| drive(engine.clone(), grouped, async move {
            // Advice only. A racing creator is still protected by the
            // backend's no-replace publication. Any ambiguity declines the
            // entire window before the first namespace change.
            let names = requests.iter().map(|(_, target, _, _)| target.clone()).collect::<Vec<_>>();
            let Some(probe) =
                engine.0.backend.stat_siblings(&names, StatSync::Refresh, 64, ctx.child())
            else {
                return Ok(declined("probe_unsupported"));
            };
            let Ok(states) = wait(&ctx, probe).await? else { return Ok(declined("probe_failed")) };
            if states.len() != names.len()
                || !states.iter().all(|r| matches!(r, Err(VfsError::NotFound { .. })))
            {
                return Ok(declined("target_occupied_or_unknown"));
            }
            ctx.copy_step().await?;
            // Admission only. The local worker still measures the pinned directory
            // again immediately before staging each file. A decline leaves the
            // entire request available to the ordinary interactive path.
            let space =
                wait(&ctx, engine.0.backend.filesystem_space(&directory, ctx.child())).await?;
            ctx.copy_step().await?;
            let Ok(space) = space else { return Ok(declined("space_failed")) };
            let need = requests.iter().fold(0u128, |sum, (_, _, _, size)| {
                sum.saturating_add(hics_fm_core::needed_bytes(
                    u128::from(*size),
                    space.allocation_unit,
                ))
            });
            if space.read_only
                || space.allocation_unit == 0
                || hics_fm_core::choose_mode(need, Some(space.available_bytes), space.total_bytes)
                    .mode
                    != hics_fm_core::CopyMode::Safe
            {
                return Ok(declined("space_policy"));
            }
            // Keep admission and rotation in the same journal turn. No
            // competing writer can consume the freshly reclaimed slots before
            // Begin, and strict copies still only reserve per operation.
            let mut pending_commit = WindowLog::default();
            // Refresh siblings in one worker before writing the intents.
            // Never retain an incomplete result or reuse it after a failed
            // probe. A declined probe falls back to the original per-item
            // observation under the directory locks.
            if grouped && ctx.portal_sources.is_none() {
                let sources: Vec<_> = requests.iter().map(|r| r.0.clone()).collect();
                if let Some(probe) =
                    engine.0.backend.stat_siblings(&sources, StatSync::Refresh, 64, ctx.child())
                {
                    if let Ok(rows) = wait(&ctx, probe).await?
                        && rows.len() == requests.len()
                            && rows.iter().zip(&requests).all(|(row, r)| {
                                row.as_ref().is_ok_and(|m| {
                                    m.kind == EntryKind::File
                                        && m.local_identity == r.2.expected_source
                                        && m.size == Some(r.3)
                                })
                            })
                        {
                            pending_commit.sources.reserve(count);
                            pending_commit
                                .sources
                                .extend(sources.into_iter().zip(rows.into_iter().flatten()));
                        }
                    ctx.copy_step().await?;
                }
            }
            let requests = if grouped || !recent.is_empty() {
                let (requests, remaining) = engine
                    .journal(move |journal| {
                        let prepared = if grouped {
                            journal.begin_copy_window(&recent, &requests)?
                        } else {
                            VecDeque::new()
                        };
                        if !extended && prepared.is_empty() && !recent.is_empty() {
                            journal.prepare_copy_slots(&recent, requests.len())?;
                        }
                        Ok((requests, prepared))
                    })
                    .await?;
                if extended && remaining.is_empty() {
                    return Ok(declined("rotation_unavailable"));
                }
                pending_commit.grouped = !remaining.is_empty();
                pending_commit.deferred.reserve(remaining.len());
                pending_commit.remaining = remaining;
                requests
            } else {
                requests
            };
            // The hint lives only as long as this bounded group. Never share
            // it with a subsequent admission or the per-file fallback.
            ctx.rejected_clone_mount = Some(Arc::default());
            // Poll only the current ticket inside run, under the usual gates.
            // A failed receipt prevents authorization of every later stage.
            if pending_commit.grouped && pending_commit.sources.len() == requests.len()
                && let Some(staged) = engine.0.backend.stage_window(&requests, &ctx)
                && staged.len() == requests.len()
            {
                pending_commit.staged = staged;
            }
            let mut results = Vec::with_capacity(requests.len());
            for (source, target, options, _) in requests {
                if let Err(e) = ctx.copy_step().await {
                    results.push(Err(e.into()));
                    break;
                }
                let result = engine
                    .run(
                        Mutation::CopyFile { source, target, options },
                        ctx.child(),
                        MoveMode::Ordinary,
                        Some(&mut pending_commit),
                        None,
                    )
                    .await;
                let stop = result.is_err();
                results.push(result);
                if stop {
                    break;
                }
            }
            pending_commit.staged.clear();
            // Unclaimed operations never entered the backend. Do not abort
            // an attempted operation whose publication outcome is uncertain.
            let WindowLog { remaining, deferred, .. } = pending_commit;
            if !remaining.is_empty() || !deferred.is_empty() {
                let fence = engine
                    .journal(move |journal| {
                        journal.finish_copy_window(remaining.into_iter().map(|(op, _)| op))?;
                        Ok(())
                    })
                    .await;
                if let Err(error) = fence {
                    if deferred.is_empty() {
                        return Err(error);
                    }
                    for slot in &mut results {
                        if let Ok(receipt) = slot
                            && deferred.contains(&receipt.op) {
                                *slot = Err(engine.uncertain(receipt.op, error.to_string()));
                            }
                    }
                }
            }
            tracing::debug!(target:"hics_files", component="ops/copy", count, completed = results.len(), grouped, elapsed_us = started.elapsed().as_micros(), "window finished");
            Ok(results)
        }))
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_reuses_gates_but_never_guards() -> Result<(), Box<dyn std::error::Error>> {
        let registry = DirectoryRegistry::default();
        let mut window = WindowLog::default();
        let first = Uri::from_absolute_bytes(b"/z/one")?;
        let second = Uri::from_absolute_bytes(b"/z/\xff")?;
        let target = Uri::from_absolute_bytes(b"/a/two")?;
        let gates = directory_gates(&registry, Some(&first), &target, Some(&mut window))?;
        assert_eq!(gates.len(), 2);
        let weak: Vec<_> = gates.iter().map(Arc::downgrade).collect();
        drop(gates);
        assert!(
            weak.iter().all(|gate| gate.strong_count() == 1),
            "only the window should retain both gates"
        );
        let next = directory_gates(&registry, Some(&second), &target, Some(&mut window))?;
        let reverse = directory_gates(&registry, Some(&target), &first, None)?;
        assert_eq!(next.len(), 2);
        assert_eq!(reverse.len(), 2);
        for (gate, other) in next.iter().zip(&reverse) {
            assert!(Arc::ptr_eq(gate, other), "reverse order changed the gate");
            let guard = gate.try_lock()?;
            assert!(other.try_lock().is_err(), "concurrent lock succeeded");
            drop(guard);
            assert!(other.try_lock().is_ok(), "gate remained locked");
        }
        let invalid = Uri::from_absolute_bytes(b"/z/.")?;
        assert!(
            directory_gates(&registry, Some(&invalid), &target, Some(&mut window)).is_err(),
            "cached parents must not bypass dot component rejection"
        );
        let same = directory_gates(&registry, Some(&first), &second, Some(&mut window))?;
        assert_eq!(same.len(), 1);
        let moved = directory_gates(&registry, Some(&target), &second, Some(&mut window))?;
        assert_eq!(moved.len(), 2);
        drop((next, reverse, same, moved, window));
        assert!(
            weak.iter().all(|gate| gate.strong_count() == 0),
            "window drop must release all gates"
        );
        Ok(())
    }
}
