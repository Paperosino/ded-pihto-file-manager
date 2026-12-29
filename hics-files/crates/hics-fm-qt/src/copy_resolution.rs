//! No-clobber publication followed by an exchange retains the previous
//! object under the numbered name, even for non-empty directories.
use super::*;
use hics_fm_ops::{Receipt, TreeStep};
use hics_fm_vfs::exchange::{Guard, Prepared, Version};
use hics_fm_vfs::{LocalIdentity, StatxLike};

pub(super) struct Pair<'a> {
    pub reserved: &'a std::collections::BTreeSet<Vec<u8>>,
    pub source: &'a Uri,
    pub source_info: &'a StatxLike,
    pub destination: &'a Uri,
    pub parent: &'a Uri,
    pub parent_id: LocalIdentity,
    pub observed: conflicts::Observation,
    pub tree: Option<&'a TreePlan>,
    pub options: CopyFileOptions,
    pub max_name_bytes: usize,
}

impl Pair<'_> {
    async fn validate(
        &self,
        backend: &dyn VfsBackend,
        context: &OpContext,
    ) -> Result<StatxLike, OperationError> {
        let current = backend
            .stat(self.destination, Follow::NoFollow, StatSync::Refresh, context.child())
            .await?;
        if conflicts::Observation::capture(&current) != Some(self.observed)
            || self
                .source_info
                .local_identity
                .is_none_or(|id| link_key(id) == link_key(self.observed.identity))
            || self
                .source
                .local_bytes()
                .strip_prefix(self.destination.local_bytes())
                .is_some_and(|tail| tail.starts_with(b"/"))
        {
            return Err(VfsError::DestinationChanged { uri: self.destination.clone() }.into());
        }
        Ok(current)
    }

    async fn exchange_guard(
        &self,
        backend: &dyn VfsBackend,
        context: &OpContext,
        completed: &[Receipt],
        root: &Uri,
    ) -> Result<Guard, OperationError> {
        let changed = || VfsError::SourceChanged { uri: root.clone() };
        let mut staged = std::collections::BTreeMap::new();
        if completed.len() != self.tree.map_or(1, |tree| tree.steps.len()) {
            return Err(changed().into());
        }
        for (index, receipt) in completed.iter().enumerate() {
            context.copy_step().await?;
            let (source, identity, kind) = if let Some(tree) = self.tree {
                let node = match tree.steps.get(index) {
                    Some(TreeStep::CreateDirectory(i) | TreeStep::CopyEntry(i)) => {
                        tree.entries.get(*i).ok_or_else(changed)?
                    },
                    Some(TreeStep::FinalizeDirectory(_)) => continue,
                    _ => return Err(changed().into()),
                };
                (&node.source, node.entry.local_identity, node.entry.kind)
            } else {
                (self.source, self.source_info.local_identity, self.source_info.kind)
            };
            let relative = relative_name(root, &receipt.target).ok_or_else(changed)?;
            if relative_name(self.source, source) != Some(relative) {
                return Err(changed().into());
            }
            let info = backend
                .stat(&receipt.target, Follow::NoFollow, StatSync::Refresh, context.child())
                .await?;
            let version = Version::capture(&info).ok_or_else(changed)?;
            if version.kind != kind
                || !created_identity(receipt)
                    .is_some_and(|id| id.matches_observation(version.identity))
                || receipt.copied.is_some_and(|copy| copy.logical_bytes != version.size)
            {
                return Err(changed().into());
            }
            let source = if kind == EntryKind::File {
                Some((source.clone(), identity.ok_or_else(changed)?))
            } else {
                None
            };
            if staged.insert(relative.to_vec(), Prepared { version, source }).is_some() {
                return Err(changed().into());
            }
        }
        let current = self.validate(backend, context).await?;
        let original = Version::capture(&current)
            .ok_or_else(|| VfsError::DestinationChanged { uri: self.destination.clone() })?;
        Ok(Guard { original, staged })
    }

    pub(super) async fn execute(
        self,
        action: Resolution,
        engine: &OperationEngine,
        backend: &dyn VfsBackend,
        context: OpContext,
        completed: &mut Vec<Receipt>,
        backup: &mut Option<Uri>,
    ) -> Result<Receipt, OperationError> {
        self.validate(backend, &context).await?;
        // Apply-to-all may include a mix of files and folders. A merge
        // preserves files. Cross-kind replacements and links are never implicit.
        if self.observed.kind != self.source_info.kind
            || !matches!(self.observed.kind, EntryKind::File | EntryKind::Directory)
            || (action == Resolution::Merge && self.observed.kind != EntryKind::Directory)
        {
            return Err(VfsError::Io {
                source: std::io::ErrorKind::AlreadyExists.into(),
                uri: Some(self.destination.clone()),
            }
            .into());
        }
        let invalid = || VfsError::DestinationChanged { uri: self.destination.clone() };
        let result = match action {
            Resolution::Merge => {
                let plan = self.tree.ok_or_else(invalid)?;
                engine
                    .merge_tree(
                        plan,
                        self.destination.clone(),
                        self.parent_id,
                        self.observed.identity,
                        self.options,
                        context.child(),
                    )
                    .await
            },
            Resolution::Replace => {
                let request = match self.tree {
                    Some(plan) => NamedCopy::Tree(plan, self.options),
                    None if self.source_info.kind == EntryKind::File => {
                        NamedCopy::File(self.options)
                    },
                    None => return Err(invalid().into()),
                };
                copy_named(
                    engine,
                    backend,
                    self.source.clone(),
                    self.destination.clone(),
                    request,
                    ConflictNaming {
                        reserved: Some(self.reserved),
                        keep_both: true,
                        max_name_bytes: self.max_name_bytes,
                    },
                    context.child(),
                )
                .await
            },
        };
        *completed = result.map_err(|failure| {
            *completed = failure.completed;
            failure.error
        })?;
        if action == Resolution::Replace {
            // The final tree step sets metadata. Its creation receipt
            // holds the root identity that the exchange must check.
            let root = completed.first().ok_or_else(invalid)?;
            let id = created_identity(root).ok_or_else(invalid)?;
            let guard = self.exchange_guard(backend, &context, completed, &root.target).await?;
            let mut context = context;
            context.exchange_guard = Some(std::sync::Arc::new(guard));
            let receipt = engine
                .exchange_checked(
                    root.target.clone(),
                    self.destination.clone(),
                    id,
                    self.observed.identity,
                    self.parent_id,
                    context,
                )
                .await?;
            *backup = Some(root.target.clone());
            return Ok(receipt);
        }
        completed.last().cloned().ok_or_else(|| invalid().into())
    }
}

fn relative_name<'a>(root: &Uri, entry: &'a Uri) -> Option<&'a [u8]> {
    let tail = entry.try_local_bytes()?.strip_prefix(root.try_local_bytes()?)?;
    if tail.is_empty() { Some(tail) } else { tail.strip_prefix(b"/") }
}
