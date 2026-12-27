//! A portal owns its own trash. A confirmation never supplies a local restore token.
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::Uri;
use hics_fm_ops::{OperationError, StorageOutcome, TrashSelection};
use hics_fm_vfs::{Follow, LocalIdentity, OpContext, StatSync, VfsBackend, VfsError};
use std::time::Duration;

pub(super) enum ResultKind {
    Done,
    Refused,
    Unconfirmed,
}

pub(super) async fn trash(
    source: Uri,
    expected: LocalIdentity,
    context: OpContext,
    selection: &mut TrashSelection,
) -> Result<ResultKind, OperationError> {
    let engine = crate::operations::engine().await?;
    let Some(file) =
        hics_fm_backend_local::trash::portal_candidate(source.clone(), expected, context.child())
            .await?
    else {
        engine.trash_selected(selection, source, expected, context).await?;
        return Ok(ResultKind::Done);
    };
    context.check()?;
    let attempt = engine.begin_storage("portalTrash").await?;
    let fresh =
        LocalBackend.stat(&source, Follow::NoFollow, StatSync::Refresh, context.child()).await;
    if context.check().is_err()
        || !fresh.is_ok_and(|s| s.local_identity.is_some_and(|id| expected.matches_observation(id)))
    {
        attempt.finish(StorageOutcome::Cancelled).await?;
        context.check()?;
        return Err(VfsError::SourceChanged { uri: source }.into());
    }
    // Once dispatched the request may have committed even if the caller cancelled.
    let response = tokio::select! {
        response = tokio::time::timeout(Duration::from_secs(10), delegate(file)) => response,
        () = context.cancellation.cancelled() => {
            attempt.finish(StorageOutcome::Cancelled).await?;
            return Ok(ResultKind::Unconfirmed);
        }
    };
    let code = response
        .as_ref()
        .ok()
        .and_then(|r| r.as_ref().ok())
        .and_then(std::process::ExitStatus::code);
    let after = LocalBackend
        .stat(&source, Follow::NoFollow, StatSync::Refresh, OpContext::new(context.generation))
        .await;
    let (result, outcome) = match (code, after) {
        (Some(0), Err(VfsError::NotFound { .. })) => (ResultKind::Done, StorageOutcome::Confirmed),
        (Some(42), Ok(s))
            if s.local_identity.is_some_and(|id| expected.matches_observation(id)) =>
        {
            (ResultKind::Refused, StorageOutcome::Unconfirmed)
        },
        _ if response.is_err() => (ResultKind::Unconfirmed, StorageOutcome::TimedOut),
        _ => (ResultKind::Unconfirmed, StorageOutcome::Unconfirmed),
    };
    attempt.finish(outcome).await?;
    Ok(result)
}

async fn delegate(file: std::fs::File) -> std::io::Result<std::process::ExitStatus> {
    use std::process::Stdio;
    let mut command =
        tokio::process::Command::new(std::env::current_exe()?.with_file_name("hics-fm-cli"));
    command.env_clear();
    for var in ["DBUS_SESSION_BUS_ADDRESS", "XDG_RUNTIME_DIR", "HOME", "TMPDIR"] {
        if let Some(value) = std::env::var_os(var) {
            command.env(var, value);
        }
    }
    command
        .arg("--portal-trash-fd")
        .stdin(Stdio::from(file))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .status()
        .await
}
