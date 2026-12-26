//! Paste as symbolic links. Only private literal link templates live outside
//! the engine. Publication, no-replace, destination guards and Undo stay in run_batch.
use super::*;
use std::os::unix::ffi::OsStrExt;

async fn prepare(
    sources: &[Source],
    context: &OpContext,
) -> Result<(tempfile::TempDir, Vec<Source>), String> {
    let originals = sources.to_vec();
    let cancel = context.cancellation.clone();
    let (guard, paths) = tokio::task::spawn_blocking(move || -> std::io::Result<_> {
        let guard = tempfile::Builder::new().prefix("hics-links-").tempdir()?;
        let mut paths = Vec::new();
        for (index, source) in originals.iter().enumerate() {
            if cancel.is_cancelled() {
                return Err(std::io::ErrorKind::Interrupted.into());
            }
            let path = std::path::Path::new(std::ffi::OsStr::from_bytes(source.uri.local_bytes()));
            let name = path.file_name().ok_or(std::io::ErrorKind::InvalidInput)?;
            let dir = guard.path().join(index.to_string());
            std::fs::create_dir(&dir)?;
            let link = dir.join(name);
            std::os::unix::fs::symlink(path, &link)?;
            paths.push(link);
        }
        Ok((guard, paths))
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;
    let mut links = Vec::new();
    for (path, source) in paths.iter().zip(sources) {
        let actual = LocalBackend
            .stat(&source.uri, Follow::NoFollow, StatSync::Refresh, context.child())
            .await
            .map_err(|e| e.to_string())?;
        if !source
            .expected
            .zip(actual.local_identity)
            .is_some_and(|(a, b)| a.matches_observation(b))
        {
            return Err(crate::model::message("copy_source_identity", &[]).to_string());
        }
        let uri =
            Uri::from_absolute_bytes(path.as_os_str().as_bytes()).map_err(|e| e.to_string())?;
        let meta = LocalBackend
            .stat(&uri, Follow::NoFollow, StatSync::Refresh, context.child())
            .await
            .map_err(|e| e.to_string())?;
        links.push(Source { uri, expected: meta.local_identity });
    }
    Ok((guard, links))
}

pub(super) async fn run(
    engine: &OperationEngine,
    sources: Vec<Source>,
    target: Uri,
    context: OpContext,
    batch: BatchOptions,
    progress: &mut impl FnMut(&Report),
) -> Report {
    let batch = BatchOptions { symbolic_links: true, hardlinks: false, ..batch };
    let (guard, links) = match prepare(&sources, &context).await {
        Ok(pair) => pair,
        Err(error) => {
            return Report { symbolic_links: true, total: sources.len(), ..Report::failure(error) };
        },
    };
    let names: BTreeMap<_, _> =
        links.iter().zip(&sources).map(|(a, b)| (a.uri.to_string(), b.uri.to_string())).collect();
    let mut report =
        run_batch(engine, &LocalBackend, links, target, context, batch, progress).await;
    for row in &mut report.rows {
        if let Some(original) =
            row.get("uri").and_then(|v| v.as_str()).and_then(|uri| names.get(uri))
        {
            if let Some(uri) = row.get_mut("uri") {
                *uri = json!(original);
            }
        }
    }
    tokio::task::spawn_blocking(move || drop(guard)).await.ok();
    report
}
