//! Literal symbolic-link copy through the durable shared operation engine.
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_ops::{
    Event, EventKind, Journal, JournalError, Limits, Mutation, MutationKind, OperationEngine,
    OperationError, State, SymlinkCopyPolicy,
};
use hics_fm_vfs::{
    CopyFileOptions, DirStream, Follow, ListOptions, OpContext, StatSync, StatxLike,
    SymlinkCopyOptions, SymlinkCopyReceipt, VfsBackend, VfsError,
};
use std::{
    future::Future,
    os::unix::{ffi::OsStrExt, fs::symlink},
    path::{Path, PathBuf},
    pin::Pin,
    sync::Arc,
};
#[derive(Clone, Copy, Debug)]
enum Boundary {
    Replace,
    Published,
    Cancel,
    Unsupported,
    WarningAllowed,
    WarningDenied,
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
    fn copy_symlink(
        &self,
        from: &Uri,
        to: &Uri,
        options: SymlinkCopyOptions,
        context: OpContext,
    ) -> Pin<Box<dyn Future<Output = Result<SymlinkCopyReceipt, VfsError>> + Send + Sync>> {
        let from = from.clone();
        let to = to.clone();
        let boundary = self.boundary;
        let retained = self.retained.clone();
        let cancel = self.cancel.clone();
        Box::pin(async move {
            if matches!(boundary, Boundary::Unsupported) {
                return Err(VfsError::Unsupported { op: "copy_symlink", scheme: "fixture" });
            }
            let mut receipt = LocalBackend.copy_symlink(&from, &to, options, context).await?;
            match boundary {
                Boundary::Replace => {
                    let path = std::ffi::OsStr::from_bytes(to.local_bytes());
                    std::fs::rename(path, retained)
                        .map_err(|source| VfsError::Published { uri: to.clone(), source })?;
                    symlink("changed", path)
                        .map_err(|source| VfsError::Published { uri: to.clone(), source })?;
                },
                Boundary::Published => {
                    return Err(VfsError::Published {
                        uri: to,
                        source: std::io::Error::from_raw_os_error(libc::EINVAL),
                    });
                },
                Boundary::Cancel => cancel.cancellation.cancel(),
                Boundary::WarningAllowed | Boundary::WarningDenied => {
                    receipt.warnings.xattrs_unsupported = true
                },
                Boundary::Unsupported => {},
            }
            Ok(receipt)
        })
    }
}
fn uri(path: &Path) -> Result<Uri, hics_fm_core::UriError> {
    Uri::from_absolute_bytes(path.as_os_str().as_bytes())
}
fn context() -> OpContext {
    OpContext::new(DirGeneration(1))
}
async fn stat(path: &Path) -> Result<StatxLike, VfsError> {
    LocalBackend
        .stat(
            &uri(path).map_err(|e| VfsError::InvalidInput(e.to_string()))?,
            Follow::NoFollow,
            StatSync::Refresh,
            context(),
        )
        .await
}
fn events(path: &Path) -> Result<Vec<Event>, Box<dyn std::error::Error>> {
    std::fs::read_to_string(path)?
        .lines()
        .map(|line| serde_json::from_str(line).map_err(Into::into))
        .collect()
}
fn policy() -> CopyFileOptions {
    let mut flags = CopyFileOptions::private_data();
    flags.preserve_times = true;
    flags.preserve_xattrs = true;
    flags.strict_durability = true;
    flags
}
#[tokio::test]
async fn literal_link_has_exact_intent_new_inode_zero_data_bytes_and_no_referent_access()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let source = root.path().join("source");
    let target = root.path().join(std::ffi::OsStr::from_bytes(b"target-\xff\n"));
    symlink(std::ffi::OsStr::from_bytes(b"../missing-\xff\n"), &source)?;
    let captured = stat(&source).await?;
    let parent = stat(root.path()).await?.local_identity.ok_or("parent")?;
    let options = SymlinkCopyOptions::from_source(&captured, parent, policy())?;
    let path = root.path().join("state/undo.jsonl");
    let engine =
        OperationEngine::open(path.clone(), Arc::new(LocalBackend), Limits::default()).await?;
    let receipt = engine
        .execute(
            Mutation::CopySymlink { source: uri(&source)?, target: uri(&target)?, options },
            context(),
        )
        .await?;
    let copied = receipt.symlink.ok_or("symlink receipt")?;
    assert_eq!(copied.link_bytes, b"../missing-\xff\n".len() as u64);
    assert!(
        receipt.copied.is_none()
            && receipt.created_directory.is_none()
            && receipt.directory_metadata.is_none(),
        "link receipt also described unrelated object creation"
    );
    assert_eq!(stat(&target).await?.local_identity, Some(copied.identity));
    assert_ne!(Some(copied.identity), captured.local_identity);
    let rows = events(&path)?;
    assert_eq!(rows.len(), 3);
    assert!(
        matches!(&rows[0].kind,EventKind::Begin{kind:MutationKind::CopySymlink,symlink:Some(policy),observed:Some(_),..} if policy.expected_parent==parent.into()&&policy.sync_parent),
        "link intent missing expected parent or sync policy: {:?}",
        rows[0].kind
    );
    assert!(
        matches!(&rows[1].kind,EventKind::StepDone{created:Some(value),observed:Some(id),..} if value==uri(&target)?.as_str()&&*id==receipt.observed),
        "link step missing created URI or identity: {:?}",
        rows[1].kind
    );
    assert!(
        matches!(rows[2].kind, EventKind::Commit { items: 1, bytes: 0, .. }),
        "link commit must count one item and zero data bytes: {:?}",
        rows[2].kind
    );
    assert_eq!(std::fs::read_link(&target)?.as_os_str().as_bytes(), b"../missing-\xff\n");
    assert!(
        matches!(
            engine
                .execute(
                    Mutation::CopySymlink { source: uri(&source)?, target: uri(&target)?, options },
                    context()
                )
                .await,
            Err(OperationError::Backend(VfsError::Io { .. }))
        ),
        "existing link at {target:?} did not cause an I/O conflict"
    );
    std::fs::rename(&source, root.path().join("original"))?;
    symlink("replacement", &source)?;
    let before = events(&path)?.len();
    assert!(
        matches!(
            engine
                .execute(
                    Mutation::CopySymlink {
                        source: uri(&source)?,
                        target: uri(&root.path().join("refused"))?,
                        options
                    },
                    context()
                )
                .await,
            Err(OperationError::Backend(VfsError::SourceChanged { .. }))
        ),
        "stale source link at {source:?} returned wrong outcome"
    );
    assert_eq!(events(&path)?.len(), before);
    drop(engine);
    assert_eq!(Journal::open(&path, Limits::default())?.unresolved().count(), 0);
    Ok(())
}
#[tokio::test]
async fn copied_symlink_postpublication_faults_stay_pending_late_cancel_and_allowed_warning_commit()
-> Result<(), Box<dyn std::error::Error>> {
    for boundary in [
        Boundary::Replace,
        Boundary::Published,
        Boundary::Cancel,
        Boundary::Unsupported,
        Boundary::WarningAllowed,
        Boundary::WarningDenied,
    ] {
        let root = tempfile::tempdir()?;
        let source = root.path().join("source");
        let target = root.path().join("target");
        symlink("missing", &source)?;
        let parent = stat(root.path()).await?.local_identity.ok_or("parent")?;
        let mut flags = policy();
        flags.allow_metadata_warnings = matches!(boundary, Boundary::WarningAllowed);
        let options = SymlinkCopyOptions::from_source(&stat(&source).await?, parent, flags)?;
        let request = context();
        let path = root.path().join("state/undo.jsonl");
        let backend =
            Backend { boundary, retained: root.path().join("retained"), cancel: request.clone() };
        let engine =
            OperationEngine::open(path.clone(), Arc::new(backend), Limits::default()).await?;
        let result = engine
            .execute(
                Mutation::CopySymlink { source: uri(&source)?, target: uri(&target)?, options },
                request,
            )
            .await;
        let rows = events(&path)?;
        match boundary {
            Boundary::Replace | Boundary::Published | Boundary::WarningDenied => {
                assert!(
                    matches!(result, Err(OperationError::Uncertain { .. })),
                    "{boundary:?} did not leave an uncertain outcome"
                );
                assert!(
                    !rows.iter().any(|row| matches!(
                        row.kind,
                        EventKind::Commit { .. } | EventKind::Abort { .. }
                    )),
                    "{boundary:?} wrote a terminal event despite uncertain publication"
                );
                drop(engine);
                let journal = Journal::open(&path, Limits::default())?;
                assert_eq!(journal.state(rows[0].op), Some(State::Pending));
                let entries = hics_fm_ops::recovery_entries(&journal);
                assert_eq!(entries.len(), 1);
                assert!(entries[0].symlink.is_some(), "{boundary:?} recovery lost symlink policy");
            },
            Boundary::Cancel => {
                assert!(
                    result.is_ok(),
                    "cancellation after symlink publication incorrectly failed"
                );
                assert!(
                    matches!(
                        rows.last().ok_or("commit")?.kind,
                        EventKind::Commit { items: 1, bytes: 0, .. }
                    ),
                    "late cancellation lacks one-item zero-data commit"
                );
            },
            Boundary::Unsupported => {
                assert!(
                    matches!(result, Err(OperationError::Backend(VfsError::Unsupported { .. }))),
                    "unsupported backend did not propagate Unsupported"
                );
                hics_fm_test_fs::assert_absent!(
                    target,
                    "unsupported link copy published destination"
                );
            },
            Boundary::WarningAllowed => {
                assert!(result.is_ok(), "allowed xattr warning caused a failure");
                drop(engine);
                let journal = Journal::open(&path, Limits::default())?;
                let entries = hics_fm_ops::warning_entries(&journal);
                assert_eq!(entries.len(), 1);
                assert_eq!(entries[0].kind, MutationKind::CopySymlink);
                assert!(
                    entries[0].warnings.xattrs_unsupported,
                    "missing xattr warning on reopened link receipt"
                );
            },
        }
        assert_eq!(std::fs::read_link(source)?, Path::new("missing"));
    }
    Ok(())
}
#[tokio::test]
async fn symlink_intent_requires_link_observation_matching_kind_and_valid_times()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let source = root.path().join("source");
    symlink("missing", &source)?;
    let captured = stat(&source).await?;
    let parent = stat(root.path()).await?.local_identity.ok_or("parent")?;
    let options = SymlinkCopyOptions::from_source(&captured, parent, policy())?;
    let base = SymlinkCopyPolicy::from(options);
    let mut journal = Journal::open(&root.path().join("undo.jsonl"), Limits::default())?;
    for (kind, observed, symlink) in [
        (MutationKind::CopySymlink, captured.local_identity.map(Into::into), None),
        (MutationKind::Rename, captured.local_identity.map(Into::into), Some(base)),
        (MutationKind::CopySymlink, None, Some(base)),
        (
            MutationKind::CopySymlink,
            captured.local_identity.map(Into::into),
            Some({
                let mut invalid = base;
                invalid.atime = Some((0, 1_000_000_000));
                invalid
            }),
        ),
    ] {
        let event = Event::new(
            hics_fm_ops::OpId::new()?,
            EventKind::Begin {
                kind,
                observed,
                symlink: symlink.map(Box::new),
                directory_metadata: None,
                hardlink: None,
                mkdir: None,
                create_file: None,
                copy: None,
                source: Some("file:///source".into()),
                target: "file:///target".into(),
            },
        )?;
        assert!(
            matches!(journal.append(event), Err(JournalError::Invalid(_))),
            "invalid symlink intent not rejected by journal"
        );
        assert!(journal.events().is_empty(), "rejected symlink intent changed event history");
    }
    Ok(())
}
