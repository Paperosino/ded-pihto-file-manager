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
use crate::transfer_estimate::{Estimate, TransferEstimate};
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
    time::{Duration, Instant},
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
                let parent = journal.parent().ok_or("Не найден каталог состояния приложения.")?;
                let Some(loaded) = crate::report_store::load(&parent.join("reports")).map_err(|e| e.to_string())? else { return Ok(None); };
                use std::os::unix::ffi::OsStrExt;
                let uri = Uri::from_absolute_bytes(loaded.path.as_os_str().as_bytes()).map_err(|e| e.to_string())?.to_string();
                let archive = Arc::new(loaded.report);
                let pages = Arc::new(crate::report_pages::ReportPages::new(archive.clone()));
                Ok(Some((archive, pages, loaded.summary, uri)))
            }).await.map_err(|e| e.to_string()).and_then(|result| result);
            let _ = qt.queue(move |mut job| {
                job.as_mut().set_restoring_report(false);
                if job.rust().serial != serial || *job.has_report() { return; }
                match result {
                    Ok(Some((archive, pages, summary, uri))) => {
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
                let parent = journal.parent().ok_or("Не найден каталог состояния приложения.")?;
                let saved = crate::report_store::save(&report, &parent.join("reports")).map_err(|error| error.to_string())?;
                use std::os::unix::ffi::OsStrExt;
                let uri = Uri::from_absolute_bytes(saved.path.as_os_str().as_bytes()).map_err(|error| error.to_string())?;
                Ok((uri.to_string(), saved.durability_warning))
            }).await.map_err(|error| error.to_string()).and_then(|result| result);
            let _ = qt.queue(move |mut job| {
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
    pub fn start(
        mut self: Pin<&mut Self>,
        sources: &QString,
        target: &QString,
        allow_low_space: bool,
        keep_both: bool,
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
        runtime.spawn(async move {
            let mut progress = move |state: &Report| {
                if updates.swap(true, Ordering::AcqRel) {
                    return;
                }
                let snapshot = state.encode(false);
                let updates = updates.clone();
                let _ = progress_qt.queue(move |mut job| {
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
            let pages = archive
                .as_ref()
                .map(|archive| Arc::new(crate::report_pages::ReportPages::new(archive.clone())));
            let _ = qt.queue(move |mut job| {
                if job.rust().serial != serial {
                    return;
                }
                if let Some(archive) = archive {
                    job.rust().page_cancellation.cancel();
                    job.as_mut().rust_mut().last_report = Some(archive);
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
    .map_err(|_| "Выберите абсолютный локальный каталог.")?;
    if target.local_bytes().split(|b| *b == b'/').any(|part| part == b"..") {
        return Err("Путь с «..» не поддерживается. Выберите каталог напрямую.".into());
    }
    Ok((uris, target))
}
#[derive(Default)]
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
    required_bytes: Option<u128>,
    available_bytes: Option<u128>,
    space_warning: String,
}
impl Report {
    fn failure(error: String) -> Self {
        Self { phase: 5, error, ..Self::default() }
    }
    fn encode(&self, rows: bool) -> String {
        self.snapshot_value(rows).to_string()
    }
    fn snapshot_value(&self, rows: bool) -> Value {
        json!({"currentIsTree":self.current_is_tree,"checkedSources":self.checked_sources,"pauseStatus":match self.pause { PauseStatus::Running=>"running",PauseStatus::Requested=>"requested",PauseStatus::Paused=>"paused" },"currentSpeedBps":self.estimate.speed_bps,"currentEtaSeconds":self.estimate.eta_seconds,"currentStalled":self.estimate.stalled,"currentBytes":self.transfer.logical_bytes.to_string(),"currentTotalBytes":self.transfer.total_bytes.map(|n|n.to_string()),"currentStage":match self.transfer.stage { CopyStage::Preparing=>"preparing",CopyStage::Data=>"data",CopyStage::Finalizing=>"finalizing" },"requiredBytes":self.required_bytes.map(|n|n.to_string()),"availableBytes":self.available_bytes.map(|n|n.to_string()),"spaceWarning":self.space_warning,"phase":self.phase,"total":self.total,"processed":self.processed,"copied":self.copied,"failed":self.failed,"warnings":self.warnings,"bytes":self.bytes.to_string(),"current":self.current,"error":self.error,"rows":if rows { self.rows.iter().take(200).map(|row| json!({"name":row["name"],"status":row["status"],"detail":row["detail"].as_str().unwrap_or_default().chars().take(512).collect::<String>()})).collect::<Vec<_>>() } else { Vec::new() },"truncated":self.processed>200})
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
    let period = Duration::from_millis(100);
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
    let target_identity = match preflight_step(
        &context,
        || backend.stat(&target, Follow::NoFollow, StatSync::Refresh, context.child()),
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
                report.error = "Не удалось подтвердить идентичность каталога назначения.".into();
                return report;
            },
        },
        Ok(_) => {
            report.phase = 5;
            report.error =
                "Цель должна быть существующим каталогом, а не ссылкой или файлом.".into();
            return report;
        },
        Err(VfsError::Cancelled | VfsError::Timeout) => {
            report.phase = 4;
            return report;
        },
        Err(error) => {
            report.phase = 5;
            report.error = format!("Каталог назначения недоступен: {error}");
            return report;
        },
    };
    let mut preflight = Vec::with_capacity(sources.len());
    let mut identities = BTreeMap::new();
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
            || backend.stat(source, Follow::NoFollow, StatSync::Refresh, context.child()),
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
                "Идентичность источника не зафиксирована. Обновите каталог и выберите объект заново.".into()
            ))?;
            if !metadata.local_identity.is_some_and(|actual| expected.matches_observation(actual)) {
                return Err(VfsError::SourceChanged { uri: source.clone() });
            }
            Ok(metadata)
        });
        if let Ok(metadata) = &metadata {
            if let Some(id) = metadata.local_identity {
                *identities
                    .entry((id.device_major, id.device_minor, id.inode))
                    .or_insert(0_usize) += 1;
            }
        }
        if let Ok(m) = &metadata {
            if m.kind == EntryKind::Directory {
                let planned = preflight_step(
                    &context,
                    || async {
                        plan_tree_ref(
                            backend,
                            source.clone(),
                            m.local_identity.ok_or_else(|| {
                                VfsError::InvalidInput("Идентичность папки недоступна.".into())
                            })?,
                            TreeLimits::default(),
                            context.child(),
                        )
                        .await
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
        if last.elapsed() >= Duration::from_millis(100) {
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
    // A full-data estimate is deliberately conservative for sparse files/reflinks.
    // It is neither a reservation nor a bound on metadata/quota usage.
    let mut max_name_bytes = 255;
    let space = preflight_step(
        &context,
        || backend.filesystem_space(&target, context.child()),
        &mut report,
        &mut last,
        progress,
    )
    .await;
    if context.check().is_err() {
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
            report.required_bytes = estimate_bytes(
                preflight
                    .iter()
                    .filter_map(|m| m.as_ref().ok())
                    .filter(|m| {
                        m.kind == EntryKind::File
                            && m.local_identity.is_some_and(|id| {
                                identities.get(&(id.device_major, id.device_minor, id.inode))
                                    == Some(&1)
                            })
                    })
                    .map(|m| m.size)
                    .chain(
                        trees
                            .values()
                            .flat_map(|plan| plan.entries.iter())
                            .filter(|n| n.entry.kind == EntryKind::File)
                            .map(|n| n.entry.size),
                    ),
                space.allocation_unit,
            );
            match report.required_bytes {
                Some(required) if required > space.available_bytes => report.space_warning = format!(
                    "Места может не хватить. Оценка данных при полном копировании: {required} байт. Доступно пользователю: {} байт. Разреженные файлы и reflink могут занять меньше; квоты и метаданные могут повлиять на результат. Продолжить?", space.available_bytes),
                None => report.space_warning = "Не удалось определить размеры всех файлов. Доступное место не гарантирует завершение копирования. Продолжить?".into(),
                _ => {},
            }
        },
        Err(error)
            if matches!(&error, VfsError::NotFound { .. } | VfsError::PermissionDenied { .. })
                || matches!(&error, VfsError::Io { source, .. } if source.kind() == std::io::ErrorKind::NotADirectory) =>
        {
            report.phase = 5;
            report.error = format!("Каталог назначения больше недоступен: {error}");
            return report;
        },
        Err(error) => {
            report.space_warning = format!(
                "Не удалось проверить свободное место: {error}. Продолжить без этой проверки?"
            )
        },
    }
    if preflight_step(&context, || async { Ok(()) }, &mut report, &mut last, progress)
        .await
        .is_err()
    {
        report.phase = 4;
        return report;
    }
    if !report.space_warning.is_empty() && !batch.allow_low_space {
        report.phase = 6;
        report.current.clear();
        return report;
    }
    report.phase = 2;
    report.current = sources.first().map(|source| source.uri.to_string()).unwrap_or_default();
    progress(&report);
    last = Instant::now();
    for (captured, metadata) in sources.into_iter().zip(preflight) {
        let source = captured.uri;
        if context.check().is_err() {
            report.phase = 4;
            break;
        }
        report.current = source.to_string();
        report.transfer = CopyProgressSnapshot::default();
        report.estimate = Estimate::default();
        report.pause = PauseStatus::Running;
        if last.elapsed() >= Duration::from_millis(100) {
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
        if metadata.kind == EntryKind::File
            && metadata.local_identity.is_some_and(|id| {
                identities.get(&(id.device_major, id.device_minor, id.inode)).copied().unwrap_or(0)
                    > 1
            })
        {
            report.failed += 1;
            report.item(
                &source,
                "error",
                "Копирование группы жёстких ссылок пока недоступно.".into(),
            );
            continue;
        }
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
        let mut copy_context = context.child();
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
            let period = Duration::from_millis(100);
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
                report.copied += 1;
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
#[derive(Clone, Copy)]
enum NamedCopy<'a> {
    File(CopyFileOptions),
    Link(SymlinkCopyOptions),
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
    Err(VfsError::InvalidInput("Не найдено свободное имя среди первых 10 000 вариантов. Освободите имя или выберите другой каталог.".into()).into())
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
    match error {VfsError::SourceChanged{..}=>"Исходный объект изменился или его идентичность не подтверждена. Обновите каталог и выберите объект заново.".into(),_=>error.to_string()}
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
            "Нельзя копировать папку в саму себя или в её вложенный каталог. Выберите другое назначение.".into()
        },
        OperationError::Backend(VfsError::DestinationChanged { .. }) => {
            "Каталог назначения изменился. Задание остановлено; уже завершённые копии сохранены."
                .into()
        },
        OperationError::Backend(VfsError::SourceChanged { .. }) => {
            "Источник изменился. Обновите каталог и повторите копирование.".into()
        },
        OperationError::Backend(VfsError::Cancelled) => {
            "Копирование отменено. Уже завершённые копии сохранены.".into()
        },
        _ => error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        error::Error,
        os::unix::{ffi::OsStrExt, fs::PermissionsExt},
        path::Path,
    };
    struct SpaceProbe(Option<hics_fm_vfs::FilesystemSpace>, Option<std::io::ErrorKind>);
    impl VfsBackend for SpaceProbe {
        fn filesystem_space(
            &self,
            _: &Uri,
            _: OpContext,
        ) -> Pin<
            Box<
                dyn std::future::Future<Output = Result<hics_fm_vfs::FilesystemSpace, VfsError>>
                    + Send,
            >,
        > {
            let result = match self.1 {
                Some(kind) => Err(VfsError::Io { source: std::io::Error::from(kind), uri: None }),
                None => {
                    self.0.ok_or(VfsError::Unsupported { op: "filesystem_space", scheme: "test" })
                },
            };
            Box::pin(async move { result })
        }
        fn stat(
            &self,
            uri: &Uri,
            follow: Follow,
            sync: StatSync,
            context: OpContext,
        ) -> Pin<
            Box<dyn std::future::Future<Output = Result<hics_fm_vfs::StatxLike, VfsError>> + Send>,
        > {
            LocalBackend.stat(uri, follow, sync, context)
        }
        fn list(
            &self,
            uri: &Uri,
            options: hics_fm_vfs::ListOptions,
            context: OpContext,
        ) -> Result<hics_fm_vfs::DirStream, VfsError> {
            LocalBackend.list(uri, options, context)
        }
    }
    #[tokio::test]
    async fn destination_replacement_stops_remaining_batch() -> Result<(), Box<dyn Error>> {
        let temp = tempfile::tempdir()?;
        let target = temp.path().join("target");
        let saved = temp.path().join("saved");
        std::fs::create_dir(&target)?;
        let mut uris = Vec::new();
        for name in ["one", "two", "three"] {
            let source = temp.path().join(name);
            std::fs::write(&source, name)?;
            uris.push(uri(&source)?);
        }
        let captured = capture_sources(uris).await;
        let engine = engine(temp.path()).await?;
        let mut replaced = false;
        let mut replacement_result = Ok(());
        let report = run_batch(
            &engine,
            &LocalBackend,
            captured,
            uri(&target)?,
            OpContext::new(DirGeneration(1)),
            BatchOptions::default(),
            &mut |report| {
                if report.phase == 2 && !replaced {
                    replacement_result = std::fs::rename(&target, &saved)
                        .and_then(|()| std::fs::create_dir(&target));
                    replaced = true;
                }
            },
        )
        .await;
        replacement_result?;
        assert!(replaced);
        assert_eq!((report.phase, report.processed, report.failed, report.copied), (5, 1, 1, 0));
        assert!(report.error.contains("Каталог назначения изменился"));
        assert!(engine.recovery_report().await?.pending.is_empty());
        let records = std::fs::read_to_string(temp.path().join("state/undo.jsonl"))?;
        let records: Vec<Value> =
            records.lines().map(serde_json::from_str).collect::<Result<_, _>>()?;
        assert_eq!(records.len(), 2);
        assert_eq!(records[0]["k"], "op.begin");
        assert_eq!(records[1]["k"], "op.abort");
        assert_eq!(std::fs::read_dir(&target)?.count(), 0);
        assert_eq!(std::fs::read_dir(&saved)?.count(), 0);
        for name in ["one", "two", "three"] {
            assert_eq!(std::fs::read(temp.path().join(name))?, name.as_bytes());
        }
        Ok(())
    }
    #[tokio::test]
    async fn paused_batch_waits_before_begin_and_can_resume_or_cancel() -> Result<(), Box<dyn Error>>
    {
        for cancel in [false, true] {
            let temp = tempfile::tempdir()?;
            let source = temp.path().join("source");
            let target = temp.path().join("target");
            std::fs::write(&source, b"data")?;
            std::fs::create_dir(&target)?;
            let engine = engine(temp.path()).await?;
            let mut context = OpContext::new(DirGeneration(1));
            let pause = Arc::new(CopyPause::default());
            context.copy_pause = Some(pause.clone());
            let cancellation = context.cancellation.clone();
            let mut requested = false;
            let mut acknowledged = false;
            let report = tokio::time::timeout(
                Duration::from_secs(3),
                run_batch(
                    &engine,
                    &LocalBackend,
                    capture_sources(vec![uri(&source)?]).await,
                    uri(&target)?,
                    context,
                    BatchOptions::default(),
                    &mut |report| {
                        if report.phase == 2 && !requested {
                            requested = true;
                            pause.request(true);
                        }
                        if report.pause == PauseStatus::Paused {
                            acknowledged = true;
                            assert!(!target.join("source").exists());
                            assert!(report.estimate.speed_bps.is_none());
                            if cancel {
                                cancellation.cancel();
                            } else {
                                pause.request(false);
                            }
                        }
                    },
                ),
            )
            .await?;
            assert!(requested && acknowledged);
            assert_eq!(report.pause, PauseStatus::Running);
            assert_eq!(std::fs::read(&source)?, b"data");
            let records = std::fs::read_to_string(temp.path().join("state/undo.jsonl"))?;
            if cancel {
                assert_eq!(report.phase, 4);
                assert!(records.is_empty());
                assert!(!target.join("source").exists());
            } else {
                assert_eq!((report.phase, report.copied), (3, 1));
                assert_eq!(records.lines().count(), 3);
                assert_eq!(std::fs::read(target.join("source"))?, b"data");
            }
            assert!(engine.recovery_report().await?.pending.is_empty());
        }
        Ok(())
    }
    #[test]
    fn complete_archive_keeps_all_raw_uris_and_details_beyond_preview_limit()
    -> Result<(), Box<dyn Error>> {
        let mut report = Report { phase: 4, total: 501, failed: 500, ..Report::default() };
        let detail = "Подробная причина\n".repeat(100);
        let mut requested = Vec::new();
        for i in 0..500 {
            let mut path = format!("/source/{i}-").into_bytes();
            path.extend_from_slice(b"\xff\n");
            let source = Uri::from_absolute_bytes(&path)?;
            requested.push(Value::String(source.to_string()));
            report.item(&source, "error", detail.clone());
        }
        requested.push(Value::String("file:///source/not-processed".into()));
        let preview = report.snapshot_value(true);
        assert_eq!(preview["rows"].as_array().ok_or("preview")?.len(), 200);
        assert_eq!(preview["rows"][0]["detail"].as_str().ok_or("detail")?.chars().count(), 512);
        assert_eq!(preview["truncated"], true);
        let archive = archive_report(report, requested, "/target".into());
        assert_eq!(archive["results"].as_array().ok_or("results")?.len(), 500);
        assert_eq!(archive["results"][499]["detail"], detail);
        assert_eq!(archive["results"][499]["uri"], "file:///source/499-%FF%0A");
        assert_eq!(archive["resultsComplete"], true);
        assert_eq!(archive["summary"]["unprocessed"], 1);
        assert_eq!(archive["summary"]["previewTruncated"], true);
        assert!(archive["summary"].get("rows").is_none());
        Ok(())
    }
    struct PreflightGate {
        blocked: Uri,
        calls: Arc<std::sync::Mutex<Vec<Uri>>>,
        active: Arc<AtomicBool>,
        release: Arc<tokio::sync::Notify>,
        space_calls: Arc<std::sync::atomic::AtomicUsize>,
    }
    impl VfsBackend for PreflightGate {
        fn list(
            &self,
            uri: &Uri,
            options: hics_fm_vfs::ListOptions,
            context: OpContext,
        ) -> Result<hics_fm_vfs::DirStream, VfsError> {
            LocalBackend.list(uri, options, context)
        }
        fn stat(
            &self,
            uri: &Uri,
            follow: Follow,
            sync: StatSync,
            context: OpContext,
        ) -> Pin<
            Box<dyn std::future::Future<Output = Result<hics_fm_vfs::StatxLike, VfsError>> + Send>,
        > {
            self.calls.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(uri.clone());
            if uri != &self.blocked {
                return LocalBackend.stat(uri, follow, sync, context);
            }
            self.active.store(true, Ordering::SeqCst);
            let active = self.active.clone();
            let release = self.release.clone();
            let uri = uri.clone();
            Box::pin(async move {
                // Deliberately do not consume a pause inside an already issued stat request.
                release.notified().await;
                let result = LocalBackend.stat(&uri, follow, sync, context).await;
                active.store(false, Ordering::SeqCst);
                result
            })
        }
        fn filesystem_space(
            &self,
            uri: &Uri,
            context: OpContext,
        ) -> Pin<
            Box<
                dyn std::future::Future<Output = Result<hics_fm_vfs::FilesystemSpace, VfsError>>
                    + Send,
            >,
        > {
            self.space_calls.fetch_add(1, Ordering::SeqCst);
            LocalBackend.filesystem_space(uri, context)
        }
    }
    #[tokio::test]
    async fn preflight_pause_finishes_inflight_stat_but_does_not_construct_next_request()
    -> Result<(), Box<dyn Error>> {
        for cancel in [false, true] {
            let temp = tempfile::tempdir()?;
            let a = temp.path().join("a");
            let b = temp.path().join("b");
            let target = temp.path().join("target");
            std::fs::write(&a, b"a")?;
            std::fs::write(&b, b"b")?;
            std::fs::create_dir(&target)?;
            let captured = capture_sources(vec![uri(&a)?, uri(&b)?]).await;
            let backend = PreflightGate {
                blocked: uri(&a)?,
                calls: Arc::default(),
                active: Arc::default(),
                release: Arc::default(),
                space_calls: Arc::default(),
            };
            let pause = Arc::new(CopyPause::default());
            let mut context = OpContext::new(DirGeneration(1));
            context.copy_pause = Some(pause.clone());
            let cancellation = context.cancellation.clone();
            let engine = engine(temp.path()).await?;
            let mut requested = false;
            let mut acknowledged = false;
            let report = tokio::time::timeout(
                Duration::from_secs(3),
                run_batch(
                    &engine,
                    &backend,
                    captured,
                    uri(&target)?,
                    context,
                    BatchOptions::default(),
                    &mut |report| {
                        if report.phase == 1 && backend.active.load(Ordering::SeqCst) && !requested
                        {
                            requested = true;
                            pause.request(true);
                            assert_eq!(pause.status(), PauseStatus::Requested);
                            assert_eq!(report.checked_sources, 0);
                            backend.release.notify_one();
                        }
                        if report.phase == 1 && report.pause == PauseStatus::Paused {
                            acknowledged = true;
                            assert_eq!(report.checked_sources, 1);
                            assert!(!backend.active.load(Ordering::SeqCst));
                            assert_eq!(
                                backend
                                    .calls
                                    .lock()
                                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                                    .len(),
                                2
                            ); // target and a; b has not even been constructed.
                            assert_eq!(backend.space_calls.load(Ordering::SeqCst), 0);
                            if cancel {
                                cancellation.cancel();
                            } else {
                                pause.request(false);
                            }
                        }
                    },
                ),
            )
            .await?;
            assert!(requested && acknowledged);
            assert_eq!(report.pause, PauseStatus::Running);
            let journal = std::fs::read_to_string(temp.path().join("state/undo.jsonl"))?;
            if cancel {
                assert_eq!((report.phase, report.checked_sources, report.copied), (4, 1, 0));
                assert!(journal.is_empty());
                assert_eq!(std::fs::read_dir(&target)?.count(), 0);
            } else {
                assert_eq!((report.phase, report.checked_sources, report.copied), (3, 2, 2));
                assert_eq!(backend.space_calls.load(Ordering::SeqCst), 1);
                assert_eq!(std::fs::read(target.join("a"))?, b"a");
                assert_eq!(std::fs::read(target.join("b"))?, b"b");
                assert_eq!(journal.lines().count(), 6);
            }
            assert_eq!(std::fs::read(&a)?, b"a");
            assert_eq!(std::fs::read(&b)?, b"b");
        }
        Ok(())
    }
    #[tokio::test]
    async fn preflight_pause_before_target_can_cancel_without_issuing_any_request()
    -> Result<(), Box<dyn Error>> {
        let temp = tempfile::tempdir()?;
        let a = temp.path().join("a");
        let target = temp.path().join("target");
        std::fs::write(&a, b"a")?;
        std::fs::create_dir(&target)?;
        let captured = capture_sources(vec![uri(&a)?]).await;
        let backend = PreflightGate {
            blocked: uri(&a)?,
            calls: Arc::default(),
            active: Arc::default(),
            release: Arc::default(),
            space_calls: Arc::default(),
        };
        let pause = Arc::new(CopyPause::default());
        pause.request(true);
        let mut context = OpContext::new(DirGeneration(1));
        context.copy_pause = Some(pause);
        let cancellation = context.cancellation.clone();
        let engine = engine(temp.path()).await?;
        let mut acknowledged = false;
        let report = tokio::time::timeout(
            Duration::from_secs(3),
            run_batch(
                &engine,
                &backend,
                captured,
                uri(&target)?,
                context,
                BatchOptions::default(),
                &mut |report| {
                    if report.pause == PauseStatus::Paused {
                        acknowledged = true;
                        assert!(
                            backend
                                .calls
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner)
                                .is_empty()
                        );
                        cancellation.cancel();
                    }
                },
            ),
        )
        .await?;
        assert!(acknowledged);
        assert_eq!((report.phase, report.checked_sources, report.processed), (4, 0, 0));
        assert!(std::fs::read_to_string(temp.path().join("state/undo.jsonl"))?.is_empty());
        Ok(())
    }
    struct TransferGate {
        data: Arc<tokio::sync::Notify>,
        finalizing: Arc<tokio::sync::Notify>,
    }
    impl VfsBackend for TransferGate {
        fn list(
            &self,
            uri: &Uri,
            options: hics_fm_vfs::ListOptions,
            context: OpContext,
        ) -> Result<hics_fm_vfs::DirStream, VfsError> {
            LocalBackend.list(uri, options, context)
        }
        fn stat(
            &self,
            uri: &Uri,
            follow: Follow,
            sync: StatSync,
            context: OpContext,
        ) -> Pin<
            Box<dyn std::future::Future<Output = Result<hics_fm_vfs::StatxLike, VfsError>> + Send>,
        > {
            LocalBackend.stat(uri, follow, sync, context)
        }
        fn copy_file(
            &self,
            from: &Uri,
            to: &Uri,
            options: CopyFileOptions,
            context: OpContext,
        ) -> Pin<
            Box<
                dyn std::future::Future<Output = Result<hics_fm_vfs::CopyReceipt, VfsError>> + Send,
            >,
        > {
            let from = from.clone();
            let to = to.clone();
            let data = self.data.clone();
            let finalizing = self.finalizing.clone();
            Box::pin(async move {
                let progress = context
                    .copy_progress
                    .as_ref()
                    .ok_or_else(|| VfsError::InvalidInput("missing copy observer".into()))?;
                progress.begin(5);
                progress.advance_to(2);
                tokio::select! { _ = data.notified() => {}, _ = context.cancellation.cancelled() => return Err(VfsError::Cancelled) }
                progress.finalizing();
                tokio::select! { _ = finalizing.notified() => {}, _ = context.cancellation.cancelled() => return Err(VfsError::Cancelled) }
                LocalBackend.copy_file(&from, &to, options, context).await
            })
        }
    }
    #[tokio::test]
    async fn active_transfer_reports_data_and_finalization_before_commit()
    -> Result<(), Box<dyn Error>> {
        let temp = tempfile::tempdir()?;
        let source = temp.path().join("source");
        let target = temp.path().join("target");
        std::fs::write(&source, b"large")?;
        std::fs::create_dir(&target)?;
        let gate = Arc::new(TransferGate {
            data: Arc::new(tokio::sync::Notify::new()),
            finalizing: Arc::new(tokio::sync::Notify::new()),
        });
        let engine = OperationEngine::open(
            temp.path().join("state/undo.jsonl"),
            gate.clone(),
            hics_fm_ops::Limits::default(),
        )
        .await?;
        let mut observations = Vec::new();
        let report = tokio::time::timeout(
            Duration::from_secs(3),
            run_batch(
                &engine,
                &LocalBackend,
                capture_sources(vec![uri(&source)?]).await,
                uri(&target)?,
                OpContext::new(DirGeneration(1)),
                BatchOptions::default(),
                &mut |report| {
                    if report.transfer.total_bytes.is_some() {
                        assert_eq!(report.copied, 0);
                        assert!(!target.join("source").exists());
                        observations.push((Instant::now(), report.transfer));
                        match report.transfer.stage {
                            CopyStage::Data => gate.data.notify_one(),
                            CopyStage::Finalizing => gate.finalizing.notify_one(),
                            CopyStage::Preparing => {},
                        }
                    }
                },
            ),
        )
        .await?;
        assert_eq!((report.phase, report.copied, report.failed), (3, 1, 0));
        assert_eq!(observations.len(), 2);
        assert_eq!(observations[0].1.logical_bytes, 2);
        assert_eq!(observations[1].1.stage, CopyStage::Finalizing);
        assert!(observations[1].0.duration_since(observations[0].0) >= Duration::from_millis(100));
        assert_eq!(std::fs::read(target.join("source"))?, b"large");
        let encoded: Value = serde_json::from_str(&report.encode(true))?;
        assert_eq!(encoded["currentBytes"], "5");
        assert_eq!(encoded["currentTotalBytes"], "5");
        assert!(engine.recovery_report().await?.pending.is_empty());
        Ok(())
    }
    struct CancelSourceStat {
        source: Uri,
        cancel: CancellationToken,
    }
    impl VfsBackend for CancelSourceStat {
        fn list(
            &self,
            uri: &Uri,
            options: hics_fm_vfs::ListOptions,
            context: OpContext,
        ) -> Result<hics_fm_vfs::DirStream, VfsError> {
            LocalBackend.list(uri, options, context)
        }
        fn stat(
            &self,
            uri: &Uri,
            follow: Follow,
            sync: StatSync,
            context: OpContext,
        ) -> Pin<
            Box<dyn std::future::Future<Output = Result<hics_fm_vfs::StatxLike, VfsError>> + Send>,
        > {
            if uri == &self.source {
                self.cancel.cancel();
                Box::pin(async { Err(VfsError::Cancelled) })
            } else {
                LocalBackend.stat(uri, follow, sync, context)
            }
        }
    }
    #[tokio::test]
    async fn cancellation_during_last_preflight_is_not_relabelled_as_invalid_selection()
    -> Result<(), Box<dyn Error>> {
        let temp = tempfile::tempdir()?;
        let source = temp.path().join("source");
        let target = temp.path().join("target");
        std::fs::create_dir(&target)?;
        std::fs::write(&source, b"contents")?;
        let captured = capture_sources(vec![uri(&source)?]).await;
        let engine = engine(temp.path()).await?;
        let context = OpContext::new(DirGeneration(1));
        let backend =
            CancelSourceStat { source: uri(&source)?, cancel: context.cancellation.clone() };
        let report = run_batch(
            &engine,
            &backend,
            captured,
            uri(&target)?,
            context,
            BatchOptions::default(),
            &mut |_| {},
        )
        .await;
        assert_eq!((report.phase, report.processed, report.failed, report.copied), (4, 0, 0, 0));
        assert!(report.rows.is_empty());
        assert_eq!(std::fs::read_dir(&target)?.count(), 0);
        assert!(std::fs::read(temp.path().join("state/undo.jsonl"))?.is_empty());
        Ok(())
    }
    #[test]
    fn allocation_estimate_preserves_large_integer_precision_and_unknown_sizes() {
        assert_eq!(estimate_bytes([Some(0), Some(1), Some(4097)].into_iter(), 4096), Some(12_288));
        assert_eq!(
            estimate_bytes([Some(u64::MAX), Some(u64::MAX)].into_iter(), 4096),
            Some(2_u128 << 64)
        );
        assert_eq!(estimate_bytes([None].into_iter(), 4096), None);
        assert_eq!(estimate_bytes([Some(1)].into_iter(), 0), None);
    }
    #[tokio::test]
    async fn space_confirmation_precedes_mutations_and_read_only_cannot_be_overridden()
    -> Result<(), Box<dyn Error>> {
        use hics_fm_vfs::FilesystemSpace;
        let temp = tempfile::tempdir()?;
        let target = temp.path().join("target");
        std::fs::create_dir(&target)?;
        let source = temp.path().join("source");
        std::fs::write(&source, b"contents")?;
        let engine = engine(temp.path()).await?;
        let low = FilesystemSpace {
            available_bytes: 0,
            total_bytes: 4096,
            allocation_unit: 4096,
            read_only: false,
            max_name_bytes: Some(255),
        };
        for (space, allow, phase) in [
            (Some(low), false, 6),
            (None, false, 6),
            (Some(FilesystemSpace { read_only: true, ..low }), true, 5),
        ] {
            let report = run_batch(
                &engine,
                &SpaceProbe(space, None),
                capture_sources(vec![uri(&source)?]).await,
                uri(&target)?,
                OpContext::new(DirGeneration(1)),
                BatchOptions { allow_low_space: allow, ..BatchOptions::default() },
                &mut |_| {},
            )
            .await;
            assert_eq!((report.phase, report.processed, report.copied), (phase, 0, 0));
            assert_eq!(std::fs::read_dir(&target)?.count(), 0);
            assert_eq!(std::fs::metadata(temp.path().join("state/undo.jsonl"))?.len(), 0);
            if space == Some(low) {
                assert_eq!((report.required_bytes, report.available_bytes), (Some(4096), Some(0)));
                let encoded: Value = serde_json::from_str(&report.encode(true))?;
                assert_eq!(encoded["availableBytes"], "0");
                assert!(report.space_warning.contains("4096"));
            }
        }
        {
            let report = run_batch(
                &engine,
                &SpaceProbe(None, Some(std::io::ErrorKind::NotADirectory)),
                capture_sources(vec![uri(&source)?]).await,
                uri(&target)?,
                OpContext::new(DirGeneration(2)),
                BatchOptions { allow_low_space: true, ..BatchOptions::default() },
                &mut |_| {},
            )
            .await;
            assert_eq!((report.phase, report.processed), (5, 0));
            assert_eq!(std::fs::metadata(temp.path().join("state/undo.jsonl"))?.len(), 0);
            assert_eq!(std::fs::read_dir(&target)?.count(), 0);
        }
        let report = run_batch(
            &engine,
            &SpaceProbe(Some(low), None),
            capture_sources(vec![uri(&source)?]).await,
            uri(&target)?,
            OpContext::new(DirGeneration(2)),
            BatchOptions { allow_low_space: true, ..BatchOptions::default() },
            &mut |_| {},
        )
        .await;
        assert_eq!((report.phase, report.copied), (3, 1));
        assert_eq!(std::fs::read(target.join("source"))?, b"contents");
        assert_eq!(std::fs::read(&source)?, b"contents");
        Ok(())
    }
    fn uri(path: &Path) -> Result<Uri, Box<dyn Error>> {
        Ok(Uri::from_absolute_bytes(path.as_os_str().as_bytes())?)
    }
    async fn engine(path: &Path) -> Result<OperationEngine, Box<dyn Error>> {
        Ok(OperationEngine::open(
            path.join("state/undo.jsonl"),
            Arc::new(LocalBackend),
            hics_fm_ops::Limits::default(),
        )
        .await?)
    }
    #[tokio::test]
    async fn keep_both_preserves_raw_names_and_occupied_symlink_and_directory()
    -> Result<(), Box<dyn Error>> {
        let temp = tempfile::tempdir()?;
        let target = temp.path().join("target");
        std::fs::create_dir(&target)?;
        let raw = EntryName::new(b"raw-\xff\n.txt".to_vec())?;
        let source = temp.path().join(std::ffi::OsStr::from_bytes(raw.as_bytes()));
        std::fs::write(&source, b"source data")?;
        let original = target.join(std::ffi::OsStr::from_bytes(raw.as_bytes()));
        std::fs::write(&original, b"original target")?;
        let outside = temp.path().join("outside");
        std::fs::write(&outside, b"outside data")?;
        let second = target
            .join(std::ffi::OsStr::from_bytes(raw.numbered(2, 255).ok_or("second")?.as_bytes()));
        std::os::unix::fs::symlink(&outside, &second)?;
        let third = target
            .join(std::ffi::OsStr::from_bytes(raw.numbered(3, 255).ok_or("third")?.as_bytes()));
        std::fs::create_dir(&third)?;
        let engine = engine(temp.path()).await?;
        let report = run_batch(
            &engine,
            &LocalBackend,
            capture_sources(vec![uri(&source)?]).await,
            uri(&target)?,
            OpContext::new(DirGeneration(1)),
            BatchOptions { keep_both: true, ..BatchOptions::default() },
            &mut |_| {},
        )
        .await;
        assert_eq!((report.phase, report.copied, report.failed), (3, 1, 0));
        assert!(report.rows[0]["detail"].as_str().ok_or("detail")?.contains(" (4).txt"));
        let fourth = target
            .join(std::ffi::OsStr::from_bytes(raw.numbered(4, 255).ok_or("fourth")?.as_bytes()));
        assert_eq!(std::fs::read(&fourth)?, b"source data");
        assert_eq!(std::fs::read(&original)?, b"original target");
        assert_eq!(std::fs::read(&outside)?, b"outside data");
        assert_eq!(std::fs::read_link(&second)?, outside);
        assert!(third.is_dir());
        assert_eq!(std::fs::read(&source)?, b"source data");
        let records = std::fs::read_to_string(temp.path().join("state/undo.jsonl"))?;
        let records: Vec<Value> =
            records.lines().map(serde_json::from_str).collect::<Result<_, _>>()?;
        assert_eq!(records.len(), 3); // stat probes of occupied names create no fake operations.
        assert_eq!(records[0]["target"], uri(&fourth)?.as_str());
        assert_eq!(report.rows[0]["targetUri"], uri(&fourth)?.as_str());
        assert_eq!(report.rows[0]["operationId"], records[0]["op"]);
        Ok(())
    }
    struct RacingTarget {
        target: Uri,
        once: Arc<AtomicBool>,
    }
    impl VfsBackend for RacingTarget {
        fn stat(
            &self,
            uri: &Uri,
            follow: Follow,
            sync: StatSync,
            context: OpContext,
        ) -> Pin<
            Box<dyn std::future::Future<Output = Result<hics_fm_vfs::StatxLike, VfsError>> + Send>,
        > {
            let uri = uri.clone();
            let target = self.target.clone();
            let once = self.once.clone();
            Box::pin(async move {
                let result = LocalBackend.stat(&uri, follow, sync, context).await;
                if uri == target
                    && matches!(&result, Err(VfsError::NotFound { .. }))
                    && once.swap(false, Ordering::AcqRel)
                {
                    // Deterministically occupy the probed name before the real engine publishes.
                    std::fs::write(
                        std::ffi::OsStr::from_bytes(target.local_bytes()),
                        b"racing writer",
                    )
                    .map_err(|error| VfsError::from_io(error, &target))?;
                }
                result
            })
        }
        fn list(
            &self,
            uri: &Uri,
            options: hics_fm_vfs::ListOptions,
            context: OpContext,
        ) -> Result<hics_fm_vfs::DirStream, VfsError> {
            LocalBackend.list(uri, options, context)
        }
    }
    #[tokio::test]
    async fn occupied_after_probe_is_not_overwritten_and_retry_is_journaled()
    -> Result<(), Box<dyn Error>> {
        let temp = tempfile::tempdir()?;
        let source = temp.path().join("source.txt");
        std::fs::write(&source, b"our data")?;
        let target = temp.path().join("target.txt");
        let engine = engine(temp.path()).await?;
        let backend = RacingTarget { target: uri(&target)?, once: Arc::new(AtomicBool::new(true)) };
        let mut options = CopyFileOptions::private_data();
        options.strict_durability = true;
        options.expected_source = LocalBackend
            .stat(
                &uri(&source)?,
                Follow::NoFollow,
                StatSync::Refresh,
                OpContext::new(DirGeneration(1)),
            )
            .await?
            .local_identity;
        let result = copy_with_policy(
            &engine,
            &backend,
            uri(&source)?,
            uri(&target)?,
            options,
            ConflictNaming { keep_both: true, max_name_bytes: 255 },
            OpContext::new(DirGeneration(2)),
        )
        .await?;
        assert_eq!(result.target, uri(&temp.path().join("target (2).txt"))?);
        assert_eq!(std::fs::read(&target)?, b"racing writer");
        assert_eq!(std::fs::read(temp.path().join("target (2).txt"))?, b"our data");
        assert_eq!(std::fs::read(&source)?, b"our data");
        let records = std::fs::read_to_string(temp.path().join("state/undo.jsonl"))?;
        let records: Vec<Value> =
            records.lines().map(serde_json::from_str).collect::<Result<_, _>>()?;
        assert_eq!(records.iter().filter(|r| r["k"] == "op.abort").count(), 1);
        assert_eq!(records.iter().filter(|r| r["k"] == "op.commit").count(), 1);
        assert!(engine.drain(Duration::from_secs(2)).await);
        drop(engine);
        assert!(
            hics_fm_ops::inspect_recovery_file(
                &temp.path().join("state/undo.jsonl"),
                hics_fm_ops::Limits::default()
            )?
            .pending
            .is_empty()
        );
        Ok(())
    }
    #[tokio::test]
    async fn copy_batch_preserves_data_and_reports_conflict_and_unsupported_entries()
    -> Result<(), Box<dyn Error>> {
        let temp = tempfile::tempdir()?;
        let source = temp.path().join("source");
        let target = temp.path().join("target");
        std::fs::create_dir(&source)?;
        std::fs::create_dir(&target)?;
        std::fs::write(source.join("a"), b"contents")?;
        std::fs::set_permissions(source.join("a"), std::fs::Permissions::from_mode(0o640))?;
        std::fs::write(source.join("conflict"), b"new")?;
        std::fs::write(target.join("conflict"), b"original")?;
        std::fs::create_dir(source.join("directory"))?;
        let raw = source.join(std::ffi::OsStr::from_bytes(b"raw-\xff\n"));
        std::fs::write(&raw, b"raw bytes")?;
        let sources = vec![
            uri(&source.join("a"))?,
            uri(&source.join("conflict"))?,
            uri(&source.join("directory"))?,
            uri(&raw)?,
        ];
        let engine = engine(temp.path()).await?;
        let report = run_batch(
            &engine,
            &LocalBackend,
            capture_sources(sources).await,
            uri(&target)?,
            OpContext::new(DirGeneration(1)),
            BatchOptions::default(),
            &mut |_| {},
        )
        .await;
        assert_eq!((report.phase, report.processed, report.copied, report.failed), (3, 4, 3, 1));
        assert_eq!(std::fs::read(target.join("a"))?, b"contents");
        assert_eq!(std::fs::read(target.join("conflict"))?, b"original");
        assert_eq!(std::fs::read(target.join(raw.file_name().ok_or("raw name")?))?, b"raw bytes");
        assert_eq!(std::fs::metadata(target.join("a"))?.permissions().mode() & 0o777, 0o640);
        assert!(target.join("directory").is_dir());
        assert_eq!(std::fs::read(source.join("conflict"))?, b"new");
        assert!(engine.drain(Duration::from_secs(2)).await);
        drop(engine);
        let journal = std::fs::read_to_string(temp.path().join("state/undo.jsonl"))?;
        let events: Vec<Value> =
            journal.lines().map(serde_json::from_str).collect::<Result<_, _>>()?;
        assert_eq!(events.iter().filter(|e| e["k"] == "op.commit").count(), 4);
        assert!(
            hics_fm_ops::inspect_recovery_file(
                &temp.path().join("state/undo.jsonl"),
                hics_fm_ops::Limits::default()
            )?
            .pending
            .is_empty()
        );
        Ok(())
    }
    #[tokio::test]
    async fn hardlink_groups_and_cancellation_do_not_publish_unintended_copies()
    -> Result<(), Box<dyn Error>> {
        let temp = tempfile::tempdir()?;
        let target = temp.path().join("target");
        std::fs::create_dir(&target)?;
        let a = temp.path().join("a");
        let b = temp.path().join("b");
        std::fs::write(&a, b"hardlink")?;
        std::fs::hard_link(&a, &b)?;
        let engine = engine(temp.path()).await?;
        let report = run_batch(
            &engine,
            &LocalBackend,
            capture_sources(vec![uri(&a)?, uri(&b)?]).await,
            uri(&target)?,
            OpContext::new(DirGeneration(1)),
            BatchOptions::default(),
            &mut |_| {},
        )
        .await;
        assert_eq!((report.copied, report.failed), (0, 2));
        assert_eq!(std::fs::read_dir(&target)?.count(), 0);
        let context = OpContext::new(DirGeneration(2));
        let cancel = context.cancellation.clone();
        let report = run_batch(
            &engine,
            &LocalBackend,
            capture_sources(vec![uri(&a)?]).await,
            uri(&target)?,
            context,
            BatchOptions::default(),
            &mut |report| {
                if report.phase == 2 {
                    cancel.cancel();
                }
            },
        )
        .await;
        assert_eq!((report.phase, report.copied), (4, 0));
        assert!(!target.join("a").exists());
        Ok(())
    }
    async fn capture_sources(uris: Vec<Uri>) -> Vec<Source> {
        let mut sources = Vec::new();
        for uri in uris {
            let expected = LocalBackend
                .stat(&uri, Follow::NoFollow, StatSync::Refresh, OpContext::new(DirGeneration(1)))
                .await
                .ok()
                .and_then(|metadata| metadata.local_identity);
            sources.push(Source { uri, expected });
        }
        sources
    }
    #[test]
    fn request_bounds_and_raw_uris_are_validated_before_mutation() -> Result<(), Box<dyn Error>> {
        let (sources, target) = parse_request(
            "[{\"uri\":\"file:///raw-%FF%0A\",\"identity\":null},{\"uri\":\"file:///raw-%FF%0A\",\"identity\":null}]",
            "/destination",
        )?;
        assert_eq!(sources.len(), 1);
        assert_eq!(sources[0].uri.local_bytes(), b"/raw-\xff\n");
        assert_eq!(target.local_bytes(), b"/destination");
        for (list, target) in [
            ("[]", "/dest"),
            ("{}", "/dest"),
            ("[{\"uri\":\"file:///../a\",\"identity\":null}]", "/dest"),
            ("[{\"uri\":\"file:///a\",\"identity\":null}]", "relative"),
            ("[{\"uri\":\"file:///a\",\"identity\":null}]", "/a/../dest"),
        ] {
            assert!(parse_request(list, target).is_err());
        }
        assert!(parse_request(&"x".repeat(4 * 1024 * 1024 + 1), "/dest").is_err());
        Ok(())
    }
    #[tokio::test]
    async fn captured_sources_reject_replacement_and_missing_identity_even_with_space_override()
    -> Result<(), Box<dyn Error>> {
        let temp = tempfile::tempdir()?;
        let source = temp.path().join("source");
        let saved = temp.path().join("saved");
        let target = temp.path().join("target");
        std::fs::create_dir(&target)?;
        std::fs::write(&source, b"original")?;
        let captured = capture_sources(vec![uri(&source)?]).await;
        std::fs::rename(&source, &saved)?;
        std::fs::write(&source, b"replacement")?;
        let engine = engine(temp.path()).await?;
        for allow in [false, true] {
            let report = run_batch(
                &engine,
                &SpaceProbe(None, None),
                captured.clone(),
                uri(&target)?,
                OpContext::new(DirGeneration(1)),
                BatchOptions { allow_low_space: allow, ..BatchOptions::default() },
                &mut |_| {},
            )
            .await;
            assert_eq!(
                (report.phase, report.processed, report.copied, report.failed),
                (3, 1, 0, 1)
            );
            assert!(
                report.rows[0]["detail"]
                    .as_str()
                    .is_some_and(|detail| detail.contains("идентичность"))
            );
            assert!(report.space_warning.is_empty());
        }
        let unknown = vec![Source { uri: uri(&source)?, expected: None }];
        let report = run_batch(
            &engine,
            &LocalBackend,
            unknown,
            uri(&target)?,
            OpContext::new(DirGeneration(2)),
            BatchOptions::default(),
            &mut |_| {},
        )
        .await;
        assert_eq!((report.copied, report.failed), (0, 1));
        assert_eq!(std::fs::read_dir(&target)?.count(), 0);
        assert_eq!(std::fs::read(&source)?, b"replacement");
        assert_eq!(std::fs::read(&saved)?, b"original");
        assert!(std::fs::read(temp.path().join("state/undo.jsonl"))?.is_empty());
        let good = temp.path().join("valid");
        std::fs::write(&good, b"valid contents")?;
        let mut mixed = captured;
        mixed.extend(capture_sources(vec![uri(&good)?]).await);
        let report = run_batch(
            &engine,
            &LocalBackend,
            mixed,
            uri(&target)?,
            OpContext::new(DirGeneration(3)),
            BatchOptions::default(),
            &mut |_| {},
        )
        .await;
        assert_eq!((report.processed, report.copied, report.failed), (2, 1, 1));
        assert_eq!(std::fs::read(target.join("valid"))?, b"valid contents");
        assert!(!target.join("source").exists());
        let journal = std::fs::read_to_string(temp.path().join("state/undo.jsonl"))?;
        let records =
            journal.lines().map(serde_json::from_str::<Value>).collect::<Result<Vec<_>, _>>()?;
        assert_eq!(records.len(), 3);
        assert_eq!(records[0]["source"], uri(&good)?.to_string());
        assert_eq!(records[2]["k"], "op.commit");
        assert!(engine.recovery_report().await?.pending.is_empty());
        Ok(())
    }
    #[tokio::test]
    async fn recursive_batch_links_keep_both_and_saved_report() -> Result<(), Box<dyn Error>> {
        use std::os::unix::fs::{MetadataExt, symlink};
        let temp = tempfile::tempdir()?;
        let folder = temp.path().join("tree");
        let target = temp.path().join("target");
        std::fs::create_dir_all(folder.join("sub"))?;
        std::fs::create_dir(&target)?;
        std::fs::create_dir(target.join("tree"))?;
        std::fs::write(folder.join("a"), b"tree data")?;
        std::fs::hard_link(folder.join("a"), folder.join("sub/b"))?;
        symlink("../missing", folder.join("sub/link"))?;
        let link = temp.path().join("literal-link");
        symlink("absent", &link)?;
        symlink("existing-victim", target.join("literal-link"))?;
        let sources = capture_sources(vec![uri(&folder)?, uri(&link)?]).await;
        let requested = sources.iter().map(|s| json!(s.uri.as_str())).collect();
        let engine = engine(temp.path()).await?;
        let report = run_batch(
            &engine,
            &LocalBackend,
            sources,
            uri(&target)?,
            OpContext::new(DirGeneration(1)),
            BatchOptions { keep_both: true, ..BatchOptions::default() },
            &mut |_| {},
        )
        .await;
        assert_eq!(
            (report.phase, report.copied, report.failed),
            (3, 2, 0),
            "{}",
            report.encode(true)
        );
        assert!(report.rows[0]["completedSteps"].as_array().is_some_and(|s| s.len() == 7));
        let copied = target.join("tree (2)");
        assert_eq!(std::fs::read(copied.join("a"))?, b"tree data");
        assert_eq!(
            std::fs::metadata(copied.join("a"))?.ino(),
            std::fs::metadata(copied.join("sub/b"))?.ino()
        );
        assert_eq!(std::fs::read_link(copied.join("sub/link"))?, Path::new("../missing"));
        assert_eq!(std::fs::read_link(target.join("literal-link (2)"))?, Path::new("absent"));
        assert_eq!(std::fs::read_link(target.join("literal-link"))?, Path::new("existing-victim"));
        let archive = archive_report(report, requested, uri(&target)?.to_string());
        let saved = temp.path().join("reports");
        crate::report_store::save(&archive, &saved)?;
        let loaded = crate::report_store::load(&saved)?.ok_or("report missing")?;
        assert_eq!(loaded.report, archive);
        Ok(())
    }
    #[tokio::test]
    async fn recursive_partial_failure_is_explicit_and_refreshes_destination()
    -> Result<(), Box<dyn Error>> {
        let temp = tempfile::tempdir()?;
        let source = temp.path().join("tree");
        let target = temp.path().join("target");
        std::fs::create_dir(&source)?;
        std::fs::create_dir(&target)?;
        std::fs::write(source.join("file"), b"selected")?;
        let engine = engine(temp.path()).await?;
        let mut changed = false;
        let mut fixture_result: std::io::Result<()> = Ok(());
        let report = run_batch(
            &engine,
            &LocalBackend,
            capture_sources(vec![uri(&source)?]).await,
            uri(&target)?,
            OpContext::new(DirGeneration(1)),
            BatchOptions::default(),
            &mut |r| {
                if r.phase == 2 && !changed {
                    changed = true;
                    // Keep the old inode alive so reuse cannot accidentally satisfy the observation.
                    fixture_result =
                        std::fs::rename(source.join("file"), temp.path().join("retained"))
                            .and_then(|()| std::fs::write(source.join("file"), b"replacement"));
                }
            },
        )
        .await;
        fixture_result?;
        assert_eq!((report.phase, report.copied, report.failed), (3, 0, 1));
        assert!(report.changed);
        assert!(target.join("tree").is_dir());
        assert!(!target.join("tree/file").exists());
        assert_eq!(report.rows[0]["completedSteps"].as_array().ok_or("steps missing")?.len(), 1);
        assert!(
            report.rows[0]["detail"].as_str().ok_or("detail")?.contains("Часть дерева уже создана")
        );
        Ok(())
    }
}
