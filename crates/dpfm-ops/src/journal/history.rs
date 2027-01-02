//! History for journal.
use super::*;

impl Journal {
    /// # Errors: returns an error when the operation fails.
    /// Discover the last reversible batch without taking the process writer lock.
    /// Never offer an inverse as another forward action, or cross a later mutation.
    pub fn latest_batch(path: &Path) -> Result<Option<OpId>, JournalError> {
        Self::open_snapshot(path, Limits::default())?.last_batch()
    }
    /// # Errors: returns an error when the operation fails.
    /// Discover the latest committed undo group that can be redone.
    pub fn latest_redo(path: &Path) -> Result<Option<OpId>, JournalError> {
        Self::open_snapshot(path, Limits::default())?.last_redo()
    }

    /// # Errors: returns an error when the operation fails.
    pub(crate) fn last_batch(&self) -> Result<Option<OpId>, JournalError> {
        let journal = self;
        if journal.tail_offset.is_some() || journal.unresolved().next().is_some() {
            return Ok(None);
        }
        // Skip only fully compensated inverses of the immediately preceding
        // group. A different commit or an interrupted attempt is a barrier.
        let mut candidate = None;
        let mut rolled_back = std::collections::BTreeSet::new();
        for event in journal.events.iter().rev() {
            if rolled_back.contains(&event.op) {
                if let EventKind::BatchBegin { undo_of, .. } = event.kind {
                    let Some(id) = undo_of else { return Ok(None) };
                    if candidate.replace(id).is_some_and(|prior| prior != id) {
                        return Ok(None);
                    }
                    rolled_back.remove(&event.op);
                }
                continue;
            }
            if matches!(event.kind, EventKind::BatchRolledBack) {
                rolled_back.insert(event.op);
                continue;
            }
            return Ok((rolled_back.is_empty()
                && candidate.is_none_or(|id| id == event.op)
                && matches!(event.kind, EventKind::Commit { warnings: None, .. })
                && journal.batch_available(event.op)?
                && journal.is_forward_batch(event.op))
            .then_some(event.op));
        }
        Ok(None)
    }

    fn is_forward_batch(&self, mut id: OpId) -> bool {
        let mut forward = true;
        for event in
            self.events.iter().rev().filter(|e| matches!(e.kind, EventKind::BatchBegin { .. }))
        {
            if event.op != id {
                continue;
            }
            let EventKind::BatchBegin { undo_of: Some(parent), .. } = event.kind else {
                return forward;
            };
            forward = !forward;
            id = parent;
        }
        false
    }

    /// # Errors: returns an error when the operation fails.
    pub(crate) fn last_redo(&self) -> Result<Option<OpId>, JournalError> {
        let journal = self;
        if journal.tail_offset.is_some() || journal.unresolved().next().is_some() {
            return Ok(None);
        }
        let Some(last) = journal.events.last() else { return Ok(None) };
        if !matches!(last.kind, EventKind::Commit { warnings: None, .. })
            || last.ts < history_cutoff()?
        {
            return Ok(None);
        }
        let op = last.op;
        let Some(parent) = journal.events.iter().find_map(|e| match &e.kind {
            EventKind::BatchBegin { undo_of: Some(parent), .. } if e.op == op => Some(*parent),
            _ => None,
        }) else {
            return Ok(None);
        };
        // Undo removes the original directory. Replaying a move into a
        // new inode would discard the persisted destination precondition.
        if journal.folder_creation(parent).is_some()
            || !journal.is_forward_batch(parent)
            || journal.state(parent) != Some(State::Committed)
            || !journal.batch_available(op)?
        {
            return Ok(None);
        }
        Ok(Some(op))
    }

    /// # Errors: returns an error when the operation fails.
    /// Discover the latest single copy-batch undo record without the writer lock.
    pub fn latest_copy_batch(
        path: &Path,
    ) -> Result<Option<(OpId, Vec<CopyBatchEntry>)>, JournalError> {
        Self::open_snapshot(path, Limits::default())?.last_copy_batch()
    }

    /// # Errors: returns an error when the operation fails.
    pub(crate) fn last_copy_batch(
        &self,
    ) -> Result<Option<(OpId, Vec<CopyBatchEntry>)>, JournalError> {
        crate::journal_copy_batch::last(self, &history_cutoff()?)
    }

    /// # Errors: returns an error when the operation fails.
    pub(crate) fn batch_available(&self, id: OpId) -> Result<bool, JournalError> {
        let cutoff = history_cutoff()?;
        Ok(self.state(id) == Some(State::Committed)
            && self
                .events
                .iter()
                .any(|e| e.op == id && matches!(e.kind, EventKind::BatchBegin { .. }))
            && self.events.iter().any(|e| {
                e.op == id && matches!(e.kind, EventKind::Commit { .. }) && e.ts >= cutoff
            })
            && !self.events.iter().any(|e| {
                matches!(e.kind,EventKind::BatchBegin{undo_of:Some(parent),..} if parent==id)
                    && self.state(e.op) != Some(State::RolledBack)
            }))
    }
}
