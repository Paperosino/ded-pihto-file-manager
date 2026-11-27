//! Process-shared lazy operation engine; no journal I/O on the Qt thread.
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::Uri;
use hics_fm_ops::{JournalError, Limits, Mutation, OperationEngine, OperationError, Receipt};
use hics_fm_vfs::OpContext;
use std::{path::PathBuf, sync::Arc, time::Duration};
static ENGINE: tokio::sync::OnceCell<OperationEngine> = tokio::sync::OnceCell::const_new();
pub(crate) async fn engine() -> Result<&'static OperationEngine, OperationError> {
    ENGINE
        .get_or_try_init(|| async {
            OperationEngine::open(journal_path()?, Arc::new(LocalBackend), Limits::default()).await
        })
        .await
}
pub(crate) async fn execute(
    source: Option<(Uri, hics_fm_vfs::LocalIdentity)>,
    target: Uri,
    context: OpContext,
) -> Result<Receipt, OperationError> {
    context.check()?;
    let engine = engine().await?;
    let mutation = match source {
        Some((source, expected)) => {
            Mutation::Rename { source, target, expected_source: Some(expected) }
        },
        None => Mutation::Mkdir { target, mode: 0o777 },
    };
    engine.execute(mutation, context).await
}
pub(crate) async fn drain(timeout: Duration) -> bool {
    match ENGINE.get() {
        Some(engine) => engine.drain(timeout).await,
        None => true,
    }
}

pub(crate) fn journal_path() -> Result<PathBuf, JournalError> {
    let base = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .map(|p| p.join(".local/state"))
        })
        .ok_or(JournalError::Invalid("absolute HOME required for operation state"))?;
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
            Ok(_) => Err("Оборванный хвост журнала: подтверждение недоступно. Исходные данные сохранены.".into()),
            Err(e) => {
                if matches!(&e, JournalError::Io(error) if error.kind() == std::io::ErrorKind::NotFound) { Ok(hics_fm_ops::RecoveryReport { pending: Vec::new(), warnings: Vec::new(), torn_tail_offset: None }) }
                else { Err(e.to_string()) }
            }
        }
    }).await.map_err(|e| e.to_string())?
}
