//! Bounded labels shared by the streaming backends. Durations are seconds.
use crate::{DirStream, DirectoryBatch, VfsError, WatchMechanism};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

/// Only protocol names can reach the recorder, never a path or authority.
#[derive(Clone, Copy)]
pub enum ListingScheme {
    /// Local directory.
    File,
    /// Container directory.
    Archive,
}

#[derive(Debug)]
struct Span {
    start: Instant,
    id: u64,
    scheme: &'static str,
}

impl ListingScheme {
    /// Include synchronous admission in the measurement, then transfer ownership to the stream.
    pub fn measure(
        self,
        open: impl FnOnce() -> Result<DirStream, VfsError>,
    ) -> Result<DirStream, VfsError> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let mut timer = Listing(Some(Span {
            start: Instant::now(),
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            scheme: match self {
                Self::File => "file",
                Self::Archive => "archive",
            },
        }));
        match open() {
            Ok(mut stream) => {
                stream.listing = timer;
                Ok(stream)
            },
            Err(error) => {
                timer.finish(outcome(&error));
                Err(error)
            },
        }
    }
}

fn outcome(error: &VfsError) -> &'static str {
    match error {
        VfsError::Cancelled => "cancelled",
        VfsError::Timeout => "timeout",
        _ => "error",
    }
}

#[derive(Debug, Default)]
pub(crate) struct Listing(Option<Span>);
impl Listing {
    pub(crate) fn delivered(&mut self, value: Option<&Result<DirectoryBatch, VfsError>>) {
        if self.0.is_none() {
            return;
        }
        match value {
            Some(Ok(batch)) => {
                if let Ok(count) = u32::try_from(batch.entries.len()) {
                    metrics::histogram!("vfs_list_batch_size").record(count);
                }
                if batch.complete {
                    self.finish("ok");
                }
            },
            Some(Err(error)) => self.finish(outcome(error)),
            None => self.finish("incomplete"),
        }
    }

    fn finish(&mut self, result: &'static str) {
        if let Some(span) = self.0.take() {
            let duration = span.start.elapsed().as_secs_f64();
            metrics::histogram!("vfs_list_duration","scheme" => span.scheme).record(duration);
            tracing::debug!(target:"hics_fm_vfs", op_id=span.id, scheme=span.scheme, duration, result, operation="list");
        }
    }
}
impl Drop for Listing {
    fn drop(&mut self) {
        self.finish("cancelled");
    }
}

/// Measure one nonempty metadata batch, including synchronous fallback and early errors.
#[must_use]
pub struct StatBatchTimer(Instant);
impl StatBatchTimer {
    /// Do not count batches for which no metadata was requested.
    pub fn start(entries: usize) -> Option<Self> {
        (entries != 0).then(|| Self(Instant::now()))
    }
}
impl Drop for StatBatchTimer {
    fn drop(&mut self) {
        metrics::histogram!("vfs_statx_batch_duration").record(self.0.elapsed().as_secs_f64());
    }
}

pub(crate) fn event(mechanism: WatchMechanism) {
    let name = match mechanism {
        WatchMechanism::Inotify => "inotify",
        WatchMechanism::Polling => "polling",
    };
    metrics::histogram!("vfs_watcher_events","mechanism"=>name).record(1_u32);
}

pub(crate) fn cache(name: &'static str, hit: bool) {
    metrics::histogram!("vfs_cache_hit_ratio","cache"=>name).record(u32::from(hit));
}
