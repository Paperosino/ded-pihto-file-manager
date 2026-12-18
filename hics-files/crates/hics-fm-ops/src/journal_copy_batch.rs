//! Copy-batch journal record validation and undo discovery, kept out of journal.rs.
use crate::engine::batch::BatchIdentity;
use crate::journal::{Event, EventKind, Journal, JournalError, OpId};
use hics_fm_core::Uri;

/// One created target of a completed copy group.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CopyBatchEntry {
    /// Exact created target URI.
    pub target: String,
    /// Observed target identity, never a path-only deletion permission.
    pub identity: BatchIdentity,
}

pub(super) fn valid(event: &Event, limit: usize) -> Result<(), JournalError> {
    let EventKind::CopyBatch { entries } = &event.kind else { return Ok(()) };
    if entries.is_empty() || entries.len() > 10_000 {
        return Err(JournalError::Invalid("copy batch requires 1..10000 entries"));
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut bytes = event.ts.len();
    for entry in entries {
        if !seen.insert(entry.target.clone())
            || Uri::parse(&entry.target).is_err()
            || entry.identity.object.inode == 0
            || entry.identity.object.birth.is_some_and(|(_, n)| n >= 1_000_000_000)
        {
            return Err(JournalError::Invalid("invalid copy batch entry"));
        }
        bytes = bytes.checked_add(entry.target.len() + 96).ok_or(JournalError::Capacity)?;
    }
    if bytes > limit {
        return Err(JournalError::Capacity);
    }
    Ok(())
}

pub(super) fn last(
    journal: &Journal,
    cutoff: &str,
) -> Result<Option<(OpId, Vec<CopyBatchEntry>)>, JournalError> {
    if journal.tail_offset().is_some() || journal.unresolved().next().is_some() {
        return Ok(None);
    }
    let Some(last) = journal.events().last() else { return Ok(None) };
    let (op, entries) = match &last.kind {
        EventKind::CopyBatch { entries } => (last.op, entries.clone()),
        _ => return Ok(None),
    };
    if !journal.events().iter().any(|e| {
        e.op == op && matches!(e.kind, EventKind::CopyBatch { .. }) && e.ts.as_str() >= cutoff
    }) {
        return Ok(None);
    }
    Ok(Some((op, entries)))
}
