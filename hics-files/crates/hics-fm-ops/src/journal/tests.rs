//! Writer lifetime and journal failure injection.

use super::*;
#[test]
fn inherited_descriptor_does_not_extend_journal_ownership() -> Result<(), Box<dyn std::error::Error>>
{
    let root = tempfile::tempdir()?;
    let path = root.path().join("undo.jsonl");
    let writer = Journal::open(&path, Limits::default())?;
    let inherited = writer.file.try_clone()?;
    assert!(
        matches!(Journal::open_snapshot(&path,Limits::default()), Err(JournalError::Io(e)) if e.kind()==std::io::ErrorKind::WouldBlock),
        "live writer must exclude recovery reader for {path:?}"
    );
    drop(writer);
    let reader = Journal::open_snapshot(&path, Limits::default())?;
    let inherited_reader = reader.file.try_clone()?;
    drop(reader);
    let next = Journal::open_existing(&path, Limits::default())?;
    drop((inherited, inherited_reader));
    assert!(
        matches!(Journal::open_existing(&path,Limits::default()),Err(JournalError::Io(e)) if e.kind()==std::io::ErrorKind::WouldBlock),
        "closing stale descriptors must not release the next owner's lock for {path:?}"
    );
    drop(next);
    Ok(())
}
#[test]
fn failed_write_poisoning_prevents_further_append() -> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("undo.jsonl");
    let mut journal = Journal::open(&path, Limits::default())?;
    // Fault injection: replace only this private test writer with a read-only FD.
    journal.file = File::open(&path)?;
    let event = Event::new(
        OpId::new()?,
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
            target: "file:///tmp/new".into(),
        },
    )?;
    assert!(
        matches!(journal.append(event.clone()), Err(JournalError::Io(_))),
        "read-only journal descriptor must fail the write"
    );
    assert!(
        matches!(journal.append(event), Err(JournalError::Poisoned)),
        "append after write failure must be poisoned"
    );
    assert!(journal.events().is_empty(), "failed write must not admit an in-memory event");
    assert_eq!(
        std::fs::metadata(path)?.len(),
        0,
        "failed write must leave the empty journal unchanged"
    );
    Ok(())
}
#[test]
fn boundary_sync_failure_after_write_poisoning_is_not_reported_as_success()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("undo.jsonl");
    let mut journal = Journal::open(&path, Limits::default())?;
    use rustix::pipe::{PipeFlags, pipe_with};
    let (input, output) = pipe_with(PipeFlags::CLOEXEC | PipeFlags::NONBLOCK)?;
    let mut reader = File::from(input);
    journal.file = File::from(output);
    let event = Event::new(
        OpId::new()?,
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
            target: "file:///tmp/new".into(),
        },
    )?;
    assert!(
        matches!(journal.append(event.clone()), Err(JournalError::Io(_))),
        "fsync on the test pipe must reject the boundary"
    );
    let mut bytes = [0; 4096];
    assert!(reader.read(&mut bytes)? > 0, "sync failure must occur after bytes reached the pipe");
    assert!(
        matches!(journal.append(event), Err(JournalError::Poisoned)),
        "append after failed fsync must remain poisoned"
    );
    assert!(journal.events().is_empty(), "unsynced boundary must not be replayable in memory");
    Ok(())
}
#[test]
fn snapshot_is_not_an_append_capability() -> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("undo.jsonl");
    drop(Journal::open(&path, Limits::default())?);
    let mut snapshot = Journal::open_snapshot(&path, Limits::default())?;
    let event = Event::new(
        OpId::new()?,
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
            target: "file:///tmp/never-touched".into(),
        },
    )?;
    assert!(
        matches!(snapshot.append(event), Err(JournalError::ReadOnly)),
        "read-only snapshot must reject append"
    );
    assert!(
        matches!(snapshot.sync_for_recovery(), Err(JournalError::ReadOnly)),
        "read-only snapshot must reject recovery sync"
    );
    assert_eq!(std::fs::metadata(path)?.len(), 0, "snapshot must not change file length");
    Ok(())
}
