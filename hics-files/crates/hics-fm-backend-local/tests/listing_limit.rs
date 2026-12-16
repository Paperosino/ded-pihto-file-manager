//! Dedicated process so no concurrent listing test shares the global budget.
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_vfs::{ListOptions, OpContext, VfsBackend, VfsError};

#[tokio::test]
async fn listing_slots_cover_finished_handles_and_release_on_close()
-> Result<(), Box<dyn std::error::Error>> {
    let folder = tempfile::tempdir()?;
    let uri = Uri::from_absolute_bytes(folder.path().as_os_str().as_encoded_bytes())?;
    let open = || LocalBackend.list(&uri, ListOptions::default(), OpContext::new(DirGeneration(1)));
    let mut streams = Vec::new();
    for _ in 0..64 {
        let mut stream = open()?;
        while let Some(batch) = stream.next().await {
            batch?;
        }
        streams.push(stream);
    }
    assert!(
        matches!(open(), Err(VfsError::BackendUnavailable { scheme, reason: "listing_limit" }) if scheme == "file"),
        "65th live handle must be refused before spawning"
    );
    for stream in streams {
        stream.close().await?;
    }
    open()?.close().await?;
    Ok(())
}
