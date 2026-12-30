//! External clipboard transfers: immutable destination, bounded sources, durable mutations.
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
        #[qproperty(bool, busy)]
        #[qproperty(bool, prepared)]
        #[qproperty(QString, snapshot)]
        type PasteJob = super::PasteJobRust;
        #[qinvokable]
        #[cxx_name = "inspectDrop"]
        fn inspect_drop(
            self: Pin<&mut PasteJob>,
            target: &QString,
            raw: &QString,
            pinned: &QString,
        );
        #[qinvokable]
        #[cxx_name = "inspectDragReturn"]
        fn inspect_drag_return(
            self: Pin<&mut PasteJob>,
            target: &QString,
            raw: &QString,
            pinned: &QString,
        );
        #[qinvokable]
        #[cxx_name = "dropList"]
        fn drop_list(self: &PasteJob, raw: &QString) -> QString;
        #[qinvokable]
        #[cxx_name = "beginDrop"]
        fn begin_drop(
            self: Pin<&mut PasteJob>,
            target: &QString,
            capture: &QString,
            sources: &QString,
            cut: bool,
        );
        #[qinvokable]
        #[cxx_name = "freezeDrop"]
        fn freeze_drop(self: Pin<&mut PasteJob>, request: i32, sources: &QString);
        #[qinvokable]
        #[cxx_name = "cancelDrops"]
        fn cancel_drops(self: Pin<&mut PasteJob>);
        #[qinvokable]
        fn begin(self: Pin<&mut PasteJob>, target: &QString);
        #[qinvokable]
        #[cxx_name = "takePortalTarget"]
        fn take_portal_target(self: Pin<&mut PasteJob>) -> QString;
        #[qinvokable]
        fn accept(self: Pin<&mut PasteJob>, uris: &QString, cut: bool);
        #[qinvokable]
        #[cxx_name = "resolveMove"]
        fn resolve_move(self: Pin<&mut PasteJob>, proceed: bool);
        #[qinvokable]
        fn cancel(self: Pin<&mut PasteJob>);
    }
    unsafe extern "RustQt" {
        #[qsignal]
        #[cxx_name = "dropFrozen"]
        fn drop_frozen(self: Pin<&mut PasteJob>, request: i32, frozen: &QString);
        #[qsignal]
        #[cxx_name = "dropChecked"]
        fn drop_checked(
            self: Pin<&mut PasteJob>,
            uri: &QString,
            capture: &QString,
            readonly: bool,
            sources: &QString,
            same: bool,
            returning: bool,
        );
        #[qsignal]
        #[cxx_name = "preparedForRead"]
        fn prepared_for_read(self: Pin<&mut PasteJob>);
        #[qsignal]
        #[cxx_name = "copyReady"]
        fn copy_ready(
            self: Pin<&mut PasteJob>,
            sources: &QString,
            target: &QString,
            target_snapshot: &QString,
            count: i32,
        );
        #[qsignal]
        #[cxx_name = "moveConflicts"]
        fn move_conflicts(self: Pin<&mut PasteJob>, sources: &QString, target: &QString);
        /// Emitted for a completely committed move. Only a single rename has one undo receipt.
        #[qsignal]
        #[cxx_name = "moveCommitted"]
        fn move_committed(self: Pin<&mut PasteJob>, directory: &QString, receipt: &QString);
        /// Emitted only after every cut entry has a known committed Rename.
        #[qsignal]
        #[cxx_name = "cutCompleted"]
        fn cut_completed(self: Pin<&mut PasteJob>);
        #[qsignal]
        #[cxx_name = "entriesPublished"]
        fn entries_published(self: Pin<&mut PasteJob>, directory: &QString, sources: &QString);
        #[qsignal]
        #[cxx_name = "directoryChanged"]
        fn directory_changed(self: Pin<&mut PasteJob>, directory: &QString);
    }
    impl cxx_qt::Threading for PasteJob {}
}
use crate::copy_sources::{self, Source};
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{ClipboardEffect, DirGeneration, FileClipboard, Uri};
use hics_fm_vfs::{EntryKind, Follow, OpContext, StatSync, VfsBackend, VfsError};
use serde_json::json;
use std::pin::Pin;
use tokio_util::sync::CancellationToken;

#[derive(Default)]
pub struct PasteJobRust {
    busy: bool,
    prepared: bool,
    snapshot: QString,
    serial: u64,
    target: Option<Source>,
    drop_probe: CancellationToken,
    queued: CancellationToken,
    decision: Option<tokio::sync::oneshot::Sender<bool>>,
    cancellation: CancellationToken,
}
impl PasteJobRust {
    // Check at delivery time. A queued worker result may outlive cancel(),
    // and busyChanged can synchronously start another lookup.
    fn accepts_lookup(&self, serial: u64) -> bool {
        self.serial == serial && !self.busy && !self.cancellation.is_cancelled()
    }
}

impl Drop for PasteJobRust {
    fn drop(&mut self) {
        self.drop_probe.cancel();
        self.queued.cancel();
        self.cancellation.cancel();
    }
}

impl qobject::PasteJob {
    pub fn drop_list(&self, raw: &QString) -> QString {
        let Some(files) = offered_files(&raw.to_string()) else { return QString::default() };
        let urls: Vec<_> = files.iter().map(Uri::as_str).collect();
        QString::from(&serde_json::to_string(&urls).unwrap_or_default())
    }
    pub fn inspect_drop(self: Pin<&mut Self>, target: &QString, raw: &QString, pinned: &QString) {
        self.inspect_offer(target, raw, pinned, false);
    }
    pub fn inspect_drag_return(
        self: Pin<&mut Self>,
        target: &QString,
        raw: &QString,
        pinned: &QString,
    ) {
        self.inspect_offer(target, raw, pinned, true);
    }
    fn inspect_offer(
        mut self: Pin<&mut Self>,
        target: &QString,
        raw: &QString,
        pinned: &QString,
        internal: bool,
    ) {
        let raw = raw.to_string();
        let pinned = pinned.to_string();
        self.rust().drop_probe.cancel();
        let token = CancellationToken::new();
        self.as_mut().rust_mut().drop_probe = token.clone();
        let Some(runtime) = crate::runtime_handle() else { return };
        let text = target.to_string();
        if text.is_empty() {
            return;
        }
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let mut context = OpContext::new(DirGeneration(0));
            context.cancellation = token.clone();
            context.deadline = Some(std::time::Instant::now() + std::time::Duration::from_secs(3));
            let (capture, readonly, sources, same, returning) =
                crate::worker::recover_worker("inspect_drop", async {
                    if internal
                        && !pinned.is_empty()
                        && returning_drop(&text, &raw, &pinned, &context).await == Some(true)
                    {
                        return (String::new(), false, String::new(), false, true);
                    }
                    let (capture, readonly) =
                        inspect_destination(&text, &context).await.unwrap_or_default();
                    let (sources, same) = inspect_members(&raw, &pinned, &capture, &context)
                        .await
                        .unwrap_or_default();
                    (capture, readonly, sources, same, false)
                })
                .await
                .unwrap_or_default();
            crate::delivery(qt.queue(move |job| {
                crate::require_gui_thread();
                if !token.is_cancelled() {
                    job.drop_checked(
                        &QString::from(&text),
                        &QString::from(&capture),
                        readonly,
                        &QString::from(&sources),
                        same,
                        returning,
                    );
                }
            }));
        });
    }
    pub fn cancel_drops(mut self: Pin<&mut Self>) {
        self.rust().queued.cancel();
        self.as_mut().rust_mut().queued = CancellationToken::new();
    }
    pub fn freeze_drop(self: Pin<&mut Self>, request: i32, sources: &QString) {
        let Some(runtime) = crate::runtime_handle() else {
            self.drop_frozen(request, &QString::default());
            return;
        };
        let qt = self.qt_thread();
        let text = sources.to_string();
        let token = self.rust().queued.child_token();
        runtime.spawn(async move {
            let mut context = OpContext::new(DirGeneration(0));
            context.cancellation = token.clone();
            context.deadline = Some(std::time::Instant::now() + std::time::Duration::from_secs(30));
            let frozen = crate::worker::recover_worker("freeze_drop", async {
                let mut entries = Vec::new();
                for uri in parse_uris_until(&text, &context)? {
                    entries.push(observe(uri, &context, false).await?);
                }
                context.check().map_err(|e| e.to_string())?;
                copy_sources::encode(&entries)
            })
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or_default();
            crate::delivery(qt.queue(move |job| {
                crate::require_gui_thread();
                if !token.is_cancelled() {
                    job.drop_frozen(request, &QString::from(&frozen));
                }
            }));
        });
    }
    // accept() re-observes the pinned directory before any mutation.
    pub fn begin_drop(
        mut self: Pin<&mut Self>,
        target: &QString,
        capture: &QString,
        sources: &QString,
        cut: bool,
    ) {
        if *self.busy() || *self.prepared() {
            return;
        }
        let Ok(entries) = copy_sources::decode(&capture.to_string()) else { return };
        let [entry] = entries.as_slice() else { return };
        if entry.expected.is_none() || entry.uri.as_str() != target.to_string() {
            return;
        }
        let Some(serial) = self.rust().serial.checked_add(1) else { return };
        self.as_mut().rust_mut().serial = serial;
        self.as_mut().rust_mut().cancellation = CancellationToken::new();
        self.as_mut().rust_mut().target = Some(entry.clone());
        self.as_mut().set_snapshot(QString::default());
        self.as_mut().set_prepared(true);
        self.accept_inner(sources, cut, true);
    }

    pub fn resolve_move(mut self: Pin<&mut Self>, proceed: bool) {
        if let Some(reply) = self.as_mut().rust_mut().decision.take()
            && reply.send(proceed).is_err()
        {
            tracing::debug!(target:"hics_files", component="paste_job", "Request closed before reply");
        }
    }
    pub fn cancel(mut self: Pin<&mut Self>) {
        self.as_mut().resolve_move(false);
        self.rust().cancellation.cancel();
        self.as_mut().set_prepared(false);
        self.as_mut().rust_mut().target = None;
        // Busy remains set until the owned mutation returns its actual outcome.
    }
    pub fn begin(mut self: Pin<&mut Self>, target: &QString) {
        if *self.busy() || *self.prepared() {
            return;
        }
        let Some(runtime) = crate::runtime_handle() else {
            self.as_mut().set_snapshot(QString::from(&failure(
                crate::model::message("paste_runtime", &[]).to_string(),
            )));
            return;
        };
        let Some(serial) = self.rust().serial.checked_add(1) else {
            return;
        };
        let context = OpContext::new(DirGeneration(serial));
        self.as_mut().rust_mut().serial = serial;
        self.as_mut().rust_mut().cancellation = context.cancellation.clone();
        self.as_mut().set_busy(true);
        self.as_mut().set_snapshot(QString::default());
        let target = target.to_string();
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let result = crate::worker::recover_worker("paste_target", async {
                if target.len() > 12_288 {
                    return Err(crate::model::message("paste_path", &[]).to_string());
                }
                let uri = hics_fm_vfs::transfer_uri(&target).map_err(|e| e.to_string())?;
                observe(uri, &context, true).await
            })
            .await
            .unwrap_or_else(|()| Err(crate::model::internal_state("paste_target").to_string()));
            crate::delivery(qt.queue(move |mut job| {
                crate::require_gui_thread();
                if job.rust().serial != serial {
                    return;
                }
                job.as_mut().set_busy(false);
                if !job.rust().accepts_lookup(serial) {
                    return;
                }
                match result {
                    Ok(target) => {
                        job.as_mut().rust_mut().target = Some(target);
                        job.as_mut().set_prepared(true);
                        if job.rust().accepts_lookup(serial) && *job.prepared() {
                            job.prepared_for_read();
                        }
                    },
                    Err(error) => job.as_mut().set_snapshot(QString::from(&failure(error))),
                }
            }));
        });
    }
    pub fn take_portal_target(mut self: Pin<&mut Self>) -> QString {
        if *self.busy() || !*self.prepared() || self.rust().cancellation.is_cancelled() {
            return QString::default();
        }
        let target = self.as_mut().rust_mut().target.take();
        self.as_mut().set_prepared(false);
        let Some(target) = target else { return QString::default() };
        QString::from(&copy_sources::encode(&[target]).unwrap_or_default())
    }
    pub fn accept(self: Pin<&mut Self>, uris: &QString, cut: bool) {
        self.accept_inner(uris, cut, false);
    }
    fn accept_inner(mut self: Pin<&mut Self>, uris: &QString, cut: bool, frozen: bool) {
        if *self.busy() || !*self.prepared() {
            return;
        }
        let Some(target) = self.rust().target.clone() else {
            return;
        };
        let Some(runtime) = crate::runtime_handle() else {
            return;
        };
        let serial = self.rust().serial;
        let mut context = OpContext::new(DirGeneration(serial));
        context.cancellation = self.rust().cancellation.child_token();
        context.destination_guard = target.expected.map(|id| (target.uri.clone(), id));
        self.as_mut().set_prepared(false);
        self.as_mut().set_busy(true);
        let uris = uris.to_string();
        let qt = self.qt_thread();
        let prompt_qt = self.qt_thread();
        let progress_qt = self.qt_thread();
        self.spawn_paste(&runtime, serial, cut, async move {
            #[cfg(test)]
            crate::worker::progress_fault().await;
            let mut requested=0;
            let mut published=Vec::new();
            let mut receipt_id = String::new();
            let result = async {
                context.check().map_err(|e| e.to_string())?;
                let pinned = if frozen {Some(copy_sources::decode(&uris)?)} else {None};
                let uris = if let Some(items) = &pinned {
                    items.iter().map(|s|s.uri.clone()).collect()
                } else {parse_uris_until(&uris, &context)?};
                requested=uris.len();
                let fresh_target = observe(target.uri.clone(), &context, true).await?;
                if !target.expected.zip(fresh_target.expected).is_some_and(|(expected, actual)|expected.matches_observation(actual)) {
                    return Err(crate::model::message("copy_paste_changed", &[]).to_string());
                }
                let mut sources = Vec::with_capacity(uris.len());
                // Freeze every source before the first namespace mutation.
                for uri in uris {
                    let captured = match observe(uri.clone(), &context, false).await {
                        Ok(source) => source,
                        Err(_) if context.check().is_ok() => Source { uri, expected: None },
                        Err(error) => return Err(error),
                    };
                    if let Some(items) = &pinned
                        && !items.get(sources.len()).and_then(|item|item.expected).zip(captured.expected)
                            .is_some_and(|(a,b)|a.matches_observation(b)) {
                            return Err(crate::model::message("copy_source_identity", &[]).to_string());
                        }
                    sources.push(captured);
                }
                if !cut {
                    return Ok((Some(copy_sources::encode(&sources)?), String::new(), Vec::new(), false));
                }
                let encoded = copy_sources::encode(&sources)?;
                let dest = target.uri.to_string();
                let collisions = crate::copy_job::conflicts::conflicts(&encoded, &dest, &context).await;
                if collisions.as_ref().is_some_and(|rows| !rows.is_empty()) {
                    // Hold the original source observations and destination guard
                    // across the prompt. No second clipboard read or path recapture.
                    let (reply, decision) = tokio::sync::oneshot::channel();
                    crate::delivery(prompt_qt.queue(move |mut job| {
                        crate::require_gui_thread();
                        if job.rust().serial != serial || job.rust().cancellation.is_cancelled() { return; }
                        job.as_mut().rust_mut().decision = Some(reply);
                        job.move_conflicts(&QString::from(&encoded), &QString::from(&dest));
                    }));
                    let proceed = tokio::select! {
                        answer = decision => answer.unwrap_or(false),
                        () = context.cancellation.cancelled() => false,
                    };
                    if !proceed { context.cancellation.cancel(); }
                }
                let total = sources.len();
                let mut skipped = 0;
                let mut rows = Vec::new();
                let mut copied = 0;
                let mut failed = 0;
                let mut warnings = 0;
                let mut changed = Vec::new();
                let mut last_update = std::time::Instant::now();
                let progress = |processed: usize, copied: usize, failed: usize, warnings: usize| {
                    let snapshot = json!({"phase":2,"total":total,"processed":processed,"copied":copied,"failed":failed,"warnings":warnings,"error":"","rows":[]}).to_string();
                    crate::delivery(progress_qt.queue(move |mut job| { crate::require_gui_thread();
                        if job.rust().serial == serial && *job.busy() {
                            job.as_mut().set_snapshot(QString::from(&snapshot));
                        }
                    }));
                };
                progress(0, 0, 0, 0);
                if total>1 && collisions.as_ref().is_some_and(Vec::is_empty) {
                    let inputs=sources.iter().map(|s|s.expected.map(|id|(s.uri.clone(),id))).collect::<Option<Vec<_>>>();
                    if let Some(inputs)=inputs {
                        let engine=crate::operations::engine().await.map_err(|e|e.to_string())?;
                        if let Some(batch)=engine.try_move_group(&inputs,&target.uri,context.child()).await.map_err(|e|e.to_string())? {
                            receipt_id=batch.op.to_string();
                            for entry in batch.entries {
                                let name=entry.source.local_bytes().rsplit(|b|*b==b'/').next().unwrap_or_default();
                                let display=hics_fm_core::EntryName::new(name.to_vec()).map(|v|v.display_one_line().into_owned()).unwrap_or_else(|_|entry.source.to_string());
                                rows.push(json!({"name":display,"uri":entry.source.to_string(),"status":"ok","detail":crate::model::message("paste_moved",&[]).to_string()}));
                                published.push(Source{uri:entry.target,expected:Some(entry.expected_source)});
                                changed.push(entry.source);
                            }
                            copied=changed.len();
                            sources.clear();
                        }
                    }
                }
                for (index,source) in sources.into_iter().enumerate() {
                    if last_update.elapsed() >= std::time::Duration::from_millis(100) {
                        progress(rows.len(), copied, failed, warnings);
                        last_update = std::time::Instant::now();
                    }
                    if context.check().is_err() { break; }
                    let name = source.uri.local_bytes().rsplit(|byte|*byte == b'/').next().unwrap_or_default();
                    let display_name = hics_fm_core::EntryName::new(name.to_vec()).map(|name| name.display_one_line().into_owned()).unwrap_or_else(|_| source.uri.to_string());
                    let mut bytes = target.uri.local_bytes().to_vec();
                    if !bytes.ends_with(b"/") { bytes.push(b'/'); }
                    bytes.extend_from_slice(name);
                    let destination = Uri::from_absolute_bytes(&bytes).map_err(|e|e.to_string())?;
                    let Some(expected) = source.expected else {
                        failed += 1;
                        rows.push(json!({"name":display_name,"uri":source.uri.to_string(),"status":"error","detail":crate::model::message("paste_source_unavailable", &[]).to_string()}));
                        continue;
                    };
                    if collisions.as_ref().is_some_and(|rows| rows.binary_search(&index).is_ok()) {
                        skipped += 1;
                        rows.push(json!({"name":display_name,"uri":source.uri.to_string(),"status":"skipped","detail":crate::model::message("copy_conflict", &[]).to_string()}));
                        continue;
                    }
                    let result = crate::operations::move_entry(source.uri.clone(), destination.clone(), expected, context.child()).await;
                    let (status, detail, stop) = match result {
                        Ok(crate::operations::MoveResult::Review(review)) => {
                            let (status, detail) = match *review {
                                Ok(outcome) => {
                                    warnings += 1;
                                    changed.push(source.uri.clone());
                                    let retained = outcome.recovery.payload.as_ref().map(ToString::to_string)
                                        .unwrap_or_else(|| crate::model::message("move_retained_unknown", &[]).to_string());
                                    ("warning", crate::model::message("move_retained_review", &[
                                        &outcome.source.to_string(), &outcome.target.to_string(), &retained,
                                        &format!("op={}; state={:?}; intended={}; quarantine={}; observation={:?}; {}", outcome.recovery.op, outcome.disposition, outcome.recovery.intended_payload, outcome.recovery.quarantine, outcome.recovery.disposition, outcome.detail),
                                    ]).to_string())
                                },
                                Err(error) => {
                                    failed += 1;
                                    if error.destination_may_exist { changed.push(source.uri.clone()); }
                                    ("error", error.user_message())
                                },
                            };
                            (status, detail, true)
                        },
                        Ok(crate::operations::MoveResult::Renamed(op)) => {
                            if total == 1 { receipt_id = op.to_string(); }
                            published.push(Source{uri:destination.clone(),expected:Some(expected)});
                            copied += 1;
                            changed.push(source.uri.clone());
                            ("ok", crate::model::message("paste_moved", &[]).to_string(), false)
                        },
                        Ok(crate::operations::MoveResult::Busy) => {
                            warnings += 1;
                            ("warning", crate::operations::busy_move_detail(expected).await, true)
                        },
                        Ok(crate::operations::MoveResult::SourceRetained(receipt)) => {
                            warnings += 1;
                            ("warning", crate::model::message("paste_retained", &[&receipt.op.to_string()]).to_string(), true)
                        },
                        Err(hics_fm_ops::OperationError::Backend(VfsError::Io { source, .. }))
                            if source.kind() == std::io::ErrorKind::AlreadyExists => {
                            skipped += 1;
                            ("skipped", crate::model::message("copy_conflict", &[]).to_string(), false)
                        },
                        Err(error) => {
                            failed += 1;
                            let stop = matches!(&error,
                                hics_fm_ops::OperationError::Backend(VfsError::DestinationChanged { .. } | VfsError::Cancelled | VfsError::Timeout)
                                | hics_fm_ops::OperationError::Uncertain { .. }
                                | hics_fm_ops::OperationError::Worker(_) | hics_fm_ops::OperationError::WorkerFailure { .. }
                                | hics_fm_ops::OperationError::Journal(_)
                                | hics_fm_ops::OperationError::RecoveryRequired);
                            ("error", crate::model::message("paste_failed", &[&error.to_string()]).to_string(), stop)
                        },
                    };
                    rows.push(json!({"name":display_name,"uri":source.uri.to_string(),"status":status,"detail":detail}));
                    if stop { break; }
                }
                let completed = cut_batch_completed(total, copied, failed, warnings, context.check().is_err());
                let phase = if context.check().is_err() {4} else if failed > 0 {5} else {3};
                Ok((None, json!({"phase":phase,"skipped":skipped,"total":total,"processed":rows.len(),"copied":copied,"failed":failed,"warnings":warnings,"error":"","truncated":rows.len()>200,"rows":rows.into_iter().take(200).collect::<Vec<_>>()}).to_string(), changed, completed))
            }.await;
            let published=if published.is_empty(){None}else{copy_sources::encode(&published).ok()};
            crate::delivery(qt.queue(move |mut job| { crate::require_gui_thread();
                if job.rust().serial != serial { return; }
                job.as_mut().set_busy(false);
                job.as_mut().rust_mut().target = None;
                match result {
                    Ok((Some(sources), _, _, _)) => {
                        if job.rust().cancellation.is_cancelled() { return; }
                        match copy_sources::encode(std::slice::from_ref(&target)) {
                            Ok(snapshot) => job.copy_ready(&QString::from(&sources), &QString::from(target.uri.as_str()), &QString::from(&snapshot), i32::try_from(requested).unwrap_or_default()),
                            Err(error) => job.as_mut().set_snapshot(QString::from(&admission_failure(error,requested))),
                        }
                    },
                    Ok((None, snapshot, changed, completed)) => {
                        job.as_mut().set_snapshot(QString::from(&snapshot));
                        if completed {
                            job.as_mut().cut_completed();
                            job.as_mut().move_committed(&QString::from(target.uri.as_str()), &QString::from(&receipt_id));
                        }
                        job.as_mut().directory_changed(&QString::from(target.uri.as_str()));
                        if let Some(entries)=published {
                            job.as_mut().entries_published(&QString::from(target.uri.as_str()),&QString::from(&entries));
                        }
                        for source in changed {
                            let bytes = source.local_bytes();
                            if let Some(parent_bytes) = bytes.iter().rposition(|b|*b == b'/').and_then(|n|bytes.get(..n.max(1)))
                                && let Ok(parent) = Uri::from_absolute_bytes(parent_bytes) {
                                    job.as_mut().directory_changed(&QString::from(parent.as_str()));
                                }
                        }
                    },
                    Err(error) => job.as_mut().set_snapshot(QString::from(&admission_failure(error,requested))),
                }
            }));
        });
    }

    fn spawn_paste(
        &self,
        runtime: &tokio::runtime::Handle,
        serial: u64,
        cut: bool,
        work: impl std::future::Future<Output = ()> + Send + 'static,
    ) {
        let qt = self.qt_thread();
        runtime.spawn(async move {
            if crate::worker::recover_worker("paste", work).await.is_err() {
                crate::delivery(qt.queue(move |mut job| {
                    crate::require_gui_thread();
                    if job.rust().serial != serial || !*job.busy() {
                        return;
                    }
                    let target = job.as_mut().rust_mut().target.take();
                    job.as_mut().cancel();
                    let error = crate::model::internal_state("paste_worker");
                    job.as_mut().set_snapshot(QString::from(&failure(error)));
                    job.as_mut().set_busy(false);
                    if let Some(target) = target.filter(|_| cut) {
                        job.directory_changed(&QString::from(target.uri.as_str()));
                    }
                }));
            }
        });
    }
}
fn failure(error: impl ToString) -> String {
    admission_failure(error, 0)
}
fn admission_failure(error: impl ToString, total: usize) -> String {
    json!({"phase":5,"total":total,"processed":0,"copied":0,"failed":0,"warnings":0,"error":crate::model::message("paste_failed", &[&error.to_string()]).to_string(),"rows":[]}).to_string()
}
async fn observe(uri: Uri, context: &OpContext, directory: bool) -> Result<Source, String> {
    let metadata = LocalBackend
        .stat(&uri, Follow::NoFollow, StatSync::Refresh, context.child())
        .await
        .map_err(|e| e.to_string())?;
    if directory && metadata.kind != EntryKind::Directory {
        return Err(crate::model::message("paste_folder", &[]).to_string());
    }
    let expected = metadata
        .local_identity
        .ok_or_else(|| crate::model::message("paste_identity", &[]).to_string())?;
    Ok(Source { uri, expected: Some(expected) })
}
async fn inspect_destination(text: &str, context: &OpContext) -> Option<(String, bool)> {
    context.check().ok()?;
    let uri = hics_fm_vfs::transfer_uri(text).ok()?;
    let target = observe(uri.clone(), context, true).await.ok()?;
    context.check().ok()?;
    let space = LocalBackend.filesystem_space(&uri, context.child()).await.ok()?;
    if space.read_only {
        return Some((String::new(), true));
    }
    Some((copy_sources::encode(&[target]).ok()?, false))
}

#[cfg(test)]
fn parse_uris(text: &str) -> Result<Vec<Uri>, String> {
    parse_uris_until(text, &OpContext::new(DirGeneration(0)))
}

fn parse_uris_until(text: &str, cx: &OpContext) -> Result<Vec<Uri>, String> {
    cx.check().map_err(|e| e.to_string())?;
    if text.len() > copy_sources::MAX_BYTES {
        return Err(crate::model::message("paste_size", &[]).to_string());
    }
    let raw: Vec<String> = serde_json::from_str(text)
        .map_err(|_| crate::model::message("paste_list", &[]).to_string())?;
    let uris = raw
        .into_iter()
        .map(|uri| {
            cx.check().map_err(|e| e.to_string())?;
            hics_fm_vfs::transfer_uri(&uri).map_err(|e| e.to_string())
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(FileClipboard::from_uris(uris, ClipboardEffect::Copy).map_err(|e| e.to_string())?.uris)
}
fn cut_batch_completed(
    total: usize,
    committed: usize,
    failed: usize,
    warnings: usize,
    cancelled: bool,
) -> bool {
    total > 0 && committed == total && failed == 0 && warnings == 0 && !cancelled
}
fn offered_files(raw: &str) -> Option<Vec<Uri>> {
    use hics_fm_core::{FileClipboardOffer, parse_file_clipboard};
    if raw.contains(char::REPLACEMENT_CHARACTER) {
        return None;
    }
    let files = parse_file_clipboard(FileClipboardOffer {
        uri_list: Some(raw.as_bytes()),
        ..Default::default()
    })
    .ok()?;
    if files.uris.iter().any(|u| u.local_bytes().len() <= 1) {
        return None;
    }
    Some(files.uris)
}

// Only the interactive drag receiver asks for this check. A no-op never
// grants permission for a mutation and cannot substitute for a copy capture.
async fn returning_drop(text: &str, raw: &str, pinned: &str, cx: &OpContext) -> Option<bool> {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt, path::Path};
    cx.check().ok()?;
    let target = hics_fm_vfs::transfer_uri(text).ok()?;
    let entries = copy_sources::decode(pinned).ok()?;
    let offered = offered_files(raw)?;
    if entries.is_empty() || entries.len() != offered.len() {
        return None;
    }
    let mut parent = None;
    let mut own = None;
    for (entry, uri) in entries.iter().zip(&offered) {
        cx.check().ok()?;
        let expected = entry.expected?;
        if entry.uri != *uri {
            return None;
        }
        let current = Path::new(OsStr::from_bytes(uri.try_local_bytes()?)).parent()?;
        if parent.replace(current).is_some_and(|previous| previous != current) {
            return Some(false);
        }
        if *uri == target {
            own = Some(expected);
        }
    }
    let parent = Uri::from_absolute_bytes(parent?.as_os_str().as_bytes()).ok()?;
    let original = observe(parent.clone(), cx, true).await.ok()?.expected?;
    // A bind mount gives the same directory a second mount ID. This is
    // sufficient only to decline an operation. Check both namespaces below.
    let same_object = |a: hics_fm_vfs::LocalIdentity, b: hics_fm_vfs::LocalIdentity| {
        a.inode == b.inode
            && a.device_major == b.device_major
            && a.device_minor == b.device_minor
            && a.birth == b.birth
    };
    let actual = if target == parent {
        original
    } else {
        observe(target.clone(), cx, own.is_none()).await.ok()?.expected?
    };
    cx.check().ok()?;
    if !own.map_or_else(|| same_object(original, actual), |id| id.matches_observation(actual)) {
        return Some(false);
    }
    // Never swallow a changed source just because its parent still matches.
    for entry in entries {
        let fresh = observe(entry.uri.clone(), cx, false).await.ok()?.expected?;
        if own.is_none() && target != parent {
            let path = Path::new(OsStr::from_bytes(entry.uri.try_local_bytes()?));
            let other = target.join(path.file_name()?.as_bytes()).ok()?;
            if !same_object(fresh, observe(other, cx, false).await.ok()?.expected?) {
                return Some(false);
            }
        }
        if !entry.expected?.matches_observation(fresh) {
            return Some(false);
        }
    }
    cx.check().ok()?;
    Some(true)
}

async fn inspect_members(
    raw: &str,
    pinned: &str,
    capture: &str,
    cx: &OpContext,
) -> Option<(String, bool)> {
    cx.check().ok()?;
    let uris = offered_files(raw)?;
    cx.check().ok()?;
    let target = copy_sources::decode(capture).ok()?.first()?.expected?;
    let entries = if pinned.is_empty() {
        let mut entries = Vec::new();
        for uri in uris {
            entries.push(observe(uri, cx, false).await.ok()?);
        }
        entries
    } else {
        let entries = copy_sources::decode(pinned).ok()?;
        if entries.len() != uris.len() {
            return None;
        }
        for (entry, uri) in entries.iter().zip(uris) {
            cx.check().ok()?;
            if entry.uri != uri {
                return None;
            }
        }
        entries
    };
    let same = !entries.is_empty()
        && entries.iter().all(|source| {
            source.expected.is_some_and(|id| {
                id.device_major == target.device_major
                    && id.device_minor == target.device_minor
                    && id.mount_id.zip(target.mount_id).is_none_or(|(a, b)| a == b)
            })
        });
    cx.check().ok()?;
    let encoded = copy_sources::encode(&entries).ok()?;
    cx.check().ok()?;
    Some((encoded, same))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn returning_drop_requires_a_homogeneous_live_selection()
    -> Result<(), Box<dyn std::error::Error>> {
        use std::{fs, os::unix::ffi::OsStrExt};
        let root = tempfile::tempdir()?;
        let path = root.path();
        let uri = |name: &str| Uri::from_absolute_bytes(path.join(name).as_os_str().as_bytes());
        fs::create_dir(path.join("nested"))?;
        fs::create_dir(path.join("other"))?;
        fs::write(path.join("a"), b"original")?;
        fs::write(path.join("other/a"), b"foreign")?;
        let cx = OpContext::new(DirGeneration(0));
        let file = observe(uri("a")?, &cx, false).await?;
        let folder = observe(uri("nested")?, &cx, true).await?;
        let foreign = observe(uri("other/a")?, &cx, false).await?;
        let parent = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
        let single = copy_sources::encode(std::slice::from_ref(&file))?;
        let raw = format!("{}\r\n", file.uri.as_str());
        let group = copy_sources::encode(&[file.clone(), folder.clone()])?;
        let list = format!("{raw}{}\r\n", folder.uri.as_str());
        for target in [&parent, &file.uri, &folder.uri] {
            assert_eq!(
                returning_drop(target.as_str(), &list, &group, &cx).await,
                Some(true),
                "own group should return silently at {target:?}"
            );
        }
        assert_eq!(
            returning_drop(folder.uri.as_str(), &raw, &single, &cx).await,
            Some(false),
            "a nested target must still accept a real move"
        );
        let mixed = copy_sources::encode(&[file.clone(), foreign.clone()])?;
        let both = format!("{raw}{}\r\n", foreign.uri.as_str());
        assert_eq!(
            returning_drop(parent.as_str(), &both, &mixed, &cx).await,
            Some(false),
            "mixed parents must not silently lose a file"
        );
        assert_eq!(
            returning_drop(parent.as_str(), &both, &group, &cx).await,
            None,
            "a substituted offer must not match the pinned selection"
        );
        fs::rename(path.join("a"), path.join("saved"))?;
        fs::write(path.join("a"), b"replacement")?;
        assert_eq!(
            returning_drop(parent.as_str(), &raw, &single, &cx).await,
            Some(false),
            "a replacement must not inherit the original identity"
        );
        Ok(())
    }

    #[tokio::test]
    async fn cancelled_drop_rejects_pinned_sources_before_delivery() -> Result<(), String> {
        let source = Source {
            uri: Uri::parse("file:///example").map_err(|e| e.to_string())?,
            expected: Some(hics_fm_vfs::LocalIdentity {
                device_major: 1,
                device_minor: 0,
                inode: 1,
                mount_id: None,
                birth: None,
            }),
        };
        let pinned = copy_sources::encode(&[source])?;
        let raw = "file:///example\r\n";
        let cx = OpContext::new(DirGeneration(0));
        let stopped = cx.child();
        stopped.cancellation.cancel();
        assert!(
            inspect_members(raw, &pinned, &pinned, &stopped).await.is_none(),
            "cancelled drag published its pinned sources"
        );
        assert_eq!(
            inspect_members(raw, &pinned, &pinned, &cx).await,
            Some((pinned, true)),
            "fresh drag lost its pinned sources"
        );
        Ok(())
    }

    #[test]
    fn paste_lookup_checks_cancellation_when_delivered() {
        let mut job = PasteJobRust::default();
        let worker = job.cancellation.clone();
        let deliver = |state: &PasteJobRust| state.accepts_lookup(0);
        assert!(!worker.is_cancelled(), "A new paste job must start with an uncancelled worker");
        assert!(deliver(&job), "A new paste job must accept its initial lookup");
        job.cancellation.cancel();
        job.busy = false;
        assert!(!deliver(&job), "A cancelled paste job must discard lookup results");
        job.serial = 2;
        job.cancellation = CancellationToken::new();
        assert!(!deliver(&job), "A replacement paste job must discard the previous lookup");
        assert!(job.accepts_lookup(2), "The replacement paste job must accept its own lookup");
        job.busy = true;
        assert!(!job.accepts_lookup(2), "A busy paste job must reject duplicate lookup results");
    }

    #[test]
    fn only_fully_committed_cut_consumes_the_receipt() {
        assert!(
            cut_batch_completed(2, 2, 0, 0, false),
            "two committed cuts with no failures or warnings did not consume receipt"
        );
        for (total, committed, failed, warnings, cancelled) in [
            (0, 0, 0, 0, false),
            (2, 1, 1, 0, false),
            (2, 1, 0, 1, false),
            (2, 2, 0, 0, true),
            (2, 2, 1, 0, false),
        ] {
            assert!(
                !cut_batch_completed(total, committed, failed, warnings, cancelled),
                "cut receipt consumed for total={total} committed={committed} failed={failed} warnings={warnings} cancelled={cancelled}"
            );
        }
    }
    #[test]
    fn external_lists_are_bounded_canonical_and_local() {
        assert!(parse_uris("[]").is_err(), "empty URI array entered paste");
        let unsupported = [
            "https://example.com/a", // audit: URI parser fixture, never dereferenced
        ];
        assert!(
            parse_uris(&serde_json::json!(unsupported).to_string()).is_err(),
            "unsupported URI entered local paste"
        );
        assert!(parse_uris("[\"file:///../a\"]").is_err(), "parent traversal entered local paste");
        assert!(
            parse_uris(&"x".repeat(copy_sources::MAX_BYTES + 1)).is_err(),
            "URI payload over the byte limit entered paste"
        );
        let result = parse_uris("[\"file:///raw-%FF\",\"file:///raw-%FF\"]");
        assert_eq!(result.map(|uris| uris.len()), Ok(1));
    }
}
