//! Checked-directory journal intent, no-clobber and post-publication uncertainty.
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_ops::{
    Event, EventKind, Journal, JournalError, Limits, MkdirPolicy, Mutation, MutationKind,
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
async fn checked_mkdir_persists_exact_policy_commits_and_rejects_changed_parent()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let parent = root.path().join("parent");
    std::fs::create_dir(&parent)?;
    let journal = root.path().join("state/undo.jsonl");
    let expected = identity(&parent).await?;
    let engine =
        OperationEngine::open(journal.clone(), Arc::new(LocalBackend), Limits::default()).await?;
    let target = parent.join("child");
    let receipt = engine
        .execute(
            Mutation::MkdirChecked {
                target: uri(&target)?,
                mode: 0o700,
                expected_parent: expected,
            },
            context(),
        )
        .await?;
    assert_eq!(receipt.observed, identity(&target).await?.into());
    let rows = events(&journal)?;
    assert_eq!(rows.len(), 3);
    let policy = match rows[0].kind {
        EventKind::Begin {
            kind: MutationKind::Mkdir, source: None, mkdir: Some(policy), ..
        } => policy,
        _ => return Err("begin".into()),
    };
    assert_eq!(policy.mode, 0o700);
    assert_eq!(policy.expected_parent, expected.into());
    assert_eq!(policy.expected_mount, expected.mount_id);
    assert!(policy.strict_durability, "mkdir lost strict durability");
    assert!(
        matches!(rows[1].kind, EventKind::StepDone { observed: Some(id), .. } if id==receipt.observed),
        "mkdir step missing observed identity"
    );
    assert!(
        matches!(rows[2].kind, EventKind::Commit { items: 1, .. }),
        "mkdir lacked single-item commit"
    );
    let child_parent = receipt.created_directory.ok_or("full directory observation")?;
    assert!(
        child_parent.matches_observation(identity(&target).await?),
        "child parent differs from created target {target:?}"
    );
    let nested = target.join("nested");
    let nested_receipt = engine
        .execute(
            Mutation::MkdirChecked {
                target: uri(&nested)?,
                mode: 0o700,
                expected_parent: child_parent,
            },
            context(),
        )
        .await?;
    assert!(
        nested.is_dir() && nested_receipt.created_directory.is_some(),
        "nested mkdir missing directory or receipt"
    );

    let conflict = engine
        .execute(
            Mutation::MkdirChecked {
                target: uri(&target)?,
                mode: 0o700,
                expected_parent: expected,
            },
            context(),
        )
        .await;
    assert!(
        matches!(conflict, Err(OperationError::Backend(VfsError::Io { .. }))),
        "occupied directory did not produce I/O conflict"
    );
    std::fs::rename(&parent, root.path().join("old"))?;
    std::fs::create_dir(&parent)?;
    let refused = parent.join("refused");
    assert!(
        matches!(
            engine
                .execute(
                    Mutation::MkdirChecked {
                        target: uri(&refused)?,
                        mode: 0o700,
                        expected_parent: expected
                    },
                    context()
                )
                .await,
            Err(OperationError::Backend(VfsError::DestinationChanged { .. }))
        ),
        "parent replacement not reported as DestinationChanged"
    );
    hics_fm_test_fs::assert_absent!(refused);
    hics_fm_test_fs::assert_absent!(root.path().join("old/refused"));
    let rows = events(&journal)?;
    assert_eq!(rows.len(), 10);
    assert!(matches!(rows[9].kind, EventKind::Abort { .. }), "changed parent missing Abort");
    drop(engine);
    let reopened = Journal::open(&journal, Limits::default())?;
    assert_eq!(reopened.unresolved().count(), 0);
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
    fn mkdir_checked(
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
                return Err(VfsError::Unsupported { op: "mkdir_checked", scheme: "fixture" });
            }
            let observed = LocalBackend.mkdir_checked(&target, mode, expected, context).await?;
            let path = std::ffi::OsStr::from_bytes(target.local_bytes());
            match boundary {
                Boundary::Replace => {
                    std::fs::rename(path, retained)
                        .map_err(|e| VfsError::Published { uri: target.clone(), source: e })?;
                    std::fs::create_dir(path)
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
                Mutation::MkdirChecked {
                    target: uri(&target)?,
                    mode: 0o700,
                    expected_parent: expected,
                },
                request,
            )
            .await;
        match boundary {
            Boundary::Replace | Boundary::Published => {
                assert!(
                    matches!(result, Err(OperationError::Uncertain { .. })),
                    "post-mkdir failure should be Uncertain"
                );
                let rows = events(&journal)?;
                assert!(
                    !rows.iter().any(|r| matches!(
                        r.kind,
                        EventKind::Abort { .. } | EventKind::Commit { .. }
                    )),
                    "uncertain mkdir received terminal record"
                );
                drop(engine);
                let history = Journal::open(&journal, Limits::default())?;
                let recovery = hics_fm_ops::recovery_entries(&history);
                assert_eq!(recovery.len(), 1);
                assert!(recovery[0].mkdir.is_some(), "recovery lost mkdir policy");
                assert_eq!(history.state(rows[0].op), Some(State::Pending));
            },
            Boundary::Cancel => {
                assert!(result.is_ok(), "late cancellation rejected published directory");
                assert!(
                    matches!(
                        events(&journal)?.last().ok_or("commit")?.kind,
                        EventKind::Commit { .. }
                    ),
                    "published directory missing Commit"
                );
            },
            Boundary::Unsupported => {
                assert!(
                    matches!(result, Err(OperationError::Backend(VfsError::Unsupported { .. }))),
                    "unsupported mkdir returned wrong error"
                );
                hics_fm_test_fs::assert_absent!(target);
                assert!(
                    matches!(
                        events(&journal)?.last().ok_or("abort")?.kind,
                        EventKind::Abort { .. }
                    ),
                    "unsupported mkdir missing Abort"
                );
            },
        }
    }
    Ok(())
}
#[tokio::test]
async fn journal_mkdir_policy_validates_kind_mode_durability_and_birth()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let expected = identity(root.path()).await?;
    let path = root.path().join("state/undo.jsonl");
    std::fs::create_dir_all(root.path().join("state"))?;
    let mut journal = Journal::open(&path, Limits::default())?;
    let base = MkdirPolicy {
        mode: 0o700,
        expected_parent: expected.into(),
        expected_mount: expected.mount_id,
        strict_durability: true,
    };
    for (kind, policy) in [
        (MutationKind::Rename, base),
        (MutationKind::Mkdir, MkdirPolicy { mode: 0o4777, ..base }),
        (MutationKind::Mkdir, MkdirPolicy { strict_durability: false, ..base }),
        (
            MutationKind::Mkdir,
            MkdirPolicy {
                expected_parent: hics_fm_ops::ObjectIdentity {
                    birth: Some((0, 1_000_000_000)),
                    ..base.expected_parent
                },
                ..base
            },
        ),
    ] {
        let event = Event::new(
            hics_fm_ops::OpId::new()?,
            EventKind::Begin {
                symlink: None,
                directory_metadata: None,
                hardlink: None,
                mkdir: Some(policy),
                create_file: None,
                copy: None,
                observed: None,
                kind,
                source: if kind == MutationKind::Rename {
                    Some("file:///source".into())
                } else {
                    None
                },
                target: "file:///target".into(),
            },
        )?;
        assert!(
            matches!(journal.append(event), Err(JournalError::Invalid(_))),
            "malformed mkdir accepted by journal"
        );
        assert!(journal.events().is_empty(), "rejected mkdir persisted an event");
    }
    let legacy: Event = serde_json::from_str(&format!(
        "{{\"v\":1,\"ts\":\"0\",\"op\":\"{}\",\"k\":\"op.begin\",\"kind\":\"mkdir\",\"source\":null,\"target\":\"file:///legacy\"}}",
        hics_fm_ops::OpId::new()?
    ))?;
    assert!(
        matches!(legacy.kind, EventKind::Begin { mkdir: None, create_file: None, .. }),
        "legacy entry invented creation policy"
    );
    Ok(())
}
