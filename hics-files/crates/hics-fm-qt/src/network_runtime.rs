//! The standalone host lends a second executor for the lifetime of the Qt session.
//! Embedders without a separate network runtime keep the original dispatch policy.
use std::sync::Mutex;
use tokio::runtime::{Handle, Runtime};

static NETWORK: Mutex<Option<Handle>> = Mutex::new(None);

struct Binding;
impl Drop for Binding {
    fn drop(&mut self) {
        NETWORK.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take();
    }
}

/// Register the host's network executor until the returned guard is dropped.
/// A second simultaneous registration is rejected.
pub fn bind_network(runtime: &Runtime) -> std::io::Result<impl Drop + use<>> {
    let mut slot = NETWORK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if slot.is_some() {
        return Err(std::io::Error::other("network runtime already bound"));
    }
    *slot = Some(runtime.handle().clone());
    Ok(Binding)
}

pub(crate) fn handle() -> Option<Handle> {
    NETWORK.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
}

/// Only enter around synchronous producer construction. Never carry EnterGuard across await.
pub(crate) fn listing<T>(mounted: bool, start: impl FnOnce() -> T) -> T {
    let remote = if mounted { handle() } else { None };
    let _scope = remote.as_ref().map(Handle::enter);
    start()
}
