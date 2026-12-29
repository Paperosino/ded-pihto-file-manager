//! Sequential no-clobber tree execution through the shared durable operation engine.
use crate::{Mutation, OperationEngine, OperationError, Receipt, TreePlan, TreeStep};
use hics_fm_core::{EntryName, Uri};
use hics_fm_vfs::{
    CopyFileOptions, DirectoryMetadataOptions, EntryKind, Follow, LocalIdentity, OpContext,
    StatSync, SymlinkCopyOptions, VfsBackend, VfsError,
};
use std::collections::{BTreeMap, BTreeSet};

/// A stopped tree retains successful per-step receipts; no implicit cleanup/rollback.
#[derive(Debug, thiserror::Error)]
#[error("tree copy stopped: {error}")]
pub struct TreeCopyError {
    /// Successfully journaled steps before the stop.
    pub completed: Vec<Receipt>,
    /// Failure, possibly Uncertain with an unresolved operation ID.
    pub error: OperationError,
}
fn invalid(message: &str) -> VfsError {
    VfsError::InvalidInput(message.into())
}
fn append(parent: &Uri, name: &EntryName) -> Result<Uri, VfsError> {
    parent.join(name.as_bytes()).map_err(|e| invalid(&e.to_string()))
}
fn parent(uri: &Uri) -> Result<Uri, VfsError> {
    let bytes = uri.local_bytes();
    let split =
        bytes.iter().rposition(|b| *b == b'/').ok_or_else(|| invalid("target parent required"))?;
    EntryName::new(bytes.get(split + 1..).ok_or_else(|| invalid("missing name"))?.to_vec())
        .map_err(|e| invalid(&e.to_string()))?;
    Uri::from_absolute_bytes(if split == 0 {
        b"/"
    } else {
        bytes.get(..split).ok_or_else(|| invalid("missing parent"))?
    })
    .map_err(|e| invalid(&e.to_string()))
}
fn targets(plan: &TreePlan, target: Uri) -> Result<Vec<Uri>, VfsError> {
    if plan.entries.is_empty()
        || plan.entries.len() > 100_000
        || plan.steps.len() > plan.entries.len() * 2
    {
        return Err(invalid("invalid tree execution budget"));
    }
    let mut uri_bytes = target.as_str().len();
    let mut targets = vec![target];
    let mut states = vec![0_u8; plan.entries.len()];
    let mut unfinished = vec![0_usize; plan.entries.len()];

    for (i, node) in plan.entries.iter().enumerate() {
        node.entry.local_identity.ok_or_else(|| invalid("source identity unavailable"))?;
        match node.entry.kind {
            EntryKind::Directory => {
                node.directory_metadata
                    .as_ref()
                    .ok_or_else(|| invalid("initial directory metadata unavailable"))?;
            },
            EntryKind::File | EntryKind::Symlink => (),
            _ => {
                return Err(VfsError::Unsupported {
                    op: "copy special tree entry",
                    scheme: "file",
                });
            },
        }
        if i == 0 {
            if node.parent.is_some() || node.entry.kind != EntryKind::Directory {
                return Err(invalid("invalid tree root"));
            }
        } else {
            let p = node.parent.filter(|p| *p < i).ok_or_else(|| invalid("invalid tree parent"))?;
            let ancestor = plan.entries.get(p).ok_or_else(|| invalid("unknown parent"))?;
            if ancestor.entry.kind != EntryKind::Directory
                || append(&ancestor.source, &node.entry.name)? != node.source
            {
                return Err(invalid("tree source path/parent mismatch"));
            }
            *unfinished.get_mut(p).ok_or_else(|| invalid("unknown parent"))? += 1;
            let destination = append(
                targets.get(p).ok_or_else(|| invalid("unknown parent target"))?,
                &node.entry.name,
            )?;
            uri_bytes = uri_bytes
                .checked_add(destination.as_str().len())
                .ok_or_else(|| invalid("target URI budget overflow"))?;
            if uri_bytes > 32 * 1024 * 1024 {
                return Err(invalid("target URI budget exceeded"));
            }
            targets.push(destination);
        }
    }
    // Public plans are observations, not trusted executable bytecode.
    for step in &plan.steps {
        let (TreeStep::CreateDirectory(i)
        | TreeStep::CopyEntry(i)
        | TreeStep::FinalizeDirectory(i)) = *step;
        let node = plan.entries.get(i).ok_or_else(|| invalid("invalid tree step index"))?;
        if node.parent.is_some_and(|p| states.get(p) != Some(&1)) {
            return Err(invalid("tree parent not open"));
        }
        let status = states.get_mut(i).ok_or_else(|| invalid("missing step"))?;
        match *step {
            TreeStep::CreateDirectory(_)
                if *status == 0 && node.entry.kind == EntryKind::Directory =>
            {
                *status = 1
            },
            TreeStep::CopyEntry(_) if *status == 0 && node.entry.kind != EntryKind::Directory => {
                *status = 2
            },
            TreeStep::FinalizeDirectory(_)
                if *status == 1 && node.entry.kind == EntryKind::Directory =>
            {
                if unfinished.get(i) != Some(&0) {
                    return Err(invalid("tree finalized before children"));
                }
                *status = 2;
            },
            _ => return Err(invalid("invalid tree step order")),
        }
        if *status == 2 {
            if let Some(p) = node.parent {
                let count = unfinished.get_mut(p).ok_or_else(|| invalid("missing parent"))?;
                *count =
                    count.checked_sub(1).ok_or_else(|| invalid("duplicate child completion"))?;
            }
        }
    }
    if states.iter().any(|s| *s != 2) {
        return Err(invalid("incomplete tree steps"));
    }
    Ok(targets)
}
pub(crate) struct Destination {
    pub(crate) expected_parent: LocalIdentity,
    pub(crate) merge_root: Option<LocalIdentity>,
}

/// # Errors: returns an error when the operation fails.
pub(crate) async fn execute(
    engine: &OperationEngine,
    backend: &dyn VfsBackend,
    plan: &TreePlan,
    target: Uri,
    Destination { expected_parent, merge_root }: Destination,
    policy: CopyFileOptions,
    context: OpContext,
) -> Result<Vec<Receipt>, TreeCopyError> {
    let mut completed = Vec::new();
    let result: Result<(), OperationError> = async {
        context.copy_step().await?;
        let root_parent = parent(&target)?;
        let targets = targets(plan, target)?;
        // Validate all directory policies before publishing any destination name.
        for node in &plan.entries {
            if let Some(metadata) = &node.directory_metadata {
                DirectoryMetadataOptions::from_source(metadata, expected_parent, policy)?
                    .validate()?;
            }
        }
        plan.check_destination(backend, &root_parent, expected_parent, context.child()).await?;
        let mut reused = BTreeSet::new();
        let mut blocked = BTreeSet::new();
        let mut first_collision = None;
        let mut created = vec![None; plan.entries.len()];
        let mut linked: BTreeMap<_, (Uri, LocalIdentity)> = BTreeMap::new();
        for step in &plan.steps {
            context.copy_step().await?;
            let (TreeStep::CreateDirectory(i)
            | TreeStep::CopyEntry(i)
            | TreeStep::FinalizeDirectory(i)) = *step;
            let node = plan.entries.get(i).ok_or_else(|| invalid("missing step"))?;
            let destination = targets.get(i).ok_or_else(|| invalid("missing target"))?;
            // Never probe descendants of a collision (in particular, a destination
            // symlink). Reused directories are parents only, never metadata targets.
            if node.parent.is_some_and(|p| blocked.contains(&p)) {
                blocked.insert(i);
                continue;
            }
            if matches!(step, TreeStep::FinalizeDirectory(_))
                && (blocked.contains(&i) || reused.contains(&i))
            {
                continue;
            }
            let source_id =
                node.entry.local_identity.ok_or_else(|| invalid("source identity unavailable"))?;
            let parent_id = match node.parent {
                Some(p) => created
                    .get(p)
                    .copied()
                    .flatten()
                    .ok_or_else(|| invalid("created parent identity unavailable"))?,
                None => expected_parent,
            };
            let destination_parent = parent(destination)?;
            // ponytail: ancestry rebuilds the source inode set per step (O(entries * directories));
            // share a prepared backend ancestry policy before large-tree performance acceptance.
            plan.check_destination(backend, &destination_parent, parent_id, context.child())
                .await?;
            let observed = backend
                .stat(&node.source, Follow::NoFollow, StatSync::Refresh, context.child())
                .await?;
            if observed.kind != node.entry.kind
                || !observed.local_identity.is_some_and(|id| source_id.matches_observation(id))
            {
                return Err(VfsError::SourceChanged { uri: node.source.clone() }.into());
            }
            if let Some(expected) =
                merge_root.filter(|_| !matches!(step, TreeStep::FinalizeDirectory(_)))
            {
                let current = backend
                    .stat(destination, Follow::NoFollow, StatSync::Refresh, context.child())
                    .await;
                match current {
                    Ok(entry)
                        if entry.kind == EntryKind::Directory
                            && node.entry.kind == EntryKind::Directory =>
                    {
                        let identity = entry.local_identity.ok_or_else(|| {
                            VfsError::DestinationChanged { uri: destination.clone() }
                        })?;
                        if i == 0 && !expected.matches_observation(identity) {
                            return Err(
                                VfsError::DestinationChanged { uri: destination.clone() }.into()
                            );
                        }
                        plan.check_destination(backend, destination, identity, context.child())
                            .await?;
                        *created.get_mut(i).ok_or_else(|| invalid("missing parent slot"))? =
                            Some(identity);
                        reused.insert(i);
                        continue;
                    },
                    Ok(_) | Err(VfsError::NotFound { .. }) if i == 0 => {
                        return Err(
                            VfsError::DestinationChanged { uri: destination.clone() }.into()
                        );
                    },
                    Ok(_) => {
                        first_collision.get_or_insert_with(|| destination.clone());
                        blocked.insert(i);
                        continue;
                    },
                    // The checked no-replace mutation remains authoritative after a miss.
                    Err(VfsError::NotFound { .. }) => {},
                    Err(error) => return Err(error.into()),
                }
            }
            let mutation = match *step {
                TreeStep::CreateDirectory(_) => Mutation::MkdirChecked {
                    target: destination.clone(),
                    mode: 0o700,
                    expected_parent: parent_id,
                },
                TreeStep::FinalizeDirectory(_) => Mutation::DirectoryMetadata {
                    source: node.source.clone(),
                    target: destination.clone(),
                    options: DirectoryMetadataOptions::from_source(
                        node.directory_metadata
                            .as_ref()
                            .ok_or_else(|| invalid("directory metadata unavailable"))?,
                        created
                            .get(i)
                            .copied()
                            .flatten()
                            .ok_or_else(|| invalid("directory receipt unavailable"))?,
                        policy,
                    )?,
                },
                TreeStep::CopyEntry(_) if node.entry.kind == EntryKind::Symlink => {
                    Mutation::CopySymlink {
                        source: node.source.clone(),
                        target: destination.clone(),
                        options: SymlinkCopyOptions::from_source(&observed, parent_id, policy)?,
                    }
                },
                TreeStep::CopyEntry(_) => {
                    let key = (
                        source_id.device_major,
                        source_id.device_minor,
                        source_id.inode,
                        source_id.birth,
                    );
                    if let Some((first, identity)) = linked.get(&key) {
                        Mutation::Hardlink {
                            source: first.clone(),
                            target: destination.clone(),
                            expected_source: *identity,
                            expected_parent: parent_id,
                        }
                    } else {
                        let mut options = policy;
                        options.expected_source = Some(source_id);
                        options.expected_target_parent = Some(parent_id);
                        Mutation::CopyFile {
                            source: node.source.clone(),
                            target: destination.clone(),
                            options,
                        }
                    }
                },
            };
            let receipt = engine.execute(mutation, context.child()).await?;
            if matches!(step, TreeStep::CreateDirectory(_)) {
                *created.get_mut(i).ok_or_else(|| invalid("missing creation slot"))? =
                    receipt.created_directory;
            }
            if let Some(identity) = receipt.copied.and_then(|copy| copy.published_identity) {
                linked.insert(
                    (
                        source_id.device_major,
                        source_id.device_minor,
                        source_id.inode,
                        source_id.birth,
                    ),
                    (destination.clone(), identity),
                );
            }
            completed.push(receipt);
        }
        if merge_root.is_some() && (first_collision.is_some() || completed.is_empty()) {
            return Err(VfsError::Io {
                source: std::io::ErrorKind::AlreadyExists.into(),
                uri: first_collision.or_else(|| targets.first().cloned()),
            }
            .into());
        }
        Ok(())
    }
    .await;
    match result {
        Ok(()) => Ok(completed),
        Err(error) => Err(TreeCopyError { completed, error }),
    }
}
