//! Explicit review never changes recorded filesystem objects or asserts success.
use hics_fm_core::Uri;
use hics_fm_ops::{
    Event, EventKind, Journal, JournalError, Limits, MutationKind, OpId, State,
    acknowledge_reviewed, recovery_entries,
};
use std::{fs, os::unix::fs::symlink};
fn begin(id: OpId, target: String) -> Result<Event, JournalError> {
    Event::new(
        id,
        EventKind::Begin {
            symlink: None,
            directory_metadata: None,
            hardlink: None,
            mkdir: None,
            create_file: None,
            copy: None,
            observed: None,
            kind: MutationKind::Mkdir,
            source: None,
            target,
        },
    )
}
#[test]
fn review_is_append_only_preserves_objects_and_survives_reopen()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("undo.jsonl");
    let target = root.path().join("foreign-data");
    fs::write(&target, b"must remain untouched")?;
    let link = root.path().join("foreign-link");
    symlink(&target, &link)?;
    let target_uri = Uri::from_absolute_bytes(link.as_os_str().as_encoded_bytes())?.to_string();
    let id = OpId::new()?;
    let mut journal = Journal::open(&path, Limits::default())?;
    journal.append(begin(id, target_uri.clone())?)?;
    journal.append(Event::new(
        id,
        EventKind::StepDone {
            observed: None,
            step: 0,
            created: Some(target_uri.clone()),
            tmp: None,
            unsafe_direct: false,
        },
    )?)?;
    let report = recovery_entries(&journal);
    assert_eq!(report.len(), 1);
    assert_eq!(report[0].target, target_uri);
    assert_eq!(report[0].completed_steps, 1);
    assert_eq!(report[0].state, State::Pending);
    let prefix = fs::read(&path)?;
    acknowledge_reviewed(&mut journal, id)?;
    assert_eq!(journal.state(id), Some(State::Reviewed));
    assert!(recovery_entries(&journal).is_empty(), "reviewed operation still offered for recovery");
    assert!(fs::read(&path)?.starts_with(&prefix), "review rewrote the journal prefix at {path:?}");
    let reviewed = fs::read(&path)?;
    acknowledge_reviewed(&mut journal, id)?;
    assert_eq!(fs::read(&path)?, reviewed); // repeated acknowledgement does not append again.
    drop(journal);
    let loaded = Journal::open_existing(&path, Limits::default())?;
    assert_eq!(loaded.state(id), Some(State::Reviewed));
    assert!(loaded.unresolved().next().is_none(), "reopened journal still has pending review");
    assert_eq!(fs::read(&target)?, b"must remain untouched");
    assert_eq!(fs::read_link(&link)?, target);
    assert!(
        matches!(loaded.events().last().map(|event| &event.kind), Some(EventKind::Reviewed)),
        "last event after reopening must be Reviewed"
    );
    assert!(
        !loaded.events().iter().any(|event| matches!(event.kind, EventKind::Commit { .. })),
        "review fabricated a commit"
    );
    Ok(())
}
#[test]
fn completed_operations_cannot_be_reclassified_and_missing_logs_are_not_created()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("undo.jsonl");
    assert!(
        matches!(Journal::open_existing(&path, Limits::default()), Err(JournalError::Io(error)) if error.kind() == std::io::ErrorKind::NotFound),
        "missing journal did not return NotFound"
    );
    hics_fm_test_fs::assert_absent!(path);
    let id = OpId::new()?;
    let unknown = OpId::new()?;
    let mut journal = Journal::open(&path, Limits::default())?;
    journal.append(begin(id, "file:///tmp/no-target-access".into())?)?;
    journal.append(Event::new(id, EventKind::Commit { warnings: None, items: 1, bytes: 0 })?)?;
    let before = fs::read(&path)?;
    assert!(
        matches!(acknowledge_reviewed(&mut journal, id), Err(JournalError::Invalid(_))),
        "completed ID {id:?} accepted as pending"
    );
    assert!(
        matches!(acknowledge_reviewed(&mut journal, unknown), Err(JournalError::Invalid(_))),
        "unknown ID {unknown:?} accepted for review"
    );
    assert_eq!(fs::read(&path)?, before);
    assert_eq!(journal.state(id), Some(State::Committed));
    Ok(())
}
#[test]
fn torn_tail_blocks_acknowledgement_without_changing_any_original_bytes()
-> Result<(), Box<dyn std::error::Error>> {
    use std::io::Write;
    let root = tempfile::tempdir()?;
    let path = root.path().join("undo.jsonl");
    let id = OpId::new()?;
    let mut journal = Journal::open(&path, Limits::default())?;
    journal.append(begin(id, "file:///tmp/untouched".into())?)?;
    drop(journal);
    fs::OpenOptions::new().append(true).open(&path)?.write_all(b"{torn")?;
    let before = fs::read(&path)?;
    let mut journal = Journal::open_existing(&path, Limits::default())?;
    assert!(journal.tail_offset().is_some(), "truncated journal has no tail offset");
    assert!(
        matches!(acknowledge_reviewed(&mut journal, id), Err(JournalError::TornTail)),
        "review bypassed TornTail protection"
    );
    assert_eq!(fs::read(path)?, before);
    assert_eq!(journal.state(id), Some(State::Pending));
    Ok(())
}
#[test]
fn abort_with_steps_can_be_reviewed_and_releases_unused_terminal_reservation()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("undo.jsonl");
    let id = OpId::new()?;
    let other = OpId::new()?;
    let mut journal = Journal::open(
        &path,
        Limits { bytes: 32768, record_bytes: 4096, events: 6, operations: 3 },
    )?;
    journal.reserve(id, 3, 4096)?;
    journal.reserve(other, 3, 4096)?;
    journal.append(begin(id, "file:///tmp/not-accessed".into())?)?;
    acknowledge_reviewed(&mut journal, id)?; // leaves one unused reserved event, which must be released.
    let next = OpId::new()?;
    journal.append(begin(next, "file:///tmp/not-accessed-either".into())?)?;
    assert_eq!(journal.state(id), Some(State::Reviewed));
    drop(journal);
    let second = root.path().join("second.jsonl");
    let mut journal = Journal::open(&second, Limits::default())?;
    journal.append(begin(id, "file:///tmp/no-filesystem-reads".into())?)?;
    journal.append(Event::new(
        id,
        EventKind::StepDone {
            observed: None,
            step: 0,
            created: None,
            tmp: None,
            unsafe_direct: false,
        },
    )?)?;
    journal.append(Event::new(
        id,
        EventKind::Abort { reason: "old writer returned after an incomplete rollback".into() },
    )?)?;
    assert_eq!(recovery_entries(&journal)[0].state, State::Aborted);
    acknowledge_reviewed(&mut journal, id)?;
    assert!(journal.unresolved().next().is_none(), "reviewed abort still pending");
    Ok(())
}
