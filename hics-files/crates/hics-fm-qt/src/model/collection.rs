use super::*;
/// Bounded one-level listing with exact URIs and getdents type information.
pub(super) async fn list_tree_children(
    uri: &Uri,
    context: OpContext,
    show_hidden: bool,
) -> Result<String, VfsError> {
    let mut options = ListOptions::default();
    options.include_hidden = show_hidden;
    options.stat_all = true;
    options.persistent_identity = true;
    options.allow_missing_metadata = true;
    options.stat_sync = StatSync::Refresh;
    let mounted = hics_fm_vfs::mounts::listing_kind(uri).await.is_some();
    let mut stream = crate::network_runtime::listing(mounted, || {
        LocalBackend.list(uri, options, context.child())
    })?;
    let result = async {
        let mut rows = Vec::new();
        let mut bytes_used = 0_usize;
        let mut complete = false;
        while let Some(batch) = stream.next().await {
            context.copy_step().await?;
            let batch = batch?;
            // Resolve unknown getdents types as ordered sibling batches, never
            // dispatch a separate async request from the row conversion loop.
            let unknown = batch
                .entries
                .iter()
                .filter(|entry| entry.kind == EntryKind::Unknown)
                .map(|entry| {
                    entry.resolve_uri(uri).map_err(|e| VfsError::InvalidInput(e.to_string()))
                })
                .collect::<Result<Vec<_>, _>>()?;
            let mut types = Vec::with_capacity(unknown.len());
            for group in unknown.chunks(1024) {
                let stats = hics_fm_vfs::stat_batch(
                    Arc::new(LocalBackend),
                    group.to_vec(),
                    hics_fm_vfs::Follow::NoFollow,
                    StatSync::Refresh,
                    context.child(),
                    std::num::NonZeroUsize::new(8).unwrap_or(std::num::NonZeroUsize::MIN),
                )
                .await?;
                types.extend(stats.into_iter().map(|stat| stat.kind));
            }
            let mut types = types.into_iter();
            for entry in batch.entries {
                let child =
                    entry.resolve_uri(uri).map_err(|e| VfsError::InvalidInput(e.to_string()))?;
                bytes_used += child.as_str().len();
                if rows.len() >= 100_000 || bytes_used > 16 * 1024 * 1024 {
                    return Err(VfsError::InvalidInput("tree listing budget exceeded".into()));
                }
                let kind = if entry.kind == EntryKind::Unknown {
                    types
                        .next()
                        .ok_or_else(|| VfsError::Worker("incomplete tree metadata".into()))?
                } else {
                    entry.kind
                };
                let snapshot = entry_source_snapshot(uri, &entry).unwrap_or_default();
                bytes_used += snapshot.len();
                if bytes_used > 16 * 1024 * 1024 {
                    return Err(VfsError::InvalidInput("tree snapshot budget exceeded".into()));
                }
                let directory = kind == EntryKind::Directory;
                let data = serde_json::json!({
                    "id": entry.id.0.to_string(),
                    "uri": child.as_str(),
                    "directory": directory,
                    "sourceSnapshot": snapshot,
                    "sizeBytes":entry.size,
                    "otherLinks":hics_fm_core::has_other_links(entry.nlink, directory),
                    "modified":entry.modified.map(|time|time.sec),
                });
                rows.push((directory, entry.name, data));
            }
            if batch.complete {
                complete = true;
                break;
            }
        }
        if !complete {
            return Err(VfsError::InvalidInput("tree listing ended before EOF".into()));
        }
        // getdents order varies across filesystems and refreshes.
        tokio::task::spawn_blocking(move || {
            context.check()?;
            rows.sort_unstable_by(|a, b| {
                b.0.cmp(&a.0)
                    .then_with(|| crate::row::compare_names(a.1.as_bytes(), b.1.as_bytes()))
            });
            context.check()?;
            let rows: Vec<_> = rows.into_iter().map(|(_, _, row)| row).collect();
            serde_json::to_string(&rows).map_err(|e| VfsError::InvalidInput(e.to_string()))
        })
        .await
        .map_err(|e| VfsError::Worker(e.to_string()))?
    }
    .await;
    let closed = stream.close().await.map_err(|e| VfsError::Worker(e.to_string()));
    match result {
        Ok(rows) => {
            closed?;
            Ok(rows)
        },
        Err(error) => Err(error),
    }
}

pub(crate) async fn collect(
    uri: &Uri,
    context: OpContext,
    sort: EntrySort,
    refresh: bool,
    mime_rows: Arc<crate::row::MimeRows>,
) -> Result<Vec<DirEntry>, VfsError> {
    use hics_fm_vfs::mounts::{self, MountIssue, MountedKind};
    context.check()?;
    if uri.is_archive() {
        return collect_once(uri, context, sort, refresh, false, mime_rows).await;
    }
    let Some((kind, id)) = mounts::listing_mount(uri).await else {
        return collect_once(uri, context, sort, refresh, false, mime_rows).await;
    };
    let _visible = mounts::Foreground::start(id);
    let mut child = context.child();
    child.first_byte = std::time::Duration::from_secs(8);
    let now = std::time::Instant::now();
    let limit = now + std::time::Duration::from_secs(30);
    let end = child.deadline.map_or(limit, |deadline| deadline.min(limit));
    child.deadline = Some(end);
    let token = child.cancellation.clone();
    let work = async {
        let result =
            collect_once(uri, child.child(), sort, false, true, Arc::clone(&mime_rows)).await;
        if kind == MountedKind::Nfs
            && matches!(&result,Err(VfsError::Io{source,..}) if source.raw_os_error()==Some(libc::ESTALE))
        {
            mounts::mark(id, Some(MountIssue::Stale));
            mime_rows.write().unwrap_or_else(std::sync::PoisonError::into_inner).clear();
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            let retry = collect_once(uri, child.child(), sort, false, true, mime_rows).await;
            if retry.is_ok() {
                mounts::mark(id, None);
            }
            return retry;
        }
        if kind == MountedKind::Fuse
            && matches!(&result, Err(VfsError::Io{source,..}) if matches!(source.raw_os_error(),Some(libc::ENOTCONN|libc::EIO)))
        {
            mounts::mark(id, Some(MountIssue::Disconnected));
            mime_rows.write().unwrap_or_else(std::sync::PoisonError::into_inner).clear();
        } else if result.is_ok() {
            mounts::mark(id, None);
        }
        result
    };
    tokio::select! {
        _=token.cancelled()=>Err(VfsError::Cancelled),
        _=tokio::time::sleep_until(end.into())=>{token.cancel();Err(VfsError::Timeout)},
        result=work=>result,
    }
}

async fn collect_once(
    uri: &Uri,
    context: OpContext,
    sort: EntrySort,
    refresh: bool,
    mounted: bool,
    mime_rows: Arc<crate::row::MimeRows>,
) -> Result<Vec<DirEntry>, VfsError> {
    let mut options = ListOptions::default();
    options.include_hidden = true;
    // Size and modification-time columns need the metadata for every entry, not only when
    // sorting by one of those fields.
    options.stat_all = true;
    options.persistent_identity = true;
    options.allow_missing_metadata = true;
    options.stat_sync = if refresh { StatSync::Refresh } else { StatSync::Cached };
    let mut stream = if uri.is_archive() {
        hics_fm_backend_archive::ArchiveBackend::default().list(uri, options, context.child())?
    } else {
        crate::network_runtime::listing(mounted, || {
            LocalBackend.list(uri, options, context.child())
        })?
    };
    // A failed batch still owns a producer. Join it just as on EOF.
    let result = async {
        let mut entries = Vec::new();
        let mut first = mounted;
        loop {
            context.check()?;
            let next = if first {
                first = false;
                tokio::time::timeout(hics_fm_vfs::mounts::FIRST_BATCH, stream.next())
                    .await
                    .map_err(|_| VfsError::Timeout)?
            } else {
                stream.next().await
            };
            let batch = next.ok_or(VfsError::Cancelled)??;
            entries.extend(batch.entries);
            if batch.complete {
                return Ok::<_, VfsError>(entries);
            }
        }
    }
    .await;
    let closed = stream.close().await;
    let mut entries = result?;
    closed?;
    context.check()?;
    // Bound concurrent MIME/sniff workers across all cached columns and windows.
    static MIME_WORKERS: std::sync::LazyLock<tokio::sync::Semaphore> =
        std::sync::LazyLock::new(|| tokio::sync::Semaphore::new(8));
    // Slow network MIME reads must not occupy local permits or local workers.
    static REMOTE_MIME: std::sync::LazyLock<tokio::sync::Semaphore> =
        std::sync::LazyLock::new(|| tokio::sync::Semaphore::new(4));
    let workers = if mounted { &REMOTE_MIME } else { &MIME_WORKERS };
    let wait_deadline = async {
        match context.deadline {
            Some(deadline) => tokio::time::sleep_until(deadline.into()).await,
            None => std::future::pending::<()>().await,
        }
    };
    let permit = tokio::select! {
        biased;
        _ = context.cancellation.cancelled() => return Err(VfsError::Cancelled),
        _ = wait_deadline => return Err(VfsError::Timeout),
        permit = workers.acquire() => permit.map_err(|_| VfsError::Cancelled)?,
    };
    let uri = uri.clone();
    crate::network_runtime::listing(mounted, || {
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            context.check()?;
            let values = if uri.is_archive() {
                if let Some(first) = entries.first().and_then(|e| e.archive_names.as_ref()) {
                    let mode = crate::view_store::archive_encoding(&first.key, None);
                    for e in &mut entries {
                        hics_fm_backend_archive::select_encoding(e, mode);
                    }
                }
                for entry in &entries {
                    context.check()?;
                    entry.resolve_uri(&uri).map_err(|e| VfsError::InvalidInput(e.to_string()))?;
                }
                Default::default()
            } else {
                crate::row::collect_mimes(&uri, &entries, &context)?
            };
            crate::row::prepare_groups(
                sort.group,
                &uri,
                &mut entries,
                &context,
                mounted,
                |entry| {
                    let key = entry.resolve_uri(&uri).ok()?;
                    crate::row::group_mime(values.get(key.as_str())?, entry)
                },
            )?;
            entries.sort_by(|a, b| compare_entries(sort, a, b));
            context.check()?;
            let mut cache = mime_rows.write().unwrap_or_else(std::sync::PoisonError::into_inner);
            context.check()?;
            let previous = std::mem::replace(&mut *cache, values);
            drop(cache);
            // Destruction of a large snapshot must not block readers of the next one.
            drop(previous);
            Ok(entries)
        })
    })
    .await
    .map_err(|error| VfsError::InvalidInput(error.to_string()))?
}
