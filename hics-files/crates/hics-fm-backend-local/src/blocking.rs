//! Shared bounded blocking filesystem request lifetime and cancellation.
use hics_fm_vfs::{OpContext, VfsError};
use std::{
    future::Future,
    pin::Pin,
    sync::{Arc, LazyLock},
};

pub(crate) static SLOTS: LazyLock<Arc<tokio::sync::Semaphore>> =
    LazyLock::new(|| Arc::new(tokio::sync::Semaphore::new(8)));
struct Request<T> {
    context: OpContext,
    worker: tokio::task::JoinHandle<Result<T, VfsError>>,
}
impl<T> Drop for Request<T> {
    fn drop(&mut self) {
        self.context.cancellation.cancel();
        // Tokio can abort queued blocking work, but cannot interrupt an already running syscall.
        self.worker.abort();
    }
}

pub(crate) fn run<T: Send + 'static, F: FnOnce() -> Result<T, VfsError> + Send + 'static>(
    context: OpContext,
    operation: F,
) -> Pin<Box<dyn Future<Output = Result<T, VfsError>> + Send + Sync>> {
    run_read(context, move |_| operation())
}

/// Multi-step reads must observe the worker scope cancelled when the waiter drops.
pub(crate) fn run_read<T: Send + 'static>(
    context: OpContext,
    operation: impl FnOnce(&OpContext) -> Result<T, VfsError> + Send + 'static,
) -> Pin<Box<dyn Future<Output = Result<T, VfsError>> + Send + Sync>> {
    let context = context.child();
    hics_fm_vfs::boxed_request(async move {
        context.check()?;
        let runtime = tokio::runtime::Handle::try_current().map_err(|_| {
            VfsError::InvalidInput("filesystem request requires a running Tokio runtime".into())
        })?;
        let deadline = context.deadline;
        let permit = tokio::select! {
            biased;
            _ = context.cancellation.cancelled() => return Err(VfsError::Cancelled),
            _ = wait_deadline(deadline) => return Err(VfsError::Timeout),
            result = SLOTS.clone().acquire_owned() => result.map_err(|error| VfsError::worker_failure("local.read.admit", error))?,
        };
        context.check()?;
        let worker_context = context.clone();
        let worker = runtime.spawn_blocking(move || {
            let _permit = permit;
            worker_context.check()?;
            let result = operation(&worker_context);
            worker_context.check()?;
            result
        });
        let mut request = Request { context, worker };
        let deadline = request.context.deadline;
        let token = request.context.cancellation.clone();
        tokio::select! {
            biased;
            _ = token.cancelled() => Err(VfsError::Cancelled),
            _ = wait_deadline(deadline) => Err(VfsError::Timeout),
            result = &mut request.worker => {
                request.context.check()?;
                result.map_err(|error| VfsError::worker_failure("local.read.join", error))?
            }
        }
    })
}

async fn wait_deadline(deadline: Option<std::time::Instant>) {
    match deadline {
        Some(at) => tokio::time::sleep_until(tokio::time::Instant::from_std(at)).await,
        None => std::future::pending::<()>().await,
    }
}

/// Admit a namespace mutation on the shared bounded pool.
/// After admission, observe the syscall result even if cancellation/deadline arrives:
/// reporting cancellation after a successful mutation would conceal its side effect.
pub(crate) fn run_mutation<
    T: Send + 'static,
    F: FnOnce(&OpContext) -> Result<T, VfsError> + Send + 'static,
>(
    context: OpContext,
    operation: F,
) -> Pin<Box<dyn Future<Output = Result<T, VfsError>> + Send + Sync>> {
    run_mutation_with_slots(context, SLOTS.clone(), operation)
}

fn run_mutation_with_slots<
    T: Send + 'static,
    F: FnOnce(&OpContext) -> Result<T, VfsError> + Send + 'static,
>(
    context: OpContext,
    slots: Arc<tokio::sync::Semaphore>,
    operation: F,
) -> Pin<Box<dyn Future<Output = Result<T, VfsError>> + Send + Sync>> {
    let context = context.child();
    hics_fm_vfs::boxed_request(async move {
        context.check()?;
        let runtime = tokio::runtime::Handle::try_current().map_err(|_| {
            VfsError::InvalidInput("filesystem request requires a running Tokio runtime".into())
        })?;
        let permit = tokio::select! {
            biased;
            _ = context.cancellation.cancelled() => return Err(VfsError::Cancelled),
            _ = wait_deadline(context.deadline) => return Err(VfsError::Timeout),
            result = slots.acquire_owned() => result.map_err(|error| VfsError::worker_failure("local.mutation.admit", error))?,
        };
        context.check()?;
        let worker_context = context.clone();
        let worker = runtime.spawn_blocking(move || {
            let _permit = permit;
            worker_context.check()?;
            operation(&worker_context)
        });
        let mut request = Request { context, worker };
        (&mut request.worker)
            .await
            .map_err(|error| VfsError::worker_failure("local.mutation.join", error))?
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[tokio::test]
    async fn dropped_read_stops_worker_after_stalled_call() -> Result<(), Box<dyn std::error::Error>>
    {
        let parent = OpContext::new(hics_fm_core::DirGeneration(1));
        let (started, entered) = tokio::sync::oneshot::channel();
        let (release, wait) = std::sync::mpsc::channel();
        let (report, outcome) = tokio::sync::oneshot::channel();
        let mut job = run_read(parent.clone(), move |worker| {
            started.send(()).map_err(|()| VfsError::Worker("missing observer".into()))?;
            wait.recv().map_err(|e| VfsError::Worker(e.to_string()))?;
            report.send(worker.check()).map_err(|_| VfsError::Worker("missing observer".into()))
        });
        tokio::select! {
            _ = &mut job => return Err("worker completed before release".into()),
            signal = entered => signal?,
        }
        drop(job);
        release.send(())?;
        assert!(
            matches!(outcome.await?, Err(VfsError::Cancelled)),
            "dropping the read must cancel the worker once the stalled call returns"
        );
        parent.check()?;
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn double_cancel_drops_late_value_after_worker_finishes_once()
    -> Result<(), Box<dyn std::error::Error>> {
        struct LateValue(tokio::sync::oneshot::Sender<()>);
        let cx = OpContext::new(hics_fm_core::DirGeneration(1));
        let cancel = cx.cancellation.clone();
        let (started, entered) = tokio::sync::oneshot::channel();
        let (release, wait) = std::sync::mpsc::channel();
        let (tx, mut dropped) = tokio::sync::oneshot::channel::<()>();
        let mut job = run(cx, move || {
            started.send(()).map_err(|()| VfsError::Worker("missing observer".into()))?;
            wait.recv().map_err(|e| VfsError::Worker(e.to_string()))?;
            Ok(LateValue(tx))
        });
        tokio::select! {
            result = &mut job => return Err(format!("worker completed before release: {}", result.is_ok()).into()),
            signal = entered => signal?,
        }
        cancel.cancel();
        cancel.cancel();
        // Do not await a worker which is waiting on us. Cancellation is ready
        // on the next poll. Any early return drops release and wakes the worker.
        let result = tokio::select! {
            biased;
            result = job => result,
            () = std::future::ready(()) => return Err("cancellation did not wake request".into()),
        };
        if let Ok(LateValue(sender)) = result {
            drop(sender);
            return Err("cancelled request leaked a late result".into());
        }
        assert!(
            matches!(result, Err(VfsError::Cancelled)),
            "cancellation must win before worker resumes"
        );
        assert!(
            matches!(dropped.try_recv(), Err(tokio::sync::oneshot::error::TryRecvError::Empty)),
            "worker must retain the value while inside the blocking call"
        );
        release.send(())?;
        assert!(
            tokio::time::timeout(Duration::from_secs(2), dropped).await?.is_err(),
            "worker result must drop its sender"
        );
        Ok(())
    }
    mod mutation {
        use super::super::*;

        #[tokio::test(flavor = "current_thread")]
        async fn worker_panics_keep_the_typed_join_cause_and_stage()
        -> Result<(), Box<dyn std::error::Error>> {
            let cx = OpContext::new(hics_fm_core::DirGeneration(1));
            let read =
                run::<(), _>(cx.child(), || std::panic::resume_unwind(Box::new("read fixture")))
                    .await;
            let mutation = run_mutation::<(), _>(cx.child(), |_| {
                std::panic::resume_unwind(Box::new("mutation fixture"))
            })
            .await;
            for (result, stage) in [(read, "local.read.join"), (mutation, "local.mutation.join")] {
                let error = result.err().ok_or("worker panic was reported as success")?;
                assert!(
                    matches!(&error, VfsError::WorkerFailure { op, .. } if *op == stage),
                    "worker stage mismatch for {stage}: {error:?}"
                );
                assert_eq!(error.code(), "vfs.worker");
                let join = std::error::Error::source(&error)
                    .and_then(|source| source.downcast_ref::<tokio::task::JoinError>())
                    .ok_or("missing typed join cause")?;
                assert!(join.is_panic(), "worker {stage} must preserve a panic");
            }
            Ok(())
        }

        #[tokio::test(flavor = "current_thread")]
        async fn synchronous_filesystem_steps_leave_the_runtime_thread()
        -> Result<(), Box<dyn std::error::Error>> {
            let runtime = std::thread::current().id();
            let cx = OpContext::new(hics_fm_core::DirGeneration(1));
            let (file, writer) = run_mutation(cx.child(), |_| {
                let file = tempfile::tempfile().map_err(|e| VfsError::Worker(e.to_string()))?;
                file.set_len(17).map_err(|e| VfsError::Worker(e.to_string()))?;
                Ok((file, std::thread::current().id()))
            })
            .await?;
            let (size, reader) = run(cx, move || {
                let metadata = file.metadata().map_err(|e| VfsError::Worker(e.to_string()))?;
                Ok((metadata.len(), std::thread::current().id()))
            })
            .await?;
            assert_eq!(size, 17);
            assert_ne!(runtime, writer);
            assert_ne!(runtime, reader);
            Ok(())
        }

        #[tokio::test]
        async fn cancellation_while_waiting_for_mutation_slot_never_runs_operation()
        -> Result<(), Box<dyn std::error::Error>> {
            let slots = Arc::new(tokio::sync::Semaphore::new(1));
            let held = slots.clone().acquire_owned().await?;
            let context = OpContext::new(hics_fm_core::DirGeneration(1));
            let cancellation = context.cancellation.clone();
            let ran = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let observed = ran.clone();
            let mut pending = run_mutation_with_slots(context, slots.clone(), move |_| {
                observed.store(true, std::sync::atomic::Ordering::SeqCst);
                Ok(())
            });
            std::future::poll_fn(|cx| {
                assert!(
                    pending.as_mut().poll(cx).is_pending(),
                    "a worker waiting for the only permit must remain pending"
                );
                std::task::Poll::Ready(())
            })
            .await;
            cancellation.cancel();
            assert!(
                matches!(pending.await, Err(VfsError::Cancelled)),
                "cancelling the queued worker must return Cancelled"
            );
            drop(held);
            assert!(
                !ran.load(std::sync::atomic::Ordering::SeqCst),
                "cancelled closure ran after the permit became available"
            );
            assert_eq!(slots.available_permits(), 1);
            Ok(())
        }

        #[tokio::test]
        async fn cancellation_after_commit_does_not_hide_success()
        -> Result<(), Box<dyn std::error::Error>> {
            let context = OpContext::new(hics_fm_core::DirGeneration(1));
            let cancellation = context.cancellation.clone();
            let (committed, observed) = tokio::sync::oneshot::channel();
            let (release, wait) = std::sync::mpsc::channel();
            let request = tokio::spawn(run_mutation_with_slots(
                context,
                Arc::new(tokio::sync::Semaphore::new(1)),
                move |_| {
                    let _ = committed.send(());
                    wait.recv().map_err(|error| VfsError::Worker(error.to_string()))?;
                    Ok(42)
                },
            ));
            observed.await?;
            cancellation.cancel();
            release.send(())?;
            assert_eq!(request.await??, 42);
            Ok(())
        }
    }
}
