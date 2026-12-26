//! Read-only bounded preparation for recursive copying. This is not a filesystem snapshot.
use hics_fm_core::{EntryId, EntryName, Uri};
use hics_fm_vfs::{
    DirEntry, EntryKind, Follow, ListOptions, LocalIdentity, OpContext, StatSync, StatxLike,
    VfsBackend, VfsError,
};
use std::{
    collections::{BTreeMap, HashSet},
    sync::Arc,
};

/// Explicit preparation budgets; exceeding one returns no executable partial plan.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct TreeLimits {
    /// Maximum number of source entries including the selected root.
    pub entries: usize,
    /// Sum of canonical source URI bytes retained in the plan.
    pub uri_bytes: usize,
    /// Maximum nested directory depth; the selected root has depth zero.
    pub depth: usize,
}
impl Default for TreeLimits {
    fn default() -> Self {
        Self { entries: 100_000, uri_bytes: 16 * 1024 * 1024, depth: 10_000 }
    }
}
/// One source observation, retaining exact names and identities for execution-time revalidation.
#[derive(Debug)]
pub struct PlannedEntry {
    /// Exact canonical source URI; never reconstructed from display text.
    pub source: Uri,
    /// Parent index; None only for the selected root.
    pub parent: Option<usize>,
    /// Raw name, kind, size and captured local identity.
    pub entry: DirEntry,
    /// Initial directory metadata, for later post-order preservation.
    pub directory_metadata: Option<StatxLike>,
}
/// Required execution ordering. No step is executed by the planner.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum TreeStep {
    /// Create this directory before any of its children.
    CreateDirectory(usize),
    /// Handle a non-directory entry, including symlinks/special files; never silently skipped.
    CopyEntry(usize),
    /// Preserve directory metadata only after all descendants.
    FinalizeDirectory(usize),
}
/// Fully enumerated source observations. Not an authorization or crash-resume token.
#[derive(Debug)]
pub struct TreePlan {
    /// Entries referenced by steps and hard-link groups.
    pub entries: Vec<PlannedEntry>,
    /// Files before subdirectories, directory creation pre-order and metadata post-order.
    pub steps: Vec<TreeStep>,
    /// Repeated regular-file (device,inode,birth) observations for preserving hard-link topology.
    pub hardlink_groups: Vec<Vec<usize>>,
    /// Sum of regular-file logical sizes, counting each selected name; None if unknown.
    /// This is not a physical allocation or free-space requirement.
    pub logical_bytes: Option<u128>,
}
impl TreePlan {
    /// # Errors: returns an error when the operation fails.
    /// Observe destination ancestry against every captured source directory.
    /// Must be repeated before execution; this is not protection against later namespace moves.
    pub async fn check_destination(
        &self,
        backend: &dyn VfsBackend,
        parent: &Uri,
        expected_parent: LocalIdentity,
        context: OpContext,
    ) -> Result<(), VfsError> {
        context.copy_step().await?;
        let sources = self
            .entries
            .iter()
            .filter(|entry| entry.entry.kind == EntryKind::Directory)
            .map(|entry| {
                entry
                    .entry
                    .local_identity
                    .ok_or_else(|| invalid("source directory identity unavailable"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        backend.check_tree_destination(parent, expected_parent, sources, context).await
    }
}

enum Work {
    Enter(usize, usize),
    Finish(usize),
}
fn invalid(message: &str) -> VfsError {
    VfsError::InvalidInput(message.into())
}
fn key(id: LocalIdentity) -> (u32, u32, u64) {
    (id.device_major, id.device_minor, id.inode)
}
fn append_source(parent: &Uri, name: &EntryName) -> Result<Uri, VfsError> {
    parent.join(name.as_bytes()).map_err(|error| invalid(&error.to_string()))
}
/// # Errors: returns an error when the operation fails.
/// Enumerate a captured local directory without mutations, recursion or following leaf symlinks.
/// Cancellation/pause is shared with the caller. A failed enumeration never yields a partial plan.
/// Source changes after preparation must still be checked by every execution-time operation.
pub async fn plan_tree(
    backend: Arc<dyn VfsBackend>,
    root: Uri,
    expected: LocalIdentity,
    limits: TreeLimits,
    context: OpContext,
) -> Result<TreePlan, VfsError> {
    plan_tree_ref(backend.as_ref(), root, expected, limits, context).await
}
/// # Errors: returns an error when the operation fails.
/// Borrowed-backend variant for batch controllers sharing an existing backend instance.
pub async fn plan_tree_ref(
    backend: &dyn VfsBackend,
    root: Uri,
    expected: LocalIdentity,
    limits: TreeLimits,
    context: OpContext,
) -> Result<TreePlan, VfsError> {
    context.copy_step().await?;
    if limits.entries == 0
        || limits.entries > 1_000_000
        || limits.uri_bytes == 0
        || limits.uri_bytes > 64 * 1024 * 1024
        || limits.depth > 10_000
    {
        return Err(invalid("invalid recursive preparation budgets"));
    }
    let name = EntryName::new(
        root.local_bytes().rsplit(|b| *b == b'/').next().unwrap_or_default().to_vec(),
    )
    .map_err(|error| invalid(&error.to_string()))?;
    let mut entry = DirEntry::new(EntryId(0), name, EntryKind::Directory);
    entry.local_identity = Some(expected);
    let mut bytes_used = root.as_str().len();
    if bytes_used > limits.uri_bytes {
        return Err(invalid("recursive URI budget exceeded"));
    }
    let mut plan = TreePlan {
        entries: vec![PlannedEntry { source: root, parent: None, entry, directory_metadata: None }],
        steps: Vec::new(),
        hardlink_groups: Vec::new(),
        logical_bytes: Some(0),
    };
    let mut work = vec![Work::Enter(0, 0)];
    let mut visited = HashSet::new();
    let mut links = BTreeMap::<_, Vec<usize>>::new();
    while let Some(task) = work.pop() {
        context.copy_step().await?;
        let (index, depth) = match task {
            Work::Finish(index) => {
                plan.steps.push(TreeStep::FinalizeDirectory(index));
                continue;
            },
            Work::Enter(index, depth) => (index, depth),
        };
        if depth > limits.depth {
            return Err(invalid("recursive depth budget exceeded"));
        }
        let entry = plan.entries.get_mut(index).ok_or_else(|| invalid("unknown tree node"))?;
        let source = entry.source.clone();
        let expected =
            entry.entry.local_identity.ok_or_else(|| invalid("directory identity unavailable"))?;
        let metadata =
            backend.stat(&source, Follow::NoFollow, StatSync::Refresh, context.child()).await?;
        context.copy_step().await?;
        if metadata.kind != EntryKind::Directory
            || !metadata.local_identity.is_some_and(|id| expected.matches_observation(id))
        {
            return Err(VfsError::SourceChanged { uri: source });
        }
        if !visited.insert(key(expected)) {
            return Err(invalid("repeated directory identity or traversal cycle"));
        }
        entry.directory_metadata = Some(metadata);
        plan.steps.push(TreeStep::CreateDirectory(index));
        let mut options = ListOptions::default();
        options.expected_directory = Some(expected);
        options.stat_all = true;
        options.stat_sync = StatSync::Refresh;
        let mut stream = backend.list(&source, options, context.child())?;
        let mut complete = false;
        let mut directories = Vec::new();
        let mut names = HashSet::new();
        while let Some(batch) = stream.next().await {
            context.copy_step().await?;
            let batch = batch?;
            if batch.generation != context.generation {
                return Err(invalid("stale directory preparation batch"));
            }
            for mut entry in batch.entries {
                context.copy_step().await?;
                // REQ-META-036: a listing batch carries the listing fields only, so its
                // identity has no birth time or mount id — the fields execution later
                // compares. Re-read each identity on the lazy path, exactly as deleting a
                // file re-reads it before an operation, so the plan holds a strong
                // observation rather than one that can only be strengthened later.
                if let Some(listed) = entry.local_identity {
                    let strong = backend
                        .stat(
                            &append_source(&source, &entry.name)?,
                            Follow::NoFollow,
                            StatSync::Refresh,
                            context.child(),
                        )
                        .await?
                        .local_identity;
                    entry.local_identity = match strong {
                        Some(strong) if listed.matches_observation(strong) => Some(strong),
                        _ => return Err(invalid("source entry identity is unavailable")),
                    };
                }
                if !names.insert(entry.name.as_bytes().to_vec()) {
                    return Err(invalid("duplicate name during directory enumeration"));
                }
                if plan.entries.len() >= limits.entries {
                    return Err(invalid("recursive entry budget exceeded"));
                }
                let uri = append_source(&source, &entry.name)?;
                bytes_used = bytes_used
                    .checked_add(uri.as_str().len())
                    .ok_or_else(|| invalid("recursive URI budget overflow"))?;
                if bytes_used > limits.uri_bytes {
                    return Err(invalid("recursive URI budget exceeded"));
                }
                let id =
                    entry.local_identity.ok_or_else(|| invalid("source identity unavailable"))?;
                let child = plan.entries.len();
                if entry.kind == EntryKind::Directory {
                    directories.push(child);
                } else {
                    if entry.kind == EntryKind::File {
                        plan.logical_bytes = plan
                            .logical_bytes
                            .zip(entry.size)
                            .and_then(|(sum, size)| sum.checked_add(u128::from(size)));
                        links.entry((key(id), id.birth)).or_default().push(child);
                    }
                    plan.steps.push(TreeStep::CopyEntry(child));
                }
                plan.entries.push(PlannedEntry {
                    source: uri,
                    parent: Some(index),
                    entry,
                    directory_metadata: None,
                });
            }
            tokio::task::yield_now().await;
            if batch.complete {
                complete = true;
                break;
            }
        }
        stream.close().await?;
        if !complete {
            return Err(invalid("directory enumeration ended without EOF"));
        }
        work.push(Work::Finish(index));
        for child in directories.into_iter().rev() {
            work.push(Work::Enter(child, depth + 1));
        }
    }
    plan.hardlink_groups = links.into_values().filter(|indices| indices.len() > 1).collect();
    Ok(plan)
}
