//! Cross-directory rows reuse the rename group's intent, rollback and replay.
use super::*;

pub(super) struct Pair {
    pub(super) row: BatchRenameEntry,
    pub(super) other: Option<LocalIdentity>,
}

impl std::ops::Deref for Pair {
    type Target = BatchRenameEntry;
    fn deref(&self) -> &Self::Target {
        &self.row
    }
}

fn volume(id: LocalIdentity) -> (u32, u32, Option<u64>) {
    (id.device_major, id.device_minor, id.mount_id)
}
fn leaf(uri: &Uri) -> &[u8] {
    uri.local_bytes().rsplit(|b| *b == b'/').next().unwrap_or_default()
}
impl Pair {
    pub(super) fn reverse(&mut self) {
        std::mem::swap(&mut self.row.source, &mut self.row.target);
        if let Some(parent) = &mut self.other {
            std::mem::swap(&mut self.row.expected_parent, parent);
        }
    }
    pub(super) fn parents(&self) -> impl Iterator<Item = (&Uri, LocalIdentity)> {
        std::iter::once((&self.source, self.expected_parent))
            .chain(self.other.map(|id| (&self.target, id)))
    }
    /// # Errors: returns an error when the operation fails.
    pub(super) fn guard(&self, child: &Uri) -> Result<(Uri, LocalIdentity), VfsError> {
        let id = if child == &self.target {
            self.other.unwrap_or(self.expected_parent)
        } else {
            self.expected_parent
        };
        Ok((
            Uri::parse(&parent_key(child)?).map_err(|e| VfsError::InvalidInput(e.to_string()))?,
            id,
        ))
    }
    pub(super) fn valid_move(&self) -> bool {
        let Some(other) = self.other else { return false };
        self.source != self.target
            && !leaf(&self.source).is_empty()
            && leaf(&self.source) == leaf(&self.target)
            && self.expected_parent != other
            && [self.expected_source, self.expected_parent, other]
                .iter()
                .all(|id| id.birth.is_some() && volume(*id) == volume(other))
    }
}

type UndoOffers = (Option<(OpId, bool)>, Option<OpId>, bool);

impl Journal {
    pub(crate) fn is_move_group(&self, id: OpId) -> bool {
        self.events().iter().any(|event| event.op==id && matches!(&event.kind, EventKind::BatchPlan{entry,..} if entry.target_parent.is_some()))
    }
    /// # Errors: returns an error when the operation fails.
    /// Read undo, redo and operation kind from the same snapshot before
    /// the application opens its exclusive journal writer.
    pub fn undo_offers(path: &std::path::Path) -> Result<UndoOffers, JournalError> {
        let offer = Self::undo_state(path)?;
        let grouped = offer.kind == Some(UndoKind::MoveGroup);
        let moved = offer.kind != Some(UndoKind::RenameGroup);
        Ok((offer.undo.map(|id| (id, moved)), offer.redo, grouped))
    }

    /// # Errors: returns an error when the operation fails.
    /// Identify a persisted cross-directory group before opening a writer.
    pub fn is_grouped_move(path: &std::path::Path, id: OpId) -> Result<bool, JournalError> {
        Ok(Self::open_snapshot(path, Limits::default())?.is_move_group(id))
    }
}
impl OperationEngine {
    /// # Errors: returns an error when the operation fails.
    /// Determine whether a committed batch is a move instead of a name edit.
    pub async fn is_grouped_move(&self, id: OpId) -> Result<bool, OperationError> {
        self.journal(move |j| Ok(j.is_move_group(id))).await
    }

    /// # Errors: returns an error when the operation fails.
    /// Move a compatible selection under one durable receipt. None means no
    /// intent or mutation occurred and the caller can use its normal per-item path.
    pub async fn try_move_group(
        &self,
        sources: &[(Uri, LocalIdentity)],
        directory: &Uri,
        context: OpContext,
    ) -> Result<Option<BatchRenameReceipt>, OperationError> {
        if !(2..=10_000).contains(&sources.len()) {
            return Ok(None);
        }
        context.check()?;
        let stat = self
            .0
            .backend
            .stat(directory, Follow::NoFollow, StatSync::Refresh, context.child())
            .await?;
        let Some(dest) = stat.local_identity.filter(|_| stat.kind == EntryKind::Directory) else {
            return Err(VfsError::DestinationChanged { uri: directory.clone() }.into());
        };
        if let Some((path, id)) = &context.destination_guard {
            if path != directory || !id.matches_observation(dest) {
                return Err(VfsError::DestinationChanged { uri: directory.clone() }.into());
            }
        }
        let mut entries = Vec::with_capacity(sources.len());
        for (source, id) in sources {
            let (_, parent) = self.move_parent(source, &context).await?;
            let target = directory.join(leaf(source)).map_err(|e| invalid(&e.to_string()))?;
            let pair = Pair {
                row: BatchRenameEntry {
                    source: source.clone(),
                    target,
                    expected_source: *id,
                    expected_parent: parent,
                },
                other: Some(dest),
            };
            if !pair.valid_move() {
                return Ok(None);
            }
            entries.push(pair);
        }
        self.admit_batch(Some(entries), None, context, None).await.map(Some)
    }

    /// # Errors: returns an error when the operation fails.
    pub(super) async fn preflight_move(
        &self,
        pair: &Pair,
        expected: LocalIdentity,
        sources: &BTreeSet<Vec<u8>>,
        cx: &OpContext,
    ) -> Result<(), OperationError> {
        let (parent, _) = pair.guard(&pair.target)?;
        let raw = parent.local_bytes();
        if sources.contains(raw)
            || raw.iter().enumerate().any(|(i, b)| {
                *b == b'/' && i > 0 && raw.get(..i).is_some_and(|p| sources.contains(p))
            })
        {
            return Err(invalid("destination below moving selection"));
        }
        self.batch_observe(&parent, expected, cx).await?;
        match self
            .0
            .backend
            .stat(&pair.target, Follow::NoFollow, StatSync::Refresh, cx.child())
            .await
        {
            Err(VfsError::NotFound { .. }) => Ok(()),
            Err(e) => Err(e.into()),
            Ok(_) => Err(VfsError::Io {
                uri: Some(pair.target.clone()),
                source: std::io::ErrorKind::AlreadyExists.into(),
            }
            .into()),
        }
    }
}
