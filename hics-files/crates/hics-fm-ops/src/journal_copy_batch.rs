//! Copy-batch journal record validation and undo discovery, kept out of journal.rs.
use crate::batch_entry::BatchIdentity;
use crate::journal::{Event, EventKind, Journal, JournalError, OpId};
use hics_fm_core::Uri;
use std::collections::HashSet;

/// One created target of a completed copy group.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CopyBatchEntry {
    /// Exact created target URI.
    pub target: String,
    /// Observed target identity, never a path-only deletion permission.
    pub identity: BatchIdentity,
}

/// # Errors: returns an error when the operation fails.
pub(super) fn valid(event: &Event, limit: usize) -> Result<(), JournalError> {
    validate_targets(event, limit, &mut HashSet::new())
}

fn validate_targets<'a>(
    event: &'a Event,
    limit: usize,
    seen: &mut HashSet<&'a str>,
) -> Result<(), JournalError> {
    let (EventKind::CopyBatch { entries } | EventKind::CopyPart { entries, .. }) = &event.kind
    else {
        return Ok(());
    };
    if entries.is_empty() || entries.len() > 10_000 {
        return Err(JournalError::Invalid("copy batch requires 1..10000 entries"));
    }
    let mut bytes = event.ts.len();
    for entry in entries {
        if !seen.insert(entry.target.as_str()) {
            return Err(JournalError::Invalid("duplicate copy batch target"));
        }
        if Uri::parse(&entry.target).is_err()
            || entry.identity.copy_undo.as_ref().is_some_and(|guard| {
                guard.parent.inode == 0
                    || guard.parent.birth.is_some_and(|(_, ns)| ns >= 1_000_000_000)
                    || guard
                        .version
                        .is_some_and(|(_, m, c)| m.nsec >= 1_000_000_000 || c.nsec >= 1_000_000_000)
            })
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

/// # Errors: returns an error when the operation fails.
pub(super) fn last(
    journal: &Journal,
    cutoff: &str,
) -> Result<Option<(OpId, Vec<CopyBatchEntry>)>, JournalError> {
    if journal.tail_offset().is_some() || journal.unresolved().next().is_some() {
        return Ok(None);
    }
    let Some(last) = journal.events().last() else { return Ok(None) };
    if last.ts.as_str() < cutoff {
        return Ok(None);
    }
    let entries = match &last.kind {
        EventKind::CopyBatch { entries } => entries.clone(),
        EventKind::CopyPart { index, count, .. } if index + 1 == *count => {
            let mut all = Vec::new();
            for part in journal
                .events()
                .len()
                .checked_sub(*count)
                .and_then(|start| journal.events().get(start..))
                .ok_or(JournalError::Corrupt(0))?
            {
                if let EventKind::CopyPart { entries, .. } = &part.kind {
                    all.extend_from_slice(entries);
                }
            }
            all
        },
        _ => return Ok(None),
    };
    Ok(Some((last.op, entries)))
}
/// # Errors: returns an error when the operation fails.
pub(super) fn split(
    op: OpId,
    entries: Vec<CopyBatchEntry>,
    limit: usize,
) -> Result<Vec<Event>, JournalError> {
    // Replay checks the group limit on the last record. Enforce it before
    // splitting too, so no oversized group can leave a valid-looking prefix.
    if !(1..=10_000).contains(&entries.len()) {
        return Err(JournalError::Invalid("copy batch requires 1..10000 entries"));
    }
    // Bound the encoded record, including JSON escaping. Reserve room for
    // envelope, timestamp and both indices before allocating each part.
    let mut groups = Vec::new();
    let mut current = Vec::new();
    let mut used = 256;
    let mut scratch = Vec::new();
    let mut seen = HashSet::with_capacity(entries.len());
    for entry in entries {
        // JSON string escaping cannot shorten the original UTF-8 bytes.
        if entry.target.len() > limit {
            return Err(JournalError::Capacity);
        }
        scratch.clear();
        serde_json::to_writer(&mut scratch, &entry).map_err(|_| JournalError::Capacity)?;
        let n = scratch.len() + 1;
        if used + n > limit && !current.is_empty() {
            groups.push(std::mem::take(&mut current));
            used = 256;
        }
        used += n;
        current.push(entry);
    }
    groups.push(current);
    let count = groups.len();
    let events = groups
        .into_iter()
        .enumerate()
        .map(|(index, entries)| {
            let kind = if count == 1 {
                EventKind::CopyBatch { entries }
            } else {
                EventKind::CopyPart { index, count, entries }
            };
            Event::new(op, kind)
        })
        .collect::<Result<Vec<_>, _>>()?;
    // One set across all parts catches both intra- and inter-record duplicates
    // during preflight, before append_copy can publish the first line.
    for event in &events {
        validate_targets(event, limit, &mut seen)?;
    }
    Ok(events)
}

/// # Errors: returns an error when the operation fails.
pub(super) fn check_part(
    journal: &Journal,
    event: &Event,
    index: usize,
    count: usize,
) -> Result<(), JournalError> {
    let events = journal.events();
    let invalid = JournalError::Invalid("invalid copy group sequence");
    if !(2..=10_000).contains(&count) || index >= count || journal.state(event.op).is_some() {
        return Err(invalid);
    }
    if index == 0 {
        if events.iter().any(|e| e.op == event.op) {
            return Err(invalid);
        }
    } else if !events.last().is_some_and(|e| {
        e.op == event.op
            && matches!(e.kind,EventKind::CopyPart{index:i,count:c,..} if i+1==index && c==count)
    }) {
        return Err(invalid);
    }
    if index + 1 == count {
        let mut targets = HashSet::new();
        for part in events.iter().rev().take(index).chain(std::iter::once(event)) {
            let EventKind::CopyPart { entries, .. } = &part.kind else { return Err(invalid) };
            for entry in entries {
                if !targets.insert(&entry.target) || targets.len() > 10_000 {
                    return Err(invalid);
                }
            }
        }
    }
    Ok(())
}
