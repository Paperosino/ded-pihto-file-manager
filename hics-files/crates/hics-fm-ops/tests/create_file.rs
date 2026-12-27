//! Empty-file journal intent, no-clobber and post-publication uncertainty.
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_ops::{
    CreateFilePolicy, Event, EventKind, Journal, JournalError, Limits, Mutation, MutationKind,
    OperationEngine, OperationError, State,
};
use hics_fm_vfs::{
    DirStream, Follow, ListOptions, LocalIdentity, OpContext, StatSync, StatxLike, VfsBackend,
    VfsError,
};
use std::{
    future::Future,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    pin::Pin,
    sync::Arc,
};
fn uri(path: &Path) -> Result<Uri, hics_fm_core::UriError> {
    Uri::from_absolute_bytes(path.as_os_str().as_bytes())
}
fn context() -> OpContext {
    OpContext::new(DirGeneration(1))
}
async fn identity(path: &Path) -> Result<LocalIdentity, Box<dyn std::error::Error>> {
    LocalBackend
        .stat(&uri(path)?, Follow::NoFollow, StatSync::Refresh, context())
        .await?
        .local_identity
        .ok_or_else(|| "identity".into())
}
fn events(path: &Path) -> Result<Vec<Event>, Box<dyn std::error::Error>> {
    std::fs::read_to_string(path)?
        .lines()
        .map(|line| serde_json::from_str(line).map_err(Into::into))
        .collect()
}
#[tokio::test]
async fn create_file_commits_truthful_kind_policy_identity_and_no_directory_receipt()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let journal = root.path().join("state/undo.jsonl");
    let expected = identity(root.path()).await?;
    let target = root.path().join(std::ffi::OsStr::from_bytes(b"empty-\xff"));
    let engine =
        OperationEngine::open(journal.clone(), Arc::new(LocalBackend), Limits::default()).await?;
    let receipt = engine
        .execute(
            Mutation::CreateFileChecked {
                target: uri(&target)?,
                mode: 0o666,
                expected_parent: expected,
            },
            context(),
        )
        .await?;
    assert_eq!(std::fs::metadata(&target)?.len(), 0);
    assert!(
        receipt.created_directory.is_none() && receipt.copied.is_none(),
        "file creation returned unrelated receipt fields"
    );
    assert!(
        receipt
            .created_file
            .ok_or("file observation")?
            .matches_observation(identity(&target).await?),
        "created file identity differs from receipt at {target:?}"
    );
    let rows = events(&journal)?;
    assert_eq!(rows.len(), 3);
    assert!(
        matches!(
            &rows[0].kind,
            EventKind::Begin {
                kind: MutationKind::CreateFile,
                source: None,
                mkdir: None,
                create_file: Some(policy),
                ..
            } if policy.mode == 0o666 && policy.strict_durability
        ),
        "file creation intent lost mode or durability"
    );
    let text = std::fs::read_to_string(&journal)?;
    assert!(
        text.contains("\"kind\":\"create_file\""),
        "serialized journal missing create_file kind"
    );
    assert_eq!(MutationKind::CreateFile.report_name(), "create-file");
    assert!(
        matches!(rows[1].kind, EventKind::StepDone { observed: Some(id), .. } if id == receipt.observed),
        "creation step omitted observed identity"
    );
    assert!(
        matches!(rows[2].kind, EventKind::Commit { items: 1, .. }),
        "file creation lacks one-item commit"
    );
    drop(engine);
    let reopened = Journal::open(&journal, Limits::default())?;
    assert_eq!(reopened.unresolved().count(), 0);
    assert_eq!(reopened.events(), rows, "restart lost creation identity or intent");
    Ok(())
}
#[derive(Clone, Copy)]
enum Boundary {
    Replace,
    Published,
    Cancel,
    Unsupported,
}
struct Backend {
    boundary: Boundary,
    retained: PathBuf,
    cancel: OpContext,
}
impl VfsBackend for Backend {
    fn stat(
        &self,
        source: &Uri,
        follow: Follow,
        sync: StatSync,
        context: OpContext,
    ) -> Pin<Box<dyn Future<Output = Result<StatxLike, VfsError>> + Send + Sync>> {
        LocalBackend.stat(source, follow, sync, context)
    }
    fn list(&self, _: &Uri, _: ListOptions, _: OpContext) -> Result<DirStream, VfsError> {
        Err(VfsError::Unsupported { op: "list", scheme: "fixture" })
    }
    fn mkdir(
        &self,
        _: &Uri,
        _: u32,
        _: OpContext,
    ) -> Pin<Box<dyn Future<Output = Result<(), VfsError>> + Send + Sync>> {
        Box::pin(async { Err(VfsError::Worker("unchecked fallback must never be called".into())) })
    }
    fn create_file_checked(
        &self,
        target: &Uri,
        mode: u32,
        expected: LocalIdentity,
        context: OpContext,
    ) -> Pin<Box<dyn Future<Output = Result<LocalIdentity, VfsError>> + Send + Sync>> {
        let target = target.clone();
        let retained = self.retained.clone();
        let boundary = self.boundary;
        let cancel = self.cancel.clone();
        Box::pin(async move {
            if matches!(boundary, Boundary::Unsupported) {
                return Err(VfsError::Unsupported { op: "create_file_checked", scheme: "fixture" });
            }
            let observed =
                LocalBackend.create_file_checked(&target, mode, expected, context).await?;
            let path = std::ffi::OsStr::from_bytes(target.local_bytes());
            match boundary {
                Boundary::Replace => {
                    std::fs::rename(path, retained)
                        .map_err(|e| VfsError::Published { uri: target.clone(), source: e })?;
                    std::fs::write(path, b"replacement")
                        .map_err(|e| VfsError::Published { uri: target.clone(), source: e })?;
                },
                Boundary::Published => {
                    return Err(VfsError::Published {
                        uri: target,
                        source: std::io::Error::from_raw_os_error(libc::EINVAL),
                    });
                },
                Boundary::Cancel => cancel.cancellation.cancel(),
                Boundary::Unsupported => {},
            }
            Ok(observed)
        })
    }
}
#[tokio::test]
async fn postpublication_replacement_and_failure_need_recovery_cancellation_still_commits()
-> Result<(), Box<dyn std::error::Error>> {
    for boundary in
        [Boundary::Replace, Boundary::Published, Boundary::Cancel, Boundary::Unsupported]
    {
        let root = tempfile::tempdir()?;
        let parent = root.path().join("parent");
        std::fs::create_dir(&parent)?;
        let expected = identity(&parent).await?;
        let target = parent.join("child");
        let request = context();
        let journal = root.path().join("state/undo.jsonl");
        let backend =
            Backend { boundary, retained: parent.join("retained"), cancel: request.clone() };
        let engine =
            OperationEngine::open(journal.clone(), Arc::new(backend), Limits::default()).await?;
        let result = engine
            .execute(
                Mutation::CreateFileChecked {
                    target: uri(&target)?,
                    mode: 0o666,
                    expected_parent: expected,
                },
                request,
            )
            .await;
        match boundary {
            Boundary::Replace | Boundary::Published => {
                assert!(
                    matches!(result, Err(OperationError::Uncertain { .. })),
                    "post-create error did not leave Uncertain outcome"
                );
                let rows = events(&journal)?;
                assert!(
                    !rows.iter().any(|r| matches!(
                        r.kind,
                        EventKind::Abort { .. } | EventKind::Commit { .. }
                    )),
                    "uncertain file creation gained terminal event"
                );
                drop(engine);
                let history = Journal::open(&journal, Limits::default())?;
                let recovery = hics_fm_ops::recovery_entries(&history);
                assert_eq!(recovery.len(), 1);
                assert!(recovery[0].create_file.is_some(), "recovery lost create_file policy");
                assert_eq!(history.state(rows[0].op), Some(State::Pending));
            },
            Boundary::Cancel => {
                assert!(result.is_ok(), "late cancellation invalidated created file");
                assert!(
                    matches!(
                        events(&journal)?.last().ok_or("commit")?.kind,
                        EventKind::Commit { .. }
                    ),
                    "published file lacks commit after late cancellation"
                );
            },
            Boundary::Unsupported => {
                assert!(
                    matches!(result, Err(OperationError::Backend(VfsError::Unsupported { .. }))),
                    "backend lacking file creation returned wrong error"
                );
                hics_fm_test_fs::assert_absent!(target);
                assert!(
                    matches!(
                        events(&journal)?.last().ok_or("abort")?.kind,
                        EventKind::Abort { .. }
                    ),
                    "unsupported file creation missing Abort"
                );
            },
        }
    }
    Ok(())
}

#[tokio::test]
async fn crash_windows_require_review_and_never_replay_or_remove_a_replacement()
-> Result<(), Box<dyn std::error::Error>> {
    for completed_step in [false, true] {
        let root = tempfile::tempdir()?;
        let expected = identity(root.path()).await?;
        let target = root.path().join("target");
        let journal_path = root.path().join("undo.jsonl");
        let mut journal = Journal::open(&journal_path, Limits::default())?;
        let op = hics_fm_ops::OpId::new()?;
        let policy = CreateFilePolicy::strict(expected, 0o666);
        journal.append(Event::new(
            op,
            EventKind::Begin {
                kind: MutationKind::CreateFile,
                source: None,
                target: uri(&target)?.to_string(),
                observed: None,
                copy: None,
                mkdir: None,
                create_file: Some(Box::new(policy)),
                hardlink: None,
                directory_metadata: None,
                symlink: None,
            },
        )?)?;
        let created =
            LocalBackend.create_file_checked(&uri(&target)?, 0o666, expected, context()).await?;
        if completed_step {
            journal.append(Event::new(
                op,
                EventKind::StepDone {
                    observed: Some(created.into()),
                    step: 0,
                    created: Some(uri(&target)?.to_string()),
                    tmp: None,
                    unsafe_direct: false,
                },
            )?)?;
            journal.sync_for_recovery()?;
        }
        drop(journal);
        // The published name is not a capability, even if a completed step was durable.
        std::fs::rename(&target, root.path().join("retained"))?;
        std::fs::write(&target, b"user replacement")?;
        let mut reopened = Journal::open(&journal_path, Limits::default())?;
        let rows = hics_fm_ops::recovery_entries(&reopened);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].kind, MutationKind::CreateFile);
        assert_eq!(rows[0].create_file, Some(policy));
        assert_eq!(rows[0].completed_steps, usize::from(completed_step));
        assert_eq!(rows[0].target_observed, completed_step.then_some(created.into()));
        hics_fm_ops::acknowledge_reviewed(&mut reopened, op)?;
        assert_eq!(reopened.state(op), Some(State::Reviewed));
        assert_eq!(std::fs::read(&target)?, b"user replacement");
        assert!(
            root.path().join("retained").is_file(),
            "retained original missing after substitution"
        );
        assert!(
            !reopened.events().iter().any(|event| matches!(event.kind, EventKind::Commit { .. })),
            "replacement was committed on reopen"
        );
    }
    Ok(())
}

#[tokio::test]
async fn create_file_journal_requires_exact_valid_policy_and_no_source()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let expected = identity(root.path()).await?;
    let mut journal = Journal::open(&root.path().join("undo.jsonl"), Limits::default())?;
    let base = CreateFilePolicy::strict(expected, 0o666);
    for (kind, policy, source) in [
        (MutationKind::CreateFile, None, None),
        (MutationKind::Mkdir, Some(base), None),
        (
            MutationKind::CreateFile,
            Some({
                let mut invalid = base;
                invalid.mode = 0o4666;
                invalid
            }),
            None,
        ),
        (
            MutationKind::CreateFile,
            Some({
                let mut invalid = base;
                invalid.strict_durability = false;
                invalid
            }),
            None,
        ),
        (
            MutationKind::CreateFile,
            Some({
                let mut invalid = base;
                invalid.expected_parent.birth = Some((0, 1_000_000_000));
                invalid
            }),
            None,
        ),
        (MutationKind::CreateFile, Some(base), Some("file:///source".into())),
    ] {
        let begin = Event::new(
            hics_fm_ops::OpId::new()?,
            EventKind::Begin {
                kind,
                source,
                target: "file:///target".into(),
                observed: None,
                copy: None,
                mkdir: None,
                create_file: policy.map(Box::new),
                hardlink: None,
                directory_metadata: None,
                symlink: None,
            },
        )?;
        assert!(
            matches!(journal.append(begin), Err(JournalError::Invalid(_))),
            "malformed file intent passed journal validation"
        );
        assert!(journal.events().is_empty(), "invalid create_file event persisted");
    }
    Ok(())
}

#[tokio::test]
async fn create_file_undo_removes_only_the_created_object() -> Result<(), Box<dyn std::error::Error>>
{
    let root = tempfile::tempdir()?;
    let journal = root.path().join("state/undo.jsonl");
    let parent = identity(root.path()).await?;
    let target = root.path().join("created");
    let engine = OperationEngine::open(journal, Arc::new(LocalBackend), Limits::default()).await?;
    engine
        .execute(
            Mutation::CreateFileChecked {
                target: uri(&target)?,
                mode: 0o666,
                expected_parent: parent,
            },
            context(),
        )
        .await?;
    let offer = engine.undo_state().await?;
    assert_eq!(offer.kind, Some(hics_fm_ops::UndoKind::CreateFile), "create undo not offered");
    let op = offer.undo.ok_or("create undo op")?;
    let (_, undone) = engine.undo_create(op, context()).await?;
    assert_eq!(undone, uri(&target)?, "undo removed another path");
    assert_eq!(
        std::fs::symlink_metadata(&target).err().map(|e| e.kind()),
        Some(std::io::ErrorKind::NotFound),
        "created file still exists at {target:?}"
    );
    assert!(engine.undo_create(op, context()).await.is_err(), "create undo replayed");
    Ok(())
}

#[tokio::test]
async fn undo_creation_rechecks_content_parent_and_identity_after_restart()
-> Result<(), Box<dyn std::error::Error>> {
    use hics_fm_ops::UndoKind;
    use std::fs;
    for directory in [false, true] {
        for scenario in ["empty", "written", "replaced", "reparented"] {
            let root = tempfile::tempdir()?;
            let journal = root.path().join("state/undo.jsonl");
            let parent = root.path().join("parent");
            fs::create_dir(&parent)?;
            let child = parent.join("child");
            let saved = root.path().join("saved");
            let expected_parent = identity(&parent).await?;
            let target = uri(&child)?;
            let (mutation, kind) = if directory {
                (
                    Mutation::MkdirChecked { target, mode: 0o700, expected_parent },
                    UndoKind::CreateFolder,
                )
            } else {
                (
                    Mutation::CreateFileChecked { target, mode: 0o600, expected_parent },
                    UndoKind::CreateFile,
                )
            };
            let engine =
                OperationEngine::open(journal.clone(), Arc::new(LocalBackend), Limits::default())
                    .await?;
            engine.execute(mutation, context()).await?;
            let op = engine.undo_state().await?.undo.ok_or("no creation offer")?;
            drop(engine);
            let restored = Journal::undo_state(&journal)?;
            assert_eq!(restored.kind, Some(kind), "creation kind lost across restart");
            assert_eq!(restored.undo, Some(op), "creation identity lost across restart");
            let engine =
                OperationEngine::open(journal, Arc::new(LocalBackend), Limits::default()).await?;
            let data = if directory { child.join("data") } else { child.clone() };
            match scenario {
                "written" => fs::write(&data, b"keep me")?,
                "replaced" => {
                    fs::rename(&child, &saved)?;
                    if directory {
                        fs::create_dir(&child)?;
                    } else {
                        fs::File::create_new(&child)?;
                    }
                },
                "reparented" => {
                    fs::rename(&parent, &saved)?;
                    fs::create_dir(&parent)?;
                    fs::rename(saved.join("child"), &child)?;
                },
                _ => {},
            }
            let before = identity(&child).await?;
            let result = engine.undo_create(op, context()).await;
            if scenario == "empty" {
                let (_, removed) = result?;
                assert_eq!(removed, uri(&child)?, "wrong undo path");
                hics_fm_test_fs::assert_absent!(child, "empty object survived undo");
                assert!(engine.undo_create(op, context()).await.is_err(), "undo replayed");
            } else {
                assert!(result.is_err(), "unsafe undo accepted for {kind:?} {scenario}");
                assert_eq!(identity(&child).await?, before, "changed object lost for {scenario}");
                if scenario == "written" {
                    assert_eq!(fs::read(data)?, b"keep me", "new data removed during undo");
                }
            }
        }
    }
    Ok(())
}
