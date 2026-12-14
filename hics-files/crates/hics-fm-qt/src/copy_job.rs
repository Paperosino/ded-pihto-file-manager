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
        type CopyJob = super::CopyJobRust;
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
    }
    unsafe extern "RustQt" {
        #[qsignal]
        #[cxx_name = "directoryChanged"]
        fn directory_changed(self: Pin<&mut CopyJob>, directory: &QString);
    }
    impl cxx_qt::Threading for CopyJob {}
}
use crate::copy_sources::{self, Source};
use crate::transfer_estimate::{Estimate, ProgressClock, TransferEstimate, UPDATE_PERIOD};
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
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};
use tokio_util::sync::CancellationToken;

#[derive(Default)]
pub struct CopyJobRust {
    busy: bool,
    pause_requested: bool,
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
}
impl Drop for CopyJobRust {
    fn drop(&mut self) {
        self.cancellation.cancel();
        self.page_cancellation.cancel();
    }
}
impl qobject::CopyJob {
    pub fn reset(mut self: Pin<&mut Self>) {
        if !*self.busy() {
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
        let Some(runtime) = crate::RUNTIME.get() else {
            return;
        };
        let serial = self.rust().serial;
        self.as_mut().set_restoring_report(true);
        self.as_mut().set_report_error(false);
        self.as_mut().set_report_status(QString::from("Чтение сохранённого отчёта…"));
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let result = tokio::task::spawn_blocking(move || -> Result<_, String> {
                let journal = crate::operations::journal_path().map_err(|e| e.to_string())?;
                let parent = journal.parent().ok_or("Не найдена папка состояния приложения.")?;
                let Some(loaded) = crate::report_store::load(&parent.join("reports")).map_err(|e| e.to_string())? else { return Ok(None); };
                use std::os::unix::ffi::OsStrExt;
                let uri = Uri::from_absolute_bytes(loaded.path.as_os_str().as_bytes()).map_err(|e| e.to_string())?.to_string();
                let archive = Arc::new(loaded.report);
                let pages = Arc::new(crate::report_pages::ReportPages::new(archive.clone()));
                let errors = report_errors(&archive);
                Ok(Some((archive, pages, loaded.summary, uri, errors)))
            }).await.map_err(|e| e.to_string()).and_then(|result| result);
            let _ = qt.queue(move |mut job| { crate::require_gui_thread();
                job.as_mut().set_restoring_report(false);
                if job.rust().serial != serial || *job.has_report() { return; }
                match result {
                    Ok(Some((archive, pages, summary, uri, errors))) => {
                        job.as_mut().set_report_errors(QString::from(&errors));
                        job.as_mut().rust_mut().last_report = Some(archive);
                        job.as_mut().rust_mut().report_pages = Some(pages);
                        job.as_mut().set_report_summary(QString::from(&summary));
                        job.as_mut().set_report_uri(QString::from(&uri));
                        job.as_mut().set_report_status(QString::from("Загружен ранее сохранённый отчёт. Он может относиться к предыдущему запуску приложения."));
                        job.as_mut().set_has_report(true);
                    },
                    Ok(None) => job.as_mut().set_report_status(QString::from("Сохранённого отчёта пока нет. Сохраните его из окна отчёта после копирования.")),
                    Err(error) => {
                        job.as_mut().set_report_error(true);
                        job.as_mut().set_report_status(QString::from(&format!("Не удалось загрузить сохранённый отчёт: {error}")));
                    },
                }
            });
        });
    }
    pub fn save_report(mut self: Pin<&mut Self>) {
        if *self.saving_report() {
            return;
        }
        let Some(report) = self.rust().last_report.clone() else {
            return;
        };
        let Some(runtime) = crate::RUNTIME.get() else {
            return;
        };
        let serial = self.rust().report_serial;
        self.as_mut().set_report_error(false);
        self.as_mut().set_saving_report(true);
        self.as_mut().set_report_status(QString::from("Сохранение отчёта…"));
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let result = tokio::task::spawn_blocking(move || -> Result<_, String> {
                let journal = crate::operations::journal_path().map_err(|error| error.to_string())?;
                let parent = journal.parent().ok_or("Не найдена папка состояния приложения.")?;
                let saved = crate::report_store::save(&report, &parent.join("reports")).map_err(|error| error.to_string())?;
                use std::os::unix::ffi::OsStrExt;
                let uri = Uri::from_absolute_bytes(saved.path.as_os_str().as_bytes()).map_err(|error| error.to_string())?;
                Ok((uri.to_string(), saved.durability_warning))
            }).await.map_err(|error| error.to_string()).and_then(|result| result);
            let _ = qt.queue(move |mut job| { crate::require_gui_thread();
                job.as_mut().set_saving_report(false);
                if job.rust().report_serial != serial { return; }
                match result {
                    Ok((uri, warning)) => {
                        job.as_mut().set_report_error(warning.is_some());
                        job.as_mut().set_report_uri(QString::from(&uri));
                        job.as_mut().set_report_status(QString::from(&if let Some(warning) = warning {
                            format!("Отчёт записан, но сохранность после сбоя питания не подтверждена: {warning}")
                        } else { "Отчёт сохранён.".into() }));
                    },
                    Err(error) => {
                        job.as_mut().set_report_error(true);
                        job.as_mut().set_report_status(QString::from(&format!("Не удалось сохранить отчёт: {error}")));
                    },
                }
            });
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
                "Счётчик запросов исчерпан. Перезапустите приложение.",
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
        let Some(runtime) = crate::RUNTIME.get() else {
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
            .unwrap_or_else(|error| Err(format!("Не удалось прочитать страницу отчёта: {error}")));
            let _ = qt.queue(move |mut job| {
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
            });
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
        allow_low_space: bool,
        keep_both: bool,
    ) {
        if *self.busy() {
            return;
        }
        let guard =
            crate::copy_sources::decode(&target_snapshot.to_string()).and_then(|mut sources| {
                if sources.len() != 1 {
                    return Err("Некорректный снимок назначения.".into());
                }
                let source = sources.remove(0);
                let identity = source.expected.ok_or("Нет идентичности назначения.")?;
                if source.uri.to_string() != target.to_string() {
                    return Err("Назначение изменилось.".into());
                }
                Ok((source.uri, identity))
            });
        match guard {
            Ok(guard) => {
                self.as_mut().start_inner(sources, target, allow_low_space, keep_both, Some(guard))
            },
            Err(error) => {
                self.as_mut().set_snapshot(QString::from(&Report::failure(error).encode(true)))
            },
        }
    }
    pub fn start(
        self: Pin<&mut Self>,
        sources: &QString,
        target: &QString,
        allow_low_space: bool,
        keep_both: bool,
    ) {
        self.start_inner(sources, target, allow_low_space, keep_both, None);
    }
    fn start_inner(
        mut self: Pin<&mut Self>,
        sources: &QString,
        target: &QString,
        allow_low_space: bool,
        keep_both: bool,
        guard: Option<(Uri, hics_fm_vfs::LocalIdentity)>,
    ) {
        if *self.busy() {
            return;
        }
        let Some(runtime) = crate::RUNTIME.get() else {
            self.as_mut().set_snapshot(QString::from(
                &Report::failure("Среда выполнения недоступна. Перезапустите приложение.".into())
                    .encode(true),
            ));
            return;
        };
        let Some(serial) = self.rust().serial.checked_add(1) else {
            self.as_mut().set_snapshot(QString::from(
                &Report::failure("Счётчик операций исчерпан. Перезапустите приложение.".into())
                    .encode(true),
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
        context.destination_guard = guard;
        let pause = Arc::new(CopyPause::default());
        context.copy_pause = Some(pause.clone());
        self.as_mut().rust_mut().pause_control = pause;
        self.as_mut().set_pause_requested(false);
        self.as_mut().rust_mut().serial = serial;
        self.as_mut().rust_mut().cancellation = context.cancellation.clone();
        let qt = self.qt_thread();
        let updates = Arc::new(AtomicBool::new(false));
        let progress_qt = self.qt_thread();
        self.as_mut()
            .set_snapshot(QString::from(&Report { phase: 1, ..Report::default() }.encode(true)));
        self.as_mut().set_busy(true);
        // Keep phase boundaries observable to the engine even for tiny batches.
        // Only presentation is rate limited. The terminal callback bypasses this gate.
        let mut presentation = ProgressClock::new();
        runtime.spawn(async move {
            let mut progress = move |state: &Report| {
                if !presentation.take(Instant::now()) || updates.swap(true, Ordering::AcqRel) {
                    return;
                }
                let snapshot = state.encode(false);
                let updates = updates.clone();
                let _ = progress_qt.queue(move |mut job| {
                    crate::require_gui_thread();
                    updates.store(false, Ordering::Release);
                    if job.rust().serial == serial && *job.busy() {
                        job.as_mut().set_snapshot(QString::from(&snapshot));
                    }
                });
            };
            let mut requested = Vec::new();
            let report = match parse_request(&sources, &target) {
                Ok((sources, target)) => {
                    requested = sources
                        .iter()
                        .map(|source| Value::String(source.uri.to_string()))
                        .collect();
                    match crate::operations::engine().await {
                        Ok(engine) => {
                            run_batch(
                                engine,
                                &LocalBackend,
                                sources,
                                target,
                                context,
                                BatchOptions { allow_low_space, keep_both },
                                &mut progress,
                            )
                            .await
                        },
                        Err(error) => Report {
                            total: sources.len(),
                            ..Report::failure(error_message(&error))
                        },
                    }
                },
                Err(error) => Report::failure(error),
            };
            let changed =
                report.changed || report.copied > 0 || (report.phase == 5 && report.total > 0);
            let snapshot = report.encode(true);
            let summary = report.encode(false);
            let archive = if report.phase == 6 {
                None
            } else {
                Some(Arc::new(archive_report(report, requested, target.clone())))
            };
            let errors = archive.as_deref().map(report_errors).unwrap_or_default();
            let pages = archive
                .as_ref()
                .map(|archive| Arc::new(crate::report_pages::ReportPages::new(archive.clone())));
            let _ = qt.queue(move |mut job| {
                crate::require_gui_thread();
                if job.rust().serial != serial {
                    return;
                }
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
                    job.directory_changed(&QString::from(&target));
                }
            });
        });
    }
}
// Prepared off the GUI thread from all results, independent of preview and paging.
// An oversized export must never silently copy just the first few errors.
fn report_errors(archive: &Value) -> String {
    const LIMIT: usize = 4 * 1024 * 1024;
    let mut text = String::new();
    let reason = archive["summary"]["error"].as_str().unwrap_or_default();
    if reason.len() > LIMIT {
        return String::new();
    }
    text.push_str(reason);
    for row in archive["results"].as_array().into_iter().flatten() {
        if row["status"] != "error" {
            continue;
        }
        let uri = row["uri"].as_str().unwrap_or_default();
        let detail = row["detail"].as_str().unwrap_or_default();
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
    if sources.len() > 4 * 1024 * 1024 || target.len() > 12_288 {
        return Err("Список или путь слишком велик.".into());
    }
    let uris = copy_sources::decode(sources)?;
    let target = if target.starts_with('/') {
        Uri::from_absolute_bytes(target.as_bytes())
    } else {
        Uri::parse(target)
    }
    .map_err(|_| "Выберите абсолютный путь к локальной папке.")?;
    if target.local_bytes().split(|b| *b == b'/').any(|part| part == b"..") {
        return Err("Путь с «..» не поддерживается. Выберите папку напрямую.".into());
    }
    Ok((uris, target))
}
struct Report {
    phase: u8,
    total: usize,
    processed: usize,
    checked_sources: usize,
    copied: usize,
    failed: usize,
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
}
impl Default for Report {
    fn default() -> Self {
        Self {
            phase: 0,
            total: 0,
            processed: 0,
            checked_sources: 0,
            copied: 0,
            failed: 0,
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
    fn snapshot_value(&self, rows: bool) -> Value {
        json!({"bytesTotal":self.bytes_total.map(|n|n.to_string()),"uncertainDirect":self.uncertain_direct.as_ref().map(|(uri,count)|json!({"uri":uri,"bytes":count.to_string()})),"currentIsTree":self.current_is_tree,"checkedSources":self.checked_sources,"pauseStatus":match self.pause { PauseStatus::Running=>"running",PauseStatus::Requested=>"requested",PauseStatus::Paused=>"paused" },"currentSpeedBps":self.estimate.speed_bps,"currentEtaSeconds":self.estimate.eta_seconds,"currentStalled":self.estimate.stalled,"currentBytes":self.transfer.logical_bytes.to_string(),"currentTotalBytes":self.transfer.total_bytes.map(|n|n.to_string()),"currentStage":match self.transfer.stage { CopyStage::Preparing=>"preparing",CopyStage::Data=>"data",CopyStage::Finalizing=>"finalizing" },"requiredBytes":self.required_bytes.map(|n|n.to_string()),"availableBytes":self.available_bytes.map(|n|n.to_string()),"spaceWarningKind":self.space_warning_kind,"directCopies":self.direct_copies,"copySafety":self.copy_safety,"phase":self.phase,"total":self.total,"processed":self.processed,"copied":self.copied,"failed":self.failed,"warnings":self.warnings,"bytes":self.bytes.to_string(),"current":self.current,"error":self.error,"rows":if rows { self.rows.iter().take(200).map(|row| json!({"name":row["name"],"status":row["status"],"detail":row["detail"].as_str().unwrap_or_default().chars().take(512).collect::<String>()})).collect::<Vec<_>>() } else { Vec::new() },"truncated":self.processed>200})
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
                row.insert("metadataWarnings".into(), json!({"xattrsUnsupported":copy.warnings.xattrs_unsupported,"selinuxDenied":copy.warnings.selinux_denied,"capabilitiesDenied":copy.warnings.capabilities_denied}));
            }
            if let Some(copy) = receipt.copied {
                row.insert("logicalBytes".into(), Value::String(copy.logical_bytes.to_string()));
                row.insert("metadataWarnings".into(), json!({"xattrsUnsupported":copy.warnings.xattrs_unsupported,"selinuxDenied":copy.warnings.selinux_denied,"capabilitiesDenied":copy.warnings.capabilities_denied}));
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
            }
            row.insert("metadataWarnings".into(), json!({"xattrsUnsupported":flags.xattrs_unsupported,"selinuxDenied":flags.selinux_denied,"capabilitiesDenied":flags.capabilities_denied}));

            if matches!(row["status"].as_str(), Some("error" | "cancelled")) {
                let detail = row["detail"].as_str().unwrap_or_default();
                row.insert("detail".into(), json!(format!("{detail} Выполнено шагов: {}. Часть дерева уже создана; автоматического отката нет.", receipts.len())));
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
#[derive(Clone, Copy, Default)]
struct BatchOptions {
    allow_low_space: bool,
    keep_both: bool,
}
#[derive(Clone, Copy)]
struct ConflictNaming {
    keep_both: bool,
    max_name_bytes: usize,
}
// Construct the next request only after the pause boundary, and keep progress live
// while an already issued request completes. No future is dropped to fake a pause.
async fn preflight_step<T, F: std::future::Future<Output = Result<T, VfsError>>>(
    context: &OpContext,
    request: impl FnOnce() -> F,
    report: &mut Report,
    last: &mut Instant,
    progress: &mut impl FnMut(&Report),
) -> Result<T, VfsError> {
    let work = async {
        context.copy_step().await?;
        request().await
    };
    tokio::pin!(work);
    let period = UPDATE_PERIOD;
    let mut ticks = tokio::time::interval_at(tokio::time::Instant::now() + period, period);
    ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            biased;
            result = &mut work => { report.pause = PauseStatus::Running; return result; },
            _ = ticks.tick() => {
                report.pause = context.copy_pause.as_ref().map_or(PauseStatus::Running, |pause| pause.status());
                if last.elapsed() >= period { progress(report); *last = Instant::now(); }
            }
        }
    }
}
async fn run_batch(
    engine: &OperationEngine,
    backend: &dyn VfsBackend,
    sources: Vec<Source>,
    target: Uri,
    context: OpContext,
    batch: BatchOptions,
    progress: &mut impl FnMut(&Report),
) -> Report {
    let mut report = Report { phase: 1, total: sources.len(), ..Report::default() };
    progress(&report);
    let mut last = Instant::now();
    if context.check().is_err() {
        report.phase = 4;
        return report;
    }
    let mounts = hics_fm_vfs::mounts::MountPlan::load().await;
    let target_identity = match preflight_step(
        &context,
        || {
            mounts.preflight(&target, &context, |ctx| {
                backend.stat(&target, Follow::NoFollow, StatSync::Refresh, ctx)
            })
        },
        &mut report,
        &mut last,
        progress,
    )
    .await
    {
        Ok(metadata) if metadata.kind == EntryKind::Directory => match metadata.local_identity {
            Some(identity) => identity,
            None => {
                report.phase = 5;
                report.error = "Не удалось подтвердить идентичность папки назначения.".into();
                return report;
            },
        },
        Ok(_) => {
            report.phase = 5;
            report.error = "Цель должна быть существующей папкой, а не ссылкой или файлом.".into();
            return report;
        },
        Err(VfsError::Cancelled | VfsError::Timeout) => {
            report.phase = 4;
            return report;
        },
        Err(error) => {
            report.phase = 5;
            report.error = format!("Папка назначения недоступна: {error}");
            return report;
        },
    };
    if context.destination_guard.as_ref().is_some_and(|(uri, expected)| {
        uri != &target || !expected.matches_observation(target_identity)
    }) {
        return Report::failure("Папка назначения изменилась. Вставка остановлена.".into());
    }
    let mut preflight = Vec::with_capacity(sources.len());
    let mut estimated = std::collections::BTreeSet::new();
    let mut trees = BTreeMap::new();
    let mut tree_entries = 0_usize;
    let mut tree_uri_bytes = 0_usize;
    for captured in &sources {
        let source = &captured.uri;
        if context.check().is_err() {
            report.phase = 4;
            return report;
        }
        report.current = source.to_string();
        let observed = preflight_step(
            &context,
            || {
                mounts.preflight(source, &context, |ctx| {
                    backend.stat(source, Follow::NoFollow, StatSync::Refresh, ctx)
                })
            },
            &mut report,
            &mut last,
            progress,
        )
        .await;
        if matches!(observed, Err(VfsError::Cancelled | VfsError::Timeout)) {
            report.phase = 4;
            return report;
        }
        let mut metadata = observed.and_then(|metadata| {
            let expected = captured.expected.ok_or_else(|| VfsError::InvalidInput(
                "Идентичность источника не зафиксирована. Обновите папку и выберите объект заново.".into()
            ))?;
            if !metadata.local_identity.is_some_and(|actual| expected.matches_observation(actual)) {
                return Err(VfsError::SourceChanged { uri: source.clone() });
            }
            Ok(metadata)
        });
        if let Ok(m) = &metadata {
            if m.kind == EntryKind::Directory {
                let planned = preflight_step(
                    &context,
                    || {
                        mounts.preflight(source, &context, |ctx| async move {
                            plan_tree_ref(
                                backend,
                                source.clone(),
                                m.local_identity.ok_or_else(|| {
                                    VfsError::InvalidInput("Идентичность папки недоступна.".into())
                                })?,
                                TreeLimits::default(),
                                ctx,
                            )
                            .await
                        })
                    },
                    &mut report,
                    &mut last,
                    progress,
                )
                .await;
                match planned {
                    Ok(plan) => {
                        tree_entries += plan.entries.len();
                        tree_uri_bytes +=
                            plan.entries.iter().map(|n| n.source.as_str().len()).sum::<usize>();
                        if tree_entries > 100_000 || tree_uri_bytes > 16 * 1024 * 1024 {
                            report.phase = 5;
                            report.error = "Общий план копирования превышает 100 000 объектов или 16 МиБ путей. Уменьшите выделение.".into();
                            return report;
                        }
                        trees.insert(source.to_string(), plan);
                    },
                    Err(VfsError::Cancelled | VfsError::Timeout) => {
                        report.phase = 4;
                        return report;
                    },
                    Err(error) => metadata = Err(error),
                }
            }
        }
        preflight.push(metadata);
        report.checked_sources += 1;
        if last.elapsed() >= UPDATE_PERIOD {
            report.current = source.to_string();
            report.transfer = CopyProgressSnapshot::default();
            report.estimate = Estimate::default();
            progress(&report);
            last = Instant::now();
        }
    }
    if context.check().is_err() {
        report.phase = 4;
        return report;
    }
    if preflight_step(&context, || async { Ok(()) }, &mut report, &mut last, progress)
        .await
        .is_err()
    {
        report.phase = 4;
        return report;
    }
    if preflight.iter().all(Result::is_err) {
        for (source, error) in sources.iter().zip(&preflight) {
            if let Err(error) = error {
                report.failed += 1;
                report.item(&source.uri, "error", source_error(error));
            }
        }
        report.phase = 3;
        return report;
    }
    // Count actual file transfers. Each tree has its own hardlink scope.
    // Keep logical bytes separate from allocation rounding and safe-space margins.
    let mut sizes: Vec<_> = preflight
        .iter()
        .filter_map(|m| m.as_ref().ok())
        .filter(|m| {
            m.kind == EntryKind::File
                && m.local_identity.is_none_or(|id| estimated.insert(link_key(id)))
        })
        .map(|m| m.size)
        .collect();
    for tree in trees.values() {
        let aliases: std::collections::BTreeSet<_> =
            tree.hardlink_groups.iter().flat_map(|g| g.iter().skip(1).copied()).collect();
        sizes.extend(
            tree.entries
                .iter()
                .enumerate()
                .filter(|(i, n)| n.entry.kind == EntryKind::File && !aliases.contains(i))
                .map(|(_, n)| n.entry.size),
        );
    }
    report.bytes_total = estimate_bytes(sizes.iter().copied(), 1);
    // A full-data estimate is deliberately conservative for sparse files/reflinks.
    // It is neither a reservation nor a bound on metadata/quota usage.
    let mut max_name_bytes = 255;
    let space = preflight_step(
        &context,
        || mounts.preflight(&target, &context, |ctx| backend.filesystem_space(&target, ctx)),
        &mut report,
        &mut last,
        progress,
    )
    .await;
    if context.check().is_err() {
        report.phase = 4;
        return report;
    }
    if matches!(space, Err(VfsError::Cancelled | VfsError::Timeout)) {
        report.phase = 4;
        return report;
    }
    match space {
        Ok(space) => {
            max_name_bytes = space
                .max_name_bytes
                .and_then(|size| usize::try_from(size).ok())
                .filter(|size| *size > 0)
                .unwrap_or(255);
            if space.read_only {
                report.phase = 5;
                report.error = "Файловая система назначения доступна только для чтения.".into();
                return report;
            }
            report.available_bytes = Some(space.available_bytes);
            report.required_bytes = estimate_bytes(sizes.into_iter(), space.allocation_unit);
            // REQ-OPS-948: the warning states the mode, the reason and the consequence
            // before anything is copied. The text is built in QML from these numbers, because
            // a message assembled here can only ever be in one language.
            let mode = hics_fm_core::choose_mode(
                report.required_bytes.unwrap_or(0),
                Some(space.available_bytes),
                space.total_bytes,
            );
            report.copy_safety = mode.report_name().to_string();
            match report.required_bytes {
                Some(required) if mode.mode == hics_fm_core::CopyMode::Direct => {
                    // Show the same safe-copy threshold that selected direct mode.
                    report.required_bytes =
                        Some(required.saturating_add(hics_fm_core::headroom(space.total_bytes)));
                    report.space_warning_kind = "short".into();
                },
                None => report.space_warning_kind = "unknown".into(),
                _ => {},
            }
        },
        Err(error)
            if matches!(&error, VfsError::NotFound { .. } | VfsError::PermissionDenied { .. })
                || matches!(&error, VfsError::Io { source, .. } if source.kind() == std::io::ErrorKind::NotADirectory) =>
        {
            report.phase = 5;
            report.error = format!("Папка назначения больше недоступна: {error}");
            return report;
        },
        Err(error) => {
            // REQ-OPS-953: an unmeasured filesystem is reported, not assumed to be roomy.
            report.space_warning_kind = "unreadable".into();
            report.copy_safety = "direct".into();
            let _ = &error;
        },
    }
    if preflight_step(&context, || async { Ok(()) }, &mut report, &mut last, progress)
        .await
        .is_err()
    {
        report.phase = 4;
        return report;
    }
    if !report.space_warning_kind.is_empty() && !batch.allow_low_space {
        report.phase = 6;
        report.current.clear();
        return report;
    }
    report.phase = 2;
    report.current = sources.first().map(|source| source.uri.to_string()).unwrap_or_default();
    progress(&report);
    last = Instant::now();
    // REQ-OPS-952: the up-front figure is a forecast. Another program can fill the disk while
    // this batch runs, and every remaining element would then fail. The space is therefore
    // re-measured as the batch proceeds, and an element that no longer fits stops it with an
    // honest report instead of a run of identical failures.
    let mut published = BTreeMap::<_, (Uri, Option<hics_fm_vfs::LocalIdentity>, _)>::new();
    const SPACE_RECHECK_INTERVAL: usize = 16;
    for (index, (captured, metadata)) in sources.into_iter().zip(preflight).enumerate() {
        let source = captured.uri;
        let group = metadata
            .as_ref()
            .ok()
            .filter(|m| m.kind == EntryKind::File)
            .and_then(|m| m.local_identity)
            .map(link_key);
        let sibling = group.and_then(|key| published.get(&key)).cloned();
        let next_needed = if sibling.is_some() {
            0
        } else {
            metadata.as_ref().ok().and_then(|value| value.size).map_or(0, u128::from)
        };
        // A user who explicitly accepted low space has already made this decision; the
        // re-check must not overrule it, or the confirmation would be meaningless.
        let recheck = index % SPACE_RECHECK_INTERVAL == 0;
        if !batch.allow_low_space && (recheck || next_needed > 0) {
            let space = mounts
                .preflight(&target, &context, |ctx| backend.filesystem_space(&target, ctx))
                .await;
            if matches!(space, Err(VfsError::Cancelled | VfsError::Timeout)) {
                report.phase = 4;
                return report;
            }
            let observed = space.ok().map(|v| v.available_bytes);
            match hics_fm_core::batch_space(index, SPACE_RECHECK_INTERVAL, next_needed, observed) {
                hics_fm_core::BatchSpace::Stop => {
                    report.space_warning_kind = "short".into();
                    report.copy_safety = "direct".into();
                    report.phase = 6;
                    report.current.clear();
                    return report;
                },
                hics_fm_core::BatchSpace::Unknown => {
                    report.space_warning_kind = "unreadable".into()
                },
                hics_fm_core::BatchSpace::Room => {},
            }
        }
        if context.check().is_err() {
            report.phase = 4;
            break;
        }
        report.current = source.to_string();
        report.transfer = CopyProgressSnapshot::default();
        report.estimate = Estimate::default();
        report.pause = PauseStatus::Running;
        if last.elapsed() >= UPDATE_PERIOD {
            progress(&report);
            last = Instant::now();
        }
        let metadata = match metadata {
            Ok(value)
                if matches!(
                    value.kind,
                    EntryKind::File | EntryKind::Directory | EntryKind::Symlink
                ) && value.local_identity.is_some() =>
            {
                value
            },
            Ok(_) => {
                report.failed += 1;
                report.item(
                    &source,
                    "error",
                    "Копирование специальных файлов пока недоступно.".into(),
                );
                continue;
            },
            Err(error) => {
                report.failed += 1;
                report.item(&source, "error", source_error(&error));
                continue;
            },
        };
        let name = match source
            .local_bytes()
            .rsplit(|b| *b == b'/')
            .next()
            .and_then(|name| EntryName::new(name.to_vec()).ok())
        {
            Some(name) => name,
            None => {
                report.failed += 1;
                report.item(&source, "error", "Некорректное имя источника.".into());
                continue;
            },
        };
        let mut bytes = target.local_bytes().to_vec();
        if !bytes.ends_with(b"/") {
            bytes.push(b'/');
        }
        bytes.extend_from_slice(name.as_bytes());
        let destination = match Uri::from_absolute_bytes(&bytes) {
            Ok(uri) => uri,
            Err(error) => {
                report.failed += 1;
                report.item(&source, "error", error.to_string());
                continue;
            },
        };
        let mut options = CopyFileOptions::private_data();
        options.expected_source = metadata.local_identity;
        options.expected_target_parent = Some(target_identity);
        options.preserve_mode = true;
        options.preserve_times = true;
        options.preserve_xattrs = true;
        options.preserve_acl = true;
        options.allow_metadata_warnings = true;
        options.strict_durability = true;
        let transfer = Arc::new(CopyProgress::default());
        let mut copy_context = mounts.copy_context(&source, &destination, &context);
        copy_context.copy_progress = Some(transfer.clone());
        report.current_is_tree = metadata.kind == EntryKind::Directory;
        let tree = trees.remove(source.as_str());
        let mut tree_receipts = Vec::new();
        let result = {
            let copying = async {
                if let Some(plan) = &tree {
                    match copy_tree_with_policy(
                        engine,
                        backend,
                        plan,
                        destination.clone(),
                        options,
                        ConflictNaming { keep_both: batch.keep_both, max_name_bytes },
                        copy_context,
                    )
                    .await
                    {
                        Ok(receipts) => {
                            tree_receipts = receipts;
                            tree_receipts.last().cloned().ok_or_else(|| {
                                OperationError::Backend(VfsError::InvalidInput(
                                    "Пустой результат копирования дерева.".into(),
                                ))
                            })
                        },
                        Err(failure) => {
                            tree_receipts = failure.completed;
                            Err(failure.error)
                        },
                    }
                } else if let Some((first, identity, stamp)) = sibling {
                    // The receipt names the newly copied inode, never the original.
                    // Reject a replaced or edited alias before linking to that receipt.
                    let current = backend
                        .stat(&source, Follow::NoFollow, StatSync::Refresh, copy_context.child())
                        .await?;
                    if current.kind != EntryKind::File
                        || !metadata
                            .local_identity
                            .zip(current.local_identity)
                            .is_some_and(|(a, b)| a.matches_observation(b))
                        || (current.size, current.mtime, current.ctime) != stamp
                    {
                        return Err(VfsError::SourceChanged { uri: source.clone() }.into());
                    }
                    let id = identity
                        .ok_or_else(|| VfsError::DestinationChanged { uri: first.clone() })?;
                    single_receipt(
                        copy_named(
                            engine,
                            backend,
                            first,
                            destination.clone(),
                            NamedCopy::Hardlink(id, target_identity),
                            ConflictNaming { keep_both: batch.keep_both, max_name_bytes },
                            copy_context,
                        )
                        .await
                        .map_err(|f| f.error)?,
                    )
                } else if metadata.kind == EntryKind::Symlink {
                    let symlink_options =
                        SymlinkCopyOptions::from_source(&metadata, target_identity, options)?;
                    copy_link_with_policy(
                        engine,
                        backend,
                        source.clone(),
                        destination.clone(),
                        symlink_options,
                        ConflictNaming { keep_both: batch.keep_both, max_name_bytes },
                        copy_context,
                    )
                    .await
                } else {
                    copy_with_policy(
                        engine,
                        backend,
                        source.clone(),
                        destination.clone(),
                        options,
                        ConflictNaming { keep_both: batch.keep_both, max_name_bytes },
                        copy_context,
                    )
                    .await
                }
            };
            tokio::pin!(copying);
            let mut estimator = TransferEstimate::default();
            let mut pause_changes = context.copy_pause.as_ref().map(|pause| pause.subscribe());
            let period = UPDATE_PERIOD;
            let mut ticks = tokio::time::interval_at(tokio::time::Instant::now() + period, period);
            ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    biased;
                    result = &mut copying => break result,
                    _ = ticks.tick() => {
                        report.transfer = if tree.is_some() { CopyProgressSnapshot::default() } else { transfer.snapshot() };
                        let pause_changed = pause_changes.as_mut().is_some_and(|changes| {
                            let changed = changes.has_changed().unwrap_or(true);
                            drop(changes.borrow_and_update());
                            changed
                        });
                        if pause_changed { estimator = TransferEstimate::default(); }
                        report.pause = context.copy_pause.as_ref().map_or(PauseStatus::Running, |pause| pause.status());
                        if report.pause == PauseStatus::Running {
                            report.estimate = estimator.observe(report.transfer, Instant::now());
                        } else {
                            estimator = TransferEstimate::default();
                            report.estimate = Estimate::default();
                        }
                        if last.elapsed() >= period {
                            progress(&report);
                            last = Instant::now();
                        }
                    }
                }
            }
        };
        report.changed |= !tree_receipts.is_empty();
        report.bytes += tree_receipts
            .iter()
            .filter_map(|r| r.copied)
            .map(|r| u128::from(r.logical_bytes))
            .sum::<u128>();
        report.transfer =
            if tree.is_some() { CopyProgressSnapshot::default() } else { transfer.snapshot() };
        report.estimate = Estimate::default();
        report.pause = PauseStatus::Running;
        match result {
            Ok(receipt) => {
                if let (Some(key), Some(copy)) = (group, receipt.copied) {
                    published.insert(
                        key,
                        (
                            receipt.target.clone(),
                            copy.published_identity,
                            (metadata.size, metadata.mtime, metadata.ctime),
                        ),
                    );
                }
                report.copied += 1;
                // REQ-OPS-955/951: the report has to say which mode actually ran, per item.
                // A direct copy is not hidden behind an aggregate count: the user needs to
                // know which files could have been left incomplete.
                if receipt.copied.is_some_and(|copy| copy.safety == hics_fm_vfs::CopySafety::Direct)
                {
                    report.copy_safety = "direct".into();
                    report.direct_copies += 1;
                }
                let detail = if receipt.target == destination {
                    "Скопировано".into()
                } else {
                    let bytes = receipt.target.local_bytes();
                    format!(
                        "Скопировано как \u{2068}{}\u{2069}",
                        String::from_utf8_lossy(
                            bytes.rsplit(|b| *b == b'/').next().unwrap_or_default()
                        )
                    )
                };
                if tree.is_some() {
                    let warnings = tree_receipts.iter().any(receipt_has_warnings);
                    if warnings {
                        report.warnings += 1;
                    }
                    report.committed(
                        &source,
                        if warnings { "warning" } else { "ok" },
                        if warnings {
                            format!("{detail}. Есть предупреждения метаданных; проверьте журнал.")
                        } else {
                            detail
                        },
                        &receipt,
                    );
                    report.completed_steps(&tree_receipts);
                    continue;
                }
                if receipt.symlink.is_some_and(|copy| !copy.warnings.is_empty()) {
                    report.warnings += 1;
                    report.committed(
                        &source,
                        "warning",
                        format!("{detail}. Есть предупреждения метаданных; проверьте журнал."),
                        &receipt,
                    );
                    continue;
                }
                if let Some(copy) = receipt.copied {
                    report.bytes += u128::from(copy.logical_bytes);
                    if !copy.warnings.is_empty() {
                        report.warnings += 1;
                        report.committed(&source,"warning",format!("{detail}. Часть расширенных атрибутов не сохранена. Подробности — в журнале."), &receipt);
                        continue;
                    }
                }
                report.committed(&source, "ok", detail, &receipt);
            },
            Err(error) => {
                let fatal = matches!(
                    error,
                    OperationError::Backend(VfsError::DestinationChanged { .. })
                        | OperationError::Uncertain { .. }
                        | OperationError::Worker(_)
                        | OperationError::Journal(_)
                        | OperationError::RecoveryRequired
                );
                let cancelled = matches!(
                    error,
                    OperationError::Backend(VfsError::Cancelled | VfsError::Timeout)
                );
                if cancelled {
                    report.item(&source, "cancelled", error_message(&error));
                    report.completed_steps(&tree_receipts);
                    report.phase = 4;
                    break;
                }
                report.failed += 1;
                report.item(&source, "error", error_message(&error));
                report.completed_steps(&tree_receipts);
                if let OperationError::Uncertain { op, .. } = &error {
                    if let Some(actual) = transfer.direct_path() {
                        report.uncertain_direct =
                            Some((actual.to_string(), transfer.snapshot().logical_bytes));
                    }
                    if let Some(Value::Object(row)) = report.rows.last_mut() {
                        row.insert("uncertain".into(), Value::Bool(true));
                        row.insert("operationId".into(), Value::String(op.to_string()));
                    }
                }
                if fatal {
                    report.phase = 5;
                    report.error = if matches!(
                        error,
                        OperationError::Backend(VfsError::DestinationChanged { .. })
                    ) {
                        error_message(&error)
                    } else {
                        format!(
                            "Операции остановлены. Проверьте журнал перед повторным запуском; часть файлов могла быть скопирована. {}",
                            error_message(&error).chars().take(1024).collect::<String>()
                        )
                    };
                    break;
                }
            },
        }
    }
    if report.phase == 2 {
        report.phase = 3;
    }
    report.current.clear();
    report
}
fn receipt_has_warnings(r: &hics_fm_ops::Receipt) -> bool {
    r.copied.is_some_and(|c| !c.warnings.is_empty())
        || r.symlink.is_some_and(|c| !c.warnings.is_empty())
        || r.directory_metadata.is_some_and(|c| !c.warnings.is_empty())
}
fn link_key(id: hics_fm_vfs::LocalIdentity) -> (u32, u32, u64, Option<(i64, u32)>) {
    (id.device_major, id.device_minor, id.inode, id.birth)
}

#[derive(Clone, Copy)]
enum NamedCopy<'a> {
    File(CopyFileOptions),
    Link(SymlinkCopyOptions),
    Hardlink(hics_fm_vfs::LocalIdentity, hics_fm_vfs::LocalIdentity),
    Tree(&'a TreePlan, CopyFileOptions),
}
fn single_receipt(
    mut receipts: Vec<hics_fm_ops::Receipt>,
) -> Result<hics_fm_ops::Receipt, OperationError> {
    receipts
        .pop()
        .ok_or_else(|| VfsError::InvalidInput("Пустой результат копирования.".into()).into())
}
async fn copy_with_policy(
    engine: &OperationEngine,
    backend: &dyn VfsBackend,
    source: Uri,
    destination: Uri,
    options: CopyFileOptions,
    naming: ConflictNaming,
    context: OpContext,
) -> Result<hics_fm_ops::Receipt, OperationError> {
    single_receipt(
        copy_named(engine, backend, source, destination, NamedCopy::File(options), naming, context)
            .await
            .map_err(|f| f.error)?,
    )
}
async fn copy_link_with_policy(
    engine: &OperationEngine,
    backend: &dyn VfsBackend,
    source: Uri,
    destination: Uri,
    options: SymlinkCopyOptions,
    naming: ConflictNaming,
    context: OpContext,
) -> Result<hics_fm_ops::Receipt, OperationError> {
    single_receipt(
        copy_named(engine, backend, source, destination, NamedCopy::Link(options), naming, context)
            .await
            .map_err(|f| f.error)?,
    )
}
async fn copy_tree_with_policy(
    engine: &OperationEngine,
    backend: &dyn VfsBackend,
    plan: &TreePlan,
    destination: Uri,
    options: CopyFileOptions,
    naming: ConflictNaming,
    context: OpContext,
) -> Result<Vec<hics_fm_ops::Receipt>, hics_fm_ops::TreeCopyError> {
    copy_named(
        engine,
        backend,
        plan.entries
            .first()
            .ok_or_else(|| hics_fm_ops::TreeCopyError {
                completed: Vec::new(),
                error: VfsError::InvalidInput("Пустой план дерева.".into()).into(),
            })?
            .source
            .clone(),
        destination,
        NamedCopy::Tree(plan, options),
        naming,
        context,
    )
    .await
}
async fn copy_named(
    engine: &OperationEngine,
    backend: &dyn VfsBackend,
    source: Uri,
    destination: Uri,
    request: NamedCopy<'_>,
    naming: ConflictNaming,
    context: OpContext,
) -> Result<Vec<hics_fm_ops::Receipt>, hics_fm_ops::TreeCopyError> {
    let mut completed = Vec::new();
    let result: Result<Vec<hics_fm_ops::Receipt>, OperationError> = async {
    let raw = destination.local_bytes();
    let split = raw
        .iter()
        .rposition(|b| *b == b'/')
        .ok_or_else(|| VfsError::InvalidInput("Некорректное назначение.".into()))?;
    let name = EntryName::new(raw[split + 1..].to_vec())
        .map_err(|error| VfsError::InvalidInput(error.to_string()))?;
    let prefix = raw[..=split].to_vec();
    for number in 1..=10_000 {
        context.copy_step().await?;
        let candidate = if number == 1 {
            destination.clone()
        } else {
            let name = name.numbered(number, naming.max_name_bytes).ok_or_else(|| {
                VfsError::InvalidInput(
                    "Не удалось подобрать имя в пределах ограничения файловой системы.".into(),
                )
            })?;
            let mut bytes = prefix.clone();
            bytes.extend_from_slice(name.as_bytes());
            Uri::from_absolute_bytes(&bytes)
                .map_err(|error| VfsError::InvalidInput(error.to_string()))?
        };
        if naming.keep_both {
            match backend
                .stat(&candidate, Follow::NoFollow, StatSync::Refresh, context.child())
                .await
            {
                Ok(_) => continue,
                Err(VfsError::NotFound { .. }) => {},
                Err(error) => return Err(error.into()),
            }
        }
        // The stat probe only avoids wasted transfers. Atomic no-clobber publication
        // in the shared engine remains authoritative if a writer wins this race.
        match match request {
            NamedCopy::File(options) => engine.execute(Mutation::CopyFile { source: source.clone(), target: candidate, options }, context.child()).await.map(|r| vec![r]),
            NamedCopy::Hardlink(expected_source,expected_parent) => engine.execute(Mutation::Hardlink {source:source.clone(),target:candidate,expected_source,expected_parent},context.child()).await.map(|r|vec![r]),
            NamedCopy::Link(options) => engine.execute(Mutation::CopySymlink { source: source.clone(), target: candidate, options }, context.child()).await.map(|r| vec![r]),
            NamedCopy::Tree(plan, options) => {
                let parent = options.expected_target_parent.ok_or_else(|| VfsError::InvalidInput("Идентичность назначения отсутствует.".into()))?;
                match engine.copy_tree(plan, candidate, parent, options, context.child()).await {
                    Ok(receipts) => Ok(receipts),
                    Err(failure) => { completed = failure.completed; Err(failure.error) },
                }
            },
        } {
            Err(OperationError::Backend(VfsError::Io { source, .. }))
                if completed.is_empty() && naming.keep_both && source.kind() == std::io::ErrorKind::AlreadyExists =>
            {
                continue;
            },
            result => return result,
        }
    }
    Err(VfsError::InvalidInput("Не найдено свободное имя среди первых 10 000 вариантов. Освободите имя или выберите другую папку.".into()).into())
    }.await;
    result.map_err(|error| hics_fm_ops::TreeCopyError { completed, error })
}

fn estimate_bytes(
    mut sizes: impl Iterator<Item = Option<u64>>,
    allocation_unit: u64,
) -> Option<u128> {
    if allocation_unit == 0 {
        return None;
    }
    let unit = u128::from(allocation_unit);
    sizes.try_fold(0_u128, |sum, size| {
        let size = u128::from(size?);
        sum.checked_add(size.div_ceil(unit) * unit)
    })
}
fn source_error(error: &VfsError) -> String {
    match error {VfsError::SourceChanged{..}=>"Исходный объект изменился или его идентичность не подтверждена. Обновите папку и выберите объект заново.".into(),_=>error.to_string()}
}
fn error_message(error: &OperationError) -> String {
    match error {
        OperationError::Backend(VfsError::Io { source, .. })
            if source.kind() == std::io::ErrorKind::AlreadyExists =>
        {
            "Цель уже существует. Объект не перезаписан.".into()
        },
        OperationError::Backend(VfsError::PermissionDenied { .. }) => {
            "Недостаточно прав для копирования.".into()
        },
        OperationError::Backend(VfsError::DestinationInsideSource { .. }) => {
            "Нельзя копировать папку в саму себя или в её вложенную папку. Выберите другое назначение.".into()
        },
        OperationError::Backend(VfsError::DestinationChanged { .. }) => {
            "Папка назначения изменилась. Задание остановлено; уже завершённые копии сохранены."
                .into()
        },
        OperationError::Backend(VfsError::SourceChanged { .. }) => {
            "Источник изменился. Обновите папку и повторите копирование.".into()
        },
        OperationError::Backend(VfsError::Cancelled) => {
            "Копирование отменено. Уже завершённые копии сохранены.".into()
        },
        _ => error.to_string(),
    }
}

#[cfg(test)]
#[path = "copy_job_tests.rs"]
mod tests;
