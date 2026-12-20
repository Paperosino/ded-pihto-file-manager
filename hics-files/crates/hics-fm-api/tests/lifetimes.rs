//! Exercise the facade with a private runtime, filesystem and persistent journal.
use hics_fm_api::FileManager;
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::Uri;
use hics_fm_ops::{Journal, Limits, Mutation, OperationEngine, OperationError};
use hics_fm_search::SearchError;
use hics_fm_vfs::{BackendRegistry, ListOptions, VfsError, WatchMode};
use std::{path::Path, sync::Arc, time::Duration};

type Test = Result<(), Box<dyn std::error::Error>>;

fn uri(p: &Path) -> Result<Uri, hics_fm_core::UriError> {
    Uri::from_absolute_bytes(p.as_os_str().as_encoded_bytes())
}

#[test]
fn independent_sessions_release_resources_and_preserve_commits() -> Test {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("files");
    std::fs::create_dir(&root)?;
    let input = root.join("needle.txt");
    std::fs::write(&input, b"hello")?;
    let log = tmp.path().join("private/history");
    let backend = Arc::new(LocalBackend);
    let mut registry = BackendRegistry::default();
    registry.register("file", "local", 1, backend.clone())?;
    let host = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    let engine = host.block_on(OperationEngine::open(log.clone(), backend, Limits::default()))?;
    let folder = uri(&root)?;
    let cancelled = root.join("cancelled");
    let committed = root.join("committed");
    let manager = FileManager::new(&host, &registry, &engine);
    let mkdir = |p: &Path| -> Result<Mutation, hics_fm_core::UriError> {
        Ok(Mutation::Mkdir { target: uri(p)?, mode: 0o700 })
    };
    // No scheduler is running yet. Dropping this job must prevent admission.
    drop(manager.operate(mkdir(&cancelled)?)?);
    let first = manager.operate(mkdir(&cancelled)?)?;
    first.cancel();
    let mut waiting = Vec::new();
    for _ in 0..62 {
        waiting.push(manager.operate(mkdir(&cancelled)?)?);
    }
    assert!(
        matches!(manager.operate(mkdir(&cancelled)?), Err(OperationError::Busy)),
        "unpolled tasks bypassed admission"
    );
    drop(waiting);
    let mut listing = manager.open_dir(&folder, ListOptions::default())?;
    let mut abandoned = manager.open_dir(&folder, ListOptions::default())?;
    abandoned.cancel();
    host.block_on(async {
        assert!(
            matches!(first.finish().await, Err(OperationError::Backend(VfsError::Cancelled))),
            "cancelled operation was admitted"
        );
        assert!(
            matches!(abandoned.next().await, Some(Err(VfsError::Cancelled))),
            "cancelled listing published data"
        );
        abandoned.close().await?;
        let mut names = Vec::new();
        while let Some(batch) = listing.next().await {
            names.extend(batch?.entries.into_iter().map(|e| e.name.display().into_owned()));
        }
        listing.close().await?;
        assert_eq!(names, ["needle.txt"]);
        assert_eq!(manager.stat(&uri(&input)?).await?.size, Some(5));
        let report = manager.search(&folder, "needle")?.finish().await?;
        let json: serde_json::Value = serde_json::from_str(&report)?;
        assert_eq!(json["rows"][0]["name"], "needle.txt");
        let stopped = manager.search(&folder, "needle")?;
        stopped.cancel();
        assert!(
            matches!(stopped.finish().await, Err(SearchError::Cancelled)),
            "late search result escaped cancellation"
        );
        let mut watch = manager.watch(&folder, WatchMode::Shallow).await?;
        manager.operate(mkdir(&committed)?)?.finish().await?;
        tokio::time::timeout(Duration::from_secs(5), watch.next_event())
            .await?
            .ok_or("watch ended")??;
        watch.cancel();
        watch.cancel();
        assert!(watch.next_event().await.is_none(), "revoked watch returned another event");
        assert!(engine.drain(Duration::from_secs(5)).await, "journal drain timed out");
        Ok::<_, Box<dyn std::error::Error>>(())
    })?;
    drop(manager);
    drop(engine);
    drop(host);
    hics_fm_test_fs::assert_absent!(cancelled, "dropped job modified the namespace");
    assert!(std::fs::symlink_metadata(&committed)?.is_dir(), "successful job was lost");
    let journal = Journal::open_existing(&log, Limits::default())?;
    assert!(!journal.events().is_empty(), "mutation bypassed journal");
    assert_eq!(journal.unresolved().count(), 0);
    Ok(())
}
