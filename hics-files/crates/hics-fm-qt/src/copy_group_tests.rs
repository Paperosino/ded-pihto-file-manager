//! Regression coverage for grouped preflight fallback.
use super::*;

/// Alternate whole-request failure, malformed reply and per-item failure.
/// The fourth group uses the ordinary sibling implementation.
#[derive(Default)]
struct GroupProbe {
    reject_group: bool,
    sizes: std::sync::Mutex<Vec<usize>>,
    singles: std::sync::Mutex<Vec<Uri>>,
}
impl VfsBackend for GroupProbe {
    fn stat_siblings(
        &self,
        uris: &[Uri],
        sync: StatSync,
        limit: usize,
        context: OpContext,
    ) -> Option<hics_fm_vfs::StatGroup> {
        let mut sizes = self.sizes.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        sizes.push(uris.len());
        let count = uris.len();
        if self.reject_group {
            let uri = uris[0].clone();
            return Some(Box::pin(async move { Err(VfsError::SourceChanged { uri }) }));
        }
        match sizes.len() {
            1 => Some(Box::pin(async {
                Err(VfsError::Unsupported { op: "stat_siblings", scheme: "test" })
            })),
            2 => Some(Box::pin(async { Ok(Vec::new()) })),
            3 => Some(Box::pin(async move {
                Ok((0..count)
                    .map(|_| Err(VfsError::Unsupported { op: "stat", scheme: "test" }))
                    .collect())
            })),
            _ => LocalBackend.stat_siblings(uris, sync, limit, context),
        }
    }
    fn stat(
        &self,
        uri: &Uri,
        follow: Follow,
        sync: StatSync,
        context: OpContext,
    ) -> Pin<
        Box<
            dyn std::future::Future<Output = Result<hics_fm_vfs::StatxLike, VfsError>>
                + Send
                + Sync,
        >,
    > {
        self.singles.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(uri.clone());
        LocalBackend.stat(uri, follow, sync, context)
    }
    fn list(
        &self,
        uri: &Uri,
        options: hics_fm_vfs::ListOptions,
        context: OpContext,
    ) -> Result<hics_fm_vfs::DirStream, VfsError> {
        LocalBackend.list(uri, options, context)
    }
    fn filesystem_space(
        &self,
        uri: &Uri,
        context: OpContext,
    ) -> Pin<
        Box<
            dyn std::future::Future<Output = Result<hics_fm_vfs::FilesystemSpace, VfsError>>
                + Send
                + Sync,
        >,
    > {
        LocalBackend.filesystem_space(uri, context)
    }
}

#[tokio::test]
async fn fallback_keeps_order_conflicts_and_single_publication() -> Result<(), Box<dyn Error>> {
    let temp = tempfile::tempdir()?;
    let target = temp.path().join("target");
    std::fs::create_dir(&target)?;
    let mut inputs = Vec::new();
    for index in 0u8..128 {
        let path = temp.path().join(index.to_string());
        std::fs::write(&path, [index])?;
        inputs.push(uri(&path)?);
    }
    std::fs::write(target.join("96"), b"occupied")?;
    let captured = capture_sources(inputs.clone()).await;
    let engine = engine(temp.path()).await?;
    let probe = GroupProbe::default();
    let mut processed = 0;
    let report = run_batch(
        &engine,
        &probe,
        captured,
        uri(&target)?,
        OpContext::new(DirGeneration(1)),
        BatchOptions::default(),
        &mut |r| {
            assert!(
                r.processed >= processed,
                "progress moved backwards from {processed} to {}",
                r.processed
            );
            processed = r.processed;
        },
    )
    .await;
    assert_eq!(
        *probe.sizes.lock().map_err(|_| "sizes lock")?,
        [64, 32, 16, 16],
        "failed groups must halve the next request, respecting the minimum"
    );
    let single_sources: Vec<_> = probe
        .singles
        .lock()
        .map_err(|_| "singles lock")?
        .iter()
        .filter(|u| inputs.contains(u))
        .cloned()
        .collect();
    assert_eq!(single_sources.len(), 112, "only affected siblings need individual preflight");
    for (i, item) in single_sources.iter().enumerate() {
        assert_eq!(item, &inputs[i], "unexpected fallback source at index {i}");
    }
    assert_eq!(
        (report.processed, report.copied, report.failed),
        (128, 127, 1),
        "only the occupied destination should fail: {}",
        report.error
    );
    for (index, input) in inputs.iter().enumerate() {
        assert_eq!(report.rows[index]["uri"], input.as_str(), "unexpected source at index {index}");
        let bytes = std::fs::read(target.join(index.to_string()))?;
        if index == 96 {
            assert_eq!(bytes, b"occupied", "failed item must not overwrite conflict");
        } else {
            assert_eq!(
                bytes,
                [u8::try_from(index)?],
                "incorrect destination bytes at index {index}"
            );
        }
    }
    assert!(
        engine.recovery_report().await?.pending.is_empty(),
        "fallback left a pending journal operation"
    );
    Ok(())
}

#[tokio::test]
async fn source_swap_is_never_retried_as_a_failed_accelerator() -> Result<(), Box<dyn Error>> {
    let temp = tempfile::tempdir()?;
    let target = temp.path().join("destination");
    std::fs::create_dir(&target)?;
    let mut inputs = Vec::new();
    for file in ["left", "right"] {
        let path = temp.path().join(file);
        std::fs::write(&path, file)?;
        inputs.push(uri(&path)?);
    }
    let engine = engine(temp.path()).await?;
    let probe = GroupProbe { reject_group: true, ..GroupProbe::default() };
    let report = run_batch(
        &engine,
        &probe,
        capture_sources(inputs.clone()).await,
        uri(&target)?,
        OpContext::new(DirGeneration(1)),
        BatchOptions::default(),
        &mut |_| {},
    )
    .await;
    assert_eq!(
        (report.phase, report.processed, report.copied),
        (5, 0, 0),
        "source change must stop publication: {}",
        report.error
    );
    assert_eq!(
        report.error,
        crate::model::message("copy_source_identity", &[]).to_string(),
        "source failure must be explained"
    );
    assert_eq!(
        std::fs::read_dir(&target)?.count(),
        0,
        "unexpected output after source substitution"
    );
    let singles = probe.singles.lock().map_err(|_| "singles lock")?;
    assert!(
        !singles.iter().any(|u| inputs.contains(u)),
        "unexpected retry of failed identity check: {singles:?}"
    );
    Ok(())
}
