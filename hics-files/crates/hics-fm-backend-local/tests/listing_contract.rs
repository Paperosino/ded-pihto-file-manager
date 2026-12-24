//! The same admission and terminal semantics on real local and archive directories.
use hics_fm_backend_archive::ArchiveBackend;
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{ListOptions, OpContext, VfsBackend, VfsError};

#[tokio::test]
async fn paired_listing_admission_and_missing_path() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("empty");
    std::fs::create_dir(&root)?;
    let container = dir.path().join("empty.tar");
    std::fs::write(&container, [0u8; 1024])?;
    let local = Uri::from_absolute_bytes(root.as_os_str().as_encoded_bytes())?;
    let archive = Uri::parse(&format!("archive://{}!/", container.display()))?;
    let archive_backend = ArchiveBackend::default();
    let cx = || OpContext::new(DirGeneration(73));
    for (backend, uri) in [(&LocalBackend as &dyn VfsBackend, &local), (&archive_backend, &archive)]
    {
        let mut options = ListOptions::default();
        for size in [255, 4097] {
            options.batch_max = size;
            assert!(
                matches!(backend.list(uri, options.clone(), cx()), Err(VfsError::InvalidInput(_))),
                "accepted batch {size}"
            );
        }
        options.batch_max = 256;
        let mut expired = cx();
        expired.deadline = Some(std::time::Instant::now());
        assert!(
            matches!(backend.list(uri, options.clone(), expired.clone()), Err(VfsError::Timeout)),
            "deadline ignored"
        );
        expired.cancellation.cancel();
        assert!(
            matches!(backend.list(uri, options.clone(), expired), Err(VfsError::Cancelled)),
            "cancellation lost priority"
        );
        let mut stream = backend.list(uri, options, cx())?;
        let batch = stream.next().await.ok_or("empty directory missing terminal batch")??;
        assert_eq!(batch.generation, DirGeneration(73));
        assert!(batch.complete && batch.entries.is_empty(), "incorrect empty EOF");
        assert!(stream.next().await.is_none(), "extra data after terminal batch");
    }
    std::fs::remove_dir(&root)?;
    let mut missing = LocalBackend.list(&local, ListOptions::default(), cx())?;
    assert!(
        matches!(missing.next().await,Some(Err(VfsError::NotFound{uri})) if uri==local),
        "ENOENT lost its URI or type"
    );
    assert!(missing.next().await.is_none(), "missing directory produced false success");
    Ok(())
}

#[tokio::test]
async fn metadata_deferral_is_only_for_explicit_provisional_views()
-> Result<(), Box<dyn std::error::Error>> {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    let dir = tempfile::tempdir()?;
    let uri = Uri::from_absolute_bytes(dir.path().as_os_str().as_encoded_bytes())?;
    for index in 0..5000 {
        std::fs::File::create_new(dir.path().join(index.to_string()))?;
    }
    for (count, presentation, expected) in
        [(5000, true, false), (5001, true, true), (5001, false, false)]
    {
        if expected {
            std::fs::File::create_new(dir.path().join("extra"))?;
        }
        let flag = Arc::new(AtomicBool::new(false));
        let mut options = ListOptions::default();
        options.stat_all = true;
        options.allow_missing_metadata = presentation;
        options.defer_large_view = Some(Arc::clone(&flag));
        let mut stream = LocalBackend.list(&uri, options, OpContext::new(DirGeneration(1)))?;
        let mut total = 0;
        let mut complete = false;
        while let Some(batch) = stream.next().await {
            let batch = batch?;
            assert!(!complete, "data after EOF");
            assert_eq!(flag.load(Ordering::Acquire), expected, "flag not visible before delivery");
            assert!(batch.entries.len() <= 1024, "oversized delivery");
            if !expected {
                assert!(batch.entries.iter().all(|e| e.size == Some(0)), "lost eager observations");
            }
            total += batch.entries.len();
            complete = batch.complete;
        }
        assert!(complete, "missing EOF");
        assert_eq!(total, count);
    }
    Ok(())
}
