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

fn archive_decl(crc: Option<u32>) -> hics_fm_vfs::ArchiveSourceIdentity {
    hics_fm_vfs::ArchiveSourceIdentity {
        container_device_major: 8,
        container_device_minor: 1,
        container_inode: 42,
        container_size: 4096,
        container_mtime_sec: 10,
        container_mtime_nsec: 11,
        container_ctime_sec: 12,
        container_ctime_nsec: 13,
        member_uri: "archive:///hics-test/source.tar!/member.bin".into(),
        member_size: 512,
        member_crc32: crc,
    }
}

fn archive_evidence(
    declared: &hics_fm_vfs::ArchiveSourceIdentity,
) -> hics_fm_vfs::VerifiedSourceIdentity {
    let crc = declared.member_crc32;
    hics_fm_vfs::VerifiedSourceIdentity {
        member_uri: declared.member_uri.clone(),
        verified_size: declared.member_size,
        declared_crc32: crc,
        verified_crc32: crc,
        crc_policy: if crc.is_some() {
            hics_fm_vfs::StreamCrcPolicy::Declared
        } else {
            hics_fm_vfs::StreamCrcPolicy::NotDeclared
        },
        container_device_major: declared.container_device_major,
        container_device_minor: declared.container_device_minor,
        container_inode: declared.container_inode,
        container_size: declared.container_size,
        container_mtime_sec: declared.container_mtime_sec,
        container_mtime_nsec: declared.container_mtime_nsec,
        container_ctime_sec: declared.container_ctime_sec,
        container_ctime_nsec: declared.container_ctime_nsec,
        container_revalidated: true,
    }
}

fn copy_begin(op: OpId) -> Result<Event, JournalError> {
    Event::new(
        op,
        EventKind::Begin {
            symlink: None,
            directory_metadata: None,
            hardlink: None,
            mkdir: None,
            create_file: None,
            copy: Some(crate::CopyPolicy::from(hics_fm_vfs::CopyFileOptions::private_data())),
            observed: None,
            kind: MutationKind::CopyFile,
            source: Some("archive:///hics-test/source.tar!/member.bin".into()),
            target: "file:///hics-test/target.bin".into(),
        },
    )
}

fn copy_commit(
    op: OpId,
    verified: Option<hics_fm_vfs::VerifiedSourceIdentity>,
) -> Result<Event, JournalError> {
    let mut event = Event::new(op, EventKind::Commit { warnings: None, items: 1, bytes: 512 })?;
    event.copy_method = Some(hics_fm_vfs::CopyMethod::ArchiveStream);
    event.archive_verified = verified;
    Ok(event)
}

fn append_rejected_pair(
    label: &str,
    begin: Event,
    commit: Event,
) -> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("undo.jsonl");
    let mut journal = Journal::open(&path, Limits::default())?;
    journal.append(begin)?;
    let result = journal.append(commit);
    assert!(
        matches!(result, Err(JournalError::Invalid(_))),
        "{label}: commit must be rejected as Invalid, got {result:?}"
    );
    drop(journal);
    let reopened = Journal::open_existing(&path, Limits::default())?;
    assert!(
        reopened.events().iter().all(|event| !matches!(event.kind, EventKind::Commit { .. })),
        "{label}: rejected commit must not be persisted: {:?}",
        reopened.events()
    );
    Ok(())
}

fn append_rejected_after_legacy_begin(
    label: &str,
    begin: Event,
    commit: Event,
) -> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("undo.jsonl");
    drop(Journal::open(&path, Limits::default())?);
    let line = format!("{}\n", serde_json::to_string(&begin)?);
    let mut file = std::fs::OpenOptions::new().append(true).open(&path)?;
    std::io::Write::write_all(&mut file, line.as_bytes())?;
    drop(file);
    let mut journal = Journal::open_existing(&path, Limits::default())?;
    assert_eq!(journal.events().len(), 1, "{label}: legacy Begin must be readable");
    let result = journal.append(commit);
    assert!(
        matches!(result, Err(JournalError::Invalid(_))),
        "{label}: commit must be rejected as Invalid, got {result:?}"
    );
    drop(journal);
    let reopened = Journal::open_existing(&path, Limits::default())?;
    assert!(
        reopened.events().iter().all(|event| !matches!(event.kind, EventKind::Commit { .. })),
        "{label}: rejected commit must not be persisted: {:?}",
        reopened.events()
    );
    Ok(())
}

#[test]
fn legacy_archive_stream_journal_without_verified_fields_still_opens()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("undo.jsonl");
    let op = OpId::new()?;
    let legacy = archive_decl(Some(0x1234_5678));
    let mut begin = copy_begin(op)?;
    begin.archive_source = Some(legacy.clone());
    let mut commit = Event::new(op, EventKind::Commit { warnings: None, items: 1, bytes: 512 })?;
    commit.copy_method = Some(hics_fm_vfs::CopyMethod::ArchiveStream);
    let text = format!("{}\n{}\n", serde_json::to_string(&begin)?, serde_json::to_string(&commit)?);
    assert!(
        !text.contains("archive_declared") && !text.contains("archive_verified"),
        "legacy fixture must omit the new archive fields: {text}"
    );
    assert!(
        text.contains("\"member_crc32\":305419896"),
        "legacy numeric member_crc32 must be present in the old archive_source: {text}"
    );
    drop(Journal::open(&path, Limits::default())?);
    let mut file = std::fs::OpenOptions::new().append(true).open(&path)?;
    std::io::Write::write_all(&mut file, text.as_bytes())?;
    let reopened = Journal::open_existing(&path, Limits::default())?;
    assert_eq!(reopened.state(op), Some(State::Committed), "legacy archive copy state");
    assert_eq!(reopened.events().len(), 2, "legacy archive copy event count");
    let stored_begin = &reopened.events()[0];
    assert_eq!(
        stored_begin.archive_source.as_ref(),
        Some(&legacy),
        "legacy Begin archive_source must survive replay"
    );
    assert!(
        stored_begin.archive_declared.is_none(),
        "legacy Begin must not acquire archive_declared on replay"
    );
    let stored_commit = &reopened.events()[1];
    assert_eq!(
        stored_commit.copy_method,
        Some(hics_fm_vfs::CopyMethod::ArchiveStream),
        "legacy Commit copy_method must be ArchiveStream"
    );
    assert!(
        stored_commit.archive_verified.is_none(),
        "legacy Commit must not acquire archive_verified on replay"
    );
    Ok(())
}

#[test]
fn new_archive_declared_and_verified_records_roundtrip_for_zip_and_tar()
-> Result<(), Box<dyn std::error::Error>> {
    for (label, crc) in [("ZIP", Some(0x89ab_cdef)), ("TAR", None)] {
        let root = tempfile::tempdir()?;
        let path = root.path().join("undo.jsonl");
        let op = OpId::new()?;
        let declared = archive_decl(crc);
        let verified = archive_evidence(&declared);
        let mut begin = copy_begin(op)?;
        begin.archive_declared = Some(declared.clone());
        let commit = copy_commit(op, Some(verified.clone()))?;
        assert!(
            begin.archive_source.is_none() && commit.archive_source.is_none(),
            "{label}: new archive records must leave archive_source empty"
        );
        let mut journal = Journal::open(&path, Limits::default())?;
        journal.append(begin.clone())?;
        journal.append(commit.clone())?;
        assert_eq!(journal.state(op), Some(State::Committed), "{label}: append state");
        drop(journal);
        let reopened = Journal::open_existing(&path, Limits::default())?;
        assert_eq!(
            reopened.events().to_vec(),
            vec![begin, commit],
            "{label}: reopened new archive records must roundtrip"
        );
        let text = std::fs::read_to_string(&path)?;
        assert!(
            !text.contains("\"archive_source\""),
            "{label}: new records must not write legacy archive_source: {text}"
        );
        assert!(
            text.contains("\"archive_declared\"") && text.contains("\"archive_verified\""),
            "{label}: new records must persist archive_declared and archive_verified: {text}"
        );
    }
    Ok(())
}

#[test]
fn archive_declaration_is_only_valid_on_file_copy_begin() -> Result<(), Box<dyn std::error::Error>>
{
    let root = tempfile::tempdir()?;
    let path = root.path().join("undo.jsonl");
    let mut journal = Journal::open(&path, Limits::default())?;
    let op = OpId::new()?;
    let mut mkdir = Event::new(
        op,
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
            target: "file:///hics-test/dir".into(),
        },
    )?;
    mkdir.archive_declared = Some(archive_decl(None));
    let result = journal.append(mkdir);
    assert!(
        matches!(result, Err(JournalError::Invalid(_))),
        "archive_declared on a mkdir Begin must be Invalid, got {result:?}"
    );
    let op2 = OpId::new()?;
    let begin = copy_begin(op2)?;
    journal.append(begin)?;
    let mut step = Event::new(
        op2,
        EventKind::StepDone {
            observed: None,
            step: 0,
            created: Some("file:///hics-test/target.bin".into()),
            tmp: None,
            unsafe_direct: false,
        },
    )?;
    step.archive_declared = Some(archive_decl(None));
    let result = journal.append(step);
    assert!(
        matches!(result, Err(JournalError::Invalid(_))),
        "archive_declared on StepDone must be Invalid, got {result:?}"
    );
    Ok(())
}

#[test]
fn archive_commit_requires_matching_verified_evidence() -> Result<(), Box<dyn std::error::Error>> {
    let zip_declared = archive_decl(Some(0x1234_5678));
    let tar_declared = archive_decl(None);

    let op = OpId::new()?;
    let mut begin = copy_begin(op)?;
    begin.archive_declared = Some(zip_declared.clone());
    append_rejected_pair(
        "declared Begin without archive_verified Commit",
        begin,
        copy_commit(op, None)?,
    )?;

    let op = OpId::new()?;
    let mut begin = copy_begin(op)?;
    begin.archive_declared = Some(zip_declared.clone());
    let mut wrong = archive_evidence(&zip_declared);
    wrong.container_inode += 1;
    append_rejected_pair(
        "verified evidence with a different container inode",
        begin,
        copy_commit(op, Some(wrong))?,
    )?;

    let op = OpId::new()?;
    let begin = copy_begin(op)?;
    append_rejected_pair(
        "archive_verified Commit without archive_declared Begin",
        begin,
        copy_commit(op, Some(archive_evidence(&tar_declared)))?,
    )?;

    let op = OpId::new()?;
    let mut begin = copy_begin(op)?;
    begin.archive_source = Some(zip_declared.clone());
    append_rejected_after_legacy_begin(
        "archive_verified Commit matching only a legacy archive_source Begin",
        begin,
        copy_commit(op, Some(archive_evidence(&zip_declared)))?,
    )?;

    let op = OpId::new()?;
    let mut begin = copy_begin(op)?;
    begin.archive_declared = Some(zip_declared.clone());
    let mut policy_mismatch = archive_evidence(&zip_declared);
    policy_mismatch.crc_policy = hics_fm_vfs::StreamCrcPolicy::NotDeclared;
    policy_mismatch.verified_crc32 = None;
    append_rejected_pair(
        "ZIP declaration with NotDeclared verified CRC policy",
        begin,
        copy_commit(op, Some(policy_mismatch))?,
    )?;

    let op = OpId::new()?;
    let mut begin = copy_begin(op)?;
    begin.archive_declared = Some(tar_declared.clone());
    let mut tar_crc_claim = archive_evidence(&tar_declared);
    tar_crc_claim.declared_crc32 = Some(0);
    tar_crc_claim.verified_crc32 = Some(0);
    tar_crc_claim.crc_policy = hics_fm_vfs::StreamCrcPolicy::Declared;
    append_rejected_pair(
        "TAR declaration with a claimed content CRC",
        begin,
        copy_commit(op, Some(tar_crc_claim))?,
    )?;
    Ok(())
}

#[test]
fn archive_verified_is_only_valid_on_a_matching_commit() -> Result<(), Box<dyn std::error::Error>> {
    let declared = archive_decl(Some(0x0bad_f00d));
    let verified = archive_evidence(&declared);

    let root = tempfile::tempdir()?;
    let path = root.path().join("undo.jsonl");
    let mut journal = Journal::open(&path, Limits::default())?;
    let op = OpId::new()?;
    let mut begin = copy_begin(op)?;
    begin.archive_verified = Some(verified.clone());
    let result = journal.append(begin);
    assert!(
        matches!(result, Err(JournalError::Invalid(_))),
        "archive_verified on Begin must be Invalid, got {result:?}"
    );

    let op = OpId::new()?;
    let mut begin = copy_begin(op)?;
    begin.archive_declared = Some(declared.clone());
    journal.append(begin)?;
    let mut step = Event::new(
        op,
        EventKind::StepDone {
            observed: None,
            step: 0,
            created: Some("file:///hics-test/target.bin".into()),
            tmp: None,
            unsafe_direct: false,
        },
    )?;
    step.archive_verified = Some(verified.clone());
    let result = journal.append(step);
    assert!(
        matches!(result, Err(JournalError::Invalid(_))),
        "archive_verified on StepDone must be Invalid, got {result:?}"
    );

    let mut commit = copy_commit(op, Some(verified))?;
    commit.archive_declared = Some(declared);
    let result = journal.append(commit);
    assert!(
        matches!(result, Err(JournalError::Invalid(_))),
        "archive_declared on Commit must be Invalid, got {result:?}"
    );
    Ok(())
}

#[test]
fn copy_history_rotation_preserves_exact_suffix_and_refuses_external_edits()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("undo.jsonl");
    let limits = Limits { operations: 2, ..Limits::default() };
    let mut journal = Journal::open(&path, limits)?;
    for _ in 0..2 {
        let op = OpId::new()?;
        journal.append(copy_begin(op)?)?;
        journal.append(Event::new(
            op,
            EventKind::StepDone {
                observed: None,
                step: 0,
                created: Some("file:///hics-test/target.bin".into()),
                tmp: None,
                unsafe_direct: false,
            },
        )?)?;
        journal
            .append(Event::new(op, EventKind::Commit { warnings: None, items: 1, bytes: 512 })?)?;
    }
    let raw = std::fs::read(&path)?;
    let mut edited = raw.clone();
    edited[0] = b'!';
    std::fs::write(&path, edited.clone())?;
    assert!(
        matches!(journal.reserve(OpId::new()?, 3, 4096), Err(JournalError::UnsafeFile)),
        "rotation must not overwrite an external same-size edit"
    );
    assert_eq!(std::fs::read(&path)?, edited, "external bytes must survive refusal");
    std::fs::write(&path, &raw)?;
    journal.reserve(OpId::new()?, 3, 4096)?;
    let suffix =
        raw.split_inclusive(|b| *b == b'\n').skip(3).flatten().copied().collect::<Vec<_>>();
    assert_eq!(std::fs::read(&path)?, suffix, "rotation must remove exactly the oldest copy");
    drop(journal);
    let reopened = Journal::open_existing(&path, limits)?;
    assert_eq!(reopened.events().len(), 3, "the other copy must replay completely");
    Ok(())
}

#[test]
fn copy_slot_reclamation_requires_exact_ordered_job_history()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("undo.jsonl");
    let limits = Limits { operations: 4, ..Limits::default() };
    let mut journal = Journal::open(&path, limits)?;
    let mut ids = Vec::new();
    for _ in 0..4 {
        let op = OpId::new()?;
        ids.push(op);
        journal.append(copy_begin(op)?)?;
        journal.append(Event::new(
            op,
            EventKind::StepDone {
                observed: None,
                step: 0,
                created: Some("file:///hics-test/target.bin".into()),
                tmp: None,
                unsafe_direct: false,
            },
        )?)?;
        journal
            .append(Event::new(op, EventKind::Commit { warnings: None, items: 1, bytes: 512 })?)?;
    }
    let raw = std::fs::read(&path)?;
    ids.swap(0, 1);
    journal.prepare_copy_slots(&ids, 2)?;
    assert_eq!(std::fs::read(&path)?, raw, "different history must not be rotated early");
    ids.swap(0, 1);
    journal.prepare_copy_slots(&ids, 2)?;
    let suffix =
        raw.split_inclusive(|b| *b == b'\n').skip(6).flatten().copied().collect::<Vec<_>>();
    assert_eq!(std::fs::read(&path)?, suffix, "a single rotation must retain the exact suffix");
    drop(journal);
    let reopened = Journal::open_existing(&path, limits)?;
    assert_eq!(reopened.events().len(), 6, "two complete triplets must survive");
    Ok(())
}

#[test]
fn copy_validation_keeps_interleaved_evidence_and_bounds_adjacent_reads()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("undo.jsonl");
    let mut journal = Journal::open(&path, Limits::default())?;
    let step = |op| {
        Event::new(
            op,
            EventKind::StepDone {
                observed: None,
                step: 0,
                created: Some("file:///hics-test/target.bin".into()),
                tmp: None,
                unsafe_direct: false,
            },
        )
    };
    let first = OpId::new()?;
    journal.append(copy_begin(first)?)?;
    for _ in 0..32 {
        let op = OpId::new()?;
        let begin = copy_begin(op)?;
        assert!(journal.validation_history(&begin).is_empty(), "fresh id has no prior events");
        journal.append(begin)?;
        assert!(journal.append(copy_begin(op)?).is_err(), "reused id cannot bypass validation");
        let applied = step(op)?;
        assert_eq!(journal.validation_history(&applied).len(), 1, "adjacent step needs Begin");
        journal.append(applied)?;
        let commit = copy_commit(op, None)?;
        assert_eq!(
            journal.validation_history(&commit).len(),
            2,
            "adjacent commit needs both events"
        );
        journal.append(commit)?;
    }
    let late = step(first)?;
    assert_eq!(journal.validation_history(&late).len(), 97, "interleaving must keep full history");
    journal.append(late)?;
    journal.append(copy_commit(first, None)?)?;
    drop(journal);
    let reopened = Journal::open_existing(&path, Limits::default())?;
    assert_eq!(reopened.events().len(), 99, "all operations replay after interleaving");
    Ok(())
}

#[test]
fn window_barrier_failure_poisoning_blocks_further_copies() -> Result<(), Box<dyn std::error::Error>>
{
    use rustix::pipe::{PipeFlags, pipe_with};
    let root = tempfile::tempdir()?;
    let path = root.path().join("undo.jsonl");
    let mut journal = Journal::open(&path, Limits::default())?;
    let op = OpId::new()?;
    let begin = copy_begin(op)?;
    assert!(
        matches!(journal.append_window_commit(begin.clone()), Err(JournalError::Invalid(_))),
        "Begin cannot be deferred"
    );
    journal.append(begin)?;
    // A pipe accepts writes but cannot sync. Discard its unflushed suffix to
    // model loss of all journal data since the last durable boundary.
    let (_reader, writer) = pipe_with(PipeFlags::CLOEXEC | PipeFlags::NONBLOCK)?;
    journal.file = File::from(writer);
    journal.append(Event::new(
        op,
        EventKind::StepDone {
            observed: None,
            step: 0,
            created: Some("file:///hics-test/target.bin".into()),
            tmp: None,
            unsafe_direct: false,
        },
    )?)?;
    journal.append_window_commit(copy_commit(op, None)?)?;
    assert!(
        matches!(journal.sync_for_recovery(), Err(JournalError::Io(_))),
        "failed fence cannot report success"
    );
    assert!(
        matches!(journal.append(copy_begin(OpId::new()?)?), Err(JournalError::Poisoned)),
        "poisoned writer cannot admit another mutation"
    );
    drop(journal);
    let reopened = Journal::open_existing(&path, Limits::default())?;
    assert_eq!(reopened.state(op), Some(State::Pending), "durable intent must remain reviewable");
    Ok(())
}

#[test]
fn interleaved_rotation_keeps_every_record_of_surviving_copies()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("undo.jsonl");
    let limits = Limits { operations: 5, ..Limits::default() };
    let mut journal = Journal::open(&path, limits)?;
    let ids = [OpId::new()?, OpId::new()?, OpId::new()?, OpId::new()?];
    for op in ids {
        journal.append(copy_begin(op)?)?;
    }
    for op in ids {
        journal.append(Event::new(
            op,
            EventKind::StepDone {
                observed: None,
                step: 0,
                created: Some("file:///hics-test/target.bin".into()),
                tmp: None,
                unsafe_direct: false,
            },
        )?)?;
        journal.append(copy_commit(op, None)?)?;
    }
    let raw = std::fs::read(&path)?;
    let mut foreign = ids;
    foreign[1] = OpId::new()?;
    journal.prepare_copy_slots(&foreign, 3)?;
    assert_eq!(std::fs::read(&path)?, raw, "must not evict records of an unrelated job");
    let expected =
        journal.events().iter().filter(|e| ids[2..].contains(&e.op)).cloned().collect::<Vec<_>>();
    journal.prepare_copy_slots(&ids, 3)?;
    drop(journal);
    let reopened = Journal::open_existing(&path, limits)?;
    assert_eq!(reopened.events(), expected, "cross-window compaction mixed up terminal events");
    for id in &ids[2..] {
        assert_eq!(reopened.state(*id), Some(State::Committed), "lost a surviving commit");
    }
    Ok(())
}
