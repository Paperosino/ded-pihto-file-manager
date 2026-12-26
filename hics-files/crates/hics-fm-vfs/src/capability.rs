//! Static operation limits shared by URI backends and session-bound clients.
//! A positive answer never replaces a mount check or an authorization decision.
use crate::{Capability, VfsBackend};

/// A provider need not own a URI scheme (e.g. a mount addressed by a private bus ID).
pub trait Provider: Send + Sync {
    /// Operations implemented by this adapter, without provider permission hints.
    fn capabilities(&self) -> &'static [Capability];
}

impl<T: VfsBackend + ?Sized> Provider for T {
    fn capabilities(&self) -> &'static [Capability] {
        VfsBackend::capabilities(self)
    }
}

/// Query one operation without constructing a request or contacting the provider.
#[must_use]
pub fn supports(provider: &(impl Provider + ?Sized), operation: Capability) -> bool {
    provider.capabilities().contains(&operation)
}
