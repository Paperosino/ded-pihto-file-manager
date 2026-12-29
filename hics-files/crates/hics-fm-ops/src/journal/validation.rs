//! Cross-event journal validation kept out of `journal.rs` to stay within its line budget.
use super::{Event, EventKind, JournalError, MutationKind};

/// # Errors: returns an error when the operation fails.
/// Validate transfer-method and archive declaration/verification fields against prior events.
///
/// Legacy records (Begin `archive_source` + Commit `copy_method: ArchiveStream`, no
/// `archive_declared`/`archive_verified`) remain valid: only the new declaration fields carry
/// the requirement that a matching verified EOF identity be committed.
pub(super) fn copy_and_archive_event_valid(
    events: &[Event],
    event: &Event,
) -> Result<(), JournalError> {
    if event.copy_method.is_some()
        && (!matches!(event.kind, EventKind::Commit { items: 1, .. })
            || !events.iter().rev().any(|e| {
                e.op == event.op
                    && matches!(e.kind, EventKind::Begin { kind: MutationKind::CopyFile, .. })
            }))
    {
        return Err(JournalError::Invalid("transfer method outside file copy commit"));
    }
    if event.archive_declared.is_some()
        && !matches!(event.kind, EventKind::Begin { kind: MutationKind::CopyFile, .. })
    {
        return Err(JournalError::Invalid("archive declaration outside file copy begin"));
    }
    // A copy window interleaves many operations. Only commits need an archive lookup.
    if !matches!(event.kind, EventKind::Commit { .. }) {
        return if event.archive_verified.is_some() {
            Err(JournalError::Invalid("archive verification outside matching commit"))
        } else {
            Ok(())
        };
    }
    let declared = events.iter().rev().find_map(|prior| {
        if prior.op == event.op && matches!(prior.kind, EventKind::Begin { .. }) {
            prior.archive_declared.as_ref()
        } else {
            None
        }
    });
    match (declared, &event.archive_verified) {
        (Some(expected), Some(actual)) if actual.confirms(expected) => {},
        (Some(_), _) => {
            return Err(JournalError::Invalid("archive commit without matching verified evidence"));
        },
        (None, Some(_)) => {
            return Err(JournalError::Invalid("archive verification outside matching commit"));
        },
        (None, None) => {},
    }
    Ok(())
}
