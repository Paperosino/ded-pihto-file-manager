//! Real producers and a recorder independent of the VFS instrumentation.
use hics_fm_backend_archive::ArchiveBackend;
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{ListOptions, OpContext, VfsBackend, VfsError, WatchMode, view_cache};
use metrics::{
    Counter, Gauge, Histogram, HistogramFn, Key, KeyName, Metadata, Recorder, SharedString, Unit,
};
use std::{
    fs,
    sync::{Arc, Mutex},
    time::Duration,
};
static SAMPLES: Mutex<Vec<(Key, f64)>> = Mutex::new(Vec::new());

struct Sample(Key);
#[derive(Debug)]
struct Capture;
impl HistogramFn for Sample {
    fn record(&self, n: f64) {
        SAMPLES.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push((self.0.clone(), n));
    }
}
impl Recorder for Capture {
    fn describe_counter(&self, _: KeyName, _: Option<Unit>, _: SharedString) {}
    fn describe_gauge(&self, _: KeyName, _: Option<Unit>, _: SharedString) {}
    fn describe_histogram(&self, _: KeyName, _: Option<Unit>, _: SharedString) {}
    fn register_counter(&self, _: &Key, _: &Metadata<'_>) -> Counter {
        Counter::noop()
    }
    fn register_gauge(&self, _: &Key, _: &Metadata<'_>) -> Gauge {
        Gauge::noop()
    }
    fn register_histogram(&self, k: &Key, _: &Metadata<'_>) -> Histogram {
        Histogram::from_arc(Arc::new(Sample(k.clone())))
    }
}
fn samples(name: &str, labels: &[(&str, &str)]) -> Vec<f64> {
    SAMPLES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .iter()
        .filter(|(k, _)| {
            k.name() == name && k.labels().map(|l| (l.key(), l.value())).eq(labels.iter().copied())
        })
        .map(|(_, n)| *n)
        .collect()
}
fn context() -> OpContext {
    OpContext::new(DirGeneration(1))
}

#[tokio::test(start_paused = true)]
async fn vfs_histograms_cover_real_streams_and_terminal_edges()
-> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    metrics::set_global_recorder(Capture)?;
    let dir = tempfile::tempdir()?;
    let log = dir.path().join("operations.log");
    tracing_subscriber::fmt()
        .without_time()
        .with_max_level(tracing_subscriber::filter::LevelFilter::DEBUG)
        .with_writer(Mutex::new(fs::File::create(&log)?))
        .try_init()?;
    let root = dir.path().join("private-name");
    fs::create_dir(&root)?;
    let uri = Uri::from_absolute_bytes(root.as_os_str().as_encoded_bytes())?;
    for index in 0..257 {
        fs::write(root.join(index.to_string()), b"abc")?;
    }
    let mut options = ListOptions::default();
    options.stat_all = true;
    options.batch_max = 256;
    let mut stream = LocalBackend.list(&uri, options.clone(), context())?;
    let mut rows = Vec::new();
    while let Some(batch) = stream.next().await {
        rows.extend(batch?.entries);
    }
    assert_eq!(rows.len(), 257);
    assert_eq!(samples("vfs_list_batch_size", &[]).iter().sum::<f64>(), 257.);
    assert!(
        samples("vfs_statx_batch_duration", &[]).iter().all(|d| d.is_finite() && *d >= 0.),
        "bad duration"
    );
    assert!(!samples("vfs_statx_batch_duration", &[]).is_empty(), "no metadata sample");
    let file = &[("scheme", "file")];
    assert_eq!(samples("vfs_list_duration", file).len(), 1);
    drop(stream);
    view_cache::invalidate();
    assert!(view_cache::preview(&uri, "name", false, false).is_none(), "unexpected warm cache");
    view_cache::publish(view_cache::generation(), &uri, "name", &rows);
    assert_eq!(view_cache::preview(&uri, "name", false, false).ok_or("lost view")?.len(), 257);
    assert_eq!(samples("vfs_cache_hit_ratio", &[("cache", "listing")]), [0., 1.]);
    assert_eq!(samples("vfs_cache_hit_ratio", &[("cache", "attr")]).len(), 257);
    view_cache::display_space(&uri, LocalBackend.filesystem_space(&uri, context())).await?;
    view_cache::display_space(&uri, async { Err(VfsError::Cancelled) }).await?;
    assert_eq!(samples("vfs_cache_hit_ratio", &[("cache", "space")]), [0., 1.]);
    let mut watch = LocalBackend.observe(&uri, WatchMode::Shallow, context()).await?;
    fs::write(root.join("changed"), b"x")?;
    tokio::time::timeout(Duration::from_secs(6), watch.next_event())
        .await??
        .ok_or("watch ended")?;
    assert_eq!(samples("vfs_watcher_events", &[("mechanism", "inotify")]), [1.]);
    drop(watch);
    let mut poll = LocalBackend
        .observe(&uri, WatchMode::Recursive { depth: 1, max_dirs: 0 }, context())
        .await?;
    fs::create_dir(root.join("child"))?;
    poll.touch();
    tokio::time::timeout(Duration::from_secs(6), poll.next_event()).await??.ok_or("poll ended")?;
    assert_eq!(samples("vfs_watcher_events", &[("mechanism", "polling")]), [1.]);
    let cancelled = context();
    cancelled.cancellation.cancel();
    assert!(
        matches!(LocalBackend.list(&uri, options.clone(), cancelled), Err(VfsError::Cancelled)),
        "cancelled request admitted"
    );
    drop(LocalBackend.list(&uri, options.clone(), context())?);
    options.batch_max = 0;
    assert!(
        matches!(LocalBackend.list(&uri, options, context()), Err(VfsError::InvalidInput(_))),
        "bad batch admitted"
    );
    assert_eq!(samples("vfs_list_duration", file).len(), 4);
    let tar = dir.path().join("private-name.tar");
    fs::write(&tar, [0u8; 1024])?;
    let archive = Uri::parse(&format!("archive://{}!/", tar.display()))?;
    let mut stream = ArchiveBackend::default().list(&archive, ListOptions::default(), context())?;
    let batch = stream.next().await.ok_or("no archive EOF")??;
    assert!(batch.complete && batch.entries.is_empty(), "wrong archive EOF");
    drop(stream);
    assert_eq!(samples("vfs_list_duration", &[("scheme", "archive")]).len(), 1);
    let data = fs::read_to_string(log)?;
    let records: Vec<_> = data.lines().filter(|line| line.contains("operation=\"list\"")).collect();
    assert_eq!(records.len(), 5, "{data}");
    for record in &records {
        for field in ["op_id=", "duration=", "scheme=", "result="] {
            assert!(record.contains(field), "missing {field} in {record}");
        }
        assert!(!record.contains("private-name"), "logged path");
    }
    assert_eq!(records.iter().filter(|s| s.contains("result=\"cancelled\"")).count(), 2);
    Ok(())
}
