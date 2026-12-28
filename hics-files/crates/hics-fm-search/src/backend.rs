//! Read-only VFS view over a saved `.hicsquery` search.
use hics_fm_core::{EntryId, EntryName, Uri};
use hics_fm_vfs::{
    BackendRegistry, Capability, DirEntry, DirStream, DirectoryBatch, EntryKind, Follow,
    ListOptions, OpContext, StatSync, StatxLike, VfsBackend, VfsError, blocking,
};
use std::future::Future;
use std::pin::Pin;

/// Read-only backend presenting a saved query as a virtual directory.
#[derive(Clone, Debug, Default)]
pub struct SearchBackend {
    paths: Option<crate::SearchPaths>,
}

impl SearchBackend {
    /// Scheme served by this backend.
    pub const SCHEME: &'static str = "search";

    /// Build a backend with explicit search roots (tests and embedded hosts).
    #[must_use]
    pub fn with_paths(paths: crate::SearchPaths) -> Self {
        Self { paths: Some(paths) }
    }

    /// # Errors: returns an error when the operation fails.
    /// Register the search backend in a VFS registry.
    pub fn register(self, registry: &mut BackendRegistry) -> Result<(), VfsError> {
        registry.register(Self::SCHEME, "search", 0, std::sync::Arc::new(self))
    }
}

impl VfsBackend for SearchBackend {
    fn capabilities(&self) -> &'static [Capability] {
        &[Capability::Stat, Capability::List]
    }

    fn stat(
        &self,
        uri: &Uri,
        _follow: Follow,
        _sync: StatSync,
        context: OpContext,
    ) -> Pin<Box<dyn Future<Output = Result<StatxLike, VfsError>> + Send + Sync>> {
        let uri = uri.clone();
        Box::pin(async move {
            context.check()?;
            saved_path(&uri)?;
            Ok(root_stat())
        })
    }

    fn list(
        &self,
        uri: &Uri,
        options: ListOptions,
        context: OpContext,
    ) -> Result<DirStream, VfsError> {
        context.check()?;
        if options.expected_directory.is_some() {
            return Err(VfsError::Unsupported { op: "list", scheme: "search" });
        }
        if !(256..=4096).contains(&options.batch_max) {
            return Err(VfsError::InvalidInput("batch_max must be between 256 and 4096".into()));
        }
        let query_path = saved_path(uri)?;
        let uri = uri.clone();
        let configured = self.paths.clone();
        blocking::prepared_dir_stream(
            context,
            move |cx| async move {
                let paths = match configured {
                    Some(paths) => paths,
                    None => crate::SearchPaths::from_environment()
                        .map_err(|error| VfsError::InvalidInput(error.to_string()))?,
                };
                let (path, id) = if query_path.starts_with("/.hics-saved") {
                    let id = crate::saved::saved_id(&uri).ok_or_else(|| {
                        VfsError::InvalidInput("invalid saved search address".into())
                    })?;
                    (paths.config.join("hics-fm/searches.toml"), Some(id))
                } else {
                    (query_path, None)
                };
                let bytes =
                    crate::saved::definition(&path, cx).await.map_err(|error| match error {
                        VfsError::NotFound { .. } if id.is_some() => {
                            VfsError::NotFound { uri: uri.clone() }
                        },
                        other => other,
                    })?;
                Ok((paths, bytes, id, uri))
            },
            move |worker, (paths, bytes, id, uri)| {
                worker.check()?;
                let saved = crate::saved::decode(&bytes, id.as_deref().map(|name| (name, &uri)))?;
                let root_uri =
                    saved.location().map_err(|error| VfsError::InvalidInput(error.to_string()))?;
                let token = worker.cancellation.clone();
                let report = crate::search_with_strategy(
                    &paths,
                    root_uri.as_str(),
                    &saved.query,
                    crate::SearchStrategy::SavedDirectory,
                    || token.is_cancelled(),
                )
                .map_err(|error| match error {
                    crate::SearchError::Cancelled => VfsError::Cancelled,
                    error => VfsError::InvalidInput(error.to_string()),
                })?;
                let parsed: serde_json::Value = serde_json::from_str(&report)
                    .map_err(|error| VfsError::InvalidInput(error.to_string()))?;
                if parsed["rootUnavailable"] == true {
                    return Err(VfsError::NotFound { uri: root_uri });
                }
                let rows =
                    parsed.get("rows").and_then(|value| value.as_array()).into_iter().flatten();
                let mut children = Vec::new();
                let mut next_id = 0u64;
                for row in rows {
                    worker.check()?;
                    let Some(target_text) = row.get("uri").and_then(|value| value.as_str()) else {
                        continue;
                    };
                    let Ok(target) = Uri::parse(target_text) else { continue };
                    let Some(bytes) = target.try_local_bytes() else { continue };
                    let Some(name_bytes) = bytes.rsplit(|byte| *byte == b'/').next() else {
                        continue;
                    };
                    let Ok(name) = EntryName::new(name_bytes.to_vec()) else { continue };
                    if !options.include_hidden && name.is_hidden() {
                        continue;
                    }
                    next_id = next_id
                        .checked_add(1)
                        .ok_or_else(|| VfsError::InvalidInput("entry identity exhausted".into()))?;
                    let directory =
                        row.get("directory").and_then(|value| value.as_bool()).unwrap_or(false);
                    let kind = if directory { EntryKind::Directory } else { EntryKind::File };
                    let mut entry = DirEntry::new(EntryId(next_id), name, kind);
                    entry.uri_override = Some(target);
                    entry.size = row.get("size").and_then(|value| {
                        value.as_str().and_then(|text| text.parse().ok()).or_else(|| value.as_u64())
                    });
                    children.push(entry);
                }
                if children.is_empty() {
                    return Ok(vec![DirectoryBatch::new(worker.generation, Vec::new(), true)]);
                }
                let mut batches = Vec::new();
                let mut pending = children.into_iter().peekable();
                loop {
                    let mut batch = Vec::with_capacity(options.batch_max);
                    for _ in 0..options.batch_max {
                        match pending.next() {
                            Some(entry) => batch.push(entry),
                            None => break,
                        }
                    }
                    let complete = pending.peek().is_none();
                    batches.push(DirectoryBatch::new(worker.generation, batch, complete));
                    if complete {
                        return Ok(batches);
                    }
                }
            },
        )
    }
}

// A cold durable catalog needs several synchronous commits before the first
// VFS batch. Probe only a bounded prefix relative to the already pinned scope.
// The real walk still applies exclusions, verifies identities and handles races.
pub(super) fn small_flat_directory(scope: &crate::Scope) -> bool {
    use rustix::fs::{Dir, FileType, Mode, OFlags, openat};
    let Ok(mut entries) = openat(
        &scope.file,
        ".",
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .and_then(Dir::new) else {
        return false;
    };
    let mut count = 0;
    for entry in &mut entries {
        let Ok(entry) = entry else { return false };
        if matches!(entry.file_name().to_bytes(), b"." | b"..") {
            continue;
        }
        count += 1;
        if count > 64 || entry.file_type() != FileType::RegularFile {
            return false;
        }
    }
    true
}

fn saved_path(uri: &Uri) -> Result<std::path::PathBuf, VfsError> {
    if !uri.is_search() {
        return Err(VfsError::InvalidInput("search URI required".into()));
    }
    use std::os::unix::ffi::OsStringExt;
    let bytes = uri.path_bytes();
    if !bytes.starts_with(b"/") {
        return Err(VfsError::InvalidInput("search query must be absolute".into()));
    }
    Ok(std::path::PathBuf::from(std::ffi::OsString::from_vec(bytes.to_vec())))
}

fn root_stat() -> StatxLike {
    StatxLike {
        mask: 0,
        kind: EntryKind::Directory,
        mode: None,
        nlink: None,
        uid: None,
        gid: None,
        ino: None,
        size: None,
        blocks: None,
        blksize: 0,
        atime: None,
        mtime: None,
        ctime: None,
        btime: None,
        dev: (0, 0),
        rdev: (0, 0),
        mnt_id: None,
        attributes: 0,
        attributes_mask: 0,
        local_identity: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hics_fm_core::{DirGeneration, UriScheme};

    #[test]
    fn cold_probe_rejects_nested_linked_and_large_directories()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let scope = crate::Scope::select(root)?;
        for n in 0..64 {
            std::fs::write(root.join(n.to_string()), b"x")?;
        }
        assert!(small_flat_directory(&scope), "64 ordinary files should fit");
        let extra = root.join("extra");
        std::fs::write(&extra, b"x")?;
        assert!(!small_flat_directory(&scope), "65 files should use the index");
        std::fs::remove_file(&extra)?;
        std::fs::remove_file(root.join("0"))?;
        std::os::unix::fs::symlink("missing", &extra)?;
        assert!(!small_flat_directory(&scope), "a link must not qualify as a plain file");
        std::fs::remove_file(&extra)?;
        std::fs::create_dir(extra)?;
        assert!(!small_flat_directory(&scope), "a subtree can exceed the probe budget");
        Ok(())
    }

    #[test]
    fn sidebar_search_follows_visible_definition_only() -> Result<(), Box<dyn std::error::Error>> {
        use crate::saved::{SavedSearch, saved_id, saved_uri, update};
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("my #folder");
        std::fs::create_dir(&root)?;
        let hit = root.join("needle.txt");
        std::fs::write(&hit, b"one")?;
        std::fs::write(root.join("other.txt"), b"two")?;
        let paths = crate::SearchPaths::new(temp.path().join("config"), temp.path().join("cache"))?;
        let mut item = SavedSearch {
            id: "A-z_1".into(),
            name: "Example".into(),
            query: "needle".into(),
            scope: format!("subtree:{}", root.display()),
            icon: "folder".into(),
            show_in_places: true,
        };
        let uri = saved_uri(&item.id)?;
        assert_eq!(uri.as_str(), "search:///.hics-saved/412d7a5f31");
        assert_eq!(saved_id(&uri).as_deref(), Some(item.id.as_str()));
        for invalid in ["4", "2f", "7A", "ff", "%34%31", "41/41"] {
            let input = Uri::parse(&format!("search:///.hics-saved/{invalid}"))?;
            assert_eq!(saved_id(&input), None, "invalid saved id: {invalid}");
        }
        let backend = SearchBackend::with_paths(paths.clone());
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
        let list = || {
            runtime.block_on(async {
                let mut stream =
                    backend.list(&uri, ListOptions::default(), OpContext::new(DirGeneration(1)))?;
                let result =
                    stream.next().await.ok_or_else(|| VfsError::InvalidInput("no batch".into()))?;
                stream.close().await?;
                result
            })
        };
        update(&paths, &item.id, Some(&item))?;
        let batch = list()?;
        assert!(batch.complete, "incomplete result");
        assert_eq!(batch.entries.len(), 1);
        assert_eq!(
            batch.entries[0].uri_override,
            Some(Uri::from_absolute_bytes(hit.as_os_str().as_encoded_bytes())?)
        );
        update(&paths, &item.id, None)?;
        assert!(matches!(list(), Err(VfsError::NotFound { .. })), "stale id accepted");
        item.show_in_places = false;
        update(&paths, &item.id, Some(&item))?;
        assert!(matches!(list(), Err(VfsError::NotFound { .. })), "hidden id accepted");
        Ok(())
    }

    #[test]
    fn search_uri_lists_saved_query_hits() -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let config = temp.path().join("config");
        let cache = temp.path().join("cache");
        let root = temp.path().join("root");
        std::fs::create_dir_all(&config)?;
        std::fs::create_dir_all(&cache)?;
        std::fs::create_dir_all(&root)?;
        std::fs::write(root.join("needle.txt"), b"needle")?;
        std::fs::write(root.join("other.txt"), b"other")?;
        let query = temp.path().join("find.hicsquery");
        std::fs::write(
            &query,
            format!(
                "[[search]]\nid = \"find\"\nname = \"Find\"\nquery = \"needle\"\nscope = \"subtree:{}\"\nicon = \"folder\"\nshow_in_places = true\n",
                root.display()
            ),
        )?;
        let uri = Uri::from_parts(UriScheme::Search, "", query.as_os_str().as_encoded_bytes())?;
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
        runtime.block_on(async {
            let context = OpContext::new(DirGeneration(1));
            let paths = crate::SearchPaths::new(&config, &cache)
                .map_err(|error| VfsError::InvalidInput(error.to_string()))?;
            let mut stream =
                SearchBackend::with_paths(paths).list(&uri, ListOptions::default(), context)?;
            let mut names = Vec::new();
            while let Some(batch) = stream.next().await {
                let batch = batch?;
                names.extend(batch.entries.into_iter().map(|entry| entry.name.as_bytes().to_vec()));
                if batch.complete {
                    break;
                }
            }
            stream.close().await?;
            assert_eq!(names, vec![b"needle.txt".to_vec()], "search virtual listing");
            Ok::<(), VfsError>(())
        })?;
        assert_eq!(
            cache.join("hics-fm/index/catalog-v3").symlink_metadata().err().map(|e| e.kind()),
            Some(std::io::ErrorKind::NotFound),
            "small saved search must not build a durable catalog"
        );
        Ok(())
    }
    #[test]
    fn search_backend_matches_listing_contract() -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let config = temp.path().join("config");
        let cache = temp.path().join("cache");
        let root = temp.path().join("root");
        std::fs::create_dir_all(&config)?;
        std::fs::create_dir_all(&cache)?;
        std::fs::create_dir_all(&root)?;
        std::fs::write(root.join("needle.txt"), b"needle")?;
        let query = temp.path().join("find.hicsquery");
        std::fs::write(
            &query,
            format!(
                "[[search]]\nid = \"find\"\nname = \"Find\"\nquery = \"needle\"\nscope = \"subtree:{}\"\nicon = \"folder\"\nshow_in_places = true\n",
                root.display()
            ),
        )?;
        let uri = Uri::from_parts(UriScheme::Search, "", query.as_os_str().as_encoded_bytes())?;
        let paths = crate::SearchPaths::new(&config, &cache)
            .map_err(|error| VfsError::InvalidInput(error.to_string()))?;
        for size in [255, 4097] {
            let mut options = ListOptions::default();
            options.batch_max = size;
            assert!(
                matches!(
                    SearchBackend::with_paths(paths.clone()).list(
                        &uri,
                        options,
                        OpContext::new(DirGeneration(1))
                    ),
                    Err(VfsError::InvalidInput(_))
                ),
                "search accepted batch {size}"
            );
        }
        let mut expired = OpContext::new(DirGeneration(2));
        expired.deadline = Some(std::time::Instant::now());
        assert!(
            matches!(
                SearchBackend::with_paths(paths.clone()).list(
                    &uri,
                    ListOptions::default(),
                    expired
                ),
                Err(VfsError::Timeout)
            ),
            "search deadline ignored"
        );
        let cancelled = OpContext::new(DirGeneration(3));
        cancelled.cancellation.cancel();
        assert!(
            matches!(
                SearchBackend::with_paths(paths.clone()).list(
                    &uri,
                    ListOptions::default(),
                    cancelled
                ),
                Err(VfsError::Cancelled)
            ),
            "search cancellation lost priority"
        );
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
        runtime.block_on(async {
            let mut stream = SearchBackend::with_paths(paths).list(
                &uri,
                ListOptions::default(),
                OpContext::new(DirGeneration(4)),
            )?;
            let batch = stream
                .next()
                .await
                .ok_or_else(|| VfsError::InvalidInput("missing search terminal batch".into()))??;
            assert!(batch.complete, "search returned incomplete result");
            assert_eq!(batch.entries.len(), 1, "search result count");
            assert_eq!(batch.entries[0].name.as_bytes(), b"needle.txt");
            assert!(stream.next().await.is_none(), "search emitted after terminal batch");
            stream.close().await?;
            Ok::<(), VfsError>(())
        })?;
        Ok(())
    }
}
