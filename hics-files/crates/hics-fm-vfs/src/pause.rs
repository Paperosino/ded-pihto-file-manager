//! Cooperative pause at safe copy boundaries, with cancellation/deadline wakeups.
use crate::{OpContext, VfsError};
use tokio::sync::watch;

/// Whether a pause is requested or actually acknowledged at a safe boundary.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub enum PauseStatus {
    /// Work may advance.
    #[default]
    Running,
    /// A running syscall/step has not reached a pause boundary yet.
    Requested,
    /// At least one worker is parked at a safe boundary.
    Paused,
}
/// Observable pause state. A parked worker acknowledges only its current safe boundary.
#[derive(Clone, Copy, Debug, Default)]
pub struct PauseObservation {
    requested: bool,
    parked: usize,
}
impl PauseObservation {
    /// Interpret the latest request and parked worker acknowledgement.
    #[must_use]
    pub fn status(self) -> PauseStatus {
        if !self.requested {
            PauseStatus::Running
        } else if self.parked > 0 {
            PauseStatus::Paused
        } else {
            PauseStatus::Requested
        }
    }
}
/// Shared cooperative gate. Waiting never polls or interrupts an in-flight syscall.
#[derive(Debug)]
pub struct CopyPause {
    state: watch::Sender<PauseObservation>,
}
impl Default for CopyPause {
    fn default() -> Self {
        Self { state: watch::channel(PauseObservation::default()).0 }
    }
}
struct Parked<'a>(&'a CopyPause);
impl Drop for Parked<'_> {
    fn drop(&mut self) {
        self.0.state.send_modify(|state| state.parked = state.parked.saturating_sub(1));
    }
}
impl CopyPause {
    /// Request a pause, or wake all parked workers to resume.
    pub fn request(&self, paused: bool) {
        self.state.send_modify(|state| state.requested = paused);
    }
    /// Subscribe to request/acknowledgement changes without polling.
    #[must_use]
    pub fn subscribe(&self) -> watch::Receiver<PauseObservation> {
        self.state.subscribe()
    }
    /// Observe acknowledgement; a request alone is never reported as paused.
    #[must_use]
    pub fn status(&self) -> PauseStatus {
        self.state.borrow().status()
    }
    /// # Errors: returns an error when the operation fails.
    /// Wait asynchronously at a safe boundary. Cancellation/deadline always wake the gate.
    pub async fn wait(&self, context: &OpContext) -> Result<(), VfsError> {
        context.check()?;
        let mut changes = self.state.subscribe();
        if !changes.borrow_and_update().requested {
            return Ok(());
        }
        let mut registered = false;
        self.state.send_modify(|state| {
            if let Some(count) = state.parked.checked_add(1) {
                state.parked = count;
                registered = true;
            }
        });
        if !registered {
            return Err(VfsError::InvalidInput("pause.waiter_limit".into()));
        }
        let _parked = Parked(self);
        loop {
            context.check()?;
            if !changes.borrow_and_update().requested {
                return Ok(());
            }
            tokio::select! {
                biased;
                _ = context.cancellation.cancelled() => return Err(VfsError::Cancelled),
                _ = async { match context.deadline {
                    Some(at) => tokio::time::sleep_until(tokio::time::Instant::from_std(at)).await,
                    None => std::future::pending::<()>().await,
                } } => return Err(VfsError::Timeout),
                result = changes.changed() => result.map_err(|error| VfsError::worker_failure("pause.changed", error))?,
            }
        }
    }
    /// # Errors: returns an error when the operation fails.
    /// Wait only from a backend blocking worker, never from an async or UI thread.
    pub fn blocking_step(&self, context: &OpContext) -> Result<(), VfsError> {
        context.check()?;
        if self.status() == PauseStatus::Running {
            return Ok(());
        }
        let runtime = tokio::runtime::Handle::try_current()
            .map_err(|_| VfsError::InvalidInput("pause.no_runtime".into()))?;
        runtime.block_on(self.wait(context))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use hics_fm_core::DirGeneration;
    use std::{
        future::Future,
        task::Poll,
        time::{Duration, Instant},
    };
    #[tokio::test]
    async fn acknowledgement_resume_and_cancellation_are_distinct()
    -> Result<(), Box<dyn std::error::Error>> {
        let pause = CopyPause::default();
        let context = OpContext::new(DirGeneration(1));
        pause.request(true);
        assert_eq!(pause.status(), PauseStatus::Requested);
        let mut waiting = Box::pin(pause.wait(&context));
        std::future::poll_fn(|cx| {
            assert!(waiting.as_mut().poll(cx).is_pending(), "pause gate immediately ready");
            Poll::Ready(())
        })
        .await;
        assert_eq!(pause.status(), PauseStatus::Paused);
        pause.request(false);
        waiting.await?;
        assert_eq!(pause.status(), PauseStatus::Running);
        pause.request(true);
        let mut waiting = Box::pin(pause.wait(&context));
        std::future::poll_fn(|cx| {
            assert!(waiting.as_mut().poll(cx).is_pending(), "pause gate woke before resume");
            Poll::Ready(())
        })
        .await;
        context.cancellation.cancel();
        assert!(
            matches!(waiting.await, Err(VfsError::Cancelled)),
            "cancelled waiter did not report Cancelled"
        );
        assert_eq!(pause.status(), PauseStatus::Requested);
        Ok(())
    }
    #[tokio::test]
    async fn rapid_resume_repause_and_multiple_waiters_keep_acknowledgement()
    -> Result<(), Box<dyn std::error::Error>> {
        let pause = CopyPause::default();
        let first = OpContext::new(DirGeneration(1));
        let second = OpContext::new(DirGeneration(2));
        pause.request(true);
        let mut a = Box::pin(pause.wait(&first));
        let mut b = Box::pin(pause.wait(&second));
        std::future::poll_fn(|cx| {
            assert!(a.as_mut().poll(cx).is_pending(), "first paused waiter immediately ready");
            assert!(b.as_mut().poll(cx).is_pending(), "second paused waiter immediately ready");
            Poll::Ready(())
        })
        .await;
        first.cancellation.cancel();
        assert!(matches!(a.await, Err(VfsError::Cancelled)), "first waiter ignored cancellation");
        assert_eq!(pause.status(), PauseStatus::Paused);
        pause.request(false);
        pause.request(true);
        std::future::poll_fn(|cx| {
            assert!(b.as_mut().poll(cx).is_pending(), "cancelling first waiter released second");
            Poll::Ready(())
        })
        .await;
        assert_eq!(pause.status(), PauseStatus::Paused);
        pause.request(false);
        b.await?;
        assert_eq!(pause.status(), PauseStatus::Running);
        let changes = pause.subscribe();
        pause.request(true);
        pause.request(false);
        assert_eq!(pause.status(), PauseStatus::Running);
        assert!(changes.has_changed()?, "pause transition lost notification"); // A coalesced short pause remains observable.
        Ok(())
    }
    #[tokio::test(start_paused = true)]
    async fn deadline_and_dropped_waiter_release_acknowledgement() {
        let pause = CopyPause::default();
        let mut context = OpContext::new(DirGeneration(1));
        pause.request(true);
        let mut waiting = Box::pin(pause.wait(&context));
        std::future::poll_fn(|cx| {
            assert!(
                waiting.as_mut().poll(cx).is_pending(),
                "paused operation returned before cancellation"
            );
            Poll::Ready(())
        })
        .await;
        drop(waiting);
        assert_eq!(pause.status(), PauseStatus::Requested);
        context.deadline = Some(Instant::now() + Duration::from_millis(5));
        assert!(
            matches!(pause.wait(&context).await, Err(VfsError::Timeout)),
            "expired pause failed to return Timeout"
        );
        assert_eq!(pause.status(), PauseStatus::Requested);
    }
}
