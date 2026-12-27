//! Permanent unlink is recorded but can never supply an Undo target.
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_ops::{EventKind, Journal, Limits, Mutation, MutationKind, OperationEngine, State};
use hics_fm_vfs::{Follow, OpContext, StatSync, VfsBackend};
use std::{fs, os::unix::fs::symlink, path::Path, sync::Arc};
type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;
fn cx() -> OpContext {
    OpContext::new(DirGeneration(1))
}
async fn capture(path: &Path) -> Test<Mutation> {
    let source = Uri::from_absolute_bytes(path.as_os_str().as_encoded_bytes())?;
    let expected = LocalBackend
        .stat(&source, Follow::NoFollow, StatSync::Refresh, cx())
        .await?
        .local_identity
        .ok_or("fixture identity")?;
    Ok(Mutation::DeletePermanent { source, expected })
}

#[tokio::test]
async fn unlink_never_becomes_an_inverse_even_after_reopening() -> Test {
    let dir = tempfile::tempdir()?;
    let leaf = dir.path().join("link");
    let file = dir.path().join("data");
    fs::write(&file, b"retained")?;
    symlink("data", &leaf)?;
    let path = dir.path().join("state/undo.jsonl");
    let engine =
        OperationEngine::open(path.clone(), Arc::new(LocalBackend), Limits::default()).await?;
    let op = engine.execute(capture(&leaf).await?, cx()).await?.op;
    hics_fm_test_fs::assert_absent!(
        leaf,
        "unlink committed but the symlink at {leaf:?} still exists"
    );
    assert_eq!(fs::read(&file)?, b"retained");
    assert_eq!(engine.latest_undo().await?, None);
    drop(engine);
    fs::write(&leaf, b"new owner")?;
    {
        let j = Journal::open_existing(&path, Limits::default())?;
        assert_eq!(j.state(op), Some(State::Committed));
        assert_eq!(j.events().len(), 3);
        assert!(
            matches!(
                j.events()[0].kind,
                EventKind::Begin { kind: MutationKind::DeletePermanent, observed: Some(_), .. }
            ),
            "unlink {op:?} missing captured identity: {:?}",
            j.events()[0].kind
        );
        assert!(
            matches!(j.events()[1].kind, EventKind::StepDone { observed: None, created: None, .. }),
            "unlink {op:?} incorrectly recorded a created object: {:?}",
            j.events()[1].kind
        );
    }
    let engine = OperationEngine::open(path, Arc::new(LocalBackend), Limits::default()).await?;
    assert_eq!(engine.latest_undo().await?, None);
    assert!(
        engine.undo_move(op, cx()).await.is_err(),
        "permanent deletion {op:?} unexpectedly accepted Undo after reopening"
    );
    assert_eq!(fs::read(leaf)?, b"new owner");
    Ok(())
}

#[tokio::test]
async fn replacement_directory_cancellation_and_journal_capacity_prevent_unlink() -> Test {
    let dir = tempfile::tempdir()?;
    let leaf = dir.path().join("data");
    fs::write(&leaf, b"original")?;
    let old = capture(&leaf).await?;
    fs::rename(&leaf, dir.path().join("old"))?;
    fs::write(&leaf, b"replacement")?;
    let path = dir.path().join("state/undo.jsonl");
    let engine =
        OperationEngine::open(path.clone(), Arc::new(LocalBackend), Limits::default()).await?;
    assert!(
        engine.execute(old, cx()).await.is_err(),
        "stale capture deleted a replacement at {leaf:?}"
    );
    assert!(
        engine.execute(capture(dir.path()).await?, cx()).await.is_err(),
        "file-only deletion accepted a directory instead of refusing it"
    );
    let cancelled = cx();
    cancelled.cancellation.cancel();
    assert!(
        engine.execute(capture(&leaf).await?, cancelled).await.is_err(),
        "pre-cancelled unlink at {leaf:?} unexpectedly completed"
    );
    drop(engine);
    let engine = OperationEngine::open(path, Arc::new(LocalBackend), {
        let mut limits = Limits::default();
        limits.bytes = 64;
        limits.record_bytes = 64;
        limits
    })
    .await?;
    assert!(
        engine.execute(capture(&leaf).await?, cx()).await.is_err(),
        "unlink at {leaf:?} succeeded without reserved journal capacity"
    );
    assert_eq!(fs::read(leaf)?, b"replacement");
    assert_eq!(fs::read(dir.path().join("old"))?, b"original");
    Ok(())
}

#[tokio::test]
async fn incomplete_delete_history_blocks_replay_and_preserves_a_reused_name() -> Test {
    for completed in [1, 2] {
        let dir = tempfile::tempdir()?;
        let leaf = dir.path().join("item");
        let path = dir.path().join("state/undo.jsonl");
        fs::write(&leaf, b"original")?;
        let engine =
            OperationEngine::open(path.clone(), Arc::new(LocalBackend), Limits::default()).await?;
        let op = engine.execute(capture(&leaf).await?, cx()).await?.op;
        drop(engine);
        let history = fs::read_to_string(&path)?;
        let prefix: String = history.split_inclusive('\n').take(completed).collect();
        fs::write(&path, prefix)?;
        fs::write(&leaf, b"unrelated")?;
        assert!(
            matches!(
                OperationEngine::open(path.clone(), Arc::new(LocalBackend), Limits::default())
                    .await,
                Err(hics_fm_ops::OperationError::RecoveryRequired)
            ),
            "accepted incomplete journal of {completed} events"
        );
        let recovery =
            OperationEngine::open_for_recovery(path, Arc::new(LocalBackend), Limits::default())
                .await?;
        let entries = recovery.recovery_entries().await?;
        assert_eq!(entries.len(), 1, "unresolved irreversible operation {op:?}");
        assert_eq!(entries[0].kind, MutationKind::DeletePermanent);
        assert_eq!(entries[0].state, State::Pending);
        assert_eq!(recovery.latest_undo().await?, None);
        assert_eq!(fs::read(&leaf)?, b"unrelated", "recovery replayed a destructive operation");
    }
    Ok(())
}

#[tokio::test]
async fn purge_requires_the_original_pair_and_never_follows_a_nested_link() -> Test {
    use std::os::unix::fs::MetadataExt;
    let root = tempfile::tempdir()?;
    let trash = root.path().join("Trash");
    fs::create_dir_all(trash.join("files/folder"))?;
    fs::create_dir(trash.join("info"))?;
    let object = trash.join("files/folder");
    let info = trash.join("info/folder.trashinfo");
    let outside = root.path().join("outside");
    fs::write(&outside, b"survivor")?;
    symlink(&outside, object.join("alias"))?;
    fs::write(object.join("item"), b"data")?;
    fs::write(&info, b"[Trash Info]\nPath=/folder\nDeletionDate=2026-03-01T10:11:12\n")?;
    let meta = info.symlink_metadata()?;
    let entry = Box::new(hics_fm_vfs::TrashEntry {
        name: "folder".into(),
        original: "/folder".into(),
        deletion_date: "2026-03-01T10:11:12".into(),
        info_path: info.clone(),
        object_path: object.clone(),
        info_identity: (meta.dev(), meta.ino()),
    });
    let Mutation::DeletePermanent { expected, .. } = capture(&object).await? else {
        return Err("capture".into());
    };
    let journal = root.path().join("state/undo.jsonl");
    let engine =
        OperationEngine::open(journal.clone(), Arc::new(LocalBackend), Limits::default()).await?;
    let request = Mutation::PurgeTrash { entry, expected };
    let saved = root.path().join("saved");
    fs::rename(&info, &saved)?;
    fs::write(&info, b"replacement")?;
    assert!(
        engine.execute(request.clone(), cx()).await.is_err(),
        "purge accepted a replacement sidecar at {info:?}"
    );
    assert_eq!(fs::read(&info)?, b"replacement");
    assert_eq!(fs::read(object.join("item"))?, b"data");
    fs::rename(&saved, &info)?;
    fs::rename(&object, &saved)?;
    fs::create_dir(&object)?;
    assert!(
        engine.execute(request.clone(), cx()).await.is_err(),
        "purge accepted a replacement directory at {object:?}"
    );
    assert!(
        object.is_dir() && info.is_file(),
        "refused purge lost object {object:?} or sidecar {info:?}"
    );
    fs::remove_dir(&object)?;
    fs::rename(&saved, &object)?;
    let op = engine.execute(request, cx()).await?.op;
    hics_fm_test_fs::assert_absent!(
        object,
        "purge committed but object {object:?} or sidecar {info:?} remains"
    );
    hics_fm_test_fs::assert_absent!(
        info,
        "purge committed but object {object:?} or sidecar {info:?} remains"
    );
    assert_eq!(fs::read(&outside)?, b"survivor");
    assert_eq!(engine.latest_undo().await?, None);
    drop(engine);
    let engine = OperationEngine::open(journal, Arc::new(LocalBackend), Limits::default()).await?;
    assert_eq!(engine.latest_undo().await?, None);
    assert!(
        engine.undo_move(op, cx()).await.is_err(),
        "purge {op:?} unexpectedly supplied an inverse"
    );
    hics_fm_test_fs::assert_absent!(
        object,
        "refused inverse of purge {op:?} recreated the trash pair"
    );
    hics_fm_test_fs::assert_absent!(
        info,
        "refused inverse of purge {op:?} recreated the trash pair"
    );
    Ok(())
}

#[path = "../../hics-fm-backend-local/tests/support/trash_home.rs"]
mod trash_home;

#[tokio::test]
async fn trash_undo_verifies_both_names_across_restart() -> Test {
    let Some(root) = trash_home::isolated("trash_undo_verifies_both_names_across_restart")? else {
        return Ok(());
    };
    let state = root.join("state/undo.jsonl");
    let file = root.join("file");
    let engine =
        OperationEngine::open(state.clone(), Arc::new(LocalBackend), Limits::default()).await?;
    let mut receipts = Vec::new();
    for body in [b"first".as_slice(), b"second"] {
        fs::write(&file, body)?;
        let Mutation::DeletePermanent { source, expected } = capture(&file).await? else {
            return Err("capture".into());
        };
        let receipt = engine.execute(Mutation::Trash { source, expected }, cx()).await?;
        hics_fm_test_fs::assert_absent!(file, "trash of {body:?} left the original at {file:?}");
        receipts.push(receipt);
    }
    assert_ne!(receipts[0].target, receipts[1].target);
    let id = receipts[1].op;
    let active = engine.undo_state().await?;
    assert_eq!(active.undo, Some(id));
    assert_eq!(active.kind, Some(hics_fm_ops::UndoKind::Trash));
    assert_eq!(active.redo, None);
    drop(engine);
    assert_eq!(hics_fm_ops::Journal::undo_state(&state)?, active);

    let engine =
        OperationEngine::open(state.clone(), Arc::new(LocalBackend), Limits::default()).await?;
    assert_eq!(engine.latest_undo().await?, Some((id, true)));
    assert!(
        engine.undo_move(receipts[0].op, cx()).await.is_err(),
        "stale Undo accepted while the latest trash operation was {id:?}"
    );
    fs::write(&file, b"occupied")?;
    assert!(
        engine.undo_move(id, cx()).await.is_err(),
        "Undo {id:?} accepted occupied destination {file:?}"
    );
    assert_eq!(fs::read(&file)?, b"occupied");
    fs::remove_file(&file)?;
    let loc = hics_fm_backend_local::trash::TrashLocation {
        root: root.join("data/Trash"),
        mount_scoped: false,
    };
    let (entries, problems) = hics_fm_backend_local::trash::list(&loc)?;
    assert!(problems.is_empty(), "{problems:?}");
    let pair = entries
        .iter()
        .find(|e| e.object_path.as_os_str().as_encoded_bytes() == receipts[1].target.local_bytes())
        .ok_or("missing actual target")?;
    for path in [&pair.info_path, &pair.object_path] {
        let saved = root.join("saved");
        fs::rename(path, &saved)?;
        fs::copy(&saved, path)?;
        assert!(engine.undo_move(id, cx()).await.is_err(), "accepted replacement {path:?}");
        hics_fm_test_fs::assert_absent!(file, "refused swap of {path:?} published {file:?}");
        assert!(
            path.symlink_metadata()?.is_file(),
            "replacement at {path:?} lost regular file type"
        );
        fs::rename(saved, path)?;
    }
    let (restored, from) = engine.undo_move(id, cx()).await?;
    assert_eq!(from, receipts[1].target);
    assert_eq!(fs::read(&file)?, b"second");
    hics_fm_test_fs::assert_absent!(
        pair.info_path,
        "Undo {id:?} restored the file but left a trash pair for {file:?}"
    );
    hics_fm_test_fs::assert_absent!(
        pair.object_path,
        "Undo {id:?} restored the file but left a trash pair for {file:?}"
    );
    assert_eq!(engine.latest_undo().await?, None);
    drop(engine);
    let journal = Journal::open_existing(&state, Limits::default())?;
    assert_eq!(journal.state(restored.op), Some(State::Committed));
    assert!(
        journal.events().iter().any(|e| e.op == restored.op
            && matches!(e.kind, EventKind::Begin { kind: MutationKind::RestoreTrash, .. })),
        "restore {:?} lacks a RestoreTrash begin record",
        restored.op
    );
    let (remaining, _) = hics_fm_backend_local::trash::list(&loc)?;
    assert_eq!(remaining.len(), 1);
    assert_eq!(fs::read(&remaining[0].object_path)?, b"first");
    Ok(())
}

#[tokio::test]
async fn trash_inverse_checks_parent_and_preserves_raw_leaf_types() -> Test {
    use std::os::unix::ffi::OsStrExt;
    let Some(root) =
        trash_home::isolated("trash_inverse_checks_parent_and_preserves_raw_leaf_types")?
    else {
        return Ok(());
    };
    let parent = root.join("original");
    fs::create_dir(&parent)?;
    let saved = root.join("saved");
    let sentinel = root.join("sentinel");
    fs::write(&sentinel, b"preserved")?;
    let engine = OperationEngine::open(
        root.join("state/undo.jsonl"),
        Arc::new(LocalBackend),
        Limits::default(),
    )
    .await?;
    for name in [b"raw\xff".as_slice(), b"link", b"dangling", b"folder"] {
        let leaf = parent.join(std::ffi::OsStr::from_bytes(name));
        match name {
            b"folder" => {
                fs::create_dir(&leaf)?;
                fs::write(leaf.join("child"), b"nested")?;
            },
            b"link" => symlink(&sentinel, &leaf)?,
            b"dangling" => symlink("missing", &leaf)?,
            _ => fs::write(&leaf, b"raw")?,
        }
        let Mutation::DeletePermanent { source, expected } = capture(&leaf).await? else {
            return Err("capture".into());
        };
        let request = || Mutation::Trash { source: source.clone(), expected };
        let stopped = cx();
        stopped.cancellation.cancel();
        assert!(
            engine.execute(request(), stopped).await.is_err(),
            "pre-cancelled trash completed for {leaf:?}"
        );
        fs::symlink_metadata(&leaf)?;
        let receipt = engine.execute(request(), cx()).await?;
        assert_eq!(
            fs::symlink_metadata(&leaf).err().map(|e| e.kind()),
            Some(std::io::ErrorKind::NotFound)
        );
        let stopped = cx();
        stopped.cancellation.cancel();
        assert!(
            engine.undo_move(receipt.op, stopped).await.is_err(),
            "pre-cancelled Undo completed for {leaf:?}"
        );
        fs::rename(&parent, &saved)?;
        fs::create_dir(&parent)?;
        assert!(
            engine.undo_move(receipt.op, cx()).await.is_err(),
            "Undo published {leaf:?} in a substituted parent directory"
        );
        fs::remove_dir(&parent)?;
        fs::rename(&saved, &parent)?;
        engine.undo_move(receipt.op, cx()).await?;
        match name {
            b"folder" => assert_eq!(fs::read(leaf.join("child"))?, b"nested"),
            b"link" => assert_eq!(fs::read_link(&leaf)?, sentinel),
            b"dangling" => assert_eq!(fs::read_link(&leaf)?, Path::new("missing")),
            _ => assert_eq!(fs::read(&leaf)?, b"raw"),
        }
        assert_eq!(fs::read(&sentinel)?, b"preserved");
    }
    Ok(())
}

#[tokio::test]
async fn trash_selection_undo_resumes_only_explicit_members() -> Test {
    let Some(root) = trash_home::isolated("trash_selection_undo_resumes_only_explicit_members")?
    else {
        return Ok(());
    };
    let path = root.join("state/group.jsonl");
    let open = || OperationEngine::open(path.clone(), Arc::new(LocalBackend), Limits::default());
    let engine = open().await?;
    let mut group = hics_fm_ops::TrashSelection::new(1);
    let mut ids = Vec::new();
    for index in 0..5 {
        let file = root.join(index.to_string());
        fs::write(&file, [index])?;
        let Mutation::DeletePermanent { source, expected } = capture(&file).await? else {
            return Err("capture".into());
        };
        // Same user, directory and journal, but a different Delete gesture.
        if index == 1 {
            group = hics_fm_ops::TrashSelection::new(4);
        }
        let receipt = engine.trash_selected(&mut group, source, expected, cx()).await?;
        ids.push(receipt.op);
    }
    drop(engine);
    let engine = open().await?;
    let mut changed = Vec::new();
    assert!(
        engine.undo_move_selection(ids[3], cx(), &mut changed).await.is_err(),
        "non-head member was accepted"
    );
    assert!(changed.is_empty(), "refused undo reported success");
    fs::write(root.join("2"), b"occupied")?;
    assert!(
        engine.undo_move_selection(ids[4], cx(), &mut changed).await.is_err(),
        "collision reported complete success"
    );
    assert_eq!(changed.len(), 4, "must have both paths of both completed inverses");
    assert_eq!(fs::read(root.join("4"))?, [4]);
    assert_eq!(fs::read(root.join("3"))?, [3]);
    assert_eq!(fs::read(root.join("2"))?, b"occupied");
    hics_fm_test_fs::assert_absent!(root.join("1"), "continued past collision");
    drop(engine);

    assert_eq!(Journal::undo_state(&path)?.undo, Some(ids[2]));
    let engine = open().await?;
    fs::remove_file(root.join("2"))?;
    engine.undo_move_selection(ids[2], cx(), &mut changed).await?;
    assert_eq!(changed.len(), 8);
    assert_eq!(fs::read(root.join("2"))?, [2]);
    assert_eq!(fs::read(root.join("1"))?, [1]);
    hics_fm_test_fs::assert_absent!(root.join("0"), "undo crossed the selection boundary");
    assert_eq!(fs::read(root.join("data/Trash/files/0"))?, [0]);
    assert_eq!(engine.latest_undo().await?, None);
    drop(engine);
    assert_eq!(Journal::undo_state(&path)?.undo, None);

    let original = fs::read(&path)?;
    let records = Journal::open_existing(&path, Limits::default())?.events().to_vec();
    for (linked, forged) in
        [([ids[1], ids[3]], [ids[1], ids[0]]), ([ids[1], ids[4]], [ids[1], ids[2]])]
    {
        let mut tampered = records.clone();
        let event = tampered
            .iter_mut()
            .find(|e| e.trash_chain == Some(linked))
            .ok_or("missing persisted trash chain")?;
        event.trash_chain = Some(forged);
        let mut bytes = Vec::new();
        for entry in tampered {
            serde_json::to_writer(&mut bytes, &entry)?;
            bytes.push(b'\n');
        }
        fs::write(&path, bytes)?;
        assert!(Journal::undo_state(&path).is_err(), "accepted invalid selection link {forged:?}");
    }
    fs::write(&path, original)?;
    assert_eq!(Journal::undo_state(&path)?.undo, None);
    Ok(())
}
