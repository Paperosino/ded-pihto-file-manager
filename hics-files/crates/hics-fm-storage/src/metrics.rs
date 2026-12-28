//! Opt-in structured samples. Only a closed vocabulary of labels crosses the
//! export boundary. Each operation owns its samples, including cancellation.
use crate::{Result, Value, json};
use std::{
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

static ENABLED: LazyLock<bool> = LazyLock::new(|| {
    std::env::var_os("HICS_FM_NET_TRACE").as_deref() == Some(std::ffi::OsStr::new("1"))
});
static OUTPUT: LazyLock<mpsc::SyncSender<Value>> = LazyLock::new(|| {
    let (tx, rx) = mpsc::sync_channel::<Value>(256);
    std::thread::spawn(move || {
        use std::io::Write;
        for value in rx {
            if std::io::stderr()
                .lock()
                .write_all(format!("NET_METRIC {value}\n").as_bytes())
                .is_err()
            {
                break;
            }
        }
    });
    tx
});
const SCHEMES: [&str; 10] =
    ["sftp", "smb", "ftp", "ftps", "davs", "s3", "mtp", "nfs", "fuse", "other"];
static ACTIVE: [AtomicUsize; SCHEMES.len()] = [const { AtomicUsize::new(0) }; SCHEMES.len()];
#[derive(Default)]
struct Counts {
    bytes: u64,
    retries: u32,
    window: Option<usize>,
}
#[derive(Clone, Default)]
// LOCK: Cloned probes update counters together and take a coherent sample.
pub(crate) struct Sample(Arc<Mutex<Counts>>);
tokio::task_local! {static CURRENT:Sample;}
struct Operation {
    counter: &'static AtomicUsize,
    scheme: &'static str,
    op: &'static str,
    start: Instant,
    max_poll: Duration,
    sample: Sample,
    result: Option<&'static str>,
    rows: Option<usize>,
    connection: Option<String>,
}

/// Scope the native operation, never passing addresses or application data to the sink.
pub struct Scope(Option<(usize, &'static str, Option<String>)>);
impl Sample {
    pub(crate) fn current() -> Option<Self> {
        CURRENT.try_with(Clone::clone).ok()
    }
    pub(crate) fn bytes(&self, n: u64) {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).bytes = n;
    }
}
impl Operation {
    fn row(&self, active: usize) -> Value {
        let data = self.sample.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let Value::Object(mut row) = json!({"scheme":self.scheme,"op":self.op,"net_inflight":active,
            "net_op_duration_us":self.start.elapsed().as_micros(),"net_poll_max_us":self.max_poll.as_micros()})
        else {
            return Value::Null;
        };
        if let Some(error) = self.result {
            row.insert("net_errors".into(), json!(1));
            row.insert("kind".into(), json!(kind(error)));
        }
        if let Some(n) = self.rows {
            row.insert("net_list_batches".into(), json!(n));
        }
        if let Some(window) = data.window {
            row.insert("net_cwnd".into(), json!(window));
            row.insert("connection".into(), json!(self.connection));
        }
        if data.retries > 0 {
            row.insert("net_reconnects".into(), json!(data.retries));
            row.insert("reason".into(), json!("transfer"));
        }
        if matches!(self.op, "upload" | "download" | "replace") {
            row.insert("net_bytes".into(), json!(data.bytes));
            row.insert("dir".into(), json!(if self.op == "download" { "in" } else { "out" }));
        }
        Value::Object(row)
    }
}
impl Drop for Operation {
    fn drop(&mut self) {
        let remaining = self.counter.fetch_sub(1, Ordering::Relaxed) - 1;
        emit(self.row(remaining));
    }
}
impl Scope {
    /// Capture only protocol, operation class and opaque connection identity.
    pub fn new(location: &str, op: &str, browser: Option<&crate::native::Browser>) -> Self {
        if !*ENABLED {
            return Self(None);
        }
        let op = match op {
            "open" => "open",
            "list" => "list",
            "download" => "download",
            "upload" => "upload",
            "replace" => "replace",
            "delete" => "delete",
            "rename" => "rename",
            "copy" => "copy",
            "bridge" => "bridge",
            "external" => "external",
            _ => "other",
        };
        Self(Some((scheme(location), op, browser.map(crate::native::Browser::metric_id))))
    }
    /// # Errors: returns an error when the operation fails.
    /// Track completion, failure or cancellation.
    pub async fn observe(self, work: impl Future<Output = Result<Value>>) -> Result<Value> {
        let Some((index, op, connection)) = self.0 else {
            return work.await;
        };
        let Some((counter, &scheme)) = ACTIVE.get(index).zip(SCHEMES.get(index)) else {
            return work.await;
        };
        let active = counter.fetch_add(1, Ordering::Relaxed) + 1;
        let mut guard = Operation {
            counter,
            scheme,
            op,
            start: Instant::now(),
            max_poll: Duration::ZERO,
            sample: Sample::default(),
            result: Some("cancelled"),
            rows: None,
            connection,
        };
        emit(json!({"scheme":scheme,"op":op,"net_inflight":active}));
        // Count synchronous work within a poll, excluding suspension between polls.
        let scoped = CURRENT.scope(guard.sample.clone(), work);
        tokio::pin!(scoped);
        let result = std::future::poll_fn(|cx| {
            let start = Instant::now();
            let result = scoped.as_mut().poll(cx);
            guard.max_poll = guard.max_poll.max(start.elapsed());
            result
        })
        .await;
        guard.result = result.as_ref().err().map(|error| error.code());
        guard.rows = result
            .as_ref()
            .ok()
            .and_then(|v| v.get("items").and_then(Value::as_array))
            .map(Vec::len);
        result
    }
}
/// Monotonic, process-relative timestamps also cover the UI cancellation edge.
pub fn leaving() {
    if *ENABLED {
        emit(json!({"scheme":"other","op":"leave"}));
    }
}
fn emit(mut row: Value) {
    if !*ENABLED {
        return;
    }
    static EPOCH: LazyLock<Instant> = LazyLock::new(Instant::now);
    let Some(fields) = row.as_object_mut() else { return };
    fields.insert("at_us".into(), json!(EPOCH.elapsed().as_micros()));
    // Backpressure from a log reader must not stall transfers.
    let _dropped = OUTPUT.try_send(row);
}
fn scheme(location: &str) -> usize {
    let key = location.split(':').next().unwrap_or_default();
    let key = if key == "https" { "davs" } else { key };
    SCHEMES.iter().position(|s| *s == key).unwrap_or(SCHEMES.len() - 1)
}
fn kind(err: &str) -> &'static str {
    match err {
        "connection" | "offline" | "refused" => "connection",
        "signIn" | "denied" => "access",
        "timeout" => "timeout",
        "cancelled" => "cancelled",
        "locked" | "changed" | "exists" => "conflict",
        _ => "other",
    }
}
pub(crate) fn window(n: usize) {
    let _sample = CURRENT.try_with(|s| {
        s.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).window = Some(n)
    });
}
/// Count a recovery attempt in the current operation only.
pub fn reconnect() {
    let _sample = CURRENT
        .try_with(|s| s.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).retries += 1);
}
pub(crate) fn cache_hit(address: &str) {
    if *ENABLED {
        emit(
            json!({"scheme":SCHEMES.get(scheme(address)).copied().unwrap_or("other"),"offline_cache_hits":1}),
        );
    }
}

#[cfg(all(test, feature = "network-acceptance"))]
#[path = "../../../tests/network/leave.rs"]
mod leave;
#[cfg(feature = "native-sftp")]
pub(crate) fn bridge(read: bool, elapsed: Duration) {
    if *ENABLED {
        emit(
            json!({"scheme":"fuse","op":if read{"read"}else{"stat"},"bridge_ops":1,"bridge_latency_us":elapsed.as_micros()}),
        );
    }
}
/// A folder change takes precedence over a simultaneously ready result.
/// Drop all operation-owned futures before returning control to the model.
pub async fn until_leave<T>(
    token: &tokio_util::sync::CancellationToken,
    work: impl Future<Output = T>,
) -> Option<T> {
    tokio::select! {
        biased;
        _=token.cancelled()=>None,
        result=work=>Some(result),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn scoped_metrics_balance_errors_and_cancellation() {
        let index = scheme("nfs");
        let scope = || Scope(Some((index, "download", None)));
        let task = scope().observe(async {
            let sample = Sample::current().ok_or(crate::StorageError::Missing)?;
            sample.bytes(8192);
            window(4);
            reconnect();
            let counts = sample.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            assert_eq!((counts.bytes, counts.retries, counts.window), (8192, 1, Some(4)));
            assert_eq!(ACTIVE[index].load(Ordering::Relaxed), 1);
            Err(crate::StorageError::Connection)
        });
        assert_eq!(task.await, Err(crate::StorageError::Connection));
        let mut stalled = Box::pin(scope().observe(std::future::pending()));
        assert!(
            futures::poll!(&mut stalled).is_pending(),
            "stalled transport was unexpectedly ready on first poll"
        );
        drop(stalled);
        assert_eq!(ACTIVE[index].load(Ordering::Relaxed), 0);
        assert_eq!(SCHEMES[scheme("private input")], "other");
        assert_eq!(kind("private input"), "other");
    }
}
