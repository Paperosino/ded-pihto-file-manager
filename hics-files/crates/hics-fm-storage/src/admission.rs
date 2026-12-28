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
    /// # Errors: returns an error when the operation fails.
    /// Enforce the per-location and process ceilings together.
    pub fn acquire(location: &str) -> Result<Self> {
        let key = if let Ok(url) = reqwest::Url::parse(location) {
            if (!url.username().is_empty() && super::cloud(location)?.is_none())
                || url.password().is_some()
                || url.query().is_some()
                || url.fragment().is_some()
            {
                return Err(crate::StorageError::Invalid);
            }
            url.as_str().trim_end_matches('/').replacen("davs://", "https://", 1)
        } else {
            let lower = location.to_ascii_lowercase();
            if ["mtp://[", "gphoto2://[", "afc://[", "obex://["]
                .iter()
                .any(|prefix| lower.starts_with(prefix))
            {
                super::address(location)?;
            }
            location.trim_end_matches('/').to_owned()
        };
        let mut c = COUNTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if c.total >= PROCESS || c.pending.get(&key).copied().unwrap_or_default() >= URI {
            return Err(crate::StorageError::BackendUnavailable);
        }
        *c.pending.entry(key.clone()).or_default() += 1;
        c.total += 1;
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
#[derive(Default)]
struct HostCounts {
    ranges: Option<std::sync::Arc<tokio::sync::Semaphore>>,
    sessions: usize,
    #[cfg(feature = "native-sftp")]
    ssh: usize,
}
static HOSTS: LazyLock<Mutex<HashMap<String, HostCounts>>> = LazyLock::new(Mutex::default);
pub(crate) struct HostLease(
    String,
    std::sync::Arc<tokio::sync::Semaphore>,
    tokio::sync::OwnedSemaphorePermit,
    tokio::sync::Semaphore,
);
impl HostLease {
    /// # Errors: returns an error when the operation fails.
    pub(crate) fn reserve(url: &reqwest::Url) -> Result<std::sync::Arc<Self>> {
        let host = url.host_str().ok_or(crate::StorageError::Invalid)?;
        Self::reserve_host(host)
    }
    /// # Errors: returns an error when the operation fails.
    pub(crate) fn reserve_host(host: &str) -> Result<std::sync::Arc<Self>> {
        let host = host.trim_end_matches('.').to_ascii_lowercase();
        if host.is_empty() {
            return Err(crate::StorageError::Invalid);
        }
        let mut hosts = HOSTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let count = hosts.entry(host.clone()).or_default();
        if count.sessions >= 2 {
            return Err(crate::StorageError::BackendUnavailable);
        }
        let ranges =
            count.ranges.get_or_insert_with(|| std::sync::Arc::new(tokio::sync::Semaphore::new(4)));
        // Two guaranteed slots per session (FTP control + passive data,
        // SMB control + writer, or SSH reconnect). A lone HTTP reader may
        // borrow the unused pair until another backend reserves it.
        let reserved = ranges
            .clone()
            .try_acquire_many_owned(2)
            .map_err(|_| crate::StorageError::BackendUnavailable)?;
        count.sessions += 1;
        Ok(std::sync::Arc::new(Self(
            host,
            ranges.clone(),
            reserved,
            tokio::sync::Semaphore::new(2),
        )))
    }
    /// # Errors: returns an error when the operation fails.
    pub(crate) async fn range(&self) -> Result<tokio::sync::SemaphorePermit<'_>> {
        debug_assert_eq!(self.2.num_permits(), 2);
        tokio::select! {
            biased;
            own=self.3.acquire()=>own,
            borrowed=self.1.acquire()=>borrowed,
        }
        .map_err(|_| crate::StorageError::Unavailable)
    }
}
impl Drop for HostLease {
    fn drop(&mut self) {
        let mut hosts = HOSTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(count) = hosts.get_mut(&self.0) {
            count.sessions -= 1;
            if count.sessions == 0 {
                hosts.remove(&self.0);
            }
        }
    }
}

// A recovery attempt can overlap a previously stalled connection. Count the
// SSH transport itself until russh drops its handler, not just Browser objects.
#[cfg(feature = "native-sftp")]
pub(crate) struct SshLease(std::sync::Arc<HostLease>);

#[cfg(feature = "native-sftp")]
impl HostLease {
    /// # Errors: returns an error when the operation fails.
    pub(crate) fn ssh(self: &std::sync::Arc<Self>) -> Result<SshLease> {
        let mut hosts = HOSTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let counts = hosts.get_mut(&self.0).ok_or(crate::StorageError::Unavailable)?;
        if counts.ssh >= 2 {
            return Err(crate::StorageError::BackendUnavailable);
        }
        counts.ssh += 1;
        Ok(SshLease(self.clone()))
    }
}

#[cfg(feature = "native-sftp")]
impl Drop for SshLease {
    fn drop(&mut self) {
        let mut hosts = HOSTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(counts) = hosts.get_mut(&self.0.0) {
            counts.ssh -= 1;
        }
    }
}
