//! OPS-145. A checked mkdir and the two-phase move hold the same exclusive
//! batch lease. A recorded relationship, not path shape, authorizes cleanup.
use super::*;

pub(super) struct NewFolder {
    directory: Uri,
    items: Vec<(Uri, LocalIdentity)>,
}

pub(super) struct Cleanup {
    directory: Uri,
    expected: LocalIdentity,
    parent: LocalIdentity,
}

impl Journal {
    pub(crate) fn folder_creation(&self, group: OpId) -> Option<OpId> {
        self.events().iter().rev().find_map(|e| match e.kind {
            EventKind::BatchBegin { folder_of, .. } if e.op == group => folder_of,
            _ => None,
        })
    }

    /// The new group may reference only the exact parent and inode recorded
    /// by the checked mkdir. Never infer ownership of a pre-existing directory.
    pub(crate) fn validate_folder_pair(
        &self,
        id: OpId,
        stored: &PersistedEntry,
    ) -> Result<(), JournalError> {
        let invalid = || JournalError::Invalid("move does not belong to created directory");
        let pair = stored.entry().map_err(|_| invalid())?;
        let mut events = self.events().iter().rev().filter(|e| e.op == id);
        let Some(EventKind::Commit { items: 1, warnings: None, .. }) =
            events.next().map(|e| &e.kind)
        else {
            return Err(invalid());
        };
        let Some(EventKind::StepDone {
            observed: Some(created), created: Some(path), step: 0, ..
        }) = events.next().map(|e| &e.kind)
        else {
            return Err(invalid());
        };
        let Some(EventKind::Begin {
            kind: MutationKind::Mkdir, mkdir: Some(policy), target, ..
        }) = events.next().map(|e| &e.kind)
        else {
            return Err(invalid());
        };
        if target != path
            || pair.other.map(ObjectIdentity::from) != Some(*created)
            || ObjectIdentity::from(pair.expected_parent) != policy.expected_parent
            || pair.expected_parent.mount_id != policy.expected_mount
            || parent_key(&pair.target).as_ref().ok() != Some(target)
            || parent_key(&Uri::parse(target).map_err(|_| invalid())?).ok()
                != parent_key(&pair.source).ok()
        {
            return Err(invalid());
        }
        Ok(())
    }
}

impl OperationEngine {
    /// Create a sibling folder and move the captured local selection into it.
    /// The ordinary grouped Undo also removes this folder if still empty.
    ///
    /// # Errors
    /// Rejects stale identities, cross-parent inputs and existing names. A
    /// failed compensation or post-commit cleanup is reported explicitly.
    pub async fn folder_with_selection(
        &self,
        sources: &[(Uri, LocalIdentity)],
        directory: &Uri,
        context: OpContext,
    ) -> Result<BatchRenameReceipt, OperationError> {
        context.check()?;
        if !directory.is_local() || !(1..=10_000).contains(&sources.len()) {
            return Err(invalid("expected a local folder and 1..10000 entries"));
        }
        let folder = NewFolder { directory: directory.clone(), items: sources.to_vec() };
        self.admit_selection(None, None, context, None, Some(folder)).await
    }

    pub(super) async fn run_folder(
        &self,
        request: NewFolder,
        context: OpContext,
    ) -> Result<BatchRenameReceipt, OperationError> {
        let NewFolder { directory, items } = request;
        let (origin, parent) = self.move_parent(&directory, &context).await?;
        if parent.birth.is_none() {
            return Err(invalid("folder parent lacks a durable identity"));
        }
        let mut seen = BTreeSet::new();
        let mut pairs = Vec::with_capacity(items.len());
        for (source, id) in items {
            context.check()?;
            if !source.is_local()
                || source == directory
                || parent_key(&source)? != origin.as_str()
                || !seen.insert(source.to_string())
                || id.birth.is_none()
                || (id.device_major, id.device_minor, id.mount_id)
                    != (parent.device_major, parent.device_minor, parent.mount_id)
            {
                return Err(invalid("expected distinct siblings on one volume"));
            }
            self.batch_observe(&source, id, &context).await?;
            let leaf = source.local_bytes().rsplit(|b| *b == b'/').next().unwrap_or_default();
            let target = directory.join(leaf).map_err(|e| invalid(&e.to_string()))?;
            pairs.push(Pair {
                row: BatchRenameEntry {
                    source,
                    target,
                    expected_source: id,
                    expected_parent: parent,
                },
                other: None,
            });
        }
        let receipt = self
            .run(
                Mutation::MkdirChecked {
                    target: directory.clone(),
                    mode: 0o777,
                    expected_parent: parent,
                },
                context.child(),
                MoveMode::Ordinary,
                None,
                None,
            )
            .await?;
        let expected = receipt
            .created_directory
            .ok_or_else(|| self.uncertain(receipt.op, "missing new directory identity".into()))?;
        for entry in &mut pairs {
            entry.other = Some(expected);
        }
        let result =
            self.run_batch(Some(pairs), None, context.child(), None, Some(receipt.op)).await;
        // Ambiguous journal/namespace states must remain available for recovery.
        // On ordinary failure the batch has either not begun or fully rolled back.
        if matches!(result, Err(OperationError::Backend(_) | OperationError::Journal(_))) {
            self.clean_folder(Cleanup { directory, expected, parent }, &context).await?;
        }
        result
    }

    // Reject foreign children before starting Undo, so a safe retry remains
    // possible. A concurrent arrival is still protected by checked rmdir.
    pub(super) async fn verify_folder_contents(
        &self,
        inverse: &[Pair],
        cx: &OpContext,
    ) -> Result<Cleanup, OperationError> {
        let first = inverse.first().ok_or_else(|| invalid("empty folder group"))?;
        let (directory, expected) = first.guard(&first.source)?;
        let parent = first.other.ok_or_else(|| invalid("missing original parent"))?;
        let mut names: BTreeSet<_> = inverse.iter().map(|p| p.source.local_bytes()).collect();
        let mut options = hics_fm_vfs::ListOptions::default();
        options.include_hidden = true;
        options.expected_directory = Some(expected);
        let mut stream = self.0.backend.list(&directory, options, cx.child())?;
        let result: Result<(), OperationError> = async {
            while let Some(batch) = stream.next().await {
                cx.check()?;
                let batch = batch?;
                for entry in batch.entries {
                    let child = directory
                        .join(entry.name.as_bytes())
                        .map_err(|e| invalid(&e.to_string()))?;
                    if !names.remove(child.local_bytes()) {
                        return Err(VfsError::DestinationChanged { uri: directory.clone() }.into());
                    }
                }
                if batch.complete && names.is_empty() {
                    return Ok(());
                }
            }
            Err(invalid("folder listing changed during undo"))
        }
        .await;
        let closed = stream.close().await;
        result?;
        closed?;
        Ok(Cleanup { directory, expected, parent })
    }

    pub(super) async fn clean_folder(
        &self,
        folder: Cleanup,
        cx: &OpContext,
    ) -> Result<(), OperationError> {
        let mut cleanup = OpContext::new(cx.generation);
        cleanup.deadline = Some(Instant::now() + Duration::from_secs(30));
        cleanup.creation_parent = Some(folder.parent);
        let mutation = Mutation::RemoveEmptyDirectory {
            source: folder.directory.clone(),
            expected: folder.expected,
        };
        match self.run(mutation, cleanup, MoveMode::Ordinary, None, None).await {
            Ok(_) => Ok(()),
            Err(error @ OperationError::Uncertain { .. }) => Err(error),
            Err(error) => Err(VfsError::Published {
                uri: folder.directory,
                source: std::io::Error::other(error),
            }
            .into()),
        }
    }
}
