//! Journal durability boundaries, replay, torn-tail preservation and file hardening.
use hics_fm_core::Uri;
use hics_fm_ops::{Event, EventKind, Journal, JournalError, Limits, MutationKind, OpId, State};
use std::{
    fs,
    io::Write,
    os::unix::fs::{PermissionsExt, symlink},
};
fn begin(id: OpId) -> Result<Event, JournalError> {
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
            kind: MutationKind::Rename,
            source: Some(
                Uri::from_absolute_bytes(b"/tmp/raw\xff\n\".txt")
                    .map_err(|_| JournalError::Invalid("fixture"))?
                    .to_string(),
            ),
            target: "file:///tmp/new%20name.txt".into(),
        },
    )
}
fn commit(id: OpId) -> Result<Event, JournalError> {
    Event::new(id, EventKind::Commit { warnings: None, items: 1, bytes: 0 })
}

#[test]
fn boundaries_roundtrip_and_preserve_pending_and_aborted_operations()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("undo.jsonl");
    let (done, pending, aborted) = (OpId::new()?, OpId::new()?, OpId::new()?);
    assert_ne!(done, pending);
    let mut journal = Journal::open(&path, Limits::default())?;
    journal.append(begin(done)?)?;
    let prefix = fs::read(&path)?;
    journal.append(Event::new(
        done,
        EventKind::StepDone {
            observed: None,
            step: 7,
            created: Some("file:///tmp/new%20name.txt".into()),
            tmp: None,
            unsafe_direct: false,
        },
    )?)?;
    journal.append(commit(done)?)?;
    journal.append(begin(pending)?)?;
    journal.append(begin(aborted)?)?;
    journal.append(Event::new(
        aborted,
        EventKind::Abort { reason: "Cancelled before mutation".into() },
    )?)?;
    assert!(fs::read(&path)?.starts_with(&prefix), "journal rewrote existing prefix at {path:?}");
    let expected = journal.events().to_vec();
    drop(journal);
    let mut loaded = Journal::open(&path, Limits::default())?;
    assert_eq!(loaded.events(), expected);
    assert_eq!(loaded.state(done), Some(State::Committed));
    assert_eq!(loaded.state(pending), Some(State::Pending));
    assert_eq!(loaded.state(aborted), Some(State::Aborted));
    let before = fs::read(&path)?;
    for id in [done, pending, aborted] {
        assert!(
            loaded.append(begin(id)?).is_err(),
            "reused operation ID {id:?} admitted after restart"
        );
        assert_eq!(loaded.events(), expected);
        assert_eq!(fs::read(&path)?, before);
    }
    for line in fs::read_to_string(&path)?.lines() {
        let event: serde_json::Value = serde_json::from_str(line)?;
        assert_eq!(event["op"].as_str().map(str::len), Some(26));
        assert_eq!(event["ts"].as_str().map(str::len), Some(24));
        assert!(
            event["ts"].as_str().is_some_and(|value| value.ends_with('Z')),
            "event timestamp is not UTC: {event}"
        );
    }
    drop(loaded);
    assert!(
        matches!(
            Journal::open(&path, {
                let mut limits = Limits::default();
                limits.operations = 2;
                limits
            }),
            Err(JournalError::Capacity)
        ),
        "journal capacity limit ignored"
    );
    Ok(())
}

#[test]
fn every_torn_commit_prefix_is_preserved_and_blocks_append()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("undo.jsonl");
    let id = OpId::new()?;
    let mut journal = Journal::open(&path, Limits::default())?;
    journal.append(begin(id)?)?;
    let boundary = fs::read(&path)?.len();
    journal.append(commit(id)?)?;
    drop(journal);
    let complete = fs::read(&path)?;
    for end in boundary..=complete.len() {
        fs::write(&path, &complete[..end])?;
        let mut loaded = Journal::open(&path, Limits::default())?;
        assert_eq!(
            loaded.state(id),
            Some(if end == complete.len() { State::Committed } else { State::Pending })
        );
        assert_eq!(
            loaded.tail_offset(),
            if end > boundary && end < complete.len() { Some(boundary) } else { None }
        );
        if loaded.tail_offset().is_some() {
            assert!(
                matches!(loaded.append(commit(id)?), Err(JournalError::TornTail)),
                "append after torn commit did not report TornTail"
            );
        }
        assert_eq!(fs::read(&path)?, &complete[..end]);
    }
    Ok(())
}

#[test]
fn invalid_transitions_and_caps_never_write_partial_records()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("undo.jsonl");
    let id = OpId::new()?;
    let mut journal = Journal::open(&path, {
        let mut limits = Limits::default();
        limits.operations = 1;
        limits
    })?;
    assert!(
        matches!(journal.append(commit(id)?), Err(JournalError::Invalid(_))),
        "invalid transition allowed before begin"
    );
    assert_eq!(fs::metadata(&path)?.len(), 0);
    journal.append(begin(id)?)?;
    let mut invalid = commit(id)?;
    invalid.copy_method = Some(hics_fm_vfs::CopyMethod::Buffered);
    let unchanged = fs::read(&path)?;
    let result = journal.append(invalid);
    assert!(
        matches!(result, Err(JournalError::Invalid(_))),
        "non-copy terminal with transfer path must fail: {result:?}"
    );
    assert_eq!(fs::read(&path)?, unchanged, "rejected method must not reach disk");
    let before = fs::read(&path)?;
    assert!(
        matches!(journal.append(begin(id)?), Err(JournalError::Invalid(_))),
        "invalid transition accepted by active journal"
    );
    assert_eq!(fs::read(&path)?, before);
    journal.append(Event::new(
        id,
        EventKind::StepDone {
            observed: None,
            step: 2,
            created: None,
            tmp: None,
            unsafe_direct: false,
        },
    )?)?;
    let before = fs::read(&path)?;
    assert!(
        matches!(
            journal.append(Event::new(
                id,
                EventKind::StepDone {
                    observed: None,
                    step: 2,
                    created: None,
                    tmp: None,
                    unsafe_direct: false
                }
            )?),
            Err(JournalError::Invalid(_))
        ),
        "inconsistent event not rejected as Invalid"
    );
    assert_eq!(fs::read(&path)?, before);
    let before = fs::read(&path)?;
    assert!(
        matches!(
            journal.append(Event::new(id, EventKind::Abort { reason: "x".repeat(100_000) })?),
            Err(JournalError::Capacity)
        ),
        "oversized event did not report Capacity"
    );
    assert_eq!(fs::read(&path)?, before);
    journal.append(commit(id)?)?;
    let before = fs::read(&path)?;
    assert!(
        matches!(journal.append(commit(id)?), Err(JournalError::Invalid(_))),
        "malformed event not classified Invalid"
    );
    assert!(
        matches!(journal.append(begin(OpId::new()?)?), Err(JournalError::Capacity)),
        "event limit did not report Capacity"
    );
    assert_eq!(fs::read(&path)?, before);
    drop(journal);
    let small = root.path().join("small.jsonl");
    let mut journal = Journal::open(&small, {
        let mut limits = Limits::default();
        limits.record_bytes = 64;
        limits
    })?;
    assert!(
        matches!(journal.append(begin(id)?), Err(JournalError::Capacity)),
        "byte budget did not report Capacity"
    );
    assert_eq!(fs::metadata(small)?.len(), 0);
    Ok(())
}

#[test]
fn complete_corruption_and_unknown_version_are_not_repaired_silently()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("undo.jsonl");
    let id = OpId::new()?;
    let mut journal = Journal::open(&path, Limits::default())?;
    journal.append(begin(id)?)?;
    drop(journal);
    let prefix = fs::read(&path)?;
    for tail in [b"{broken}\n".as_slice(), b"\n"] {
        let mut file = fs::OpenOptions::new().append(true).open(&path)?;
        file.write_all(tail)?;
        drop(file);
        let bytes = fs::read(&path)?;
        assert!(
            matches!(Journal::open(&path, Limits::default()), Err(JournalError::Corrupt(_))),
            "complete corrupted record not rejected as Corrupt"
        );
        assert_eq!(fs::read(&path)?, bytes);
        fs::write(&path, &prefix)?;
    }
    let mut future = commit(id)?;
    future.v = 2;
    let mut bytes = serde_json::to_vec(&future)?;
    bytes.push(b'\n');
    fs::OpenOptions::new().append(true).open(&path)?.write_all(&bytes)?;
    let before = fs::read(&path)?;
    assert!(
        matches!(Journal::open(&path, Limits::default()), Err(JournalError::Corrupt(_))),
        "unknown journal version not rejected as Corrupt"
    );
    assert_eq!(fs::read(&path)?, before);
    Ok(())
}

#[test]
fn exclusive_lock_and_private_file_checks_protect_existing_bytes()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("undo.jsonl");
    let journal = Journal::open(&path, Limits::default())?;
    assert_eq!(fs::metadata(&path)?.permissions().mode() & 0o077, 0);
    assert!(
        matches!(Journal::open(&path, Limits::default()), Err(JournalError::Io(error)) if error.kind() == std::io::ErrorKind::WouldBlock),
        "second writer did not report WouldBlock"
    );
    drop(journal);
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644))?;
    assert!(
        matches!(Journal::open(&path, Limits::default()), Err(JournalError::UnsafeFile)),
        "unsafe journal object accepted"
    );
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    let alias = root.path().join("alias.jsonl");
    fs::hard_link(&path, &alias)?;
    assert!(
        matches!(Journal::open(&alias, Limits::default()), Err(JournalError::UnsafeFile)),
        "unsafe file mode not reported as UnsafeFile"
    );
    fs::remove_file(&alias)?;
    symlink(&path, &alias)?;
    assert!(
        matches!(Journal::open(&alias, Limits::default()), Err(JournalError::Io(_))),
        "invalid path did not produce I/O error"
    );
    fs::set_permissions(root.path(), fs::Permissions::from_mode(0o770))?;
    let unsafe_path = root.path().join("not-created.jsonl");
    assert!(
        matches!(Journal::open(&unsafe_path, Limits::default()), Err(JournalError::UnsafeFile)),
        "unsafe journal location not refused"
    );
    hics_fm_test_fs::assert_absent!(unsafe_path);
    fs::set_permissions(root.path(), fs::Permissions::from_mode(0o700))?;
    assert_eq!(fs::metadata(path)?.len(), 0);
    Ok(())
}

#[test]
fn reserved_terminal_budget_cannot_be_consumed_by_other_operations()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("undo.jsonl");
    let limits = Limits::new(8192, 4096, 3, 2);
    let mut journal = Journal::open(&path, limits)?;
    let owner = OpId::new()?;
    journal.reserve(owner, 3, 4096)?;
    assert!(
        matches!(journal.append(begin(OpId::new()?)?), Err(JournalError::Capacity)),
        "another operation consumed reserved record capacity"
    );
    journal.append(begin(owner)?)?;
    journal.release_reservation(owner); // Pending operation retains its terminal budget.
    assert!(
        matches!(journal.append(begin(OpId::new()?)?), Err(JournalError::Capacity)),
        "another operation consumed reserved byte capacity"
    );
    journal.append(Event::new(
        owner,
        EventKind::StepDone {
            observed: None,
            step: 0,
            created: Some("file:///tmp/result".into()),
            tmp: None,
            unsafe_direct: false,
        },
    )?)?;
    journal.append(commit(owner)?)?;
    assert_eq!(journal.state(owner), Some(State::Committed));
    Ok(())
}

#[test]
fn retirement_marker_requires_exact_version_begin_and_rename_and_preserves_legacy_prefix()
-> Result<(), Box<dyn std::error::Error>> {
    use hics_fm_ops::RetirementIntent;
    let root = tempfile::tempdir()?;
    let path = root.path().join("undo.jsonl");
    let mut journal = Journal::open(&path, Limits::default())?;
    let legacy = OpId::new()?;
    journal.append(begin(legacy)?)?;
    let prefix = fs::read(&path)?;
    let id = OpId::new()?;
    let mut typed = begin(id)?;
    typed.v = 2;
    typed.retirement = Some(RetirementIntent::RetainedSource);
    let mut wrong_version = typed.clone();
    wrong_version.v = 1;
    let mut missing_marker = typed.clone();
    missing_marker.retirement = None;
    let mut future = typed.clone();
    future.v = 3;
    let mut wrong_kind = typed.clone();
    if let EventKind::Begin { kind, source, .. } = &mut wrong_kind.kind {
        *kind = MutationKind::Mkdir;
        *source = None;
    }
    let mut wrong_event = typed.clone();
    wrong_event.op = legacy;
    wrong_event.kind = EventKind::Reviewed;
    for invalid in [wrong_version, missing_marker, future, wrong_kind, wrong_event] {
        assert!(
            matches!(journal.append(invalid), Err(JournalError::Invalid(_))),
            "invalid retirement marker passed validation"
        );
        assert_eq!(fs::read(&path)?, prefix);
    }
    journal.append(typed.clone())?;
    journal.append(Event::new(id, EventKind::Reviewed)?)?;
    let expected = journal.events().to_vec();
    drop(journal);
    let loaded = Journal::open_existing(&path, Limits::default())?;
    assert_eq!(loaded.events(), expected);
    assert_eq!(loaded.state(id), Some(State::Reviewed));
    assert!(fs::read(path)?.starts_with(&prefix), "legacy bytes overwritten by retirement marker");
    Ok(())
}

#[test]
fn unknown_retirement_semantics_are_rejected_without_repairing_bytes()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("undo.jsonl");
    let id = OpId::new()?;
    {
        let mut journal = Journal::open(&path, Limits::default())?;
        journal.append(begin(id)?)?;
    }
    let prefix = fs::read(&path)?;
    for version in [1, 2, 3] {
        let mut unknown = serde_json::to_value(begin(OpId::new()?)?)?;
        unknown["v"] = version.into();
        unknown["retirement"] = "future_purge_authority".into();
        let mut bytes = prefix.clone();
        bytes.extend(serde_json::to_vec(&unknown)?);
        bytes.extend(b"\n{\"torn\":");
        fs::write(&path, &bytes)?;
        assert!(
            matches!(
                Journal::open_existing(&path, Limits::default()),
                Err(JournalError::Corrupt(_))
            ),
            "unknown retirement semantics not rejected as Corrupt"
        );
        assert!(
            hics_fm_ops::inspect_retained_source_file(&path, Limits::default(), 0, 200).is_err(),
            "inspection accepted unknown retirement semantics"
        );
        assert_eq!(fs::read(&path)?, bytes);
    }
    Ok(())
}

#[test]
fn retention_keeps_pending_and_newest_locked_across_reopen()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("undo.jsonl");
    let limits = {
        let mut limits = Limits::default();
        limits.operations = 3;
        limits
    };
    let mut journal = Journal::open(&path, limits)?;
    let pending = OpId::new()?;
    journal.append(begin(pending)?)?;
    let mut completed = Vec::new();
    for _ in 0..5 {
        let op = OpId::new()?;
        journal.reserve(op, 2, 4096)?;
        journal.append(begin(op)?)?;
        journal.append(commit(op)?)?;
        completed.push(op);
        assert!(Journal::open_existing(&path, limits).is_err(), "retention bypassed existing lock");
    }
    drop(journal);
    let journal = Journal::open_existing(&path, limits)?;
    assert_eq!(journal.unresolved().collect::<Vec<_>>(), vec![pending]);
    assert_eq!(journal.events().len(), 5);
    for (index, op) in completed.into_iter().enumerate() {
        assert_eq!(journal.state(op), (index >= 3).then_some(State::Committed));
    }
    Ok(())
}

#[test]
fn retention_expires_completed_history_but_rejects_replaced_file()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("undo.jsonl");
    let mut journal = Journal::open(&path, Limits::default())?;
    let old = OpId::new()?;
    for mut event in [begin(old)?, commit(old)?] {
        event.ts = "2001-01-01T00:00:00.000Z".into();
        journal.append(event)?;
    }
    let next = OpId::new()?;
    journal.reserve(next, 2, 4096)?;
    assert_eq!(journal.state(old), None);
    journal.append(begin(next)?)?;
    journal.append(commit(next)?)?;
    drop(journal);
    let mut journal = Journal::open_existing(&path, {
        let mut limits = Limits::default();
        limits.operations = 1;
        limits
    })?;
    let original = fs::read(&path)?;
    fs::rename(&path, dir.path().join("moved"))?;
    fs::write(&path, b"foreign")?;
    assert!(
        matches!(journal.reserve(OpId::new()?, 2, 4096), Err(JournalError::UnsafeFile)),
        "replacement journal not reported as UnsafeFile"
    );
    assert_eq!(fs::read(&path)?, b"foreign");
    assert_eq!(fs::read(dir.path().join("moved"))?, original);
    Ok(())
}

#[test]
fn retention_refuses_same_length_external_edit() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("undo.jsonl");
    let mut journal = Journal::open(&path, {
        let mut limits = Limits::default();
        limits.operations = 1;
        limits
    })?;
    let op = OpId::new()?;
    journal.append(begin(op)?)?;
    journal.append(commit(op)?)?;
    let mut changed = fs::read(&path)?;
    changed[0] = b'!';
    fs::write(&path, &changed)?;
    assert!(
        matches!(journal.reserve(OpId::new()?, 2, 4096), Err(JournalError::UnsafeFile)),
        "rotation must not overwrite a changed journal"
    );
    assert_eq!(fs::read(&path)?, changed, "foreign bytes must survive rejection");
    Ok(())
}

#[test]
fn interleaved_reserved_writes_cannot_borrow_a_neighbours_bytes()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("undo.jsonl");
    let records = (0..64)
        .map(|_| {
            let id = OpId::new()?;
            Ok::<_, JournalError>((begin(id)?, commit(id)?))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let limits = Limits::new(1024 * 1024, 4096, 128, 64);
    let mut journal = Journal::open(&path, limits)?;
    for (start, end) in &records {
        let bytes = serde_json::to_vec(start)?.len() + serde_json::to_vec(end)?.len() + 2;
        journal.reserve(start.op, 2, bytes)?;
    }
    for (start, _) in &records {
        journal.append(start.clone())?;
    }
    let before = fs::read(&path)?;
    let owner = records.first().ok_or("missing first reservation")?.0.op;
    let abort = Event::new(owner, EventKind::Abort { reason: "a".repeat(1024) })?;
    assert!(
        matches!(journal.append(abort), Err(JournalError::Capacity)),
        "segment-wide space cannot substitute for the owner's remaining bytes"
    );
    assert_eq!(fs::read(&path)?, before, "rejected event changed the journal");
    for (_, end) in records.iter().rev() {
        journal.append(end.clone())?;
    }
    drop(journal);
    let reopened = Journal::open_existing(&path, limits)?;
    for (start, _) in records {
        assert_eq!(reopened.state(start.op), Some(State::Committed));
    }
    Ok(())
}
