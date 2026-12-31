//! Frozen selection, bounded preview worker and one durable grouped rename/undo.
#[cxx_qt::bridge(namespace = "hics")]
mod qobject {
    #[namespace = ""]
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }
    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qproperty(bool, busy, READ, NOTIFY)]
        #[qproperty(QString, error, READ, NOTIFY)]
        #[qproperty(i32, revision, READ, NOTIFY)]
        #[qproperty(QString, preview_json, cxx_name = "previewJson", READ, NOTIFY)]
        #[qproperty(bool, can_apply, cxx_name = "canApply", READ, NOTIFY)]
        #[qproperty(bool, can_undo, cxx_name = "canUndo", READ, NOTIFY)]
        #[qproperty(bool, can_redo, cxx_name = "canRedo", READ, NOTIFY)]
        #[qproperty(i32, undo_percent, cxx_name = "undoPercent", READ, NOTIFY)]
        #[qproperty(bool, grouped_move, cxx_name = "groupedMove", READ, NOTIFY)]
        #[qproperty(bool, trash_undo, cxx_name = "trashUndo", READ, NOTIFY)]
        #[qproperty(bool, move_undo, cxx_name = "moveUndo", READ, NOTIFY)]
        #[qproperty(bool, create_undo, cxx_name = "createUndo", READ, NOTIFY)]
        #[qproperty(bool, create_folder_undo, cxx_name = "createFolderUndo", READ, NOTIFY)]
        type BatchRenameModel = super::BatchRenameModelRust;
        #[qinvokable]
        fn begin(self: Pin<&mut BatchRenameModel>, sources: QString);
        #[qinvokable]
        fn preview(self: Pin<&mut BatchRenameModel>, spec: QString);
        #[qinvokable]
        fn apply(self: Pin<&mut BatchRenameModel>);
        #[qinvokable]
        #[cxx_name = "restoreUndo"]
        fn restore_undo(self: Pin<&mut BatchRenameModel>);
        #[qinvokable]
        #[cxx_name = "undoReceipt"]
        fn undo_receipt(self: &BatchRenameModel) -> QString;
        #[qinvokable]
        fn undo(self: Pin<&mut BatchRenameModel>);
        #[qinvokable]
        fn redo(self: Pin<&mut BatchRenameModel>);
        #[qinvokable]
        fn reset(self: Pin<&mut BatchRenameModel>);
        #[qinvokable]
        fn cancel(self: Pin<&mut BatchRenameModel>);
        #[qsignal]
        #[cxx_name = "moveConflict"]
        fn move_conflict(self: Pin<&mut BatchRenameModel>, path: QString);
        #[qsignal]
        #[cxx_name = "directoryChanged"]
        fn directory_changed(self: Pin<&mut BatchRenameModel>, directory: QString);
    }
    impl cxx_qt::Threading for BatchRenameModel {}
}
use crate::model::{codes, message};
use crate::worker::recover_worker;
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{
    BatchMode, BatchRenameItem, BatchRenameSpec, BatchVerdict, CaseTransform, ConflictStrategy,
    DirGeneration, EntryName, Numbering, RenameMetadata, RenameScope, Uri,
    preview_batch_with_metadata,
};
use hics_fm_ops::{BatchRenameEntry, OpId, UndoState};
use hics_fm_vfs::{EntryKind, Follow, LocalIdentity, OpContext, StatSync, VfsBackend};
use serde_json::{Value, json};
use std::{collections::BTreeSet, os::unix::ffi::OsStrExt, path::Path, pin::Pin, sync::Arc};
use tokio_util::sync::CancellationToken;
static PREVIEW_WORKERS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
#[derive(Clone)]
struct Frozen {
    sheet_id: u64,
    source: Uri,
    parent: Uri,
    expected: LocalIdentity,
    parent_identity: LocalIdentity,
    item: BatchRenameItem,
}
pub struct BatchRenameModelRust {
    busy: bool,
    error: QString,
    revision: i32,
    preview_json: QString,
    can_apply: bool,
    can_undo: bool,
    can_redo: bool,
    frozen: Arc<Vec<Frozen>>,
    entries: Vec<BatchRenameEntry>,
    // -1 idle, -2 compensating. 100 waits for durable sync.
    undo_percent: i32,
    trash_undo: bool,
    move_undo: bool,
    create_undo: bool,
    create_folder_undo: bool,
    grouped_move: bool,
    lookup: u64,
    startup: Option<crate::host_runtime::InitialUndo>,
    undo_id: Option<OpId>,
    redo_id: Option<OpId>,
    cancellation: CancellationToken,
    preparing: bool,
    applying: bool,
    pending: Option<String>,
}
impl Default for BatchRenameModelRust {
    fn default() -> Self {
        Self {
            busy: false,
            error: QString::default(),
            revision: 0,
            preview_json: QString::from("{}"),
            can_apply: false,
            can_undo: false,
            can_redo: false,
            frozen: Arc::new(Vec::new()),
            entries: Vec::new(),
            undo_percent: -1,
            trash_undo: false,
            move_undo: false,
            create_undo: false,
            create_folder_undo: false,
            grouped_move: false,
            lookup: 0,
            startup: None,
            undo_id: None,
            redo_id: None,
            cancellation: CancellationToken::new(),
            preparing: false,
            applying: false,
            pending: None,
        }
    }
}
impl BatchRenameModelRust {
    fn begin_apply(&mut self, replay: bool) -> OpContext {
        self.cancellation.cancel();
        let context = OpContext::new(DirGeneration(0));
        self.cancellation = context.cancellation.clone();
        self.busy = true;
        self.applying = true;
        self.undo_percent = if replay { 0 } else { -1 };
        self.can_apply = false;
        self.error = QString::default();
        context
    }

    fn begin_lookup(
        &mut self,
        initial: Option<crate::host_runtime::InitialUndo>,
    ) -> (u64, Option<crate::host_runtime::InitialUndo>) {
        self.lookup = self.lookup.wrapping_add(1);
        // Keep an unseen receiver only while the writer is running. A completed
        // replay is valid for its original request, never for a later mutation.
        self.startup = initial
            .or_else(|| self.startup.take().filter(|rx| matches!(rx.has_changed(), Ok(false))));
        (self.lookup, self.startup.clone())
    }

    fn accepts_lookup(&self, revision: i32, lookup: u64) -> bool {
        self.revision == revision && !self.busy && self.lookup == lookup
    }

    fn finish_apply(&mut self, interrupted: bool) {
        self.busy = false;
        self.applying = false;
        self.undo_percent = -1;
        if interrupted {
            self.cancellation.cancel();
            // The journal head may already have changed. Never reuse these receipts.
            self.undo_id = None;
            self.redo_id = None;
            self.can_undo = false;
            self.can_redo = false;
            self.error = message("vfs.worker", &[]);
        }
    }
}
impl Drop for BatchRenameModelRust {
    fn drop(&mut self) {
        self.cancellation.cancel();
    }
}

async fn read_snapshot() -> Option<UndoState> {
    tokio::task::spawn_blocking(|| {
        let path = crate::operations::journal_path()?;
        hics_fm_ops::Journal::undo_state(&path)
    })
    .await
    .ok()?
    .ok()
}

async fn restore_offer(
    initial: Option<crate::host_runtime::InitialUndo>,
    snapshot: impl std::future::Future<Output = Option<UndoState>>,
) -> Option<UndoState> {
    // Cleanup owns the exclusive lock and can outlive a snapshot's timeout.
    // Wait for that worker to finish or drop its sender before retrying a read.
    let replay = match initial {
        Some(mut receiver) => receiver.changed().await.ok().map(|()| *receiver.borrow()),
        None => None,
    };
    if let Some(engine) = crate::operations::active_engine() {
        return engine.undo_state().await.ok();
    }
    if let Some(offer) = replay {
        return offer;
    }
    tokio::time::timeout(std::time::Duration::from_secs(2), snapshot).await.ok().flatten()
}

impl qobject::BatchRenameModel {
    fn publish(mut self: Pin<&mut Self>) {
        self.as_mut().grouped_move_changed();
        self.as_mut().trash_undo_changed();
        self.as_mut().move_undo_changed();
        self.as_mut().create_folder_undo_changed();
        self.as_mut().create_undo_changed();
        self.as_mut().undo_percent_changed();
        self.as_mut().busy_changed();
        self.as_mut().error_changed();
        self.as_mut().revision_changed();
        self.as_mut().preview_json_changed();
        self.as_mut().can_apply_changed();
        self.as_mut().can_undo_changed();
        self.as_mut().can_redo_changed();
    }
    fn invalidate(mut self: Pin<&mut Self>) {
        let mut rust = self.as_mut().rust_mut();
        rust.cancellation.cancel();
        rust.cancellation = CancellationToken::new();
        rust.revision = rust.revision.wrapping_add(1);
        rust.can_apply = false;
        rust.entries.clear();
        rust.error = QString::default();
    }
    fn reset(mut self: Pin<&mut Self>) {
        if self.rust().applying {
            return;
        }
        self.as_mut().invalidate();
        {
            let mut rust = self.as_mut().rust_mut();
            rust.busy = false;
            rust.preparing = false;
            rust.pending = None;
            rust.frozen = Arc::new(Vec::new());
            rust.preview_json = QString::from("{}");
        }
        self.publish();
    }
    fn cancel(mut self: Pin<&mut Self>) {
        self.rust().cancellation.cancel();
        if !self.rust().applying {
            self.as_mut().reset();
        }
    }
    fn begin(mut self: Pin<&mut Self>, sources: QString) {
        if self.rust().applying {
            return;
        }
        self.as_mut().reset();
        let sources = match crate::copy_sources::decode(&sources.to_string()) {
            Ok(value) => value,
            Err(error) => {
                self.as_mut().rust_mut().error =
                    message(codes::BATCH_RENAME_PREVIEW_FAILED, &[&error]);
                self.publish();
                return;
            },
        };
        let Some(runtime) = crate::runtime_handle() else {
            return;
        };
        let revision = self.rust().revision;
        let cancellation = self.rust().cancellation.clone();
        let qt = self.qt_thread();
        {
            let mut rust = self.as_mut().rust_mut();
            rust.busy = true;
            rust.preparing = true;
        }
        self.as_mut().publish();
        runtime.spawn(async move {
            let result = recover_worker("batch.prepare", prepare(sources, cancellation))
                .await
                .unwrap_or_else(|()| Err(message("vfs.worker", &[]).to_string()));
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                if model.rust().revision != revision {
                    return;
                }
                {
                    let mut rust = model.as_mut().rust_mut();
                    rust.preparing = false;
                    rust.busy = false;
                    match result {
                        Ok(rows) => rust.frozen = Arc::new(rows),
                        Err(error) => {
                            rust.error = message(codes::BATCH_RENAME_PREVIEW_FAILED, &[&error])
                        },
                    }
                }
                let pending = model.as_mut().rust_mut().pending.take();
                model.as_mut().publish();
                if let Some(spec) = pending
                    && model.rust().error.to_string().is_empty()
                {
                    model.preview(QString::from(&spec));
                }
            }));
        });
    }
    fn preview(mut self: Pin<&mut Self>, spec: QString) {
        if self.rust().applying {
            return;
        }
        let text = spec.to_string();
        if self.rust().preparing {
            self.as_mut().rust_mut().pending = Some(text);
            return;
        }
        self.as_mut().invalidate();
        if self.rust().frozen.is_empty() {
            self.as_mut().publish();
            return;
        }
        let table = text.strip_prefix("TSV:").map(str::to_owned);
        let spec = match if table.is_some() {
            Ok(BatchRenameSpec::default())
        } else {
            parse_spec(&text)
        } {
            Ok(spec) => spec,
            Err(error) => {
                self.as_mut().rust_mut().error =
                    message(codes::BATCH_RENAME_PREVIEW_FAILED, &[&error]);
                self.as_mut().rust_mut().busy = false;
                self.publish();
                return;
            },
        };
        let Some(runtime) = crate::runtime_handle() else {
            return;
        };
        let revision = self.rust().revision;
        let cancellation = self.rust().cancellation.clone();
        let frozen = self.rust().frozen.clone();
        let qt = self.qt_thread();
        self.as_mut().rust_mut().busy = true;
        self.as_mut().publish();
        runtime.spawn(async move {
            let permit = tokio::select! {
                value = PREVIEW_WORKERS.acquire() => value.ok(),
                _ = cancellation.cancelled() => None,
            };
            if permit.is_none() {
                return;
            }
            let facts = read_tags(&frozen, &spec, &cancellation).await;
            let source_check = if table.is_some() {
                verify_table_sources(&frozen, cancellation.clone()).await
            } else {
                Ok(())
            };
            let result = tokio::task::spawn_blocking(move || {
                source_check?;
                plan(&frozen, &spec, &cancellation, &facts, table.as_deref())
            })
            .await
            .map_err(|_| message("vfs.worker", &[]).to_string())
            .and_then(|value| value);
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                if model.rust().revision != revision {
                    return;
                }
                {
                    let mut rust = model.as_mut().rust_mut();
                    rust.busy = false;
                    match result {
                        Ok((snapshot, entries)) => {
                            rust.can_apply = !entries.is_empty();
                            rust.preview_json = QString::from(&snapshot);
                            rust.entries = entries;
                        },
                        Err(error) => {
                            rust.error = message(codes::BATCH_RENAME_PREVIEW_FAILED, &[&error])
                        },
                    }
                }
                model.publish();
            }));
        });
    }
    fn apply(mut self: Pin<&mut Self>) {
        if self.rust().busy || !self.rust().can_apply {
            return;
        }
        self.as_mut().run(false, false);
    }
    fn restore_undo(mut self: Pin<&mut Self>) {
        let Some(runtime) = crate::runtime_handle() else { return };
        let qt = self.qt_thread();
        let revision = self.rust().revision;
        let (lookup, initial) =
            self.as_mut().rust_mut().begin_lookup(crate::host_runtime::take_initial_undo());
        runtime.spawn(async move {
            use hics_fm_ops::UndoKind;
            let Some(offer) = restore_offer(initial, read_snapshot()).await else { return };
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                if !model.rust().accepts_lookup(revision, lookup) {
                    return;
                }
                {
                    let mut rust = model.as_mut().rust_mut();
                    rust.undo_id = offer.undo;
                    rust.redo_id = offer.redo;
                    rust.grouped_move = offer.kind == Some(UndoKind::MoveGroup);
                    rust.trash_undo = offer.kind == Some(UndoKind::Trash);
                    rust.move_undo = offer.undo.is_some()
                        && matches!(
                            offer.kind,
                            Some(UndoKind::Move | UndoKind::MoveGroup | UndoKind::Trash)
                        );
                    rust.can_undo = offer.undo.is_some();
                    rust.can_redo = offer.redo.is_some();
                    rust.create_folder_undo = offer.kind == Some(UndoKind::CreateFolder);
                    rust.create_undo =
                        rust.create_folder_undo || offer.kind == Some(UndoKind::CreateFile);
                }
                model.as_mut().grouped_move_changed();
                model.as_mut().trash_undo_changed();
                model.as_mut().move_undo_changed();
                model.as_mut().create_folder_undo_changed();
                model.as_mut().create_undo_changed();
                model.as_mut().can_undo_changed();
                model.as_mut().can_redo_changed();
            }));
        });
    }
    fn undo_receipt(&self) -> QString {
        self.rust().undo_id.map(|id| QString::from(&id.0.to_string())).unwrap_or_default()
    }
    fn undo(mut self: Pin<&mut Self>) {
        if self.rust().busy || !self.rust().can_undo {
            return;
        }
        self.as_mut().run(true, false);
    }
    fn redo(mut self: Pin<&mut Self>) {
        if self.rust().busy || !self.rust().can_redo {
            return;
        }
        self.as_mut().run(false, true);
    }
    fn run(mut self: Pin<&mut Self>, undo: bool, redo: bool) {
        let Some(runtime) = crate::runtime_handle() else {
            return;
        };
        let entries = self.rust().entries.clone();
        let op = if redo { self.rust().redo_id } else { self.rust().undo_id };
        let moving = undo && self.rust().move_undo;
        let restoring_trash = moving && self.rust().trash_undo;
        let creating = undo && self.rust().create_undo;
        let group = (undo || redo) && self.rust().grouped_move;
        let context = self.as_mut().rust_mut().begin_apply(undo || redo);
        self.as_mut().publish();
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let mut restored = Vec::new();
            let mut replayable = !group;
            let work = async {
                #[cfg(test)]
                crate::worker::progress_fault().await;
                context.check()?;
                let engine = crate::operations::engine().await?;
                context.check()?;
                if creating {
                    let id = op.ok_or_else(|| hics_fm_ops::OperationError::Worker(crate::model::message("batch_no_undo", &[]).to_string()))?;
                    let (receipt, source) = engine.undo_create(id, context).await?;
                    return Ok((receipt.op, vec![source]));
                }
                if moving {
                    let id=op.ok_or_else(||hics_fm_ops::OperationError::Worker(crate::model::message("batch_no_receipt", &[]).to_string()))?;
                    let grouped = engine.is_grouped_move(id).await?;
                    context.check()?;
                    if !grouped {
                        let last=engine.undo_move_selection(id,context,&mut restored).await?;
                        return Ok((last,std::mem::take(&mut restored)));
                    }
                }
                let receipt=if undo || redo {
                    let id=op.ok_or_else(||hics_fm_ops::OperationError::Worker(crate::model::message("batch_no_undo", &[]).to_string()))?;
                    let (tx,mut rx)=tokio::sync::watch::channel(hics_fm_ops::BatchProgress::default());
                    let work=async {
                        if redo {
                            engine.redo_batch_observed(id,context,tx).await
                        } else {
                            engine.undo_batch_observed(id,context,tx).await
                        }
                    };
                    tokio::pin!(work);
                    let mut last=0;
                    loop {
                        tokio::select! {
                            result=&mut work=>break result,
                            changed=rx.changed()=>{
                                if changed.is_err(){break work.await;}
                                let progress=*rx.borrow_and_update();
                                let percent=if progress.rollback {-2} else {
                                    i32::try_from(progress.done.saturating_mul(100)/progress.total.max(1)).unwrap_or(100).min(100)
                                };
                                if last==percent {continue;}
                                last=percent;
                                crate::delivery(qt.queue(move |mut model|{
                                    crate::require_gui_thread();
                                    if model.rust().applying && model.rust().undo_id==Some(id) {
                                        model.as_mut().rust_mut().undo_percent=percent;
                                        model.undo_percent_changed();
                                    }
                                }));
                            }
                        }
                    }
                } else {
                    engine.rename_batch(entries, context).await
                }?;
                // A group that also removed its container cannot be replayed
                // against that stale directory identity. Consult the committed head.
                if group && undo {
                    match engine.undo_state().await {
                        Ok(state) => replayable = state.redo == Some(receipt.op),
                        Err(error) => tracing::warn!(target:"hics_files", component="undo", %error, "cannot confirm redo"),
                    }
                }
                Ok((receipt.op,receipt.entries.into_iter().flat_map(|e|[e.source,e.target]).collect::<Vec<_>>()))
            };
            let result = recover_worker("batch.apply", work).await;
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                model.as_mut().rust_mut().finish_apply(result.is_err());
                if !restored.is_empty() {
                    // A later refusal must not hide earlier durable restores or
                    // retry the already consumed head of the same selection.
                    let changed=restored.iter().filter_map(|path| split(path).ok().map(|(parent,_)| parent.to_string())).collect::<BTreeSet<_>>();
                    for directory in changed {
                        model.as_mut().directory_changed(QString::from(&directory));
                    }
                    model.as_mut().rust_mut().can_undo = false;
                    model.as_mut().restore_undo();
                }
                let Ok(result) = result else {
                    if restored.is_empty() {
                        model.as_mut().restore_undo();
                    }
                    model.publish();
                    return;
                };
                match result {
                    Ok((receipt_id,paths)) => {
                        let mut directories = BTreeSet::new();
                        for path in &paths {
                            if let Ok((parent, _)) = split(path) {
                                directories.insert(parent.to_string());
                            }
                        }
                        {
                            let mut rust = model.as_mut().rust_mut();
                            rust.grouped_move=group;
                            rust.trash_undo=false;
                            rust.move_undo=group && redo;
                            rust.create_undo=false;
                            rust.create_folder_undo=false;
                            rust.undo_id = (!undo).then_some(receipt_id);
                            // Removing a created object is not a replayable batch rename.
                            rust.redo_id = (undo && replayable && !creating && (!moving || group)).then_some(receipt_id);
                            rust.can_undo = !undo;
                            rust.can_redo = rust.redo_id.is_some();
                            rust.entries.clear();
                            rust.preview_json = if restoring_trash {
                                // undo_move_selection returns one source/target pair per commit.
                                QString::from(&serde_json::json!({"outcome":"undone","trashRestored":paths.len()/2}).to_string())
                            } else if undo {
                                QString::from("{\"outcome\":\"undone\"}")
                            } else {
                                QString::from("{\"outcome\":\"applied\"}")
                            };
                        }
                        for directory in directories {
                            model.as_mut().directory_changed(QString::from(&directory));
                        }
                    },
                    Err(hics_fm_ops::OperationError::Backend(hics_fm_vfs::VfsError::Io{source,uri:Some(path)}))
                        if moving && source.kind()==std::io::ErrorKind::AlreadyExists=>{
                        model.as_mut().move_conflict(QString::from(&path.to_string()));
                    },
                    Err(hics_fm_ops::OperationError::Backend(
                        hics_fm_vfs::VfsError::SourceChanged { uri },
                    )) if undo => {
                        model.as_mut().rust_mut().error =
                            message(codes::BATCH_UNDO_CHANGED, &[uri.as_str()]);
                    },
                    Err(error) => {
                        if let hics_fm_ops::OperationError::Backend(
                            hics_fm_vfs::VfsError::Published { uri, .. }
                        ) = &error {
                            if let Ok((parent, _)) = split(uri) {
                                model.as_mut().directory_changed(QString::from(parent.as_str()));
                            }
                            model.as_mut().directory_changed(QString::from(uri.as_str()));
                            model.as_mut().rust_mut().can_undo = false;
                            model.as_mut().restore_undo();
                        }
                        model.as_mut().rust_mut().error = message(
                            if undo {
                                if redo { codes::BATCH_RENAME_FAILED } else { codes::BATCH_RENAME_UNDO_FAILED }
                            } else {
                                codes::BATCH_RENAME_FAILED
                            },
                            &[&error.to_string()],
                        );
                    },
                }
                model.publish();
            }));
        });
    }
}
fn split(uri: &Uri) -> Result<(Uri, EntryName), String> {
    let bytes = uri.local_bytes();
    let index = bytes
        .iter()
        .rposition(|byte| *byte == b'/')
        .ok_or_else(|| crate::model::message("batch_parent_missing", &[]).to_string())?;
    let (parent, leaf) = bytes
        .split_at_checked(index)
        .and_then(|(p, l)| Some((p, l.strip_prefix(b"/")?)))
        .ok_or_else(|| crate::model::message("batch_parent_missing", &[]).to_string())?;
    Ok((
        Uri::from_absolute_bytes(if parent.is_empty() { b"/" } else { parent })
            .map_err(|e| e.to_string())?,
        EntryName::new(leaf.to_vec()).map_err(|e| e.to_string())?,
    ))
}
async fn prepare(
    sources: Vec<crate::copy_sources::Source>,
    cancellation: CancellationToken,
) -> Result<Vec<Frozen>, String> {
    let context = OpContext::new(DirGeneration(0));
    let mut context = context;
    context.cancellation = cancellation;
    use std::hash::BuildHasher;
    let sheet_id = std::collections::hash_map::RandomState::new().hash_one("rename");
    let mut frozen = Vec::with_capacity(sources.len());
    let mut limits = std::collections::HashMap::new();
    for source in sources {
        context.check().map_err(|e| e.to_string())?;
        let expected = source
            .expected
            .ok_or("Source identity unavailable. Refresh the folder and select the files again.")?;
        let (parent, name) = split(&source.uri)?;
        let meta = LocalBackend
            .stat(&source.uri, Follow::NoFollow, StatSync::Refresh, context.child())
            .await
            .map_err(|e| e.to_string())?;
        if !meta.local_identity.is_some_and(|actual| expected.matches_observation(actual)) {
            return Err(crate::model::message("batch_selection_changed", &[]).to_string());
        }
        let parent_meta = LocalBackend
            .stat(&parent, Follow::Follow, StatSync::Refresh, context.child())
            .await
            .map_err(|e| e.to_string())?;
        let parent_identity = parent_meta
            .local_identity
            .ok_or_else(|| crate::model::message("batch_parent_identity", &[]).to_string())?;
        let parent_name =
            parent.local_bytes().rsplit(|byte| *byte == b'/').next().unwrap_or_default().to_vec();
        let max_name_bytes = if let Some(&value) = limits.get(&parent) {
            value
        } else {
            let value = LocalBackend
                .filesystem_space(&parent, context.child())
                .await
                .map_err(|e| e.to_string())?
                .max_name_bytes
                .and_then(|v| usize::try_from(v).ok())
                .unwrap_or(usize::MAX);
            limits.insert(parent.clone(), value);
            value
        };
        let item = BatchRenameItem {
            max_name_bytes,
            name,
            parent_key: parent.local_bytes().to_vec(),
            parent_name,
            date: meta.mtime.and_then(|time| iso_date(time.sec)),
            is_directory: meta.kind == EntryKind::Directory,
        };
        frozen.push(Frozen {
            sheet_id,
            source: source.uri,
            parent,
            expected,
            parent_identity,
            item,
        });
    }
    Ok(frozen)
}
fn iso_date(seconds: i64) -> Option<String> {
    let seconds: libc::time_t = seconds;
    let date = hics_fm_backend_local::linux::local_calendar(seconds)?;
    Some(format!("{:04}-{:02}-{:02}", date.year, date.month, date.day))
}
async fn read_tags(
    frozen: &[Frozen],
    spec: &BatchRenameSpec,
    cancel: &CancellationToken,
) -> Vec<RenameMetadata> {
    if spec.mode != BatchMode::Pattern
        || !["{taken", "{camera", "{artist", "{track"].iter().any(|key| spec.pattern.contains(key))
    {
        return Vec::new();
    }
    let mut cx = OpContext::new(DirGeneration(0));
    cx.cancellation = cancel.clone();
    let mut facts = Vec::with_capacity(frozen.len());
    for row in frozen {
        if cancel.is_cancelled() {
            break;
        }
        facts.push(read_one(row, &cx).await.unwrap_or_default());
    }
    facts
}
async fn read_one(row: &Frozen, cx: &OpContext) -> Option<RenameMetadata> {
    let stat = || LocalBackend.stat(&row.source, Follow::NoFollow, StatSync::Refresh, cx.child());
    let before = stat().await.ok()?;
    if before.kind != EntryKind::File
        || !before.local_identity.is_some_and(|id| row.expected.matches_observation(id))
    {
        return None;
    }
    let reader = LocalBackend.open_read(&row.source, cx.child()).await.ok()?;
    let mut bytes = Vec::new();
    let limit = before.size?.min(256 * 1024);
    while (bytes.len() as u64) < limit {
        cx.check().ok()?;
        let offset = bytes.len() as u64;
        let part =
            reader.read_at(offset, u32::try_from(limit - offset).ok()?, cx.child()).await.ok()?;
        if part.is_empty() {
            return None;
        }
        bytes.extend_from_slice(&part);
    }
    if !bytes.starts_with(b"ID3") && !bytes.starts_with(&[255, 216]) {
        return None;
    }
    let cancel = cx.cancellation.clone();
    let values = tokio::task::spawn_blocking(move || crate::preview::rename_tags(&bytes, &cancel))
        .await
        .ok()?
        .ok()?;
    let after = stat().await.ok()?;
    (before.local_identity == after.local_identity
        && before.size == after.size
        && before.ctime == after.ctime
        && before.mtime == after.mtime)
        .then_some(values)
}

// TSV fields are prefixed to prevent spreadsheet formula evaluation and
// numeric coercion. Rows never supply a path or a filesystem identity.
const TABLE_LIMIT: usize = 16 * 1024;
const TABLE_HEADER: &str = "id\toriginal\tresult";
const TABLE_INVALID: &str = "rename.table_invalid";

fn table_key(index: usize, row: &Frozen) -> String {
    format!("r{:016x}-{index}", row.sheet_id)
}

fn table_cell(name: &EntryName) -> String {
    // Excel-style TSV quoting doubles embedded quotes when exporting.
    format!(":{}", name.edit_text().replace('"', r"\x22"))
}

fn import_table(text: &str, frozen: &[Frozen]) -> Result<Vec<EntryName>, String> {
    if text.len() > TABLE_LIMIT {
        return Err(TABLE_INVALID.into());
    }
    let mut lines = text.lines();
    if lines.next() != Some(TABLE_HEADER) {
        return Err(TABLE_INVALID.into());
    }
    let mut by_key = std::collections::HashMap::new();
    for line in lines {
        let mut cells = line.split('\t');
        let (Some(key), Some(old), Some(new), None) =
            (cells.next(), cells.next(), cells.next(), cells.next())
        else {
            return Err(TABLE_INVALID.into());
        };
        if by_key.insert(key, (old, new)).is_some() || by_key.len() > frozen.len() {
            return Err(TABLE_INVALID.into());
        }
    }
    frozen
        .iter()
        .enumerate()
        .map(|(index, row)| {
            let (old, new) = by_key.remove(table_key(index, row).as_str()).ok_or(TABLE_INVALID)?;
            if old != table_cell(&row.item.name) {
                return Err(TABLE_INVALID.into());
            }
            EntryName::from_escaped_text(new.strip_prefix(':').ok_or(TABLE_INVALID)?)
                .map_err(|_| TABLE_INVALID.into())
        })
        .collect()
}

async fn verify_table_sources(
    frozen: &[Frozen],
    cancellation: CancellationToken,
) -> Result<(), String> {
    let mut cx = OpContext::new(DirGeneration(0));
    cx.cancellation = cancellation;
    let mut parents = BTreeSet::new();
    for row in frozen {
        let parent = parents.insert(row.parent.as_str()).then_some((
            &row.parent,
            Follow::Follow,
            row.parent_identity,
        ));
        for (uri, follow, expected) in
            std::iter::once((&row.source, Follow::NoFollow, row.expected)).chain(parent)
        {
            cx.check().map_err(|e| e.to_string())?;
            let actual = LocalBackend
                .stat(uri, follow, StatSync::Refresh, cx.child())
                .await
                .map_err(|e| e.to_string())?
                .local_identity;
            if !actual.is_some_and(|id| expected.matches_observation(id)) {
                return Err(message("batch_selection_changed", &[]).to_string());
            }
        }
    }
    Ok(())
}

fn plan(
    frozen: &[Frozen],
    spec: &BatchRenameSpec,
    cancel: &CancellationToken,
    facts: &[RenameMetadata],
    table: Option<&str>,
) -> Result<(String, Vec<BatchRenameEntry>), String> {
    let mut occupied = Vec::new();
    let mut parents = std::collections::BTreeMap::new();
    for row in frozen {
        if let std::collections::btree_map::Entry::Vacant(slot) =
            parents.entry(row.parent.local_bytes().to_vec())
        {
            let path = Path::new(std::ffi::OsStr::from_bytes(row.parent.local_bytes()));
            use std::os::unix::fs::OpenOptionsExt;
            let dir = std::fs::OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_DIRECTORY | libc::O_CLOEXEC)
                .open(path)
                .map_err(|e| e.to_string())?;
            slot.insert(
                hics_fm_backend_local::NamePolicy::for_directory(&dir)
                    .map_err(|e| e.to_string())?,
            );
            for entry in std::fs::read_dir(path).map_err(|e| e.to_string())? {
                if cancel.is_cancelled() {
                    return Err(crate::model::message("operation_cancelled", &[]).to_string());
                }
                if occupied.len() >= 200_000 {
                    return Err(
                        "The selected folders contain too many entries to preview safely.".into()
                    );
                }
                occupied.push((
                    row.parent.local_bytes().to_vec(),
                    entry.map_err(|e| e.to_string())?.file_name().as_bytes().to_vec(),
                ));
            }
        }
    }
    let items: Vec<_> = frozen.iter().map(|row| row.item.clone()).collect();
    let mut preview = if let Some(text) = table {
        let names = import_table(text, frozen)?;
        hics_fm_core::preview_batch_names(&items, &names, &occupied)
    } else {
        preview_batch_with_metadata(&items, spec, &occupied, facts)
    }
    .map_err(|e| message(&e.0, &[]).to_string())?;
    if cancel.is_cancelled() {
        return Err(crate::model::message("operation_cancelled", &[]).to_string());
    }
    let mut entries = Vec::new();
    let mut rows = Vec::new();
    for (row, input) in preview.rows.iter_mut().zip(frozen) {
        if row.verdict == BatchVerdict::Changed {
            let policy = parents
                .get(input.parent.local_bytes())
                .ok_or_else(|| message("batch_name_missing", &[]).to_string())?;
            if let Some(key) = row.new.as_ref().and_then(|name| policy.issue(name.as_bytes())) {
                row.error = Some(key.into());
                row.verdict = BatchVerdict::Error;
                preview.can_apply = false;
            }
        }
    }
    let mut changed = 0;
    if preview.rows.len() != frozen.len() {
        return Err(message("batch_parent_missing", &[]).to_string());
    }
    for (row, source) in preview.rows.iter().zip(frozen.iter()) {
        let target = row.new.as_ref().and_then(|name| {
            let mut bytes = source.parent.local_bytes().to_vec();
            if !bytes.ends_with(b"/") {
                bytes.push(b'/');
            }
            bytes.extend_from_slice(name.as_bytes());
            Uri::from_absolute_bytes(&bytes).ok()
        });
        if row.verdict == BatchVerdict::Changed {
            changed += 1;
        }
        rows.push(json!({"old":row.old.display_one_line(),"new":row.new.as_ref().map(|name|name.display_one_line()),"verdict":format!("{:?}",row.verdict),"error":row.error,"sourceUri":source.source.to_string(),"targetUri":target.as_ref().map(Uri::as_str)}));
        if preview.can_apply && row.verdict == BatchVerdict::Changed {
            let mut bytes = source.parent.local_bytes().to_vec();
            if !bytes.ends_with(b"/") {
                bytes.push(b'/');
            }
            bytes.extend_from_slice(
                row.new
                    .as_ref()
                    .ok_or_else(|| crate::model::message("batch_name_missing", &[]).to_string())?
                    .as_bytes(),
            );
            entries.push(BatchRenameEntry {
                source: source.source.clone(),
                target: Uri::from_absolute_bytes(&bytes).map_err(|e| e.to_string())?,
                expected_source: source.expected,
                expected_parent: source.parent_identity,
            });
        }
    }
    let mut sheet = String::from(TABLE_HEADER);
    for (index, (source, row)) in frozen.iter().zip(&preview.rows).enumerate() {
        sheet.push_str(&format!(
            "\n{}\t{}\t{}",
            table_key(index, source),
            table_cell(&row.old),
            table_cell(row.new.as_ref().unwrap_or(&row.old))
        ));
        if sheet.len() > TABLE_LIMIT {
            sheet.clear();
            break;
        }
    }
    Ok((json!({"sheet":sheet,"rows":rows,"total":frozen.len(),"changed":changed,"unchanged":preview.unchanged,"conflicts":preview.conflicts.len()}).to_string(),entries))
}
fn parse_spec(text: &str) -> Result<BatchRenameSpec, String> {
    if text.len() > 65536 {
        return Err(crate::model::message("batch_settings_limit", &[]).to_string());
    }
    let value: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let string = |key: &str| value.get(key).and_then(|v| v.as_str()).unwrap_or("").to_owned();
    Ok({
        let mut settings = BatchRenameSpec::default();
        settings.mode = match string("mode").as_str() {
            "FindReplace" => BatchMode::FindReplace,
            "Numbering" => BatchMode::Numbering,
            "Case" => BatchMode::Case,
            _ => BatchMode::Pattern,
        };
        settings.pattern = string("pattern");
        settings.find = string("find");
        settings.replacement = string("replacement");
        settings.regex = value.get("regex").and_then(|v| v.as_bool()).unwrap_or(false);
        settings.numbering = {
            let mut settings = Numbering::default();
            settings.start = value.get("start").and_then(|v| v.as_i64()).unwrap_or(1);
            settings.step = value.get("step").and_then(|v| v.as_i64()).unwrap_or(1);
            settings.padding =
                usize::try_from(value.get("padding").and_then(|v| v.as_u64()).unwrap_or(0))
                    .map_err(|e| e.to_string())?;
            settings.reverse = value.get("reverse").and_then(|v| v.as_bool()).unwrap_or(false);
            settings
        };
        settings.case = match string("case").as_str() {
            "Upper" => CaseTransform::Upper,
            "Lower" => CaseTransform::Lower,
            "Title" => CaseTransform::Title,
            "Sentence" => CaseTransform::Sentence,
            _ => CaseTransform::None,
        };
        settings.translit = value.get("translit").and_then(|v| v.as_bool()).unwrap_or(false);
        settings.apply_to = match string("scope").as_str() {
            "Ext" => RenameScope::Ext,
            "Both" => RenameScope::Both,
            _ => RenameScope::Name,
        };
        settings.locale = string("locale");
        settings.conflict_strategy = match string("conflict").as_str() {
            "Suffix" => ConflictStrategy::Suffix,
            "Exclude" => ConflictStrategy::Exclude,
            _ => ConflictStrategy::Block,
        };
        settings
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancelled_batch_undo_keeps_receipt_until_worker_finishes()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut state = BatchRenameModelRust::default();
        let id = OpId::new()?;
        state.undo_id = Some(id);
        state.can_undo = true;
        let old = state.cancellation.clone();
        let context = state.begin_apply(true);
        assert!(old.is_cancelled(), "old preview still running");
        state.cancellation.cancel();
        assert!(
            matches!(context.check(), Err(hics_fm_vfs::VfsError::Cancelled)),
            "undo request did not receive Stop for receipt {id:?}"
        );
        assert!(state.busy && state.applying, "cancel claimed completion before delivery");
        assert_eq!(state.undo_percent, 0);
        state.finish_apply(false);
        assert_eq!(state.undo_id, Some(id));
        assert!(state.can_undo && !state.busy, "preflight cancellation lost retry");
        state.begin_apply(true).check()?;
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn startup_undo_repeated_lookup_shares_locked_replay()
    -> Result<(), Box<dyn std::error::Error>> {
        use std::{cell::Cell, time::Duration};
        use tokio::time::timeout;

        let root = tempfile::tempdir()?;
        let path = root.path().join("undo.jsonl");
        let writer = hics_fm_ops::Journal::open(&path, hics_fm_ops::Limits::default())?;
        let mut model = BatchRenameModelRust::default();
        let revision = model.revision;
        let (sender, receiver) = tokio::sync::watch::channel(None);
        let reads = Cell::new(0);
        let snapshot = || async {
            reads.set(reads.get() + 1);
            hics_fm_ops::Journal::undo_state(&path).ok()
        };
        let (first, initial) = model.begin_lookup(Some(receiver));
        let original = restore_offer(initial, snapshot());
        tokio::pin!(original);
        assert!(
            timeout(Duration::from_secs(3), &mut original).await.is_err(),
            "startup lookup ended before the second request"
        );
        let (second, pending) = model.begin_lookup(None);
        let repeated = restore_offer(pending, snapshot());
        tokio::pin!(repeated);
        assert!(
            timeout(Duration::from_secs(1), &mut repeated).await.is_err(),
            "second lookup raced the exclusive journal lock"
        );
        assert_eq!(reads.get(), 0, "unexpected snapshot during cleanup");
        drop(writer);
        let state = hics_fm_ops::Journal::undo_state(&path)?;
        sender.send(Some(state)).map_err(|_| "startup subscribers disconnected")?;
        drop(sender);
        let results = tokio::join!(original, repeated);
        assert_eq!(results, (Some(state), Some(state)), "pending lookups lost startup state");
        assert!(!model.accepts_lookup(revision, first), "stale result could publish twice");
        assert!(model.accepts_lookup(revision, second), "latest request lost its result");
        assert_eq!(reads.get(), 0, "successful replay reopened the journal");
        let (_, later) = model.begin_lookup(None);
        assert!(later.is_none(), "later mutation inherited the startup state");
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn startup_undo_survives_slow_cleanup() -> Result<(), Box<dyn std::error::Error>> {
        use std::{cell::Cell, time::Duration};
        use tokio::time::timeout;

        let root = tempfile::tempdir()?;
        let path = root.path().join("undo.jsonl");
        drop(hics_fm_ops::Journal::open(&path, hics_fm_ops::Limits::default())?);
        let state = hics_fm_ops::Journal::undo_state(&path)?;
        for success in [true, false] {
            let (sender, receiver) = tokio::sync::watch::channel(None);
            let reads = Cell::new(0);
            let lookup = restore_offer(Some(receiver), async {
                reads.set(reads.get() + 1);
                tokio::time::sleep(Duration::from_secs(1)).await;
                Some(state)
            });
            tokio::pin!(lookup);
            assert!(
                timeout(Duration::from_secs(3), &mut lookup).await.is_err(),
                "lookup returned before cleanup released the journal"
            );
            assert_eq!(reads.get(), 0, "snapshot competed with the startup writer");
            if success {
                sender.send(Some(state)).map_err(|_| "late startup offer lost")?;
            } else {
                drop(sender);
            }
            let result = timeout(Duration::from_secs(2), lookup).await?;
            assert_eq!(result, Some(state), "lost Undo state after delayed cleanup");
            assert_eq!(reads.get(), i32::from(!success), "unexpected number of snapshot retries");
        }
        Ok(())
    }

    #[tokio::test]
    async fn batch_panic_ends_rollback_and_invalidates_receipts()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut state = BatchRenameModelRust::default();
        state.busy = true;
        state.applying = true;
        state.undo_percent = -2;
        state.can_undo = true;
        state.undo_id = Some(OpId::new()?);
        let result = recover_worker("batch.apply", async {
            tokio::task::yield_now().await;
            std::panic::resume_unwind(Box::new("batch worker fault"))
        })
        .await;
        state.finish_apply(result.is_err());
        assert!(!state.busy && !state.applying, "batch still applying");
        assert_eq!(state.undo_percent, -1);
        assert!(!state.can_undo && state.undo_id.is_none(), "stale undo offered");
        assert!(state.cancellation.is_cancelled(), "batch children still live");
        assert!(!state.error.to_string().is_empty(), "missing failure message");
        Ok(())
    }

    #[test]
    fn frozen_preview_preserves_order_and_never_changes_disk()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        std::fs::write(directory.path().join("b.txt"), b"b")?;
        std::fs::write(directory.path().join("a.txt"), b"a")?;
        let parent = Uri::from_absolute_bytes(directory.path().as_os_str().as_bytes())?;
        let identity = LocalIdentity {
            device_major: 0,
            device_minor: 0,
            inode: 1,
            mount_id: None,
            birth: None,
        };
        let frozen: Vec<_> = ["b.txt", "a.txt"]
            .into_iter()
            .map(|name| {
                let source =
                    Uri::from_absolute_bytes(directory.path().join(name).as_os_str().as_bytes())?;
                Ok::<_, Box<dyn std::error::Error>>(Frozen {
                    sheet_id: 17,
                    source,
                    parent: parent.clone(),
                    expected: identity,
                    parent_identity: identity,
                    item: BatchRenameItem {
                        max_name_bytes: 255,
                        name: EntryName::new(name.as_bytes().to_vec())?,
                        parent_key: parent.local_bytes().to_vec(),
                        parent_name: b"fixture".to_vec(),
                        date: None,
                        is_directory: false,
                    },
                })
            })
            .collect::<Result<_, _>>()?;
        let spec = parse_spec(r#"{"mode":"Pattern","pattern":"doc-{nn}","scope":"Name"}"#)?;
        let (json, entries) = plan(&frozen, &spec, &CancellationToken::new(), &[], None)?;
        let preview: Value = serde_json::from_str(&json)?;
        let sheet = preview["sheet"].as_str().ok_or("missing sheet")?;
        let lines: Vec<_> = sheet.lines().collect();
        assert_eq!(lines.len(), 3);
        let reordered = format!("{}\r\n{}\r\n{}\r\n", lines[0], lines[2], lines[1]);
        let imported = import_table(&reordered, &frozen)?;
        assert_eq!(imported[0].as_bytes(), b"doc-01.txt");
        assert_eq!(imported[1].as_bytes(), b"doc-02.txt");
        for bad in [
            sheet.replace(lines[2], lines[1]),
            sheet.replace("b.txt", "B.txt"),
            sheet.replace("doc-01.txt", "../out"),
            sheet.replace("doc-01.txt", r"..\x2fout"),
            sheet.replace("doc-01.txt", ".."),
            lines[..2].join("\n"),
            sheet.replace("r0000", "rffff"),
        ] {
            assert_eq!(import_table(&bad, &frozen).err().as_deref(), Some(TABLE_INVALID));
        }
        let mut special = frozen.clone();
        special[0].item.name = EntryName::new(b"=raw\n\t\xff\\\"".to_vec())?;
        let cell = table_cell(&special[0].item.name);
        let edge = sheet.replace(":b.txt", &cell).replace(":doc-01.txt", &cell);
        assert_eq!(edge.lines().count(), 3);
        assert_eq!(import_table(&edge, &special)?[0], special[0].item.name);
        let duplicates = sheet.replace("doc-02.txt", "doc-01.txt");
        let (_, blocked) = plan(&frozen, &spec, &CancellationToken::new(), &[], Some(&duplicates))?;
        assert_eq!(blocked.len(), 0);
        assert_eq!(preview["rows"][0]["old"], "b.txt");
        assert_eq!(preview["rows"][0]["new"], "doc-01.txt");
        assert_eq!(entries[0].source, frozen[0].source);
        assert_eq!(std::fs::read(directory.path().join("b.txt"))?, b"b");
        hics_fm_test_fs::assert_absent!(
            directory.path().join("doc-01.txt"),
            "failed batch left doc-01.txt under {:?}",
            directory.path()
        );
        let conflict = parse_spec(r#"{"mode":"Pattern","pattern":"constant","scope":"Both"}"#)?;
        let (_, entries) = plan(&frozen, &conflict, &CancellationToken::new(), &[], None)?;
        assert!(
            entries.is_empty(),
            "conflicting batch scheduled {} renames instead of zero",
            entries.len()
        );
        Ok(())
    }
}
