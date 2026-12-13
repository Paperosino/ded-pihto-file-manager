//! Admission happens before queueing on the worker semaphore. No address is logged.
use super::Result;
use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
};
const PROCESS: usize = 64;
const URI: usize = 3;
#[derive(Default)]
struct Counts {
    total: usize,
    pending: HashMap<String, usize>,
}
static COUNTS: LazyLock<Mutex<Counts>> = LazyLock::new(Mutex::default);
/// A request owns its admission through completion, including cancellation of a blocking worker.
pub struct Admission(String);
impl Admission {
    /// Enforce the per-location and process ceilings together.
    pub fn acquire(location: &str) -> Result<Self> {
        let key = if let Ok(url) = reqwest::Url::parse(location) {
            if (!url.username().is_empty() && super::cloud(location)?.is_none())
                || url.password().is_some()
                || url.query().is_some()
                || url.fragment().is_some()
            {
                return Err("invalid");
            }
            url.as_str().trim_end_matches('/').replacen("davs://", "https://", 1)
        } else {
            location.to_owned()
        };
        let mut c = COUNTS.lock().map_err(|_| "unavailable")?;
        if c.total >= PROCESS || c.pending.get(&key).copied().unwrap_or_default() >= URI {
            return Err("backendUnavailable");
        }
        c.total += 1;
        *c.pending.entry(key.clone()).or_default() += 1;
        Ok(Self(key))
    }
}
impl Drop for Admission {
    fn drop(&mut self) {
        let mut c = COUNTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(n) = c.pending.get_mut(&self.0) {
            *n -= 1;
            if *n == 0 {
                c.pending.remove(&self.0);
            }
            c.total -= 1;
        }
    }
}

// Reserve both control and data capacity for FTP, and room for asynchronous
// recovery/cleanup on the other native transports. Two SFTP sessions at most.
static HOSTS: LazyLock<Mutex<HashMap<String, usize>>> = LazyLock::new(Mutex::default);
pub(crate) struct HostLease(String);
impl HostLease {
    pub(crate) fn reserve(url: &reqwest::Url) -> Result<std::sync::Arc<Self>> {
        let host = url.host_str().ok_or("invalid")?.trim_end_matches('.').to_ascii_lowercase();
        if host.is_empty() {
            return Err("invalid");
        }
        let mut hosts = HOSTS.lock().map_err(|_| "unavailable")?;
        let count = hosts.entry(host.clone()).or_default();
        if *count >= 2 {
            return Err("backendUnavailable");
        }
        *count += 1;
        Ok(std::sync::Arc::new(Self(host)))
    }
}
impl Drop for HostLease {
    fn drop(&mut self) {
        let mut hosts = HOSTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(count) = hosts.get_mut(&self.0) {
            *count -= 1;
            if *count == 0 {
                hosts.remove(&self.0);
            }
        }
    }
}
