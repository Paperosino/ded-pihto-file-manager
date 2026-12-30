//! Keep the fresh named lookup on the mutation worker for grouped local copies.
use super::*;
use hics_fm_vfs::{ObservedCopy, ObservedCopyRequest, mounts::STAT_LIMIT};
use std::time::Instant;
use tokio::sync::oneshot;

type Published = (CopyReceipt, Instant);

pub(crate) fn request(
    from: &Uri,
    to: &Uri,
    options: CopyFileOptions,
    context: &OpContext,
) -> Option<ObservedCopyRequest> {
    let (parent, _) = crate::namespace::split_entry(to).ok()?;
    let (directory, _) = context.batch_directory.as_ref()?;
    if directory.local_bytes() != parent
        || context.portal_sources.is_some()
        || options.expected_source.is_none()
        || options.expected_target_parent.is_none()
        || options.strict_durability
        || !crate::mounted_read::registered()
        || tracing::enabled!(target: "hics_fm_vfs", tracing::Level::DEBUG)
    {
        return None;
    }
    let pair = [from.clone(), to.clone()];
    let [from, to] = pair.clone();
    let context = context.child();
    Some(hics_fm_vfs::boxed_request(async move {
        let (send, published) = oneshot::channel();
        let worker = crate::blocking::run_mutation(context.child(), move |cx| {
            let Some(receipt) = admission::local_copy(&pair, options, None, true, cx)? else {
                return Ok(None);
            };
            observe(receipt, &pair, cx, send)
        });
        if let Some(copy) = finish(worker, published).await? {
            return Ok(copy);
        }
        // Admission declined before mutation. The isolated handler retains
        // its normal publication and subsequent independent observation.
        let receipt = crate::mounted_read::transfer::copy(from, to, options, context).await?;
        Ok(ObservedCopy { receipt, observation: None })
    }))
}

async fn finish(
    worker: impl std::future::Future<Output = Result<Option<ObservedCopy>, VfsError>>,
    mut published: oneshot::Receiver<Published>,
) -> Result<Option<ObservedCopy>, VfsError> {
    tokio::pin!(worker);
    // No timeout while a mutation could still publish. Only the read can
    // be abandoned, and its semaphore permit stays with the blocked worker.
    let ((receipt, _), result) = tokio::select! {
        biased;
        result = &mut worker => {
            let Ok(signal) = published.try_recv() else { return result };
            (signal, result)
        },
        signal = &mut published => {
            let Ok(signal) = signal else { return worker.await };
            let result = tokio::time::timeout_at(signal.1.into(), worker)
                .await.unwrap_or(Err(VfsError::Timeout));
            (signal, result)
        },
    };
    let error = match result {
        Ok(Some(copy)) => return Ok(Some(copy)),
        Err(error) => error,
        Ok(None) => VfsError::InvalidInput("lost published copy observation".into()),
    };
    Ok(Some(ObservedCopy { receipt, observation: Some(Err(error)) }))
}

fn observe(
    receipt: CopyReceipt,
    pair: &[Uri; 2],
    cx: &OpContext,
    send: oneshot::Sender<Published>,
) -> Result<Option<ObservedCopy>, VfsError> {
    // Publication wins over cancellation. The lookup is a separate
    // operation on the current spelling, never a stat of the output fd.
    let deadline = Instant::now() + STAT_LIMIT;
    let mut read = OpContext::new(cx.generation);
    read.deadline = Some(deadline);
    let observation = if send.send((receipt, deadline)).is_ok() {
        let result =
            crate::metadata::local_stat(&pair[1], Follow::NoFollow, StatSync::Refresh, &read);
        read.check().and(result).transpose()
    } else {
        None
    };
    Ok(Some(ObservedCopy { receipt, observation }))
}

use std::collections::VecDeque;
use std::sync::{Arc, LazyLock};
const WIDTH: usize = 4;
pub(super) const STAGE_LIMIT: u64 = 64 * 1024;
static STAGING: LazyLock<Arc<tokio::sync::Semaphore>> =
    LazyLock::new(|| Arc::new(tokio::sync::Semaphore::new(WIDTH)));

// One active speculative window per process. Each lane keeps one anonymous
// inode at most, and retains its local I/O permit through a stalled lookup.
// No lane can occupy a Tokio worker while waiting for the engine.
pub(super) enum Gate {
    Waiting(oneshot::Receiver<()>),
    Declined,
    Authorized,
}

impl Gate {
    pub(super) fn decline(&mut self) -> VfsError {
        *self = Self::Declined;
        unsupported("anonymous staging")
    }

    pub(super) fn wait(&mut self) -> Result<(), VfsError> {
        let Self::Waiting(receiver) = std::mem::replace(self, Self::Authorized) else {
            return Err(VfsError::Cancelled);
        };
        receiver.blocking_recv().map_err(|_| VfsError::Cancelled)
    }
}

struct Job {
    context: OpContext,
    pair: [Uri; 2],
    options: CopyFileOptions,
    gate: oneshot::Receiver<()>,
    published: oneshot::Sender<Published>,
    done: oneshot::Sender<Result<Option<ObservedCopy>, VfsError>>,
}
impl Job {
    fn run(self, root: Option<&crate::namespace::LocalRoot>) {
        let cx = &self.context;
        let mut gate = Gate::Waiting(self.gate);
        let result = (|| {
            cx.blocking_copy_step()?;
            let admission::Route::Pinned(pin) = admission::route_at(&self.pair, cx, root)? else {
                return Ok(None);
            };
            let receipt = execute::queued(&self.pair, self.options, cx, pin, &mut gate, root)?;
            observe(receipt, &self.pair, cx, self.published)
        })();
        // Only an explicit capability decline may fall back. Propagate real I/O failures.
        let _ = self.done.send(if matches!(gate, Gate::Declined) { Ok(None) } else { result });
    }
}
pub(crate) fn stage_window(
    files: &[(Uri, Uri, CopyFileOptions, u64)],
    context: &OpContext,
) -> Option<VecDeque<ObservedCopyRequest>> {
    if !(32..=256).contains(&files.len())
        || context.direct_copy_confirmed
        || context.portal_sources.is_some()
        || context.copy_progress.is_some()
        || !crate::mounted_read::registered()
        || tracing::enabled!(target:"hics_fm_vfs",tracing::Level::DEBUG)
    {
        return None;
    }
    let (parent, _) = context.batch_directory.as_ref()?;
    if files.iter().any(|(s, t, o, n)| {
        !s.is_local()
            || !t.is_local()
            || o.strict_durability
            || o.expected_source.is_none()
            || o.expected_target_parent.is_none()
            || *n > STAGE_LIMIT
            || crate::namespace::split_entry(t).map_or(true, |(dir, _)| dir != parent.local_bytes())
    }) {
        return None;
    }
    // Reserve without waiting. Release each lane independently so a single
    // blocked observation cannot retain the other three local I/O permits.
    let runtime = tokio::runtime::Handle::try_current().ok()?;
    let mut resources = Vec::with_capacity(WIDTH);
    for _ in 0..WIDTH {
        resources.push((
            STAGING.clone().try_acquire_owned().ok()?,
            crate::blocking::SLOTS.clone().try_acquire_owned().ok()?,
        ));
    }
    let mut jobs: [Vec<Job>; WIDTH] = std::array::from_fn(|_| Vec::new());
    let mut requests = VecDeque::<ObservedCopyRequest>::new();
    for (i, (from, to, options, _)) in files.iter().enumerate() {
        let (go, gate) = oneshot::channel();
        let (published, signal) = oneshot::channel();
        let (done, result) = oneshot::channel();
        let fallback = request(from, to, *options, context)?;
        let stage = context.child();
        let cancel = stage.cancellation.clone().drop_guard();
        jobs[i % WIDTH].push(Job {
            context: stage,
            pair: [from.clone(), to.clone()],
            options: *options,
            gate,
            published,
            done,
        });
        requests.push_back(hics_fm_vfs::boxed_request(async move {
            // The engine polls exactly one request under its directory gates.
            // Dropping a suffix also wakes preparation paused before the gate.
            let _cancel = cancel;
            let _ = go.send(());
            let worker =
                async move { result.await.map_err(|e| VfsError::worker_failure("copy.stage", e))? };
            match finish(worker, signal).await? {
                Some(copy) => Ok(copy),
                None => fallback.await,
            }
        }));
    }
    for (lane, held) in jobs.into_iter().zip(resources) {
        let runtime = runtime.clone();
        std::thread::Builder::new()
            .name("copy-stage".into())
            .spawn(move || {
                let _held = held;
                // blocking_copy_step uses the runtime to await pause and cancellation.
                let _entered = runtime.enter();
                let root = crate::namespace::LocalRoot::pin().ok();
                for job in lane {
                    if job.done.is_closed() {
                        break;
                    }
                    job.run(root.as_ref());
                }
            })
            .ok()?;
    }
    Some(requests)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn publication() -> Published {
        (CopyReceipt::new(73, CopyMethod::Buffered, false), Instant::now() + STAT_LIMIT)
    }

    #[tokio::test(start_paused = true)]
    async fn only_post_publication_read_times_out() -> Result<(), VfsError> {
        let (send, receive) = oneshot::channel();
        let worker = async move {
            tokio::time::sleep(STAT_LIMIT * 2).await;
            assert!(send.send(publication()).is_ok(), "mutation timed out before publication");
            std::future::pending().await
        };
        let copy = finish(worker, receive).await?.ok_or(VfsError::Cancelled)?;
        assert_eq!(copy.receipt.logical_bytes, 73);
        assert!(matches!(copy.observation, Some(Err(VfsError::Timeout))), "read timeout lost");
        Ok(())
    }

    #[tokio::test]
    async fn same_poll_failure_keeps_receipt_only_after_publication() -> Result<(), VfsError> {
        for published in [true, false] {
            let (send, receive) = oneshot::channel();
            let worker = async move {
                if published {
                    assert!(send.send(publication()).is_ok(), "receiver gone before publication");
                }
                Err(VfsError::Cancelled)
            };
            let result = finish(worker, receive).await;
            if published {
                let copy = result?.ok_or(VfsError::Timeout)?;
                assert_eq!(copy.receipt.logical_bytes, 73);
                assert!(matches!(copy.observation, Some(Err(VfsError::Cancelled))), "lost failure");
            } else {
                assert!(matches!(result, Err(VfsError::Cancelled)), "unexpected receipt");
            }
        }
        Ok(())
    }
}
