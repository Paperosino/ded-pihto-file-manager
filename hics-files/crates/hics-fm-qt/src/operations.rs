//! Process-shared lazy operation engine; no journal I/O on the Qt thread.
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::Uri;
use hics_fm_ops::{JournalError, Limits, Mutation, OperationEngine, OperationError, Receipt};
use hics_fm_vfs::OpContext;
use std::{path::PathBuf, sync::Arc, time::Duration};
// Never open a second journal handle during lazy initialization.
static STARTUP: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

static ENGINE: tokio::sync::OnceCell<OperationEngine> = tokio::sync::OnceCell::const_new();
type OperationProviders = (
    Arc<dyn hics_fm_vfs::VfsBackend>,
    Arc<hics_fm_vfs::BackendRegistry>,
    Arc<dyn hics_fm_vfs::StreamDestination>,
);

/// Journaled GUI move outcome. A copied source is never reported as a completed move.
pub(crate) enum MoveResult {
    Renamed(hics_fm_ops::OpId),
    /// No copy is implied: the rename or guarded copy refused a busy object.
    Busy,
    SourceRetained(Box<Receipt>),
    Review(Box<Result<crate::move_tree::MoveTreeOutcome, crate::move_tree::MoveTreeFailure>>),
}
fn operation_providers() -> Result<OperationProviders, hics_fm_vfs::VfsError> {
    let mut registry = hics_fm_vfs::BackendRegistry::default();
    let local: Arc<dyn hics_fm_vfs::VfsBackend> = Arc::new(LocalBackend);
    let stream: Arc<dyn hics_fm_vfs::StreamDestination> = Arc::new(LocalBackend);
    registry.register("file", "local", 0, local.clone())?;
    hics_fm_backend_archive::ArchiveBackend::default().register(&mut registry)?;
    Ok((local, Arc::new(registry), stream))
}

/// Prepare on the GUI thread before loading QML. Poll only after the first frame.
/// An absent journal stays absent.
pub fn cleanup_abandoned_extractions() -> impl std::future::Future<Output = ()> {
    run_cleanup(crate::host_runtime::prepare_initial_undo())
}

async fn run_cleanup(sender: tokio::sync::watch::Sender<Option<hics_fm_ops::UndoState>>) {
    let _guard = STARTUP.lock().await;
    if ENGINE.get().is_some() {
        return;
    }
    let Ok(path) = journal_path() else { return };
    let mut ctx = OpContext::new(hics_fm_core::DirGeneration(0));
    ctx.deadline = Some(std::time::Instant::now() + Duration::from_secs(5));
    match OperationEngine::startup_cleanup_and_undo(
        path,
        Arc::new(LocalBackend),
        Limits::default(),
        std::time::SystemTime::now(),
        ctx,
    )
    .await
    {
        Ok((count, offer)) => {
            if count > 0 {
                tracing::info!(target: "hics_files", component = "startup_cleanup", count, "Moved expired extraction stages to trash");
            }
            // The window may have closed while cleanup continued.
            let _ = sender.send(offer);
        },
        Err(OperationError::Journal(JournalError::Io(error)))
            if error.kind() == std::io::ErrorKind::WouldBlock => {},
        Err(error) => {
            let reason = match error {
                OperationError::Journal(_) => "journal",
                OperationError::RecoveryRequired => "recovery",
                OperationError::Backend(_) => "filesystem",
                _ => "operation",
            };
            tracing::warn!(target: "hics_files", component = "startup_cleanup", reason, "Deferred cleanup of interrupted extractions");
        },
    }
}
pub(crate) async fn engine() -> Result<&'static OperationEngine, OperationError> {
    ENGINE
        .get_or_try_init(|| async {
            let _guard = STARTUP.lock().await;
            let (backend, sources, stream_destination) = operation_providers()?;
            OperationEngine::open_with_providers(
                journal_path()?,
                backend,
                sources,
                Some(stream_destination),
                Limits::default(),
            )
            .await
        })
        .await
}
pub(crate) fn active_engine() -> Option<&'static OperationEngine> {
    ENGINE.get()
}

async fn recovery_engine() -> Result<&'static OperationEngine, OperationError> {
    ENGINE
        .get_or_try_init(|| async {
            let _guard = STARTUP.lock().await;
            let (backend, sources, stream_destination) = operation_providers()?;
            OperationEngine::open_for_recovery_with_providers(
                journal_path()?,
                backend,
                sources,
                Some(stream_destination),
                Limits::default(),
            )
            .await
        })
        .await
}

/// Explicit restore only; backend receives persisted observations, never a generic rename.
pub(crate) async fn restore_retained(
    op: hics_fm_ops::OpId,
) -> Result<hics_fm_ops::RetainedSourceRestore, String> {
    fn local(id: hics_fm_ops::ObjectIdentity) -> hics_fm_vfs::LocalIdentity {
        hics_fm_vfs::LocalIdentity {
            device_major: id.device_major,
            device_minor: id.device_minor,
            inode: id.inode,
            birth: id.birth,
            mount_id: None,
        }
    }
    let engine = recovery_engine().await.map_err(|error| error.to_string())?;
    engine
        .restore_retained_source_with(
            op,
            OpContext::new(hics_fm_core::DirGeneration(0)),
            |request, context| async move {
                let anchor = hics_fm_backend_local::RetainedSourceAnchor {
                    source_parent: local(request.anchor.source_parent),
                    quarantine: local(request.anchor.quarantine),
                    payload: local(request.anchor.payload),
                };
                let outcome = LocalBackend
                    .restore_retained_source(
                        request.source,
                        request.payload,
                        anchor,
                        request.claim_name,
                        context,
                    )
                    .await?;
                Ok(match outcome {
                    hics_fm_backend_local::RetainedSourceRestore::Restored { source, observed } => {
                        hics_fm_ops::RetainedSourceRestore::Restored {
                            source: source.to_string(),
                            observed: observed.into(),
                        }
                    },
                    hics_fm_backend_local::RetainedSourceRestore::Unknown {
                        claim,
                        confirmed,
                        detail,
                    } => hics_fm_ops::RetainedSourceRestore::Unknown {
                        claim: claim.to_string(),
                        confirmed: confirmed.map(|uri| uri.to_string()),
                        detail,
                    },
                    _ => {
                        return Err(hics_fm_vfs::VfsError::Unsupported {
                            op: "restore",
                            scheme: "file",
                        });
                    },
                })
            },
        )
        .await
        .map_err(|error| error.to_string())
}

/// Explicit terminal purge of a reviewed retained payload; backend validates pinned anchors.
pub(crate) async fn purge_retained(
    op: hics_fm_ops::OpId,
) -> Result<hics_fm_ops::RetainedSourceRestore, String> {
    fn local(id: hics_fm_ops::ObjectIdentity) -> hics_fm_vfs::LocalIdentity {
        hics_fm_vfs::LocalIdentity {
            device_major: id.device_major,
            device_minor: id.device_minor,
            inode: id.inode,
            birth: id.birth,
            mount_id: None,
        }
    }
    let engine = recovery_engine().await.map_err(|error| error.to_string())?;
    engine
        .purge_retained_source_with(
            op,
            OpContext::new(hics_fm_core::DirGeneration(0)),
            |request, context| async move {
                let anchor = hics_fm_backend_local::RetainedSourceAnchor {
                    source_parent: local(request.anchor.source_parent),
                    quarantine: local(request.anchor.quarantine),
                    payload: local(request.anchor.payload),
                };
                let claim = request.payload.to_string();
                let outcome = LocalBackend
                    .purge_retained_source(request.source, request.payload, anchor, context)
                    .await?;
                Ok(match outcome {
                    hics_fm_backend_local::RetainedSourcePurge::Purged {
                        payload,
                        observed,
                        ..
                    } => hics_fm_ops::RetainedSourceRestore::Purged {
                        payload: payload.to_string(),
                        observed: observed.into(),
                    },
                    hics_fm_backend_local::RetainedSourcePurge::Unknown { detail } => {
                        hics_fm_ops::RetainedSourceRestore::Unknown {
                            claim,
                            confirmed: None,
                            detail,
                        }
                    },
                    _ => {
                        return Err(hics_fm_vfs::VfsError::Unsupported {
                            op: "purge",
                            scheme: "file",
                        });
                    },
                })
            },
        )
        .await
        .map_err(|error| error.to_string())
}
pub(crate) fn destination_parent(target: &Uri) -> Result<Uri, hics_fm_vfs::VfsError> {
    use hics_fm_vfs::VfsError;
    let bytes = target.local_bytes();
    let split = bytes
        .iter()
        .rposition(|byte| *byte == b'/')
        .filter(|split| split + 1 < bytes.len())
        .ok_or_else(|| VfsError::InvalidInput("missing destination leaf".into()))?;
    Uri::from_absolute_bytes(if split == 0 {
        b"/"
    } else {
        bytes
            .get(..split)
            .ok_or_else(|| VfsError::InvalidInput("missing destination parent".into()))?
    })
    .map_err(|error| VfsError::InvalidInput(error.to_string()))
}

// A case-only target that resolves to our single-link inode must go through
// the durable staging protocol. Never downgrade NOREPLACE to plain rename.
// Two distinct hard links are an occupied destination, not a spelling change.
fn different_case(from: &[u8], to: &[u8]) -> bool {
    from != to
        && (from.eq_ignore_ascii_case(to)
            || matches!((std::str::from_utf8(from),std::str::from_utf8(to)),
        (Ok(a),Ok(b)) if a.to_lowercase()==b.to_lowercase()))
}

async fn rename_selected(
    engine: &OperationEngine,
    source: Uri,
    target: Uri,
    expected: hics_fm_vfs::LocalIdentity,
    context: OpContext,
) -> Result<Receipt, OperationError> {
    use hics_fm_vfs::{EntryKind, Follow, StatSync, VfsBackend as _, VfsError};
    if different_case(source.local_bytes(), target.local_bytes())
        && destination_parent(&source)? == destination_parent(&target)?
    {
        let alias = match LocalBackend
            .stat(&target, Follow::NoFollow, StatSync::Refresh, context.child())
            .await
        {
            Ok(info) => {
                info.local_identity.is_some_and(|id| expected.matches_observation(id))
                    && (info.kind == EntryKind::Directory || info.nlink == Some(1))
            },
            Err(VfsError::NotFound { .. }) => false,
            Err(VfsError::Io { source, .. }) if source.kind() == std::io::ErrorKind::NotFound => {
                false
            },
            Err(error) => return Err(error.into()),
        };
        if alias {
            let parent = destination_parent(&source)?;
            let info = LocalBackend
                .stat(&parent, Follow::NoFollow, StatSync::Refresh, context.child())
                .await?;
            let expected_parent = info
                .local_identity
                .filter(|_| info.kind == EntryKind::Directory)
                .ok_or(VfsError::DestinationChanged { uri: parent })?;
            let pair = hics_fm_ops::BatchRenameEntry {
                source,
                target: target.clone(),
                expected_source: expected,
                expected_parent,
            };
            let committed = engine.rename_batch(vec![pair], context).await?;
            // rename_batch has verified the destination identity and synced the parent.
            return Ok(Receipt {
                op: committed.op,
                target,
                observed: expected.into(),
                permissions: None,
                acl: None,
                copied: None,
                created_directory: None,
                created_file: None,
                linked_file: None,
                directory_metadata: None,
                symlink: None,
            });
        }
    }
    // Persist both parent identities for the checked inverse after restart.
    engine.move_checked(source, target, expected, context).await
}

pub(crate) async fn execute(
    source: Option<(Uri, hics_fm_vfs::LocalIdentity)>,
    target: Uri,
    context: OpContext,
) -> Result<Receipt, OperationError> {
    use hics_fm_vfs::{EntryKind, Follow, StatSync, VfsBackend as _, VfsError};
    context.check()?;
    let engine = engine().await?;
    let mutation = match source {
        Some((source, expected)) => {
            return rename_selected(engine, source, target, expected, context).await;
        },
        None => {
            let parent = destination_parent(&target)?;
            let observed = LocalBackend
                .stat(&parent, Follow::Follow, StatSync::Refresh, context.child())
                .await?;
            if observed.kind != EntryKind::Directory {
                return Err(VfsError::DestinationChanged { uri: parent }.into());
            }
            let expected_parent = observed.local_identity.ok_or_else(|| {
                VfsError::InvalidInput("destination directory identity unavailable".into())
            })?;
            // Checked mkdir returns the new directory's full FD observation, required
            // for publication. A later pathname observation is not a creation receipt.
            Mutation::MkdirChecked { target, mode: 0o777, expected_parent }
        },
    };
    engine.execute(mutation, context).await
}

/// Create an empty file through the same durable journal as other namespace changes.
pub(crate) async fn create_file(
    target: Uri,
    context: OpContext,
) -> Result<Receipt, OperationError> {
    use hics_fm_vfs::{EntryKind, Follow, StatSync, VfsBackend as _, VfsError};
    context.check()?;
    let engine = engine().await?;
    let parent = destination_parent(&target)?;
    let observed =
        LocalBackend.stat(&parent, Follow::Follow, StatSync::Refresh, context.child()).await?;
    if observed.kind != EntryKind::Directory {
        return Err(VfsError::DestinationChanged { uri: parent }.into());
    }
    let expected_parent = observed.local_identity.ok_or_else(|| {
        VfsError::InvalidInput("destination directory identity unavailable".into())
    })?;
    engine
        .execute(Mutation::CreateFileChecked { target, mode: 0o666, expected_parent }, context)
        .await
}

pub(crate) async fn move_entry(
    source: Uri,
    target: Uri,
    expected: hics_fm_vfs::LocalIdentity,
    context: OpContext,
) -> Result<MoveResult, OperationError> {
    let copied = classify_move(
        move_entry_with_engine(
            engine().await?,
            source.clone(),
            target.clone(),
            expected,
            context.child(),
        )
        .await,
    );
    let review = match copied {
        Err(OperationError::Backend(hics_fm_vfs::VfsError::Unsupported {
            op: "move directory across filesystems",
            ..
        })) => {
            crate::move_tree::move_directory_across_filesystems(&source, &target, expected, context)
                .await
        },
        Ok(MoveResult::SourceRetained(receipt)) => {
            // A missing birth timestamp precludes safe restore across restarts.
            let published = receipt
                .copied
                .as_ref()
                .filter(|copy| copy.warnings.is_empty() && receipt.target == target)
                .and_then(|copy| copy.published_identity);
            let Some(published) = published.filter(|_| expected.birth.is_some()) else {
                return Ok(MoveResult::SourceRetained(receipt));
            };
            let node = hics_fm_backend_local::RetirementNode {
                relative: Vec::new(),
                kind: hics_fm_vfs::EntryKind::File,
                source: expected,
                target: published,
            };
            crate::move_tree::retire_verified(&source, &target, expected, vec![node], context).await
        },
        other => return other,
    };
    Ok(MoveResult::Review(Box::new(review)))
}

fn classify_move(result: Result<MoveResult, OperationError>) -> Result<MoveResult, OperationError> {
    match result {
        Err(OperationError::Backend(hics_fm_vfs::VfsError::Io { source, .. }))
            if matches!(source.raw_os_error(), Some(libc::EBUSY | libc::ETXTBSY)) =>
        {
            Ok(MoveResult::Busy)
        },
        other => other,
    }
}

pub(crate) async fn busy_move_detail(expected: hics_fm_vfs::LocalIdentity) -> String {
    let reason = crate::busy::detail(expected).await;
    crate::model::message("move_tree_incomplete", &[&reason]).to_string()
}

async fn move_entry_with_engine(
    engine: &OperationEngine,
    source: Uri,
    target: Uri,
    expected: hics_fm_vfs::LocalIdentity,
    context: OpContext,
) -> Result<MoveResult, OperationError> {
    use hics_fm_vfs::{EntryKind, Follow, StatSync, VfsBackend as _, VfsError};
    match engine.move_checked(source.clone(), target.clone(), expected, context.child()).await {
        Ok(receipt) => return Ok(MoveResult::Renamed(receipt.op)),
        Err(OperationError::Backend(VfsError::Io { source: error, .. }))
            if error.raw_os_error() == Some(libc::EXDEV) => {},
        Err(error) => return Err(error),
    }
    let backend = LocalBackend;
    let observed =
        backend.stat(&source, Follow::NoFollow, StatSync::Refresh, context.child()).await?;
    if !observed.local_identity.is_some_and(|actual| expected.matches_observation(actual)) {
        return Err(VfsError::SourceChanged { uri: source }.into());
    }
    if observed.kind == EntryKind::Directory {
        // Empty and nonempty directories use the same durable tree/retirement path.
        return Err(VfsError::Unsupported {
            op: "move directory across filesystems",
            scheme: "file",
        }
        .into());
    }
    if observed.kind != EntryKind::File {
        return Err(VfsError::Unsupported { op: "move special file", scheme: "file" }.into());
    }
    let parent = destination_parent(&target)?;
    let space = backend.filesystem_space(&parent, context.child()).await?;
    let size =
        observed.size.ok_or_else(|| VfsError::InvalidInput("source size unavailable".into()))?;
    let unit = u128::from(space.allocation_unit.max(1));
    let required = u128::from(size).div_ceil(unit) * unit;
    if space.read_only || required > space.available_bytes {
        return Err(VfsError::InvalidInput(format!(
            "read_only={}, required={required}, available={}",
            space.read_only, space.available_bytes
        ))
        .into());
    }
    let mut options = hics_fm_vfs::CopyFileOptions::private_data();
    options.expected_source = Some(expected);
    if let Some((guarded_parent, identity)) = &context.destination_guard {
        if guarded_parent != &parent {
            return Err(VfsError::DestinationChanged { uri: target }.into());
        }
        options.expected_target_parent = Some(*identity);
    }
    options.preserve_mode = true;
    options.preserve_owner = true;
    options.preserve_times = true;
    options.preserve_xattrs = true;
    options.preserve_acl = true;
    options.allow_metadata_warnings = true;
    options.strict_durability = true;
    // execute owns the worker and writes durable Begin before publishing any copy.
    // There is no source mutation and no implicit deletion task after this receipt.
    let receipt = engine.execute(Mutation::CopyFile { source, target, options }, context).await?;
    Ok(MoveResult::SourceRetained(Box::new(receipt)))
}
pub(crate) async fn drain(timeout: Duration) -> bool {
    match ENGINE.get() {
        Some(engine) => engine.drain(timeout).await,
        None => true,
    }
}

pub(crate) fn journal_path() -> Result<PathBuf, JournalError> {
    let base = crate::qt_profile::current()
        .ok_or(JournalError::Invalid("operation state requires a host profile"))?
        .state_root();
    Ok(base.join("hics-fm/undo.jsonl"))
}
pub(crate) async fn review(
    ack: Option<hics_fm_ops::OpId>,
) -> Result<hics_fm_ops::RecoveryReport, String> {
    if let Some(engine) = ENGINE.get() {
        if let Some(op) = ack {
            engine
                .acknowledge_reviewed(op, OpContext::new(hics_fm_core::DirGeneration(0)))
                .await
                .map_err(|e| e.to_string())?;
        }
        return engine.recovery_report().await.map_err(|e| e.to_string());
    }
    let path = journal_path().map_err(|e| e.to_string())?;
    tokio::task::spawn_blocking(move || {
        if let Some(op) = ack {
            let mut journal = hics_fm_ops::Journal::open_existing(&path, Limits::default()).map_err(|e| e.to_string())?;
            hics_fm_ops::acknowledge_reviewed(&mut journal, op).map_err(|e| e.to_string())?;
            return Ok(hics_fm_ops::RecoveryReport { pending: hics_fm_ops::recovery_entries(&journal), warnings: hics_fm_ops::warning_entries(&journal), torn_tail_offset: journal.tail_offset() });
        }
        match hics_fm_ops::inspect_recovery_file(&path, Limits::default()) {
            Ok(report) if report.torn_tail_offset.is_none() => Ok(report),
            Ok(_) => Err(crate::model::message("journal_incomplete", &[]).to_string()),
            Err(e) => {
                if matches!(&e, JournalError::Io(error) if error.kind() == std::io::ErrorKind::NotFound) { Ok(hics_fm_ops::RecoveryReport { pending: Vec::new(), warnings: Vec::new(), torn_tail_offset: None }) }
                else { Err(e.to_string()) }
            }
        }
    }).await.map_err(|e| e.to_string())?
}

/// Read retained-source history without creating a journal merely to inspect it.
pub(crate) async fn retained_history(
    offset: usize,
) -> Result<hics_fm_ops::RetainedSourcePage, String> {
    if let Some(engine) = ENGINE.get() {
        return engine.retained_source_reviews(offset, 50).await.map_err(|error| error.to_string());
    }
    let path = journal_path().map_err(|error| error.to_string())?;
    tokio::task::spawn_blocking(move || {
        match hics_fm_ops::inspect_retained_source_file(&path, Limits::default(), offset, 50) {
            Ok(page) => Ok(page),
            Err(JournalError::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => {
                Ok(hics_fm_ops::RetainedSourcePage {
                    items: Vec::new(),
                    total: 0,
                    truncated: false,
                })
            },
            Err(error) => Err(error.to_string()),
        }
    })
    .await
    .map_err(|error| error.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;
    use hics_fm_core::DirGeneration;
    use hics_fm_vfs::{Follow, StatSync, VfsBackend as _};
    use std::{fs, os::unix::ffi::OsStrExt, path::Path};
    type TestResult = Result<(), Box<dyn std::error::Error>>;
    fn uri(path: &Path) -> Result<Uri, hics_fm_core::UriError> {
        Uri::from_absolute_bytes(path.as_os_str().as_bytes())
    }
    #[test]
    fn busy_move_is_incomplete_without_a_fictitious_receipt() {
        let classify = |errno| {
            classify_move(Err(OperationError::Backend(hics_fm_vfs::VfsError::Io {
                source: std::io::Error::from_raw_os_error(errno),
                uri: None,
            })))
        };
        for errno in [libc::EBUSY, libc::ETXTBSY] {
            assert!(
                matches!(classify(errno), Ok(MoveResult::Busy)),
                "errno {errno} must retain the source and stop"
            );
        }
        assert!(classify(libc::EACCES).is_err(), "permission failure must not be reported as busy");
    }
    fn context() -> OpContext {
        OpContext::new(DirGeneration(1))
    }
    async fn observed(
        path: &Uri,
    ) -> Result<hics_fm_vfs::LocalIdentity, Box<dyn std::error::Error>> {
        LocalBackend
            .stat(path, Follow::NoFollow, StatSync::Refresh, context())
            .await?
            .local_identity
            .ok_or_else(|| "missing identity".into())
    }
    #[tokio::test]
    async fn spelling_change_never_replaces_a_second_link() -> TestResult {
        let root = tempfile::tempdir()?;
        let source = root.path().join("Sample");
        let target = root.path().join("sample");
        let engine = OperationEngine::open(
            root.path().join("state/undo.jsonl"),
            Arc::new(LocalBackend),
            Limits::default(),
        )
        .await?;
        fs::write(&source, b"data")?;
        let id = observed(&uri(&source)?).await?;
        fs::hard_link(&source, &target)?;
        assert!(
            rename_selected(&engine, uri(&source)?, uri(&target)?, id, context()).await.is_err(),
            "case variant hardlink is occupied"
        );
        assert_eq!(fs::read(&source)?, b"data");
        assert_eq!(fs::read(&target)?, b"data");
        fs::remove_file(&target)?;
        rename_selected(&engine, uri(&source)?, uri(&target)?, id, context()).await?;
        hics_fm_test_fs::assert_absent!(source);
        assert_eq!(fs::read(&target)?, b"data");
        assert!(different_case("ПАПКА".as_bytes(), "папка".as_bytes()), "Unicode case variant");
        assert!(different_case(b"X\xff", b"x\xff"), "non-UTF8 ASCII case variant");
        Ok(())
    }
    #[tokio::test]
    async fn journaled_move_uses_selected_identity_and_records_atomic_rename() -> TestResult {
        let root = tempfile::tempdir()?;
        let source = root.path().join("source");
        let target = root.path().join("target");
        fs::write(&source, b"selected bytes")?;
        let source_uri = uri(&source)?;
        let target_uri = uri(&target)?;
        let selected = observed(&source_uri).await?;
        let engine = OperationEngine::open(
            root.path().join("state/undo.jsonl"),
            Arc::new(LocalBackend),
            Limits::default(),
        )
        .await?;
        fs::rename(&source, root.path().join("original"))?;
        fs::write(&source, b"replacement must stay")?;
        assert!(
            move_entry_with_engine(
                &engine,
                source_uri.clone(),
                target_uri.clone(),
                selected,
                context()
            )
            .await
            .is_err(),
            "stale selection was moved from {source_uri:?} to {target_uri:?}"
        );
        assert_eq!(fs::read(&source)?, b"replacement must stay");
        hics_fm_test_fs::assert_absent!(target);
        let current = observed(&source_uri).await?;
        assert!(
            matches!(
                move_entry_with_engine(&engine, source_uri, target_uri, current, context()).await?,
                MoveResult::Renamed(_)
            ),
            "same-volume move did not return atomic rename"
        );
        hics_fm_test_fs::assert_absent!(source);
        assert_eq!(fs::read(target)?, b"replacement must stay");
        assert!(
            engine.recovery_entries().await?.is_empty(),
            "successful rename left recovery work"
        );
        Ok(())
    }
    #[tokio::test]
    async fn crossfs_copy_is_journaled_and_keeps_the_source() -> TestResult {
        let root = tempfile::tempdir()?;
        let Some(second) = hics_fm_test_fs::verified_second_filesystem(
            root.path(),
            "crossfs GUI operation adapter",
        )?
        else {
            return Ok(());
        };
        let dest = tempfile::tempdir_in(second)?;
        let source = root.path().join("source");
        let target = dest.path().join("target");
        fs::write(&source, b"durable copy leaves source intact")
            .map_err(|error| format!("fs::write(source): {error:?}"))?;
        let source_uri = uri(&source)?;
        let expected = observed(&source_uri).await?;
        let engine = OperationEngine::open(
            root.path().join("state/undo.jsonl"),
            Arc::new(LocalBackend),
            Limits::default(),
        )
        .await?;
        let result =
            move_entry_with_engine(&engine, source_uri, uri(&target)?, expected, context()).await?;
        let MoveResult::SourceRetained(receipt) = result else {
            return Err("crossfs claimed completed rename".into());
        };
        assert!(receipt.copied.is_some(), "cross-volume move missing copy receipt");
        assert_eq!(fs::read(&source)?, b"durable copy leaves source intact");
        assert_eq!(fs::read(&source)?, fs::read(&target)?);
        assert!(
            engine.recovery_entries().await?.is_empty(),
            "finished cross-volume copy left recovery work"
        );
        assert!(
            engine.drain(Duration::from_secs(2)).await,
            "move worker did not drain within two seconds"
        );
        drop(engine);
        let journal = hics_fm_ops::Journal::open_existing(
            &root.path().join("state/undo.jsonl"),
            Limits::default(),
        )?;
        assert_eq!(journal.state(receipt.op), Some(hics_fm_ops::State::Committed));
        assert!(
            journal.events().iter().any(|event| event.op == receipt.op
                && matches!(
                    event.kind,
                    hics_fm_ops::EventKind::Begin { kind: hics_fm_ops::MutationKind::CopyFile, .. }
                )),
            "no copy intent for move operation {:?}",
            receipt.op
        );
        Ok(())
    }
}
