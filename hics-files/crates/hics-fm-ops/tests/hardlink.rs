//! Shared-engine hard-link topology, journal policy and publication boundaries.
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_ops::{
    Event, EventKind, HardlinkPolicy, Journal, JournalError, Limits, Mutation, MutationKind,
    OperationEngine, OperationError, State,
};
use hics_fm_vfs::{
    CopyFileOptions, DirStream, Follow, ListOptions, LocalIdentity, OpContext, StatSync, StatxLike,
    VfsBackend, VfsError,
};
use std::{
    future::Future,
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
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
async fn copied_group_uses_one_new_inode_and_persists_exact_hardlink_intent()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let source = root.path().join("source");
    let alias = root.path().join("alias");
    let parent = root.path().join("destination");
    std::fs::write(&source, b"shared payload")?;
    std::fs::hard_link(&source, &alias)?;
    std::fs::create_dir(&parent)?;
    let journal = root.path().join("state/undo.jsonl");
    let engine =
        OperationEngine::open(journal.clone(), Arc::new(LocalBackend), Limits::default()).await?;
    let first = parent.join("first");
    let next = parent.join(std::ffi::OsStr::from_bytes(b"next-\xff\n"));
    let expected_parent = identity(&parent).await?;
    let mut options = CopyFileOptions::private_data();
    options.expected_source = Some(identity(&source).await?);
    options.expected_target_parent = Some(expected_parent);
    let copied = engine
        .execute(
            Mutation::CopyFile { source: uri(&source)?, target: uri(&first)?, options },
            context(),
        )
        .await?;
    let expected =
        copied.copied.ok_or("copy receipt")?.published_identity.ok_or("copy identity")?;
    let linked = engine
        .execute(
            Mutation::Hardlink {
                source: uri(&first)?,
                target: uri(&next)?,
                expected_source: expected,
                expected_parent,
            },
            context(),
        )
        .await?;
    assert_eq!(linked.observed, copied.observed);
    assert!(linked.copied.is_none(), "hard link incorrectly reported a data copy");
    assert_eq!(std::fs::metadata(&first)?.ino(), std::fs::metadata(&next)?.ino());
    assert_ne!(std::fs::metadata(&source)?.ino(), std::fs::metadata(&next)?.ino());
    assert_eq!(std::fs::metadata(&source)?.nlink(), 2);
    assert_eq!(std::fs::metadata(&first)?.nlink(), 2);
    assert_eq!(std::fs::read(&next)?, b"shared payload");
    let rows = events(&journal)?;
    assert_eq!(rows.len(), 6);
    let policy = match rows[3].kind {
        EventKind::Begin {
            kind: MutationKind::Hardlink,
            observed: Some(id),
            hardlink: Some(policy),
            copy: None,
            mkdir: None,
            create_file: None,
            ..
        } => {
            assert_eq!(id, copied.observed);
            policy
        },
        _ => return Err("hardlink begin".into()),
    };
    assert_eq!(policy.expected_parent, expected_parent.into());
    assert_eq!(policy.expected_source_mount, expected.mount_id);
    assert!(policy.strict_durability, "strict durability lost from hardlink policy");
    assert!(
        matches!(rows[5].kind, EventKind::Commit { items: 1, bytes: 0, .. }),
        "hardlink commit must count one item and zero bytes"
    );
    let conflict = engine
        .execute(
            Mutation::Hardlink {
                source: uri(&first)?,
                target: uri(&next)?,
                expected_source: expected,
                expected_parent,
            },
            context(),
        )
        .await;
    assert!(
        matches!(conflict, Err(OperationError::Backend(VfsError::Io { .. }))),
        "occupied link did not return backend I/O error"
    );
    let mut wrong = expected;
    wrong.inode = wrong.inode.wrapping_add(1);
    let before = events(&journal)?.len();
    assert!(
        matches!(
            engine
                .execute(
                    Mutation::Hardlink {
                        source: uri(&first)?,
                        target: uri(&parent.join("refused"))?,
                        expected_source: wrong,
                        expected_parent
                    },
                    context()
                )
                .await,
            Err(OperationError::Backend(VfsError::SourceChanged { .. }))
        ),
        "stale hardlink source did not return SourceChanged"
    );
    assert_eq!(events(&journal)?.len(), before);
    hics_fm_test_fs::assert_absent!(parent.join("refused"));
    drop(engine);
    let journal = Journal::open(&journal, Limits::default())?;
    assert_eq!(journal.unresolved().count(), 0);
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
    fn hard_link(
        &self,
        from: &Uri,
        to: &Uri,
        source: LocalIdentity,
        parent: LocalIdentity,
        context: OpContext,
    ) -> Pin<Box<dyn Future<Output = Result<LocalIdentity, VfsError>> + Send + Sync>> {
        let from = from.clone();
        let to = to.clone();
        let boundary = self.boundary;
        let retained = self.retained.clone();
        let cancel = self.cancel.clone();
        Box::pin(async move {
            if matches!(boundary, Boundary::Unsupported) {
                return Err(VfsError::Unsupported { op: "hard_link", scheme: "fixture" });
            }
            let observed = LocalBackend.hard_link(&from, &to, source, parent, context).await?;
            match boundary {
                Boundary::Replace => {
                    let path = std::ffi::OsStr::from_bytes(to.local_bytes());
                    std::fs::rename(path, retained)
                        .map_err(|source| VfsError::Published { uri: to.clone(), source })?;
                    std::fs::write(path, b"replacement")
                        .map_err(|source| VfsError::Published { uri: to.clone(), source })?;
                },
                Boundary::Published => {
                    return Err(VfsError::Published {
                        uri: to,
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
async fn hardlink_postpublication_errors_are_pending_late_cancel_commits_and_unsupported_never_copies()
-> Result<(), Box<dyn std::error::Error>> {
    for boundary in
        [Boundary::Replace, Boundary::Published, Boundary::Cancel, Boundary::Unsupported]
    {
        let root = tempfile::tempdir()?;
        let source = root.path().join("source");
        let target = root.path().join("target");
        std::fs::write(&source, b"payload")?;
        let expected_source = identity(&source).await?;
        let expected_parent = identity(root.path()).await?;
        let request = context();
        let journal = root.path().join("state/undo.jsonl");
        let backend =
            Backend { boundary, retained: root.path().join("retained"), cancel: request.clone() };
        let engine =
            OperationEngine::open(journal.clone(), Arc::new(backend), Limits::default()).await?;
        let result = engine
            .execute(
                Mutation::Hardlink {
                    source: uri(&source)?,
                    target: uri(&target)?,
                    expected_source,
                    expected_parent,
                },
                request,
            )
            .await;
        let rows = events(&journal)?;
        match boundary {
            Boundary::Replace | Boundary::Published => {
                assert!(
                    matches!(result, Err(OperationError::Uncertain { .. })),
                    "post-publication link fault must remain Uncertain"
                );
                assert!(
                    !rows.iter().any(|r| matches!(
                        r.kind,
                        EventKind::Abort { .. } | EventKind::Commit { .. }
                    )),
                    "uncertain hardlink gained terminal event"
                );
                drop(engine);
                let journal = Journal::open(&journal, Limits::default())?;
                assert_eq!(journal.state(rows[0].op), Some(State::Pending));
                let pending = hics_fm_ops::recovery_entries(&journal);
                assert_eq!(pending.len(), 1);
                assert!(pending[0].hardlink.is_some(), "pending entry lost hardlink policy");
            },
            Boundary::Cancel => {
                assert!(result.is_ok(), "late cancellation rolled back a published hardlink");
                assert!(
                    matches!(
                        rows.last().ok_or("commit")?.kind,
                        EventKind::Commit { items: 1, bytes: 0, .. }
                    ),
                    "published hardlink missing zero-byte commit"
                );
            },
            Boundary::Unsupported => {
                assert!(
                    matches!(result, Err(OperationError::Backend(VfsError::Unsupported { .. }))),
                    "unsupported link backend silently fell back"
                );
                hics_fm_test_fs::assert_absent!(target);
                assert!(
                    matches!(rows.last().ok_or("abort")?.kind, EventKind::Abort { .. }),
                    "unsupported hardlink missing Abort"
                );
            },
        }
        assert_eq!(std::fs::read(&source)?, b"payload");
    }
    Ok(())
}
#[tokio::test]
async fn hardlink_journal_policy_requires_source_observation_and_matching_kind()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let expected = identity(root.path()).await?;
    let policy = HardlinkPolicy {
        expected_parent: expected.into(),
        expected_parent_mount: expected.mount_id,
        expected_source_mount: expected.mount_id,
        strict_durability: true,
    };
    let mut journal = Journal::open(&root.path().join("undo.jsonl"), Limits::default())?;
    for (kind, observed, hardlink) in [
        (MutationKind::Hardlink, Some(expected.into()), None),
        (MutationKind::Rename, Some(expected.into()), Some(policy)),
        (MutationKind::Hardlink, None, Some(policy)),
        (
            MutationKind::Hardlink,
            Some(expected.into()),
            Some(HardlinkPolicy { strict_durability: false, ..policy }),
        ),
    ] {
        let event = Event::new(
            hics_fm_ops::OpId::new()?,
            EventKind::Begin {
                symlink: None,
                directory_metadata: None,
                kind,
                observed,
                hardlink,
                mkdir: None,
                create_file: None,
                copy: None,
                source: Some("file:///source".into()),
                target: "file:///target".into(),
            },
        )?;
        assert!(
            matches!(journal.append(event), Err(JournalError::Invalid(_))),
            "inconsistent hardlink policy not rejected as Invalid"
        );
        assert!(journal.events().is_empty(), "invalid hardlink event persisted");
    }
    Ok(())
}
