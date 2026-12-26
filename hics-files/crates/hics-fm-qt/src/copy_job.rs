//! Bounded copy batch controller. Namespace changes use the shared durable engine.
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
        #[qproperty(QString, conflict_detail, cxx_name = "conflictDetail")]
        #[qproperty(QString, hardlink_scanned, cxx_name = "hardlinkScanned")]
        #[qproperty(bool, hardlink_ready, cxx_name = "hardlinkReady")]
        #[qproperty(QString, conflict_exceptions, cxx_name = "conflictExceptions")]
        #[qproperty(QString, conflict_rows, cxx_name = "conflictRows")]
        #[qproperty(bool, busy)]
        #[qproperty(QString, snapshot)]
        #[qproperty(bool, has_report, cxx_name = "hasReport")]
        #[qproperty(bool, saving_report, cxx_name = "savingReport")]
        #[qproperty(bool, restoring_report, cxx_name = "restoringReport")]
        #[qproperty(QString, report_errors, cxx_name = "reportErrors")]
        #[qproperty(QString, report_summary, cxx_name = "reportSummary")]
        #[qproperty(QString, report_status, cxx_name = "reportStatus")]
        #[qproperty(QString, report_uri, cxx_name = "reportUri")]
        #[qproperty(bool, report_error, cxx_name = "reportError")]
        #[qproperty(QString, report_page, cxx_name = "reportPage")]
        #[qproperty(QString, report_page_error, cxx_name = "reportPageError")]
        #[qproperty(bool, report_loading, cxx_name = "reportLoading")]
        #[qproperty(bool, pause_requested, cxx_name = "pauseRequested")]
        #[qproperty(bool, can_undo, cxx_name = "canUndo")]
        type CopyJob = super::CopyJobRust;
        #[qinvokable]
        #[cxx_name = "compareConflict"]
        fn compare_conflict(
            self: Pin<&mut CopyJob>,
            sources: &QString,
            target: &QString,
            index: i32,
        );
        #[qinvokable]
        #[cxx_name = "inspectConflicts"]
        fn inspect_conflicts(
            self: Pin<&mut CopyJob>,
            sources: &QString,
            target: &QString,
            check_links: bool,
        );
        #[qinvokable]
        #[cxx_name = "startHardlinks"]
        fn start_hardlinks(
            self: Pin<&mut CopyJob>,
            sources: &QString,
            target: &QString,
            keep_both: bool,
        );
        #[qinvokable]
        fn start(
            self: Pin<&mut CopyJob>,
            sources: &QString,
            target: &QString,
            allow_low_space: bool,
            keep_both: bool,
        );
        #[qinvokable]
        #[cxx_name = "startFrozen"]
        fn start_frozen(
            self: Pin<&mut CopyJob>,
            sources: &QString,
            target: &QString,
            target_snapshot: &QString,
            operation: &QString,
            allow_low_space: bool,
            keep_both: bool,
        );
        #[qinvokable]
        #[cxx_name = "requestPause"]
        fn request_pause(self: Pin<&mut CopyJob>, paused: bool);
        #[qinvokable]
        #[cxx_name = "loadSavedReport"]
        fn load_saved_report(self: Pin<&mut CopyJob>);
        #[qinvokable]
        #[cxx_name = "saveReport"]
        fn save_report(self: Pin<&mut CopyJob>);
        #[qinvokable]
        #[cxx_name = "loadReportPage"]
        fn load_report_page(self: Pin<&mut CopyJob>, page: i32, problems: bool);
        #[qinvokable]
        #[cxx_name = "searchReportPage"]
        fn search_report_page(self: Pin<&mut CopyJob>, page: i32, problems: bool, query: &QString);
        #[qinvokable]
        #[cxx_name = "cancelReportPage"]
        fn cancel_report_page(self: Pin<&mut CopyJob>);
        #[qinvokable]
        fn cancel(self: Pin<&mut CopyJob>);
        #[qinvokable]
        fn reset(self: Pin<&mut CopyJob>);
        #[qinvokable]
        #[cxx_name = "undoCopy"]
        fn undo_copy(self: Pin<&mut CopyJob>);
    }
    unsafe extern "RustQt" {
        #[qsignal]
        #[cxx_name = "entriesPublished"]
        fn entries_published(self: Pin<&mut CopyJob>, directory: &QString, sources: &QString);
        #[qsignal]
        #[cxx_name = "directoryChanged"]
        fn directory_changed(self: Pin<&mut CopyJob>, directory: &QString);
    }
    impl cxx_qt::Threading for CopyJob {}
}
#[path = "copy_cadence.rs"]
mod cadence;
#[path = "portal_transfer.rs"]
mod portal_transfer;
use crate::copy_sources::{self, Source};
use crate::transfer_estimate::{Estimate, TransferEstimate, UPDATE_PERIOD};
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{DirGeneration, EntryName, Uri};
use hics_fm_ops::{Mutation, OperationEngine, OperationError, TreeLimits, TreePlan, plan_tree_ref};
use hics_fm_vfs::{
    CopyFileOptions, CopyPause, CopyProgress, CopyProgressSnapshot, CopyStage, EntryKind, Follow,
    OpContext, PauseStatus, StatSync, SymlinkCopyOptions, VfsBackend, VfsError,
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    pin::Pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};
use tokio_util::sync::CancellationToken;

#[derive(Default)]
pub struct CopyJobRust {
    // Exact request that produced a warning, consumed by the next start only.
    space_prompt: Option<SpacePrompt>,
    conflict_exceptions: QString,
    hardlink_ready: bool,
    hardlink_scanned: QString,
    link_request: Option<(String, String, Uri, hics_fm_vfs::LocalIdentity)>,
    conflict_rows: QString,
    conflict_detail: QString,
    detail_probe: CancellationToken,
    probe: CancellationToken,
    busy: bool,
    pause_requested: bool,
    can_undo: bool,
    pause_control: Arc<CopyPause>,
    snapshot: QString,
    has_report: bool,
    saving_report: bool,
    restoring_report: bool,
    report_summary: QString,
    report_errors: QString,
    report_status: QString,
    report_uri: QString,
    report_error: bool,
    report_page: QString,
    report_page_error: QString,
    report_loading: bool,
    page_serial: u64,
    pending_page: Option<(i32, bool, String, u64)>,
    page_cancellation: CancellationToken,
    report_pages: Option<Arc<crate::report_pages::ReportPages>>,
    last_report: Option<Arc<Value>>,
    report_serial: u64,
    serial: u64,
    cancellation: CancellationToken,
    undo_op: Option<hics_fm_ops::OpId>,
}
impl Drop for CopyJobRust {
    fn drop(&mut self) {
        self.detail_probe.cancel();
        self.probe.cancel();
        self.cancellation.cancel();
        self.page_cancellation.cancel();
    }
}
impl qobject::CopyJob {
    pub fn undo_copy(mut self: Pin<&mut Self>) {
        if *self.busy() || !*self.can_undo() {
            return;
        }
        let Some(op) = self.rust().undo_op else { return };
        let Some(runtime) = crate::runtime_handle() else { return };
        self.as_mut().set_busy(true);
        self.as_mut().set_can_undo(false);
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let result = async {
                let engine = crate::operations::engine().await?;
                engine.undo_copy_batch(op, OpContext::new(DirGeneration(0))).await
            }
            .await;
            crate::delivery(qt.queue(move |mut job| {
                crate::require_gui_thread();
                job.as_mut().set_busy(false);
                job.as_mut().rust_mut().undo_op = None;
                job.as_mut().set_can_undo(false);
                if let Ok(receipts) = result {
                    let parents: std::collections::BTreeSet<_> = receipts
                        .iter()
                        .filter_map(|receipt| {
                            receipt.target.as_str().rsplit_once('/').map(|(p, _)| p)
                        })
                        .collect();
                    for parent in parents {
                        job.as_mut().directory_changed(&QString::from(parent));
                    }
                } else {
                    job.as_mut().set_report_error(true);
                    job.as_mut().set_report_status(crate::model::message("copy_undo_stopped", &[]));
                }
            }));
        });
    }
    pub fn reset(mut self: Pin<&mut Self>) {
        if !*self.busy() {
            self.as_mut().rust_mut().space_prompt = None;
            self.as_mut().set_snapshot(QString::default());
        }
    }
    pub fn request_pause(mut self: Pin<&mut Self>, paused: bool) {
        if *self.busy() {
            self.rust().pause_control.request(paused);
            self.as_mut().set_pause_requested(paused);
        }
    }
    pub fn load_saved_report(mut self: Pin<&mut Self>) {
        if *self.has_report() || *self.busy() || *self.saving_report() || *self.restoring_report() {
            return;
        }
        let Some(runtime) = crate::runtime_handle() else {
            return;
        };
        let serial = self.rust().serial;
        self.as_mut().set_restoring_report(true);
        self.as_mut().set_report_error(false);
        self.as_mut().set_report_status(crate::model::message("report_loading", &[]));
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let result = tokio::task::spawn_blocking(move || -> Result<_, String> {
                let journal = crate::operations::journal_path().map_err(|e| e.to_string())?;
                let parent = journal
                    .parent()
                    .ok_or_else(|| crate::model::message("report_state", &[]).to_string())?;
                let Some(loaded) = crate::report_store::load(&parent.join("reports"))
                    .map_err(|e| e.to_string())?
                else {
                    return Ok(None);
                };
                use std::os::unix::ffi::OsStrExt;
                let uri = Uri::from_absolute_bytes(loaded.path.as_os_str().as_bytes())
                    .map_err(|e| e.to_string())?
                    .to_string();
                let archive = Arc::new(loaded.report);
                let pages = Arc::new(crate::report_pages::ReportPages::new(archive.clone()));
                let errors = report_errors(&archive);
                Ok(Some((archive, pages, loaded.summary, uri, errors)))
            })
            .await
            .map_err(|e| e.to_string())
            .and_then(|result| result);
            crate::delivery(qt.queue(move |mut job| {
                crate::require_gui_thread();
                job.as_mut().set_restoring_report(false);
                if job.rust().serial != serial || *job.has_report() {
                    return;
                }
                match result {
                    Ok(Some((archive, pages, summary, uri, errors))) => {
                        job.as_mut().set_report_errors(QString::from(&errors));
                        job.as_mut().rust_mut().last_report = Some(archive);
                        job.as_mut().rust_mut().report_pages = Some(pages);
                        job.as_mut().set_report_summary(QString::from(&summary));
                        job.as_mut().set_report_uri(QString::from(&uri));
                        job.as_mut().set_report_status(crate::model::message("report_loaded", &[]));
                        job.as_mut().set_has_report(true);
                    },
                    Ok(None) => {
                        job.as_mut().set_report_status(crate::model::message("report_absent", &[]))
                    },
                    Err(error) => {
                        job.as_mut().set_report_error(true);
                        job.as_mut().set_report_status(crate::model::message(
                            "report_load_failed",
                            &[&error.to_string()],
                        ));
                    },
                }
            }));
        });
    }
    pub fn save_report(mut self: Pin<&mut Self>) {
        if *self.saving_report() {
            return;
        }
        let Some(report) = self.rust().last_report.clone() else {
            return;
        };
        let Some(runtime) = crate::runtime_handle() else {
            return;
        };
        let serial = self.rust().report_serial;
        self.as_mut().set_report_error(false);
        self.as_mut().set_saving_report(true);
        self.as_mut().set_report_status(crate::model::message("report_saving", &[]));
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let result = tokio::task::spawn_blocking(move || -> Result<_, String> {
                let journal =
                    crate::operations::journal_path().map_err(|error| error.to_string())?;
                let parent = journal
                    .parent()
                    .ok_or_else(|| crate::model::message("report_state", &[]).to_string())?;
                let saved = crate::report_store::save(&report, &parent.join("reports"))
                    .map_err(|error| error.to_string())?;
                use std::os::unix::ffi::OsStrExt;
                let uri = Uri::from_absolute_bytes(saved.path.as_os_str().as_bytes())
                    .map_err(|error| error.to_string())?;
                Ok((uri.to_string(), saved.durability_warning))
            })
            .await
            .map_err(|error| error.to_string())
            .and_then(|result| result);
            crate::delivery(qt.queue(move |mut job| {
                crate::require_gui_thread();
                job.as_mut().set_saving_report(false);
                if job.rust().report_serial != serial {
                    return;
                }
                match result {
                    Ok((uri, warning)) => {
                        job.as_mut().set_report_error(warning.is_some());
                        job.as_mut().set_report_uri(QString::from(&uri));
                        job.as_mut().set_report_status(QString::from(
                            &if let Some(warning) = warning {
                                crate::model::message("report_durability", &[&warning.to_string()])
                                    .to_string()
                            } else {
                                crate::model::message("report_saved", &[]).to_string()
                            },
                        ));
                    },
                    Err(error) => {
                        job.as_mut().set_report_error(true);
                        job.as_mut().set_report_status(crate::model::message(
                            "report_save_failed",
                            &[&error.to_string()],
                        ));
                    },
                }
            }));
        });
    }
    pub fn load_report_page(self: Pin<&mut Self>, page: i32, problems: bool) {
        self.request_report_page(page, problems, String::new());
    }
    pub fn search_report_page(self: Pin<&mut Self>, page: i32, problems: bool, query: &QString) {
        self.request_report_page(page, problems, query.to_string());
    }
    fn request_report_page(mut self: Pin<&mut Self>, page: i32, problems: bool, query: String) {
        let Some(serial) = self.rust().page_serial.checked_add(1) else {
            self.as_mut().set_report_page_error(QString::from(
                &crate::model::message("report_requests", &[]).to_string(),
            ));
            return;
        };
        self.rust().page_cancellation.cancel();
        self.as_mut().rust_mut().page_cancellation = CancellationToken::new();
        self.as_mut().rust_mut().page_serial = serial;
        self.as_mut().rust_mut().pending_page = Some((page, problems, query, serial));
        self.as_mut().set_report_page(QString::default());
        self.as_mut().set_report_page_error(QString::default());
        self.start_report_page();
    }
    fn start_report_page(mut self: Pin<&mut Self>) {
        if *self.report_loading() {
            return;
        }
        let Some((page, problems, query, serial)) = self.as_mut().rust_mut().pending_page.take()
        else {
            return;
        };
        let Some(pages) = self.rust().report_pages.clone() else {
            return;
        };
        let Some(runtime) = crate::runtime_handle() else {
            return;
        };
        let report_serial = self.rust().report_serial;
        let cancellation = self.rust().page_cancellation.clone();
        let qt = self.qt_thread();
        self.as_mut().set_report_loading(true);
        runtime.spawn(async move {
            let worker_cancellation = cancellation.clone();
            let result = tokio::task::spawn_blocking(move || {
                if query.is_empty() {
                    pages.page(page, problems)
                } else {
                    pages.search(page, problems, &query, &worker_cancellation)
                }
            })
            .await
            .unwrap_or_else(|error| {
                Err(crate::model::message("report_read", &[&error.to_string()]).to_string())
            });
            crate::delivery(qt.queue(move |mut job| {
                crate::require_gui_thread();
                job.as_mut().set_report_loading(false);
                if !cancellation.is_cancelled()
                    && job.rust().page_serial == serial
                    && job.rust().report_serial == report_serial
                {
                    match result {
                        Ok(page) => job.as_mut().set_report_page(QString::from(&page)),
                        Err(error) => job.as_mut().set_report_page_error(QString::from(&error)),
                    }
                }
                job.start_report_page();
            }));
        });
    }
    pub fn cancel_report_page(mut self: Pin<&mut Self>) {
        self.rust().page_cancellation.cancel();
        self.as_mut().rust_mut().pending_page = None;
        self.as_mut().set_report_page(QString::default());
        self.as_mut().set_report_page_error(QString::default());
    }
    pub fn cancel(self: Pin<&mut Self>) {
        self.rust().cancellation.cancel();
    }
    pub fn start_frozen(
        mut self: Pin<&mut Self>,
        sources: &QString,
        target: &QString,
        target_snapshot: &QString,
        operation: &QString,
        allow_low_space: bool,
        keep_both: bool,
    ) {
        if *self.busy() {
            return;
        }
        let guard =
            crate::copy_sources::decode(&target_snapshot.to_string()).and_then(|mut sources| {
                if sources.len() != 1 {
                    return Err(crate::model::message("job_snapshot", &[]).to_string());
                }
                let source = sources.remove(0);
                let identity = source
                    .expected
                    .ok_or_else(|| crate::model::message("job_identity", &[]).to_string())?;
                if source.uri.to_string() != target.to_string() {
                    return Err(crate::model::message("job_changed", &[]).to_string());
                }
                Ok((source.uri, identity))
            });
        match guard {
            Ok(guard) => self.as_mut().start_inner(
                sources,
                target,
                allow_low_space,
                keep_both,
                Some(guard),
                match operation.to_string().as_str() {
                    "portal" => LinkMode::Portal,
                    "link" => LinkMode::Symbolic,
                    "copy" => LinkMode::None,
                    _ => return,
                },
            ),
            Err(error) => {
                self.as_mut().set_snapshot(QString::from(&Report::failure(error).encode(true)))
            },
        }
    }
    pub fn start_hardlinks(
        mut self: Pin<&mut Self>,
        sources: &QString,
        target: &QString,
        keep_both: bool,
    ) {
        if *self.busy() {
            return;
        }
        let request = self.as_mut().rust_mut().link_request.take();
        self.as_mut().set_hardlink_ready(false);
        if let Some((old_sources, old_target, dir, identity)) = request {
            if old_sources == sources.to_string() && old_target == target.to_string() {
                self.start_inner(
                    sources,
                    target,
                    false,
                    keep_both,
                    Some((dir, identity)),
                    LinkMode::Hard,
                );
                return;
            }
        }
        let failure = Report::failure(crate::model::message("job_changed", &[]).to_string());
        self.as_mut().set_snapshot(QString::from(&failure.encode(true)));
    }
    pub fn start(
        self: Pin<&mut Self>,
        sources: &QString,
        target: &QString,
        allow_low_space: bool,
        keep_both: bool,
    ) {
        self.start_inner(sources, target, allow_low_space, keep_both, None, LinkMode::None);
    }
    fn start_inner(
        mut self: Pin<&mut Self>,
        sources: &QString,
        target: &QString,
        allow_low_space: bool,
        keep_both: bool,
        guard: Option<(Uri, hics_fm_vfs::LocalIdentity)>,
        links: LinkMode,
    ) {
        if *self.busy() {
            return;
        }
        let Some(runtime) = crate::runtime_handle() else {
            self.as_mut().set_snapshot(QString::from(
                &Report::failure(crate::model::message("job_runtime", &[]).to_string())
                    .encode(true),
            ));
            return;
        };
        let Some(serial) = self.rust().serial.checked_add(1) else {
            self.as_mut().set_snapshot(QString::from(
                &Report::failure(crate::model::message("job_limit", &[]).to_string()).encode(true),
            ));
            return;
        };
        if *self.restoring_report() {
            // A new copy supersedes the pending restore; do not leave its reading text behind.
            self.as_mut().set_report_status(QString::default());
            self.as_mut().set_report_error(false);
        }
        let sources = sources.to_string();
        let target = target.to_string();
        let mut context = OpContext::new(DirGeneration(serial));
        let exceptions = self.conflict_exceptions().to_string();
        let Some(policy) = ConflictPolicy::decode(keep_both, &exceptions) else {
            let error = Report::failure(crate::model::message("job_changed", &[]).to_string());
            self.as_mut().set_snapshot(QString::from(&error.encode(true)));
            return;
        };
        let confirmed = self.as_mut().rust_mut().space_prompt.take().filter(|prompt| {
            allow_low_space
                && prompt.sources == sources
                && prompt.target == target
                && prompt.policy == policy
                && prompt.mode == links
        });
        let allow_low_space = confirmed.is_some();
        context.direct_copy_confirmed = confirmed.is_some_and(|p| p.short);
        context.destination_guard = guard;
        let pause = Arc::new(CopyPause::default());
        context.copy_pause = Some(pause.clone());
        self.as_mut().rust_mut().pause_control = pause;
        self.as_mut().set_pause_requested(false);
        self.as_mut().rust_mut().serial = serial;
        self.as_mut().rust_mut().cancellation = context.cancellation.clone();
        let qt = self.qt_thread();
        let progress_qt = self.qt_thread();
        self.as_mut()
            .set_snapshot(QString::from(&Report { phase: 1, ..Report::default() }.encode(true)));
        self.as_mut().set_busy(true);
        // Keep report rows and Undo identities on the worker. A presentation
        // tick must never clone the accumulated data under the shared lock.
        // LOCK: The producer replaces one latest report while the timer samples it. A FIFO would retain stale reports.
        let latest_report: Arc<Mutex<Option<Arc<Report>>>> = Arc::new(Mutex::new(None));
        let finished = Arc::new(AtomicBool::new(false));
        let timer_latest = latest_report.clone();
        let timer_finished = finished.clone();
        let timer_qt = progress_qt.clone();
        let _timer = runtime.spawn(async move {
            let mut timer_estimate = TransferEstimate::default();
            let mut presentation_tick = 0u64;
            // Keep at most one callback in flight. Rate limiting uses the
            // confirmed delivery window even if the GUI thread stalls.
            let mut cadence = cadence::Cadence::default();
            let trace = std::env::var_os("HICS_FM_TRACE_COPY_CADENCE").is_some();
            let mut previous = None;
            let mut deadline = tokio::time::Instant::now();
            loop {
                tokio::time::sleep_until(deadline).await;
                let woke = tokio::time::Instant::now();
                if timer_finished.load(Ordering::Acquire) {
                    break;
                }
                let Some(report) =
                    timer_latest.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
                else {
                    deadline = tokio::time::Instant::now() + UPDATE_PERIOD;
                    continue;
                };
                let mut snapshot = report.progress_snapshot(&mut timer_estimate, Instant::now());
                presentation_tick += 1;
                // A presentation refresh is still a progress update: the UI must be able
                // to redraw at the promised cadence even when a single large object has
                // not produced a new byte count during this 100 ms window.
                if let Some(fields)=snapshot.as_object_mut(){fields.insert("presentedAt".into(),json!(presentation_tick));}
                let snapshot = snapshot.to_string();
                let (ack, delivered) = tokio::sync::oneshot::channel();
                let queued = tokio::time::Instant::now();
                if timer_qt
                    .queue(move |mut job| {
                        crate::require_gui_thread();
                        if job.rust().serial == serial && *job.busy() {
                            let entered = tokio::time::Instant::now();
                            job.as_mut().set_snapshot(QString::from(&snapshot));
                            // Receiver may already be gone during runtime shutdown.
                            if ack.send((entered,tokio::time::Instant::now())).is_err() { tracing::debug!(target:"hics_files", component="copy_job", "Request closed before reply"); }
                        }
                    })
                    .is_err()
                {
                    break;
                }
                let Ok((entered,at)) = delivered.await else { break };
                if trace {
                    if let Some(last) = previous {
                        let gap = entered.duration_since(last).as_micros();
                        if gap > 110_000 || at.duration_since(entered).as_millis() >= 5 {
                            tracing::warn!(target:"hics_files", component="copy_cadence", tick=presentation_tick,
                                gap_us=gap, planned_us=deadline.duration_since(last).as_micros(),
                                wake_us=woke.duration_since(deadline).as_micros(),
                                prepare_us=queued.duration_since(woke).as_micros(),
                                queue_us=entered.duration_since(queued).as_micros(),
                                apply_us=at.duration_since(entered).as_micros(),
                                "Slow copy presentation");
                        }
                    }
                    previous = Some(entered);
                }
                deadline = cadence.after_delivery(deadline, at);
            }
        });
        let mut progress = {
            let latest_report = latest_report.clone();
            move |state: &Report| {
                let sample = Arc::new(state.presentation());
                if let Ok(mut slot) = latest_report.lock() {
                    *slot = Some(sample);
                }
            }
        };
        hics_fm_vfs::spawner::track_service_on(&runtime, async move {
            let mut requested = Vec::new();
            let request = if links == LinkMode::Portal {
                portal_transfer::retrieve(&sources, &mut context).await
            } else {
                let allow_documents =
                    links == LinkMode::None && context.destination_guard.is_none();
                match parse_request_for_copy(&sources, &target, allow_documents) {
                    Ok((items, dest))
                        if items.iter().any(|s| hics_fm_core::is_document_portal_uri(&s.uri)) =>
                    {
                        portal_transfer::pin_selection(items, dest, &mut context).await
                    },
                    other => other,
                }
            };
            let mut report = match request {
                Ok((sources, target)) => {
                    requested = sources
                        .iter()
                        .map(|source| Value::String(source.uri.to_string()))
                        .collect();
                    match crate::operations::engine().await {
                        Ok(engine) => {
                            let undo_context = OpContext::new(context.generation);
                            let mut report = if links == LinkMode::Symbolic {
                                link_batch::run(
                                    engine,
                                    sources,
                                    target,
                                    context,
                                    BatchOptions {
                                        allow_low_space,
                                        keep_both,
                                        exceptions: policy.exceptions.clone(),
                                        hardlinks: links == LinkMode::Hard,
                                        ..BatchOptions::default()
                                    },
                                    &mut progress,
                                )
                                .await
                            } else {
                                run_batch(
                                    engine,
                                    &LocalBackend,
                                    sources,
                                    target,
                                    context,
                                    BatchOptions {
                                        allow_low_space,
                                        keep_both,
                                        exceptions: policy.exceptions.clone(),
                                        hardlinks: links == LinkMode::Hard,
                                        ..BatchOptions::default()
                                    },
                                    &mut progress,
                                )
                                .await
                            };
                            if !report.created_targets.is_empty() {
                                let entries = report
                                    .created_targets
                                    .iter()
                                    .map(|(target, identity)| hics_fm_ops::CopyBatchEntry {
                                        target: target.clone(),
                                        identity: (*identity).into(),
                                    })
                                    .collect();
                                match engine.remember_copy_batch(entries, undo_context).await {
                                    Ok(op) => report.undo_op = Some(op),
                                    Err(_) => {
                                        report.warnings += 1;
                                        if !report.error.is_empty() {
                                            report.error.push('\n');
                                        }
                                        report.error.push_str(
                                            &crate::model::message("copy_undo_unavailable", &[])
                                                .to_string(),
                                        );
                                    },
                                }
                            }
                            report
                        },
                        Err(error) => Report {
                            total: sources.len(),
                            ..Report::failure(error_message(&error))
                        },
                    }
                },
                Err(error) => Report::failure(error),
            };
            // Preflight can fail before the batch is constructed. Keep its operation in the report.
            report.symbolic_links = links == LinkMode::Symbolic;
            report.hardlinks = links == LinkMode::Hard;
            if links == LinkMode::Portal && report.phase == 6 {
                // A transfer key is single-use. Never retry by reopening its paths.
                report =
                    Report::failure(crate::model::message("copy_space_failed", &[]).to_string());
            }
            finished.store(true, Ordering::Release);
            let changed =
                report.changed || report.copied > 0 || (report.phase == 5 && report.total > 0);
            // Only confirmed, top-level publications can become the next selection.
            let published = Uri::parse(&target)
                .ok()
                .or_else(|| Uri::from_absolute_bytes(target.as_bytes()).ok())
                .and_then(|parent| {
                    let entries: Vec<_> = report
                        .created_targets
                        .iter()
                        .filter_map(|(path, id)| {
                            let uri = Uri::parse(path).ok()?;
                            let bytes = uri.local_bytes();
                            let split = bytes.iter().rposition(|b| *b == b'/')?;
                            let dir = bytes.get(..split.max(1))?;
                            if dir != parent.local_bytes() {
                                return None;
                            }
                            Some(Source { uri, expected: Some(*id) })
                        })
                        .collect();
                    if entries.is_empty() { None } else { copy_sources::encode(&entries).ok() }
                });
            let undo_op = report.undo_op;
            let snapshot = report.encode(true);
            let summary = report.encode(false);
            let prompt = (report.phase == 6).then(|| SpacePrompt {
                sources,
                target: target.clone(),
                policy,
                mode: links,
                short: report.space_warning_kind == "short",
            });
            let archive = if report.phase == 6 {
                None
            } else {
                Some(Arc::new(archive_report(report, requested, target.clone())))
            };
            let errors = archive.as_deref().map(report_errors).unwrap_or_default();
            let pages = archive
                .as_ref()
                .map(|archive| Arc::new(crate::report_pages::ReportPages::new(archive.clone())));
            crate::delivery(qt.queue(move |mut job| {
                crate::require_gui_thread();
                if job.rust().serial != serial {
                    return;
                }
                job.as_mut().rust_mut().space_prompt = prompt;
                job.as_mut().rust_mut().undo_op = undo_op;
                job.as_mut().set_can_undo(undo_op.is_some());
                if let Some(archive) = archive {
                    job.rust().page_cancellation.cancel();
                    job.as_mut().rust_mut().last_report = Some(archive);
                    job.as_mut().set_report_errors(QString::from(&errors));
                    job.as_mut().rust_mut().report_pages = pages;
                    job.as_mut().rust_mut().pending_page = None;
                    job.as_mut().set_report_page(QString::default());
                    job.as_mut().set_report_page_error(QString::default());
                    job.as_mut().rust_mut().report_serial = serial;
                    job.as_mut().set_report_summary(QString::from(&summary));
                    job.as_mut().set_report_status(QString::default());
                    job.as_mut().set_report_uri(QString::default());
                    job.as_mut().set_report_error(false);
                    job.as_mut().set_has_report(true);
                }
                job.as_mut().set_snapshot(QString::from(&snapshot));
                job.as_mut().set_pause_requested(false);
                job.as_mut().set_busy(false);
                if changed {
                    job.as_mut().directory_changed(&QString::from(&target));
                    if let Some(entries) = published {
                        job.entries_published(&QString::from(&target), &QString::from(&entries));
                    }
                }
            }));
        });
    }
}
// Prepared off the GUI thread from all results, independent of preview and paging.
// An oversized export must never silently copy just the first few errors.
fn report_errors(archive: &Value) -> String {
    const LIMIT: usize = 4 * 1024 * 1024;
    let mut text = String::new();
    let reason = archive
        .get("summary")
        .and_then(|v| v.get("error"))
        .and_then(|v| v.as_str())
        .unwrap_or_default();
    if reason.len() > LIMIT {
        return String::new();
    }
    text.push_str(reason);
    for row in archive.get("results").and_then(|v| v.as_array()).into_iter().flatten() {
        if row.get("status").and_then(Value::as_str) != Some("error") {
            continue;
        }
        let uri = row.get("uri").and_then(|v| v.as_str()).unwrap_or_default();
        let detail = row.get("detail").and_then(|v| v.as_str()).unwrap_or_default();
        if text.len() + usize::from(!text.is_empty()) + uri.len() + 2 + detail.len() > LIMIT {
            return String::new();
        }
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(uri);
        text.push_str(": ");
        text.push_str(detail);
    }
    text
}

fn archive_report(report: Report, requested: Vec<Value>, target: String) -> Value {
    let mut summary = report.snapshot_value(false);
    if let Value::Object(fields) = &mut summary {
        fields.remove("rows");
        fields.remove("truncated");
        fields.insert("previewTruncated".into(), Value::Bool(report.processed > 200));
        fields.insert("unprocessed".into(), json!(report.total.saturating_sub(report.processed)));
    }
    Value::Object(serde_json::Map::from_iter([
        ("format".into(), Value::String("hics-copy-report".into())),
        ("version".into(), json!(1)),
        (
            "requestedTarget".into(),
            if target.len() <= 12_288 { Value::String(target) } else { Value::Null },
        ),
        ("requestedSources".into(), Value::Array(requested)),
        ("summary".into(), summary),
        ("resultsComplete".into(), Value::Bool(report.rows.len() == report.processed)),
        ("results".into(), Value::Array(report.rows)),
    ]))
}
fn parse_request(sources: &str, target: &str) -> Result<(Vec<Source>, Uri), String> {
    parse_request_for_copy(sources, target, false)
}
fn parse_request_for_copy(
    sources: &str,
    target: &str,
    allow_documents: bool,
) -> Result<(Vec<Source>, Uri), String> {
    if sources.len() > 4 * 1024 * 1024 || target.len() > 12_288 {
        return Err(crate::model::message("job_size", &[]).to_string());
    }
    let uris = copy_sources::decode_selection(sources, allow_documents)?;
    let target = if target.starts_with('/') {
        Uri::from_absolute_bytes(target.as_bytes())
    } else {
        Uri::parse(target)
    }
    .map_err(|_| crate::model::message("job_absolute", &[]).to_string())?;
    if crate::model::local_uri_bytes(&target).is_err() {
        return Err(crate::model::message("job_absolute", &[]).to_string());
    }
    if target.local_bytes().split(|b| *b == b'/').any(|part| part == b"..") {
        return Err(crate::model::message("job_parent", &[]).to_string());
    }
    Ok((uris, target))
}
#[derive(Clone)]
struct Report {
    hardlinks: bool,
    symbolic_links: bool,
    windows: usize,
    window_items: usize,
    phase: u8,
    total: usize,
    processed: usize,
    checked_sources: usize,
    copied: usize,
    failed: usize,
    skipped: usize,
    warnings: usize,
    bytes: u128,
    current: String,
    current_is_tree: bool,
    changed: bool,
    transfer: CopyProgressSnapshot,
    estimate: Estimate,
    pause: PauseStatus,
    error: String,
    rows: Vec<Value>,
    bytes_total: Option<u128>,
    required_bytes: Option<u128>,
    available_bytes: Option<u128>,
    /// Which warning the interface shows: "short", "unknown", "unreadable" or empty
    /// (REQ-OPS-948). A kind rather than text, so the message is translated in one place.
    space_warning_kind: String,
    /// How many objects were written without a staging file (REQ-OPS-951).
    ///
    /// The interface names these, because "3 of 5 copied" hides that one of them may be
    /// incomplete after an interruption.
    direct_copies: usize,
    uncertain_direct: Option<(String, u64)>,
    /// The mode this copy will run in: "safe" or "direct" (REQ-OPS-955).
    ///
    /// It starts at "safe" because staging is what the product does unless the measurement
    /// says otherwise: an empty value would read as "unknown" for every copy that never
    /// reached the space check.
    copy_safety: String,
    created_targets: Vec<(String, hics_fm_vfs::LocalIdentity)>,
    undo_op: Option<hics_fm_ops::OpId>,
}
impl Default for Report {
    fn default() -> Self {
        Self {
            hardlinks: false,
            symbolic_links: false,
            windows: 0,
            window_items: 0,
            phase: 0,
            total: 0,
            processed: 0,
            checked_sources: 0,
            copied: 0,
            failed: 0,
            skipped: 0,
            warnings: 0,
            bytes: 0,
            current: String::new(),
            current_is_tree: false,
            changed: false,
            transfer: CopyProgressSnapshot::default(),
            estimate: Estimate::default(),
            pause: PauseStatus::Running,
            error: String::new(),
            rows: Vec::new(),
            bytes_total: None,
            required_bytes: None,
            available_bytes: None,
            space_warning_kind: String::new(),
            direct_copies: 0,
            uncertain_direct: None,
            // Staging is what the product does unless the measurement says otherwise.
            copy_safety: "safe".to_string(),
            created_targets: Vec::new(),
            undo_op: None,
        }
    }
}

impl Report {
    fn failure(error: String) -> Self {
        Self { phase: 5, error, ..Self::default() }
    }
    fn encode(&self, rows: bool) -> String {
        self.snapshot_value(rows).to_string()
    }
    // Each selected root contributes one unit. Fractional coverage is logical,
    // independent of sparse data throughput and of the previous file's size.
    fn presentation(&self) -> Self {
        Self {
            hardlinks: self.hardlinks,
            symbolic_links: self.symbolic_links,
            windows: self.windows,
            window_items: self.window_items,
            phase: self.phase,
            total: self.total,
            processed: self.processed,
            checked_sources: self.checked_sources,
            copied: self.copied,
            failed: self.failed,
            skipped: self.skipped,
            warnings: self.warnings,
            bytes: self.bytes,
            current: self.current.clone(),
            current_is_tree: self.current_is_tree,
            changed: self.changed,
            transfer: self.transfer,
            estimate: self.estimate,
            pause: self.pause,
            error: self.error.clone(),
            bytes_total: self.bytes_total,
            required_bytes: self.required_bytes,
            available_bytes: self.available_bytes,
            space_warning_kind: self.space_warning_kind.clone(),
            direct_copies: self.direct_copies,
            uncertain_direct: self.uncertain_direct.clone(),
            copy_safety: self.copy_safety.clone(),
            rows: Vec::new(),
            created_targets: Vec::new(),
            undo_op: None,
        }
    }
    fn batch_sample(&self) -> CopyProgressSnapshot {
        const UNIT: u64 = 1_000_000;
        if self.phase != 2 || self.pause != PauseStatus::Running || self.total == 0 {
            return CopyProgressSnapshot::default();
        }
        let fraction = self.transfer.total_bytes.filter(|&n| n > 0).map_or(0, |total| {
            let scaled = u128::from(self.transfer.logical_bytes.min(total)) * u128::from(UNIT)
                / u128::from(total);
            u64::try_from(scaled).unwrap_or_default()
        });
        let total = (self.total as u64).saturating_mul(UNIT);
        let done = (self.processed as u64).saturating_mul(UNIT).saturating_add(fraction).min(total);
        CopyProgressSnapshot {
            attempt: 1,
            logical_bytes: done,
            total_bytes: Some(total),
            data_bytes: None,
            stage: CopyStage::Data,
        }
    }
    fn progress_snapshot(&self, estimate: &mut TransferEstimate, now: Instant) -> Value {
        let mut snapshot = self.snapshot_value(false);
        let eta = estimate.observe(self.batch_sample(), now).eta_seconds;
        if self.total > 1 && self.processed > 0 {
            if let Some(fields) = snapshot.as_object_mut() {
                fields.insert("batchEtaSeconds".into(), json!(eta));
            }
        }
        snapshot
    }
    fn snapshot_value(&self, rows: bool) -> Value {
        json!({"symbolicLinks":self.symbolic_links,"hardlinks":self.hardlinks,"copyWindows":self.windows,"windowItems":self.window_items,"bytesTotal":self.bytes_total.map(|n|n.to_string()),"uncertainDirect":self.uncertain_direct.as_ref().map(|(uri,count)|json!({"uri":uri,"bytes":count.to_string()})),"currentIsTree":self.current_is_tree,"checkedSources":self.checked_sources,"pauseStatus":match self.pause { PauseStatus::Running=>"running",PauseStatus::Requested=>"requested",PauseStatus::Paused=>"paused",_=>"unknown" },"currentSpeedBps":self.estimate.speed_bps,"currentEtaSeconds":self.estimate.eta_seconds,"currentStalled":self.estimate.stalled,"currentBytes":self.transfer.logical_bytes.to_string(),"currentTotalBytes":self.transfer.total_bytes.map(|n|n.to_string()),"currentStage":match self.transfer.stage { CopyStage::Preparing=>"preparing",CopyStage::Data=>"data",CopyStage::Finalizing=>"finalizing",_=>"unknown" },"requiredBytes":self.required_bytes.map(|n|n.to_string()),"availableBytes":self.available_bytes.map(|n|n.to_string()),"spaceWarningKind":self.space_warning_kind,"directCopies":self.direct_copies,"copySafety":self.copy_safety,"phase":self.phase,"total":self.total,"processed":self.processed,"unprocessed":self.total.saturating_sub(self.processed),"copied":self.copied,"failed":self.failed,"skipped":self.skipped,"errors":self.failed.saturating_sub(self.skipped),"warnings":self.warnings,"bytes":self.bytes.to_string(),"current":self.current,"error":self.error,"rows":if rows { self.rows.iter().take(200).map(|row| json!({"name":row["name"],"status":row["status"],"detail":row.get("detail").and_then(|v| v.as_str()).unwrap_or_default().chars().take(512).collect::<String>()})).collect::<Vec<_>>() } else { Vec::new() },"truncated":self.processed>200})
    }
    fn committed(
        &mut self,
        source: &Uri,
        status: &str,
        detail: String,
        receipt: &hics_fm_ops::Receipt,
    ) {
        self.item(source, status, detail);
        if let Some(Value::Object(row)) = self.rows.last_mut() {
            row.insert("operationId".into(), Value::String(receipt.op.to_string()));
            row.insert("targetUri".into(), Value::String(receipt.target.to_string()));
            if let Some(copy) = receipt.symlink {
                row.insert("metadataWarnings".into(), json!({"xattrsUnsupported":copy.warnings.xattrs_unsupported,"selinuxDenied":copy.warnings.selinux_denied,"capabilitiesDenied":copy.warnings.capabilities_denied,"ownerDenied":copy.warnings.owner_denied,"specialBitsCleared":copy.warnings.special_bits_cleared}));
            }
            if let Some(copy) = receipt.copied {
                row.insert("logicalBytes".into(), Value::String(copy.logical_bytes.to_string()));
                if let Some(holes) = copy.hole_bytes.filter(|&n| n <= copy.logical_bytes) {
                    row.insert("dataBytes".into(), json!((copy.logical_bytes - holes).to_string()));
                    row.insert("holeBytes".into(), json!(holes.to_string()));
                }
                row.insert("metadataWarnings".into(), json!({"xattrsUnsupported":copy.warnings.xattrs_unsupported,"selinuxDenied":copy.warnings.selinux_denied,"capabilitiesDenied":copy.warnings.capabilities_denied,"ownerDenied":copy.warnings.owner_denied,"specialBitsCleared":copy.warnings.special_bits_cleared}));
            }
        }
    }
    fn completed_steps(&mut self, receipts: &[hics_fm_ops::Receipt]) {
        if receipts.is_empty() {
            return;
        }
        if let Some(Value::Object(row)) = self.rows.last_mut() {
            let mut flags = hics_fm_vfs::CopyWarnings::default();
            for receipt in receipts {
                let warnings = receipt
                    .copied
                    .map(|c| c.warnings)
                    .or_else(|| receipt.symlink.map(|c| c.warnings))
                    .or_else(|| receipt.directory_metadata.map(|c| c.warnings))
                    .unwrap_or_default();
                flags.xattrs_unsupported |= warnings.xattrs_unsupported;
                flags.selinux_denied |= warnings.selinux_denied;
                flags.capabilities_denied |= warnings.capabilities_denied;
                flags.owner_denied |= warnings.owner_denied;
                flags.special_bits_cleared |= warnings.special_bits_cleared;
            }
            row.insert("metadataWarnings".into(), json!({"xattrsUnsupported":flags.xattrs_unsupported,"selinuxDenied":flags.selinux_denied,"capabilitiesDenied":flags.capabilities_denied,"ownerDenied":flags.owner_denied,"specialBitsCleared":flags.special_bits_cleared}));

            if matches!(row.get("status").and_then(|v| v.as_str()), Some("error" | "cancelled")) {
                let detail = row.get("detail").and_then(|v| v.as_str()).unwrap_or_default();
                row.insert(
                    "detail".into(),
                    json!(
                        crate::model::message(
                            "job_partial",
                            &[&receipts.len().to_string(), detail]
                        )
                        .to_string()
                    ),
                );
            }
            row.insert("completedSteps".into(), json!(receipts.iter().map(|r| json!({"operationId":r.op.to_string(),"targetUri":r.target.as_str()})).collect::<Vec<_>>()));
        }
    }
    fn item(&mut self, source: &Uri, status: &str, detail: String) {
        self.processed += 1;
        let name = source.local_bytes().rsplit(|b| *b == b'/').next().unwrap_or_default();
        self.rows.push(json!({"uri":source.as_str(),"name":EntryName::new(name.to_vec()).map(|name|name.display_one_line().into_owned()).unwrap_or_else(|_|source.to_string()),"status":status,"detail":detail}));
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum LinkMode {
    Portal,
    None,
    Symbolic,
    Hard,
}
struct SpacePrompt {
    sources: String,
    target: String,
    policy: ConflictPolicy,
    mode: LinkMode,
    short: bool,
}

#[derive(PartialEq, Eq)]
struct ConflictPolicy {
    keep_both: bool,
    exceptions: std::collections::BTreeSet<usize>,
}
impl ConflictPolicy {
    fn decode(keep_both: bool, encoded: &str) -> Option<Self> {
        if encoded.len() > 65536 {
            return None;
        }
        let exceptions: std::collections::BTreeSet<usize> = if encoded.is_empty() {
            Default::default()
        } else {
            serde_json::from_str(encoded).ok()?
        };
        if exceptions.last().is_some_and(|index| *index >= 10000) {
            return None;
        }
        Some(Self { keep_both, exceptions })
    }
}
#[derive(Clone, Default)]
struct BatchOptions {
    exceptions: std::collections::BTreeSet<usize>,
    hardlinks: bool,
    symbolic_links: bool,
    allow_low_space: bool,
    keep_both: bool,
}
#[derive(Clone, Copy)]
struct ConflictNaming {
    keep_both: bool,
    max_name_bytes: usize,
}
#[path = "copy_batch.rs"]
mod batch;
#[path = "copy_conflicts.rs"]
pub(crate) mod conflicts;
#[path = "link_batch.rs"]
mod link_batch;
#[cfg(test)]
use batch::{copy_with_policy, estimate_bytes};
use batch::{error_message, run_batch};

#[cfg(test)]
#[path = "copy_job_tests.rs"]
mod tests;

// Drive exactly one progress tick after the pause is acknowledged. During
// real filesystem waits the runtime must not skip over a stat deadline.
#[cfg(test)]
async fn disk_guard<F: std::future::Future>(
    limit: std::time::Duration,
    pause: Option<&CopyPause>,
    work: F,
) -> Result<F::Output, std::io::Error> {
    hics_fm_test_fs::disk_guard!(limit, async {
        let Some(pause) = pause else { return work.await };
        let mut events = pause.subscribe();
        tokio::pin!(work);
        tokio::select! {
            result = &mut work => return result,
            _ = events.wait_for(|state| state.status() == PauseStatus::Paused) => {}
        }
        progress_tick().await;
        work.await
    })
    .await
}

#[cfg(test)]
async fn progress_tick() {
    // Tokio rounds timer deadlines up to a millisecond.
    tokio::time::advance(UPDATE_PERIOD + std::time::Duration::from_millis(1)).await;
}
