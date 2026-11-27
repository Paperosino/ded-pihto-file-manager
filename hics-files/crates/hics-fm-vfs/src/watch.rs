//! Independent, optional directory observation. Events are hints, never mutation authority.
use crate::{OpContext, PollState, VfsError};
use hics_fm_core::Uri;
use std::{future::Future, pin::Pin};

/// Requested observation depth; unsupported modes must fail explicitly.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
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
pub enum RescanReason {
    /// One or more immediate directory entries or their attributes changed.
    Changed,
    /// The watched directory moved, disappeared or its subscription was removed.
    Invalidated,
}
/// Bounded observation hint. Consumers must reconcile against a new authoritative listing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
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
pub enum WatchMechanism {
    /// Native Linux directory events.
    Inotify,
    /// Adaptive directory metadata checks.
    Polling,
}
/// Lifetime-owned subscription. Dropping it releases native descriptors and budget.
/// Pull-based delivery bounds user-space buffering without a detached producer task.
pub trait WatchSubscription: Send {
    /// Report the current mechanism; observation loss may switch it to polling.
    fn mechanism(&self) -> WatchMechanism;
    /// Update polling activity; native event subscriptions may ignore this.
    fn set_poll_state(&mut self, _state: PollState) {}
    /// Notify user access, including input while the window remains unfocused.
    fn touch(&mut self) {}
    /// Wait for one hint; `None` means the subscription has ended.
    fn next_event(
        &mut self,
    ) -> Pin<Box<dyn Future<Output = Result<Option<WatchEvent>, VfsError>> + Send + '_>>;
}
/// Asynchronous owned subscription registration result.
pub type WatchRegistration =
    Pin<Box<dyn Future<Output = Result<Box<dyn WatchSubscription>, VfsError>> + Send>>;
/// Optional observation capability, separate from file access and namespace mutation.
pub trait Watcher: Send + Sync {
    /// Register before listing; rescan once registration completes to cover startup races.
    fn watch(&self, target: &Uri, mode: WatchMode, context: OpContext) -> WatchRegistration;
}
