//! Congestion feedback is scoped to one connection and traffic class.
//! A dropped future releases admission even while its peer is unresponsive.
use super::Result;
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};
use tokio::sync::{Notify, Semaphore};

use super::link::Link;

static REQUESTS: Semaphore = Semaphore::const_new(64);
pub(super) struct Flow {
    host: Option<std::sync::Arc<crate::admission::HostLease>>,
    state: Mutex<State>,
    changed: Notify,
    max: usize,
}
struct State {
    link: Link,
    active: usize,
    window: usize,
    successes: u8,
    baseline: Option<Duration>,
    epoch: u64,
}
impl State {
    fn feedback(&mut self, max: usize, epoch: u64, delay: Duration, success: bool) {
        // Only one decrease per burst of requests admitted at the old rate.
        if self.epoch != epoch {
            return;
        }
        let slow = self.baseline.is_some_and(|base| {
            delay > base.saturating_mul(3) && delay > base + Duration::from_millis(100)
        });
        if !success || slow {
            self.window = (self.window / 2).max(1);
            self.successes = 0;
            self.epoch = self.epoch.wrapping_add(1);
            return;
        }
        self.baseline = Some(self.baseline.map_or(delay, |d| d.min(delay)));
        self.successes += 1;
        if self.successes == 32 {
            self.window = (self.window + 1).min(max);
            self.successes = 0;
        }
    }
}
struct Active<'a>(&'a Flow, u64);
impl Drop for Active<'_> {
    fn drop(&mut self) {
        self.0.lock().active -= 1;
        self.0.changed.notify_waiters();
    }
}
impl Flow {
    pub(super) fn new(initial: usize, max: usize) -> Self {
        Self {
            host: None,
            state: Mutex::new(State {
                link: Link::default(),
                active: 0,
                window: initial,
                successes: 0,
                baseline: None,
                epoch: 0,
            }),
            max,
            changed: Notify::new(),
        }
    }
    pub(super) fn with_host(mut self, host: &std::sync::Arc<crate::admission::HostLease>) -> Self {
        self.host = Some(host.clone());
        self
    }
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    pub(super) fn current(&self) -> usize {
        let state = self.lock();
        state.link.window(state.window)
    }
    pub(super) fn link(&self) -> Link {
        self.lock().link
    }
    pub(super) fn set_link(&self, link: Link) {
        self.lock().link = link;
        self.changed.notify_waiters();
    }
    async fn enter(&self) -> Active<'_> {
        loop {
            let changed = self.changed.notified();
            {
                let mut s = self.lock();
                if s.active < s.link.window(s.window) {
                    s.active += 1;
                    return Active(self, s.epoch);
                }
            }
            changed.await;
        }
    }
    /// # Errors: returns an error when the operation fails.
    pub(super) async fn run<T>(&self, request: impl Future<Output = Result<T>>) -> Result<T> {
        let active = self.enter().await;
        let _host = if let Some(host) = &self.host { Some(host.range().await?) } else { None };
        let _process = REQUESTS.acquire().await.map_err(|_| crate::StorageError::Unavailable)?;
        let start = Instant::now();
        let result = request.await;
        if result.is_ok()
            || matches!(
                &result,
                Err(crate::StorageError::Connection
                    | crate::StorageError::Timeout
                    | crate::StorageError::Transfer)
            )
        {
            self.lock().feedback(self.max, active.1, start.elapsed(), result.is_ok());
        }
        crate::metrics::window(self.current());
        result
    }
}

#[cfg(all(test, feature = "network-acceptance"))]
#[path = "../../../../tests/network/netem.rs"]
mod netem;

impl Flow {
    /// # Errors: returns an error when the operation fails.
    /// At most four HTTP range requests per host. Ordered delivery
    /// bounds memory even if the first range is delayed.
    pub(super) async fn ranges<F, R, W>(
        &self,
        start: &mut u64,
        size: u64,
        step: u64,
        output: &mut W,
        fetch: F,
    ) -> Result<()>
    where
        F: Fn(std::ops::Range<u64>) -> R,
        R: Future<Output = Result<Vec<u8>>>,
        W: tokio::io::AsyncWrite + Unpin,
    {
        use futures::{TryStreamExt, stream::FuturesOrdered};
        use tokio::io::AsyncWriteExt;
        let mut pending = FuturesOrdered::new();
        let mut next = *start;
        while *start < size {
            while next < size && pending.len() < self.current().min(4) {
                let end = next.saturating_add(step).min(size);
                pending.push_back(self.run(fetch(next..end)));
                next = end;
            }
            let data = pending.try_next().await?.ok_or(crate::StorageError::Connection)?;
            if data.len() as u64 != step.min(size - *start) {
                return Err(crate::StorageError::Changed);
            }
            output.write_all(&data).await.map_err(|_| crate::StorageError::Local)?;
            *start += data.len() as u64;
            crate::progress::record(*start, Some(size));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adaptive_windows_are_bounded_and_cancellation_releases_slots() -> std::io::Result<()> {
        tokio::runtime::Builder::new_current_thread().build()?.block_on(async {
            for (start, cap) in [(4, 8), (4, 16), (32, 64)] {
                let f = Flow::new(start, cap);
                for _ in 0..32 * cap {
                    f.lock().feedback(cap, 0, Duration::from_millis(5), true);
                }
                assert_eq!(f.current(), cap);
                for _ in 0..cap {
                    f.lock().feedback(cap, 0, Duration::from_millis(205), true);
                }
                assert_eq!(f.current(), cap / 2);
                let _ = f.run(async { Err::<(), _>(crate::StorageError::Timeout) }).await;
                assert_eq!(f.current(), cap / 4);
                let pending = f.run(std::future::pending::<Result<()>>());
                use futures::FutureExt;
                assert!(
                    pending.now_or_never().is_none(),
                    "pending transfer completed without any readiness event"
                );
                assert_eq!(f.lock().active, 0);
            }
        });
        Ok(())
    }
}
