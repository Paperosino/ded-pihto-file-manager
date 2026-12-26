//! Journaled existing-directory finalization and non-atomic metadata boundaries.
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, Uri};
use hics_fm_ops::{
    DirectoryMetadataPolicy, Event, EventKind, Journal, JournalError, Limits, Mutation,
    MutationKind, OperationEngine, OperationError, State,
};
use hics_fm_vfs::{
    CopyFileOptions, DirStream, DirectoryMetadataOptions, DirectoryMetadataReceipt, Follow,
    ListOptions, OpContext, StatSync, StatxLike, VfsBackend, VfsError,
};
use std::{
    fs::File,
    future::Future,
    os::unix::{ffi::OsStrExt, fs::PermissionsExt},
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
fn flags() -> CopyFileOptions {
    let mut policy = CopyFileOptions::private_data();
    policy.preserve_mode = true;
    policy.preserve_times = true;
    policy.strict_durability = true;
    policy
}
#[tokio::test]
async fn mkdir_population_then_metadata_restores_initial_directory_times_and_logs_no_created_entry()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let source = root.path().join("source");
    let target = root.path().join("target");
    std::fs::create_dir(&source)?;
    std::fs::write(source.join("file"), b"payload")?;
    std::fs::set_permissions(&source, std::fs::Permissions::from_mode(0o750))?;
    let file = File::open(&source)?;
    let times = rustix::fs::Timestamps {
        last_access: rustix::fs::Timespec { tv_sec: 1000, tv_nsec: 123 },
        last_modification: rustix::fs::Timespec { tv_sec: 2000, tv_nsec: 456 },
    };
    rustix::fs::futimens(&file, &times)?;
    let captured = stat(&source).await?;
    let parent = stat(root.path()).await?.local_identity.ok_or("parent")?;
    let journal = root.path().join("state/undo.jsonl");
    let engine =
        OperationEngine::open(journal.clone(), Arc::new(LocalBackend), Limits::default()).await?;
    let created = engine
        .execute(
            Mutation::MkdirChecked { target: uri(&target)?, mode: 0o700, expected_parent: parent },
            context(),
        )
        .await?;
    let expected = created.created_directory.ok_or("created identity")?;
    let mut copy = CopyFileOptions::private_data();
    copy.expected_source = stat(&source.join("file")).await?.local_identity;
    copy.expected_target_parent = Some(expected);
    copy.strict_durability = true;
    engine
        .execute(
            Mutation::CopyFile {
                source: uri(&source.join("file"))?,
                target: uri(&target.join("file"))?,
                options: copy,
            },
            context(),
        )
        .await?;
    assert_ne!(stat(&target).await?.mtime, captured.mtime);
    let options = DirectoryMetadataOptions::from_source(&captured, expected, flags())?;
    let receipt = engine
        .execute(
            Mutation::DirectoryMetadata { source: uri(&source)?, target: uri(&target)?, options },
            context(),
        )
        .await?;
    assert!(receipt.directory_metadata.is_some(), "directory update missing metadata receipt");
    assert!(
        receipt.created_directory.is_none() && receipt.copied.is_none(),
        "metadata update claims data copy or directory creation"
    );
    let actual = stat(&target).await?;
    assert_eq!(actual.mode.map(|m| m & 0o7777), Some(0o750));
    assert_eq!(actual.atime, captured.atime);
    assert_eq!(actual.mtime, captured.mtime);
    assert_eq!(std::fs::read(target.join("file"))?, b"payload");
    let rows = events(&journal)?;
    assert_eq!(rows.len(), 9);
    assert!(
        matches!(&rows[6].kind,EventKind::Begin{kind:MutationKind::DirectoryMetadata,directory_metadata:Some(policy),..} if policy.mode==Some(0o750)&&policy.expected_target==expected.into()),
        "directory intent lost expected target"
    );
    assert!(
        matches!(rows[7].kind,EventKind::StepDone{created:None,observed:Some(id),..} if id==created.observed),
        "metadata step identity differs from created directory"
    );
    assert!(
        matches!(rows[8].kind, EventKind::Commit { items: 1, bytes: 0, warnings: None }),
        "metadata commit should be one item with zero bytes and no warning"
    );
    std::fs::set_permissions(&source, std::fs::Permissions::from_mode(0o710))?;
    assert!(
        matches!(
            engine
                .execute(
                    Mutation::DirectoryMetadata {
                        source: uri(&source)?,
                        target: uri(&target)?,
                        options
                    },
                    context()
                )
                .await,
            Err(OperationError::Backend(VfsError::SourceChanged { .. }))
        ),
        "stale metadata source failed to report SourceChanged"
    );
    assert_eq!(events(&journal)?.len(), 9);
    drop(engine);
    assert_eq!(Journal::open(&journal, Limits::default())?.unresolved().count(), 0);
    Ok(())
}
#[derive(Clone, Copy)]
enum Boundary {
    Replace,
    Published,
    Cancel,
    Unsupported,
    WarningAllowed,
    WarningDenied,
    ModeChanged,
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
    fn set_directory_metadata(
        &self,
        from: &Uri,
        to: &Uri,
        options: DirectoryMetadataOptions,
        context: OpContext,
    ) -> Pin<Box<dyn Future<Output = Result<DirectoryMetadataReceipt, VfsError>> + Send + Sync>>
    {
        let from = from.clone();
        let to = to.clone();
        let boundary = self.boundary;
        let retained = self.retained.clone();
        let cancel = self.cancel.clone();
        Box::pin(async move {
            if matches!(boundary, Boundary::Unsupported) {
                return Err(VfsError::Unsupported {
                    op: "set_directory_metadata",
                    scheme: "fixture",
                });
            }
            let mut receipt =
                LocalBackend.set_directory_metadata(&from, &to, options, context).await?;
            let path = std::ffi::OsStr::from_bytes(to.local_bytes());
            match boundary {
                Boundary::Replace => {
                    std::fs::rename(path, retained)
                        .map_err(|source| VfsError::Published { uri: to.clone(), source })?;
                    std::fs::create_dir(path)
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
                Boundary::ModeChanged => {
                    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o710))
                        .map_err(|source| VfsError::Published { uri: to.clone(), source })?
                },
                Boundary::Unsupported => {},
            }
            Ok(receipt)
        })
    }
}
#[tokio::test]
async fn partial_or_changed_metadata_is_pending_and_late_cancel_or_allowed_warning_commits()
-> Result<(), Box<dyn std::error::Error>> {
    for boundary in [
        Boundary::Replace,
        Boundary::Published,
        Boundary::Cancel,
        Boundary::Unsupported,
        Boundary::WarningAllowed,
        Boundary::WarningDenied,
        Boundary::ModeChanged,
    ] {
        let root = tempfile::tempdir()?;
        let source = root.path().join("source");
        let target = root.path().join("target");
        std::fs::create_dir(&source)?;
        std::fs::create_dir(&target)?;
        std::fs::set_permissions(&source, std::fs::Permissions::from_mode(0o750))?;
        let expected = stat(&target).await?.local_identity.ok_or("target")?;
        let mut preservation = flags();
        preservation.preserve_xattrs = true;
        preservation.allow_metadata_warnings = matches!(boundary, Boundary::WarningAllowed);
        let options =
            DirectoryMetadataOptions::from_source(&stat(&source).await?, expected, preservation)?;
        let request = context();
        let journal = root.path().join("state/undo.jsonl");
        let backend =
            Backend { boundary, retained: root.path().join("retained"), cancel: request.clone() };
        let engine =
            OperationEngine::open(journal.clone(), Arc::new(backend), Limits::default()).await?;
        let result = engine
            .execute(
                Mutation::DirectoryMetadata {
                    source: uri(&source)?,
                    target: uri(&target)?,
                    options,
                },
                request,
            )
            .await;
        let rows = events(&journal)?;
        match boundary {
            Boundary::Replace
            | Boundary::Published
            | Boundary::WarningDenied
            | Boundary::ModeChanged => {
                assert!(
                    matches!(result, Err(OperationError::Uncertain { .. })),
                    "post-update failure did not leave Uncertain outcome"
                );
                assert!(
                    !rows.iter().any(|row| matches!(
                        row.kind,
                        EventKind::Abort { .. } | EventKind::Commit { .. }
                    )),
                    "uncertain metadata update gained terminal event"
                );
                drop(engine);
                let journal = Journal::open(&journal, Limits::default())?;
                assert_eq!(journal.state(rows[0].op), Some(State::Pending));
                let pending = hics_fm_ops::recovery_entries(&journal);
                assert_eq!(pending.len(), 1);
                assert!(
                    pending[0].directory_metadata.is_some(),
                    "pending entry lost directory metadata"
                );
            },
            Boundary::Cancel => {
                assert!(result.is_ok(), "late cancellation lost completed metadata update");
                assert!(
                    matches!(rows.last().ok_or("commit")?.kind, EventKind::Commit { .. }),
                    "completed metadata update lacks Commit"
                );
            },
            Boundary::WarningAllowed => {
                assert!(result.is_ok(), "allowed metadata warning failed the operation");
                drop(engine);
                let journal = Journal::open(&journal, Limits::default())?;
                let warnings = hics_fm_ops::warning_entries(&journal);
                assert_eq!(warnings.len(), 1);
                assert_eq!(warnings[0].kind, MutationKind::DirectoryMetadata);
                assert!(
                    warnings[0].warnings.xattrs_unsupported,
                    "missing unsupported-xattr warning"
                );
            },
            Boundary::Unsupported => {
                assert!(
                    matches!(result, Err(OperationError::Backend(VfsError::Unsupported { .. }))),
                    "unsupported metadata operation returned wrong error"
                );
                assert!(
                    matches!(rows.last().ok_or("abort")?.kind, EventKind::Abort { .. }),
                    "unsupported metadata operation missing Abort"
                );
            },
        }
    }
    Ok(())
}
#[tokio::test]
async fn directory_policy_validates_kind_observation_modes_acls_and_timestamps()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let source = stat(root.path()).await?;
    let target = source.local_identity.ok_or("target")?;
    let options = DirectoryMetadataOptions::from_source(&source, target, flags())?;
    let base = DirectoryMetadataPolicy::from(options);
    let mut journal = Journal::open(&root.path().join("undo.jsonl"), Limits::default())?;
    for (kind, observed, directory_metadata) in [
        (MutationKind::DirectoryMetadata, Some(target.into()), None),
        (MutationKind::Rename, Some(target.into()), Some(base)),
        (MutationKind::DirectoryMetadata, None, Some(base)),
        (
            MutationKind::DirectoryMetadata,
            Some(target.into()),
            Some({
                let mut invalid = base;
                invalid.mode = Some(0o10000);
                invalid
            }),
        ),
        (
            MutationKind::DirectoryMetadata,
            Some(target.into()),
            Some({
                let mut invalid = base;
                invalid.mode = None;
                invalid.preserve_acl = true;
                invalid
            }),
        ),
        (
            MutationKind::DirectoryMetadata,
            Some(target.into()),
            Some({
                let mut invalid = base;
                invalid.mtime = Some((0, 1_000_000_000));
                invalid
            }),
        ),
    ] {
        let event = Event::new(
            hics_fm_ops::OpId::new()?,
            EventKind::Begin {
                symlink: None,
                kind,
                observed,
                directory_metadata: directory_metadata.map(Box::new),
                copy: None,
                mkdir: None,
                create_file: None,
                hardlink: None,
                source: Some("file:///source".into()),
                target: "file:///target".into(),
            },
        )?;
        assert!(
            matches!(journal.append(event), Err(JournalError::Invalid(_))),
            "invalid metadata record accepted"
        );
        assert!(journal.events().is_empty(), "malformed metadata event persisted");
    }
    Ok(())
}
