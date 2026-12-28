//! Independent, optional directory observation. Events are hints, never mutation authority.
use crate::{OpContext, PollState, VfsError};
use hics_fm_core::Uri;
use std::{future::Future, pin::Pin};

/// Requested observation depth; unsupported modes must fail explicitly.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum WatchMode {
    /// Observe immediate children and the directory itself.
    Shallow,
    /// Only invalidation hints are required.
    DirtyOnly,
    /// Observe descendants within both explicit limits.
    Recursive {
        /// Maximum descendant depth.
        depth: u8,
        /// Maximum subscribed directories.
        max_dirs: u32,
    },
}
/// Why exact events are unavailable and a fresh listing is needed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum RescanReason {
    /// One or more immediate directory entries or their attributes changed.
    Changed,
    /// The watched directory moved, disappeared or its subscription was removed.
    Invalidated,
}
/// Bounded observation hint. Consumers must reconcile against a new authoritative listing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum WatchEvent {
    /// Refresh the subscribed directory.
    Rescan {
        /// Cause of invalidation.
        reason: RescanReason,
    },
    /// The kernel queue lost events; rescan every directory belonging to this instance.
    Overflow,
    /// The subscribed filesystem was unmounted.
    Unmounted,
}
/// Actual mechanism, rather than a requested capability.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum WatchMechanism {
    /// Native Linux directory events.
    Inotify,
    /// Adaptive directory metadata checks.
    Polling,
}
/// Lifetime-owned subscription. Dropping it releases native descriptors and budget.
/// Pull-based delivery bounds user-space buffering without a detached producer task.
/// Boxed futures keep dynamic dispatch object-safe and preserve cancellation
/// across backends without committing callers to a concrete executor.
pub trait WatchSubscription: Send + Sync {
    /// Process-wide diagnostic identity for registered observers.
    fn watch_id(&self) -> Option<u64> {
        None
    }
    /// Directory counts (native, polled) for tree observers.
    fn tree_coverage(&self) -> Option<(usize, usize)> {
        None
    }
    /// Report the current mechanism; observation loss may switch it to polling.
    fn mechanism(&self) -> WatchMechanism;
    /// Update polling activity; native event subscriptions may ignore this.
    fn set_poll_state(&mut self, _state: PollState) {}
    /// Notify user access, including input while the window remains unfocused.
    fn touch(&mut self) {}
    /// Wait for one hint; `None` means the subscription has ended.
    fn next_event(
        &mut self,
    ) -> Pin<Box<dyn Future<Output = Result<Option<WatchEvent>, VfsError>> + Send + Sync + '_>>;
}
/// Asynchronous owned subscription registration result.
pub type WatchRegistration =
    Pin<Box<dyn Future<Output = Result<Box<dyn WatchSubscription>, VfsError>> + Send + Sync>>;
/// Optional observation capability, separate from file access and namespace mutation.
/// Boxed futures keep dynamic dispatch object-safe and preserve cancellation
/// across backends without committing callers to a concrete executor.
pub trait Watcher: Send + Sync {
    /// Register before listing; rescan once registration completes to cover startup races.
    fn watch(&self, target: &Uri, mode: WatchMode, context: OpContext) -> WatchRegistration;
}

/// One lifetime and identity across native and fallback subscriptions.
/// No paths or user-supplied strings are included in diagnostics.
pub struct RegisteredWatch {
    id: u64,
    inner: Box<dyn WatchSubscription>,
    reported: WatchMechanism,
    debug: bool,
}
impl WatchMode {
    /// Recursive watch budget from VFS §9.2. Depth zero covers the root only.
    pub const fn recursive(depth: u8) -> Self {
        Self::Recursive { depth, max_dirs: 2000 }
    }
}

impl RegisteredWatch {
    /// # Errors: returns an error when the operation fails.
    /// Assign a non-recycled ID only after successful registration.
    pub fn new(inner: Box<dyn WatchSubscription>) -> Result<Self, VfsError> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
            .map_err(|_| VfsError::InvalidInput("watch.id_exhausted".into()))?;
        let watch = Self {
            id,
            reported: inner.mechanism(),
            inner,
            debug: std::env::var("HICS_FM_LOG").as_deref() == Ok("debug"),
        };
        watch.report();
        Ok(watch)
    }

    fn report(&self) {
        if self.debug {
            use std::io::Write;
            // Last-resort stderr diagnostic. Do not recurse if the sink is closed.
            writeln!(std::io::stderr().lock(), "watch {}: {:?}", self.id, self.reported).ok();
            if let Some((native, polling)) = self.tree_coverage() {
                // Last-resort stderr diagnostic. Do not recurse if the sink is closed.
                writeln!(
                    std::io::stderr().lock(),
                    "tree {} native={native} polling={polling}",
                    self.id
                )
                .ok();
            }
        }
    }
}

impl WatchSubscription for RegisteredWatch {
    fn watch_id(&self) -> Option<u64> {
        Some(self.id)
    }
    fn mechanism(&self) -> WatchMechanism {
        self.inner.mechanism()
    }
    fn tree_coverage(&self) -> Option<(usize, usize)> {
        self.inner.tree_coverage()
    }
    fn touch(&mut self) {
        self.inner.touch();
    }
    fn set_poll_state(&mut self, state: PollState) {
        self.inner.set_poll_state(state);
    }
    fn next_event(
        &mut self,
    ) -> Pin<Box<dyn Future<Output = Result<Option<WatchEvent>, VfsError>> + Send + Sync + '_>>
    {
        Box::pin(async move {
            let old = self.tree_coverage();
            let event = self.inner.next_event().await;
            if matches!(event, Ok(Some(_))) {
                crate::telemetry::event(self.inner.mechanism());
            }
            if matches!(event, Ok(Some(WatchEvent::Unmounted))) {
                crate::mounts::invalidate();
            } else {
                // Invalidate every alias before the consumer can observe the event.
                crate::view_cache::invalidate();
            }
            let mechanism = self.inner.mechanism();
            if mechanism != self.reported || old != self.tree_coverage() {
                self.reported = mechanism;
                self.report();
            }
            event
        })
    }
}
