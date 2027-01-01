//! collection module for model.
use super::*;

static MIME_WORKERS: std::sync::LazyLock<tokio::sync::Semaphore> =
    std::sync::LazyLock::new(|| tokio::sync::Semaphore::new(8));

/// Do not hold a permit during Qt backpressure. Only the acknowledged prefix
/// plus one pending batch may have descriptions ready for this generation.
pub(super) async fn describe_batch(
    uri: Uri,
    batch: Vec<DirEntry>,
    context: OpContext,
    cache: Arc<crate::row::MimeRows>,
) -> Result<Vec<DirEntry>, VfsError> {
    let permit = tokio::select! {
        biased;
        _ = context.cancellation.cancelled() => return Err(VfsError::Cancelled),
        result = MIME_WORKERS.acquire() => result.map_err(|_| VfsError::Cancelled)?,
    };
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        context.check()?;
        if uri.is_virtual() {
            return Ok(batch);
        }
        let values = crate::row::collect_mimes(&uri, &batch, &context)?;
        let mut rows = cache.write().unwrap_or_else(std::sync::PoisonError::into_inner);
        context.check()?;
        rows.extend(values);
        Ok(batch)
    })
    .await
    .map_err(|e| VfsError::worker_failure("qt.listing.join", e))?
}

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
        .map_err(|e| VfsError::worker_failure("qt.listing.join", e))?
    }
    .await;
    let closed = stream.close().await.map_err(|e| VfsError::worker_failure("qt.listing.join", e));
    match result {
        Ok(rows) => {
            closed?;
            Ok(rows)
        },
        Err(error) => Err(error),
    }
}

pub(super) async fn listing_mount(uri: &Uri) -> Option<(hics_fm_vfs::mounts::MountedKind, u64)> {
    if uri.is_virtual() { None } else { hics_fm_vfs::mounts::listing_mount(uri).await }
}

pub(crate) async fn collect(
    uri: &Uri,
    context: OpContext,
    sort: EntrySort,
    refresh: bool,
    mime_rows: Arc<crate::row::MimeRows>,
) -> Result<Vec<DirEntry>, VfsError> {
    context.check()?;
    let mount = listing_mount(uri).await;
    collect_routed(uri, context, sort, refresh, mime_rows, mount).await
}

async fn collect_routed(
    uri: &Uri,
    context: OpContext,
    sort: EntrySort,
    refresh: bool,
    mime_rows: Arc<crate::row::MimeRows>,
    mount: Option<(hics_fm_vfs::mounts::MountedKind, u64)>,
) -> Result<Vec<DirEntry>, VfsError> {
    use hics_fm_vfs::mounts::{self, MountIssue, MountedKind};
    let Some((kind, id)) = mount else {
        return collect_once(uri, context, sort, refresh, false, mime_rows, None).await;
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
            collect_once(uri, child.child(), sort, false, true, Arc::clone(&mime_rows), None).await;
        if kind == MountedKind::Nfs
            && matches!(&result,Err(VfsError::Io{source,..}) if source.raw_os_error()==Some(libc::ESTALE))
        {
            mounts::mark(id, Some(MountIssue::Stale));
            mime_rows.write().unwrap_or_else(std::sync::PoisonError::into_inner).clear();
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            let retry = collect_once(uri, child.child(), sort, false, true, mime_rows, None).await;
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

/// Avoid provisional sort keys and never downgrade refreshes, archives or mounts.
pub(super) async fn initial(
    uri: &Uri,
    context: OpContext,
    sort: EntrySort,
    show_hidden: bool,
    retry: bool,
    mount: Option<(hics_fm_vfs::mounts::MountedKind, u64)>,
    mimes: Arc<crate::row::MimeRows>,
) -> Result<(Vec<DirEntry>, bool, bool), VfsError> {
    context.check()?;
    if retry || uri.is_virtual() || sort.group != 0 || mount.is_some() {
        return collect_routed(uri, context, sort, retry, mimes, mount)
            .await
            .map(|rows| (rows, false, false));
    }
    let signal = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let entries = collect_once(
        uri,
        context,
        sort,
        false,
        false,
        mimes,
        Some((Arc::clone(&signal), show_hidden)),
    )
    .await?;
    let deferred = signal.load(std::sync::atomic::Ordering::Acquire);
    let batched = entries.len() > 5000 || deferred;
    Ok((entries, deferred, batched))
}

/// Select the first visible names after sorting, including hidden files only
/// when shown. An observation never grants authority for a later mutation.
pub(super) async fn fill_window(
    uri: &Uri,
    entries: &mut Vec<DirEntry>,
    show_hidden: bool,
    context: &OpContext,
) -> Result<(), VfsError> {
    let mut indices = Vec::new();
    let mut targets = Vec::new();
    for (i, entry) in entries.iter().enumerate() {
        context.check()?;
        if !show_hidden && entry.hidden_in_view() {
            continue;
        }
        targets.push(entry.resolve_uri(uri).map_err(|e| VfsError::InvalidInput(e.to_string()))?);
        indices.push(i);
        if targets.len() == 200 {
            break;
        }
    }
    let stats = match targets.as_slice() {
        [] => return Ok(()),
        [one] => vec![
            LocalBackend
                .stat(one, hics_fm_vfs::Follow::NoFollow, StatSync::Cached, context.child())
                .await,
        ],
        _ => {
            LocalBackend
                .stat_siblings(&targets, StatSync::Cached, 128, context.child())
                .ok_or_else(|| VfsError::Worker("invalid metadata window".into()))?
                .await?
        },
    };
    context.check()?;
    if stats.len() != indices.len() {
        return Err(VfsError::Worker("missing window observation".into()));
    }
    let mut vanished = Vec::new();
    for (index, stat) in indices.into_iter().zip(stats) {
        match stat {
            Ok(meta) => entries
                .get_mut(index)
                .ok_or_else(|| VfsError::InvalidInput("invalid observation slot".into()))?
                .apply_observation(&meta),
            Err(VfsError::NotFound { .. }) => vanished.push(index),
            Err(VfsError::PermissionDenied { .. }) => {},
            Err(error) => return Err(error),
        }
    }
    if !vanished.is_empty() {
        let mut i = 0;
        entries.retain(|_| {
            let keep = vanished.binary_search(&i).is_err();
            i += 1;
            keep
        });
    }
    Ok(())
}

async fn collect_once(
    uri: &Uri,
    context: OpContext,
    sort: EntrySort,
    refresh: bool,
    mounted: bool,
    mime_rows: Arc<crate::row::MimeRows>,
    deferred: Option<(Arc<std::sync::atomic::AtomicBool>, bool)>,
) -> Result<Vec<DirEntry>, VfsError> {
    let mut options = ListOptions::default();
    options.include_hidden = true;
    if sort.field == hics_fm_core::SortField::Name && sort.secondary.is_none() {
        options.defer_large_view = deferred.as_ref().map(|(signal, _)| Arc::clone(signal));
    }
    options.stat_all = true;
    options.persistent_identity = true;
    options.allow_missing_metadata = true;
    options.stat_sync = if refresh { StatSync::Refresh } else { StatSync::Cached };
    let mut stream = if uri.is_archive() {
        hics_fm_backend_archive::ArchiveBackend::default().list(uri, options, context.child())?
    } else if uri.is_search() {
        let profile = crate::qt_profile::current()
            .ok_or_else(|| VfsError::InvalidInput("missing search profile".into()))?;
        hics_fm_search::SearchBackend::with_paths(profile.search.clone()).list(
            uri,
            options,
            context.child(),
        )?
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
    if !mounted
        && uri.is_local()
        && entries.iter().any(|entry| {
            entry.name.as_bytes() == b".hidden"
                && matches!(entry.kind, EntryKind::File | EntryKind::Unknown)
        })
    {
        let names = hidden::local_names(uri, &context).await;
        context.check()?;
        for entry in &mut entries {
            entry.view_hidden = names.contains(entry.name.as_bytes());
        }
    }
    // Bound concurrent MIME/sniff workers across all cached columns and windows.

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
    // The MIME cache key contains identity, size and timestamps. Populate
    // the initial window before fingerprinting it, never on the GUI thread.
    let batch_mime = deferred.is_some() && entries.len() > 5000;
    let window = deferred.filter(|(flag, _)| flag.load(std::sync::atomic::Ordering::Acquire));
    let presorted = window.is_some();
    if let Some((_, show_hidden)) = window {
        let task = context.child();
        entries = tokio::task::spawn_blocking(move || {
            task.check()?;
            entries.sort_unstable_by(|a, b| compare_entries(sort, a, b));
            task.check()?;
            Ok::<_, VfsError>(entries)
        })
        .await
        .map_err(|e| VfsError::worker_failure("qt.listing.join", e))??;
        fill_window(uri, &mut entries, show_hidden, &context).await?;
    }
    let uri = uri.clone();
    crate::network_runtime::listing(mounted, || {
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            context.check()?;
            // Groups that depend on MIME never take this path. Sorting uses
            // complete keys and ends with the unique entry ID.
            let values = if batch_mime || presorted {
                Default::default()
            } else if uri.is_virtual() {
                if uri.is_archive()
                    && let Some(first) = entries.first().and_then(|e| e.archive_names.as_ref())
                {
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
                    crate::row::cached_mime_at(key.as_str(), entry, &values)
                        .map(std::borrow::Cow::Borrowed)
                },
            )?;
            if batch_mime && !presorted {
                entries.sort_unstable_by(|a, b| compare_entries(sort, a, b));
            } else if !presorted {
                entries.sort_by(|a, b| compare_entries(sort, a, b));
            }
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

pub(super) fn listing_failure_kind(error: &VfsError) -> &'static str {
    match error {
        VfsError::Unsupported { op: "read_rar" | "solid_over_limit", scheme: "archive" } => {
            "archiveLimit"
        },
        VfsError::Timeout => "timeout",
        VfsError::Io { source, .. } if source.raw_os_error() == Some(libc::ESTALE) => "stale",
        VfsError::Io { source, .. } if source.raw_os_error() == Some(libc::ENOTCONN) => {
            "disconnected"
        },
        VfsError::NotFound { .. } => "missing",
        VfsError::PermissionDenied { .. } => "denied",
        _ => "other",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn tree_sources_distinguish_replacement_and_cancelled_listing()
    -> Result<(), Box<dyn std::error::Error>> {
        use std::os::unix::ffi::OsStrExt;
        let root = tempfile::tempdir()?;
        std::fs::write(root.path().join("source"), b"before")?;
        let uri = Uri::from_absolute_bytes(root.path().as_os_str().as_bytes())?;
        let before: Vec<serde_json::Value> = serde_json::from_str(
            &list_tree_children(&uri, OpContext::new(DirGeneration(1)), true).await?,
        )?;
        let expected =
            crate::copy_sources::decode(before[0]["sourceSnapshot"].as_str().ok_or("snapshot")?)?;
        std::fs::write(root.path().join("replacement"), b"after")?;
        std::fs::rename(root.path().join("replacement"), root.path().join("source"))?;
        let after: Vec<serde_json::Value> = serde_json::from_str(
            &list_tree_children(&uri, OpContext::new(DirGeneration(2)), true).await?,
        )?;
        let observed =
            crate::copy_sources::decode(after[0]["sourceSnapshot"].as_str().ok_or("snapshot")?)?;
        assert_eq!(expected[0].uri, observed[0].uri);
        assert!(
            !expected[0]
                .expected
                .ok_or("expected identity")?
                .matches_observation(observed[0].expected.ok_or("observed identity")?),
            "replacement matched the captured Tree identity at {uri:?}"
        );
        let context = OpContext::new(DirGeneration(3));
        context.cancellation.cancel();
        assert!(
            list_tree_children(&uri, context, true).await.is_err(),
            "cancelled listing returned a usable snapshot for {uri:?}"
        );
        assert_eq!(std::fs::read(root.path().join("source"))?, b"after");
        Ok(())
    }
    #[tokio::test]
    async fn listing_transports_types_and_raw_names_without_following_symlinks()
    -> Result<(), Box<dyn std::error::Error>> {
        use std::os::unix::{ffi::OsStrExt, fs::symlink};
        let root = tempfile::tempdir()?;
        let raw = root.path().join(std::ffi::OsStr::from_bytes(b"nested-\xff\n"));
        std::fs::create_dir(&raw)?;
        std::fs::write(root.path().join(".hidden"), b"private")?;
        symlink(&raw, root.path().join("link"))?;
        let uri = Uri::from_absolute_bytes(root.path().as_os_str().as_bytes())?;
        let rows: Vec<serde_json::Value> = serde_json::from_str(
            &list_tree_children(&uri, OpContext::new(DirGeneration(42)), false).await?,
        )?;
        assert_eq!(rows.len(), 2);
        for row in &rows {
            let captured = crate::copy_sources::decode(
                row.get("sourceSnapshot").and_then(|v| v.as_str()).ok_or("snapshot missing")?,
            )?;
            assert_eq!(captured.len(), 1);
            assert!(
                captured[0].expected.is_some(),
                "Tree selection lost the first captured identity"
            );
            assert_eq!(Some(captured[0].uri.as_str()), row.get("uri").and_then(|v| v.as_str()));
        }
        let nested = rows.iter().find(|r| r["directory"] == true).ok_or("directory type lost")?;
        let child = Uri::parse(nested.get("uri").and_then(|v| v.as_str()).ok_or("URI")?)?;
        assert_eq!(child.local_bytes(), raw.as_os_str().as_bytes());
        assert!(
            rows.iter().any(|r| r["directory"] == false
                && r.get("uri").and_then(|v| v.as_str()).is_some_and(|u| u.ends_with("/link"))),
            "symlink missing or classified as a directory: {rows:?}"
        );
        let shown: Vec<serde_json::Value> = serde_json::from_str(
            &list_tree_children(&uri, OpContext::new(DirGeneration(43)), true).await?,
        )?;
        assert_eq!(shown.len(), 3);
        Ok(())
    }

    #[test]
    fn stale_listing_offers_retry_instead_of_missing_folder()
    -> Result<(), Box<dyn std::error::Error>> {
        let uri = Uri::from_absolute_bytes(b"/mnt/export")?;
        for (errno, issue) in [
            (libc::ESTALE, "stale"),
            (libc::ENOENT, "missing"),
            (libc::ENOTCONN, "disconnected"),
            (libc::EACCES, "denied"),
            (libc::EIO, "other"),
        ] {
            let error = VfsError::from_io(std::io::Error::from_raw_os_error(errno), &uri);
            assert_eq!(
                listing_failure_kind(&error),
                issue,
                "listing {uri:?}, errno {errno}: {error:?}"
            );
        }
        Ok(())
    }
}
