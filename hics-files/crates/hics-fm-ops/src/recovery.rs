//! Review uncertain outcomes without replaying or deleting filesystem objects.
use crate::{Event, EventKind, Journal, JournalError, MutationKind, ObjectIdentity, OpId, State};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

/// Bounded journal-derived review row. Paths/identities are evidence, not authorization.
#[derive(Clone, Debug, Serialize)]
pub struct RecoveryEntry {
    /// Full ordered streamed batch plan; incomplete plans remain review-only.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub batch: Vec<crate::PersistedEntry>,
    /// Original operation ID.
    pub op: OpId,
    /// Explicit retirement marker from Begin; absent for all legacy/ordinary records.
    /// This distinction is evidence for presentation, never mutation authority.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retirement: Option<crate::RetirementIntent>,
    /// Correlated retained-source operation, absent for ordinary operations.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub restore_of: Option<OpId>,
    /// Intended claim persisted before restore mutation; never a confirmed URI fallback.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub restore_claim: Option<String>,
    /// Last typed restore result, absent across a crash before outcome persistence.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub restore_result: Option<crate::RetainedSourceRestore>,
    /// Original mutation category.
    pub kind: MutationKind,
    /// Source URI, if any.
    pub source: Option<String>,
    /// Destination URI.
    pub target: String,
    /// Original start timestamp; not a monotonic clock.
    pub started: String,
    /// Reconstructed uncertain state.
    pub state: State,
    /// Source observation before mutation, if available.
    pub source_observed: Option<ObjectIdentity>,
    /// Most recent target observation, if available.
    pub target_observed: Option<ObjectIdentity>,
    /// Number of reported completed steps, not proof of durable filesystem changes.
    pub completed_steps: usize,
    /// Requested copy policy, absent for namespace-only operations.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub copy: Option<crate::CopyPolicy>,
    /// Captured checked-mkdir intent, absent for historical namespace records.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mkdir: Option<crate::MkdirPolicy>,
    /// Exclusive empty-file intent; paths are evidence, never deletion authority.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub create_file: Option<crate::CreateFilePolicy>,
    /// Hard-link intent, absent for other operation types.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hardlink: Option<crate::HardlinkPolicy>,
    /// Existing-directory finalization intent, absent for other kinds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub directory_metadata: Option<crate::DirectoryMetadataPolicy>,
    /// Literal symlink copy intent, absent for other kinds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub symlink: Option<crate::SymlinkCopyPolicy>,
}

/// Owned read-only report, without any missing file/parent creation or target-path I/O.
#[derive(Clone, Debug, Serialize)]
pub struct RecoveryReport {
    /// Unresolved operations in original begin order.
    pub pending: Vec<RecoveryEntry>,
    /// Preserved unterminated tail, if present; review cannot repair this condition.
    pub torn_tail_offset: Option<usize>,
    /// Successful copies with explicit metadata losses, newest completion first.
    pub warnings: Vec<CopyWarningEntry>,
}

/// Completed copy with nonfatal metadata losses. Not an unresolved operation.
#[derive(Clone, Debug, Serialize)]
pub struct CopyWarningEntry {
    /// Operation kind; directory metadata warnings are not data-copy receipts.
    pub kind: MutationKind,
    /// Durable operation ID.
    pub op: OpId,
    /// Source URI from its intent.
    pub source: Option<String>,
    /// Destination URI.
    pub target: String,
    /// Terminal event timestamp.
    pub completed: String,
    /// Completed logical data size.
    pub bytes: u64,
    /// Deduplicated metadata losses; no attribute values.
    pub warnings: crate::MetadataWarnings,
}

/// Validated summary of the current segment. Never includes names, URIs or payload bytes.
#[derive(Debug, Serialize)]
pub struct JournalHistory {
    /// Operations in first appearance order.
    pub operations: Vec<HistoryRow>,
    /// An incomplete last line is excluded and never repaired by inspection.
    pub torn_tail_offset: Option<usize>,
}

/// One operation, including batch headers and interrupted operations.
#[derive(Debug, Serialize)]
pub struct HistoryRow {
    /// Stable identifier used in receipts.
    pub op_id: OpId,
    /// Machine-readable mutation class.
    pub kind: &'static str,
    /// Validated final state of the operation in this snapshot.
    pub state: Option<State>,
    /// Copy groups are correlation records, not independent mutations.
    /// True only when the complete group has been recorded.
    pub group_complete: Option<bool>,
    /// Timestamp of the first retained record.
    pub first: String,
    /// Timestamp of the last retained record.
    pub last: String,
    /// Number of records, not a count of affected files.
    pub events: usize,
}
/// Build a review list in original begin order. Reads only journal memory, never paths
/// mentioned by its records. At most the segment's operation limit can be returned.
pub fn recovery_entries(journal: &Journal) -> Vec<RecoveryEntry> {
    let pending: BTreeSet<_> = journal.unresolved().collect();
    let mut steps: BTreeMap<OpId, (usize, Option<ObjectIdentity>)> = BTreeMap::new();
    let mut restore_results = BTreeMap::new();
    for event in journal.events() {
        if !pending.contains(&event.op) {
            continue;
        }
        if let Some(result) = &event.restore_result {
            restore_results.insert(event.op, result);
        }
        if let EventKind::StepDone { observed, .. } = event.kind {
            let entry = steps.entry(event.op).or_default();
            entry.0 += 1;
            entry.1 = observed;
        }
    }
    journal
        .events()
        .iter()
        .filter_map(|event| {
            if !pending.contains(&event.op) {
                return None;
            }
            if let EventKind::BatchBegin { .. } = &event.kind {
                let batch: Vec<_> = journal
                    .events()
                    .iter()
                    .filter_map(|e| {
                        if e.op == event.op {
                            if let EventKind::BatchPlan { entry, .. } = &e.kind {
                                return Some(entry.clone());
                            }
                        }
                        None
                    })
                    .collect();
                let (count, target_observed) = steps.get(&event.op).copied().unwrap_or_default();
                return Some(RecoveryEntry {
                    op: event.op,
                    kind: MutationKind::BatchRename,
                    retirement: None,
                    restore_of: None,
                    restore_claim: None,
                    restore_result: None,
                    source: batch.first().map(|e| e.source.clone()),
                    target: batch.first().map_or_else(|| "file:///".into(), |e| e.target.clone()),
                    started: event.ts.clone(),
                    state: journal.state(event.op)?,
                    source_observed: None,
                    target_observed,
                    completed_steps: count,
                    copy: None,
                    mkdir: None,
                    create_file: None,
                    hardlink: None,
                    directory_metadata: None,
                    symlink: None,
                    batch,
                });
            }
            let EventKind::Begin {
                copy,
                mkdir,
                create_file,
                hardlink,
                kind,
                source,
                target,
                observed,
                directory_metadata,
                symlink,
            } = &event.kind
            else {
                return None;
            };
            let (count, target_observed) = steps.get(&event.op).copied().unwrap_or_default();
            Some(RecoveryEntry {
                batch: Vec::new(),
                op: event.op,
                kind: *kind,
                retirement: event.retirement,
                restore_of: event.restore_of,
                restore_claim: event.restore_claim.clone(),
                restore_result: restore_results.get(&event.op).map(|result| (*result).clone()),
                source: source.clone(),
                target: target.clone(),
                started: event.ts.clone(),
                state: journal.state(event.op)?,
                source_observed: *observed,
                target_observed,
                completed_steps: count,
                copy: *copy,
                mkdir: *mkdir,
                create_file: create_file.as_deref().copied(),
                hardlink: *hardlink,
                directory_metadata: directory_metadata.as_deref().copied(),
                symlink: symlink.as_deref().copied(),
            })
        })
        .collect()
}
/// # Errors: returns an error when the operation fails.
/// Persist explicit user review as a separate append-only terminal event.
/// Does not inspect, move, delete, or claim ownership of any recorded user path.
/// A repeated review is idempotent but still requires a healthy journal.
pub fn acknowledge_reviewed(journal: &mut Journal, op: OpId) -> Result<(), JournalError> {
    if journal.state(op) == Some(State::Reviewed) {
        return journal.sync_for_recovery();
    }
    journal.append(Event::new(op, EventKind::Reviewed)?)
}
/// # Errors: returns an error when the operation fails.
/// Inspect an existing private journal with O_RDONLY and a shared nonblocking lock.
/// This blocking function belongs on a worker or diagnostic CLI thread, never the UI.
pub fn inspect_recovery_file(
    path: &std::path::Path,
    limits: crate::Limits,
) -> Result<RecoveryReport, JournalError> {
    let journal = Journal::open_snapshot(path, limits)?;
    Ok(RecoveryReport {
        pending: recovery_entries(&journal),
        torn_tail_offset: journal.tail_offset(),
        warnings: warning_entries(&journal),
    })
}
/// List durable committed warnings without touching paths mentioned in the journal.
pub fn warning_entries(journal: &Journal) -> Vec<CopyWarningEntry> {
    let begins: BTreeMap<_, _> = journal
        .events()
        .iter()
        .filter_map(|event| {
            if let EventKind::Begin { source, target, kind, .. } = &event.kind {
                Some((event.op, (source, target, kind)))
            } else {
                None
            }
        })
        .collect();
    journal
        .events()
        .iter()
        .rev()
        .filter_map(|event| {
            let EventKind::Commit { warnings: Some(warnings), bytes, .. } = event.kind else {
                return None;
            };
            let (source, target, kind) = begins.get(&event.op)?;
            Some(CopyWarningEntry {
                kind: **kind,
                op: event.op,
                source: (*source).clone(),
                target: (*target).clone(),
                completed: event.ts.clone(),
                bytes,
                warnings,
            })
        })
        .collect()
}

/// # Errors: returns an error when the operation fails.
/// Inspect under a shared nonblocking lock and release it before writing output.
pub fn inspect_history(path: &std::path::Path) -> Result<JournalHistory, JournalError> {
    let journal = Journal::open_snapshot(path, crate::Limits::default())?;
    let mut positions = BTreeMap::<OpId, usize>::new();
    let mut operations = Vec::<HistoryRow>::new();
    for event in journal.events() {
        if let Some(&index) = positions.get(&event.op) {
            let row = operations.get_mut(index).ok_or(JournalError::Corrupt(0))?;
            if let EventKind::CopyPart { index, count, .. } = &event.kind {
                row.group_complete = Some(index.checked_add(1) == Some(*count));
            }
            row.events += 1;
            row.last.clone_from(&event.ts);
            continue;
        }
        let kind = match &event.kind {
            EventKind::Begin { kind, .. } => kind.report_name(),
            EventKind::BatchBegin { .. } => "batch-rename",
            EventKind::CopyPart { .. } | EventKind::CopyBatch { .. } => "batch-copy",
            _ => return Err(JournalError::Corrupt(0)),
        };
        let state = journal.state(event.op);
        let group_complete = match &event.kind {
            EventKind::CopyPart { index, count, .. } => Some(index.checked_add(1) == Some(*count)),
            EventKind::CopyBatch { .. } => Some(true),
            _ => None,
        };
        positions.insert(event.op, operations.len());
        operations.push(HistoryRow {
            op_id: event.op,
            kind,
            state,
            group_complete,
            first: event.ts.clone(),
            last: event.ts.clone(),
            events: 1,
        });
    }
    Ok(JournalHistory { operations, torn_tail_offset: journal.tail_offset() })
}
