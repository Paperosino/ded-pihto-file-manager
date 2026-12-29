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
        #[cxx_name = "cancelReportLoad"]
        fn cancel_report_load(self: Pin<&mut CopyJob>);
        #[qinvokable]
        #[cxx_name = "saveReport"]
        fn save_report(self: Pin<&mut CopyJob>);
        #[qinvokable]
        #[cxx_name = "cancelReportSave"]
        fn cancel_report_save(self: Pin<&mut CopyJob>);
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
#[cfg(test)]
use batch::{copy_with_policy, estimate_bytes};
use batch::{error_message, run_batch};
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
#[path = "copy_controller.rs"]
mod controller;
#[path = "copy_preflight.rs"]
mod preflight;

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
    save_cancellation: CancellationToken,
    load_cancellation: CancellationToken,
    report_pages: Option<Arc<crate::report_pages::ReportPages>>,
    last_report: Option<Arc<Value>>,
    report_serial: u64,
    serial: u64,
    cancellation: CancellationToken,
    undo_op: Option<hics_fm_ops::OpId>,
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
    /// REQ-OPS-951. Name unstaged copies in the UI because an interruption
    /// can leave them incomplete even when the completed count looks correct.
    direct_copies: usize,
    uncertain_direct: Option<(String, u64)>,
    /// REQ-OPS-955. Default to "safe" until measurement selects "direct".
    /// An empty value would show "unknown" before the space check.
    copy_safety: String,
    created_targets: Vec<(String, hics_fm_vfs::LocalIdentity)>,
    undo_op: Option<hics_fm_ops::OpId>,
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
impl Drop for CopyJobRust {
    fn drop(&mut self) {
        self.detail_probe.cancel();
        self.probe.cancel();
        self.cancellation.cancel();
        self.page_cancellation.cancel();
        self.save_cancellation.cancel();
        self.load_cancellation.cancel();
    }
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
                row.insert("metadataWarnings".into(), json!({"xattrsUnsupported":copy.warnings.xattrs_unsupported,"selinuxDenied":copy.warnings.selinux_denied,"capabilitiesDenied":copy.warnings.capabilities_denied,"ownerDenied":copy.warnings.owner_denied,"nfsServerDenied":copy.warnings.nfs_server_denied,"specialBitsCleared":copy.warnings.special_bits_cleared}));
            }
            if let Some(copy) = receipt.copied {
                row.insert("logicalBytes".into(), Value::String(copy.logical_bytes.to_string()));
                if let Some(holes) = copy.hole_bytes.filter(|&n| n <= copy.logical_bytes) {
                    row.insert("dataBytes".into(), json!((copy.logical_bytes - holes).to_string()));
                    row.insert("holeBytes".into(), json!(holes.to_string()));
                }
                row.insert("metadataWarnings".into(), json!({"xattrsUnsupported":copy.warnings.xattrs_unsupported,"selinuxDenied":copy.warnings.selinux_denied,"capabilitiesDenied":copy.warnings.capabilities_denied,"ownerDenied":copy.warnings.owner_denied,"nfsServerDenied":copy.warnings.nfs_server_denied,"specialBitsCleared":copy.warnings.special_bits_cleared}));
            }
        }
    }
    fn completed_steps(&mut self, receipts: &[hics_fm_ops::Receipt], nfs_server_denied: bool) {
        if receipts.is_empty() && !nfs_server_denied {
            return;
        }
        if let Some(Value::Object(row)) = self.rows.last_mut() {
            let mut flags = hics_fm_vfs::CopyWarnings { nfs_server_denied, ..Default::default() };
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
                flags.nfs_server_denied |= warnings.nfs_server_denied;
                flags.special_bits_cleared |= warnings.special_bits_cleared;
            }
            row.insert("metadataWarnings".into(), json!({"xattrsUnsupported":flags.xattrs_unsupported,"selinuxDenied":flags.selinux_denied,"capabilitiesDenied":flags.capabilities_denied,"ownerDenied":flags.owner_denied,"nfsServerDenied":flags.nfs_server_denied,"specialBitsCleared":flags.special_bits_cleared}));

            if nfs_server_denied {
                row.insert("nfsInDetail".into(), Value::Bool(true));
            }
            if receipts.is_empty() {
                return;
            }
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
        let entry = EntryName::new(name.to_vec()).ok();
        let display = entry.as_ref().map(EntryName::display_one_line);
        let mut row = json!({"uri":source.as_str(), "name": display.as_deref().unwrap_or(source.as_str()), "status":status});
        if let Value::Object(fields) = &mut row {
            fields.insert("detail".into(), Value::String(detail));
        }
        self.rows.push(row);
    }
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
// Prepared off the GUI thread from all results, independent of preview and paging.
// An oversized export must never silently copy just the first few errors.
fn report_errors(archive: &Value) -> String {
    report_errors_until(archive, &|| false)
}

fn report_errors_until(archive: &Value, cancelled: &dyn Fn() -> bool) -> String {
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
        if cancelled() {
            return String::new();
        }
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
#[path = "copy_batch.rs"]
mod batch;
#[path = "copy_conflicts.rs"]
pub(crate) mod conflicts;
#[path = "link_batch.rs"]
mod link_batch;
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        error::Error,
        os::unix::{ffi::OsStrExt, fs::PermissionsExt},
        path::Path,
        time::Duration,
    };
    pub(super) struct SpaceProbe(
        pub(super) Option<hics_fm_vfs::FilesystemSpace>,
        pub(super) Option<std::io::ErrorKind>,
        pub(super) Option<std::sync::atomic::AtomicUsize>,
    );
    impl VfsBackend for SpaceProbe {
        fn filesystem_space(
            &self,
            _: &Uri,
            _: OpContext,
        ) -> Pin<
            Box<
                dyn std::future::Future<Output = Result<hics_fm_vfs::FilesystemSpace, VfsError>>
                    + Send
                    + Sync,
            >,
        > {
            if self
                .2
                .as_ref()
                .is_some_and(|calls| calls.fetch_add(1, std::sync::atomic::Ordering::Relaxed) > 0)
            {
                return Box::pin(async {
                    Err(VfsError::Unsupported { op: "filesystem_space", scheme: "test" })
                });
            }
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
            Box<
                dyn std::future::Future<Output = Result<hics_fm_vfs::StatxLike, VfsError>>
                    + Send
                    + Sync,
            >,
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
        assert_eq!(preview.get("rows").and_then(|v| v.as_array()).ok_or("preview")?.len(), 200);
        assert_eq!(preview["rows"][0]["detail"].as_str().ok_or("detail")?.chars().count(), 512);
        assert_eq!(preview["truncated"], true);
        let archive = archive_report(report, requested, "/target".into());
        assert_eq!(archive.get("results").and_then(|v| v.as_array()).ok_or("results")?.len(), 500);
        assert_eq!(archive["results"][499]["detail"], detail);
        assert_eq!(archive["results"][499]["uri"], "file:///source/499-%FF%0A");
        assert_eq!(archive["resultsComplete"], true);
        assert_eq!(archive["summary"]["unprocessed"], 1);
        assert_eq!(archive["summary"]["previewTruncated"], true);
        assert!(
            archive["summary"].get("rows").is_none(),
            "summary must not duplicate the archived rows"
        );
        Ok(())
    }
    pub(super) fn uri(path: &Path) -> Result<Uri, Box<dyn Error>> {
        Ok(Uri::from_absolute_bytes(path.as_os_str().as_bytes())?)
    }
    pub(super) async fn engine(path: &Path) -> Result<OperationEngine, Box<dyn Error>> {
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
        assert!(
            report.rows[0]["detail"].as_str().ok_or("detail")?.contains(" (4).txt"),
            "expected fourth candidate in copy detail, got {}",
            report.rows[0]["detail"]
        );
        let fourth = target
            .join(std::ffi::OsStr::from_bytes(raw.numbered(4, 255).ok_or("fourth")?.as_bytes()));
        assert_eq!(std::fs::read(&fourth)?, b"source data");
        assert_eq!(std::fs::read(&original)?, b"original target");
        assert_eq!(std::fs::read(&outside)?, b"outside data");
        assert_eq!(std::fs::read_link(&second)?, outside);
        assert!(third.is_dir(), "expected occupied directory at {third:?}");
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
            Box<
                dyn std::future::Future<Output = Result<hics_fm_vfs::StatxLike, VfsError>>
                    + Send
                    + Sync,
            >,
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
        assert!(
            engine.drain(Duration::from_secs(2)).await,
            "operation engine failed to drain within two seconds"
        );
        drop(engine);
        assert!(
            hics_fm_ops::inspect_recovery_file(
                &temp.path().join("state/undo.jsonl"),
                hics_fm_ops::Limits::default()
            )?
            .pending
            .is_empty(),
            "journal still has pending entries after worker drain"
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
        assert!(target.join("directory").is_dir(), "directory missing from {target:?}");
        assert_eq!(std::fs::read(source.join("conflict"))?, b"new");
        assert!(
            engine.drain(Duration::from_secs(2)).await,
            "directory job failed to drain within two seconds"
        );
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
            .is_empty(),
            "pending directory journal entries after drain"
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
        assert_eq!((report.copied, report.failed), (2, 0), "{:?}", report.rows);
        use std::os::unix::fs::MetadataExt;
        let first = target.join("a").metadata()?;
        assert_eq!(first.ino(), target.join("b").metadata()?.ino());
        assert_ne!(first.ino(), a.metadata()?.ino());
        assert_eq!(first.nlink(), 2);
        assert_eq!(report.bytes, 8);
        assert_eq!(report.snapshot_value(true)["bytesTotal"], "8");
        let target = temp.path().join("cancel");
        std::fs::create_dir(&target)?;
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
        hics_fm_test_fs::assert_absent!(
            target.join("a"),
            "preflight published a file at {target:?}/a"
        );
        Ok(())
    }
    // Argument evaluation precedes disk_guard(run_batch(...)). Under load a
    // queued stat can otherwise consume its entire virtual deadline before the
    // worker is admitted. Missing fixture identity is not a valid test input here.
    pub(super) async fn guarded_sources(uris: Vec<Uri>) -> Result<Vec<Source>, Box<dyn Error>> {
        hics_fm_test_fs::disk_guard!(Duration::from_secs(3), async {
            let mut sources = Vec::new();
            for uri in uris {
                let metadata = LocalBackend
                    .stat(
                        &uri,
                        Follow::NoFollow,
                        StatSync::Refresh,
                        OpContext::new(DirGeneration(1)),
                    )
                    .await?;
                let identity = metadata.local_identity.ok_or("fixture has no local identity")?;
                sources.push(Source { uri, expected: Some(identity) });
            }
            Ok(sources)
        })
        .await?
    }

    pub(super) async fn capture_sources(uris: Vec<Uri>) -> Vec<Source> {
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
            assert!(
                parse_request(list, target).is_err(),
                "invalid request accepted for list={list:?}, target={target:?}"
            );
        }
        assert!(
            parse_request(&"x".repeat(4 * 1024 * 1024 + 1), "/dest").is_err(),
            "accepted request one byte above the 4 MiB limit"
        );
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
                &SpaceProbe(None, None, None),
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
            assert_eq!(
                report.rows[0]["detail"],
                crate::model::message("copy_source_identity", &[]).to_string(),
                "replacement source {source:?}, space override {allow}"
            );
            assert!(report.space_warning_kind.is_empty(), "a failed copy is not a space warning");
            assert_eq!(report.copy_safety, "safe");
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
        assert!(
            std::fs::read(temp.path().join("state/undo.jsonl"))?.is_empty(),
            "rejected source identity wrote journal data"
        );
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
        hics_fm_test_fs::assert_absent!(
            target.join("source"),
            "stale selection published into {target:?}"
        );
        let journal = std::fs::read_to_string(temp.path().join("state/undo.jsonl"))?;
        let records =
            journal.lines().map(serde_json::from_str::<Value>).collect::<Result<Vec<_>, _>>()?;
        assert_eq!(records.len(), 3);
        assert_eq!(records[0]["source"], uri(&good)?.to_string());
        assert_eq!(records[2]["k"], "op.commit");
        assert!(
            engine.recovery_report().await?.pending.is_empty(),
            "rejected source left pending recovery"
        );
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
        assert_eq!(report.snapshot_value(true)["bytesTotal"], "9");
        assert!(
            report.rows[0]["completedSteps"].as_array().is_some_and(|s| s.len() == 7),
            "expected seven completed steps, got {}",
            report.rows[0]["completedSteps"]
        );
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
        assert!(report.changed, "partially published tree must mark destination changed");
        assert!(target.join("tree").is_dir(), "expected published tree at {target:?}");
        hics_fm_test_fs::assert_absent!(
            target.join("tree/file"),
            "partial tree unexpectedly contains file at {target:?}"
        );
        assert_eq!(report.rows[0]["completedSteps"].as_array().ok_or("steps missing")?.len(), 1);
        assert!(
            report.rows[0]["detail"]
                .as_str()
                .ok_or("detail")?
                .ends_with(&crate::model::message("job_partial", &["1", ""]).to_string()),
            "partial tree warning missing from {}",
            report.rows[0]["detail"]
        );
        Ok(())
    }

    #[tokio::test]
    async fn paste_guard_rejects_replacement_before_copy_preflight() -> Result<(), Box<dyn Error>> {
        let temp = tempfile::tempdir()?;
        let target = temp.path().join("target");
        let saved = temp.path().join("saved");
        let source = temp.path().join("source");
        std::fs::create_dir(&target)?;
        std::fs::write(&source, b"unchanged")?;
        let target_uri = uri(&target)?;
        let expected = LocalBackend
            .stat(
                &target_uri,
                Follow::NoFollow,
                StatSync::Refresh,
                OpContext::new(DirGeneration(1)),
            )
            .await?
            .local_identity
            .ok_or("missing identity")?;
        std::fs::rename(&target, &saved)?;
        std::fs::create_dir(&target)?;
        let engine = engine(temp.path()).await?;
        let mut context = OpContext::new(DirGeneration(1));
        context.destination_guard = Some((target_uri.clone(), expected));
        let report = run_batch(
            &engine,
            &LocalBackend,
            capture_sources(vec![uri(&source)?]).await,
            target_uri,
            context,
            BatchOptions::default(),
            &mut |_| {},
        )
        .await;
        assert_eq!(report.phase, 5);
        assert_eq!(report.copied, 0);
        assert_eq!(std::fs::read_dir(&target)?.count(), 0);
        assert_eq!(std::fs::read_dir(&saved)?.count(), 0);
        assert_eq!(std::fs::read(&source)?, b"unchanged");
        Ok(())
    }

    #[tokio::test]
    async fn paste_missing_first_source_records_error_and_copies_next() -> Result<(), Box<dyn Error>>
    {
        let temp = tempfile::tempdir()?;
        let missing = temp.path().join("missing");
        let existing = temp.path().join("existing");
        let target = temp.path().join("target");
        std::fs::write(&existing, b"available source")?;
        std::fs::create_dir(&target)?;
        let sources = capture_sources(vec![uri(&missing)?, uri(&existing)?]).await;
        assert!(sources[0].expected.is_none(), "missing input unexpectedly acquired an identity");
        assert!(sources[1].expected.is_some(), "second input lost its valid identity");
        let engine = engine(temp.path()).await?;
        let report = run_batch(
            &engine,
            &LocalBackend,
            sources,
            uri(&target)?,
            OpContext::new(DirGeneration(1)),
            BatchOptions::default(),
            &mut |_| {},
        )
        .await;
        assert_eq!((report.total, report.processed, report.failed, report.copied), (2, 2, 1, 1));
        assert_eq!(report.rows.len(), 2);
        assert_eq!(report.rows[0]["uri"], uri(&missing)?.as_str());
        assert_eq!(report.rows[0]["status"], "error");
        assert!(
            !report.rows[0]["detail"].as_str().ok_or("missing error detail")?.is_empty(),
            "missing source has no actionable error"
        );
        assert_eq!(report.rows[1]["uri"], uri(&existing)?.as_str());
        assert_eq!(report.rows[1]["status"], "ok");
        assert_eq!(std::fs::read(target.join("existing"))?, b"available source");
        assert_eq!(std::fs::read(&existing)?, b"available source");
        hics_fm_test_fs::assert_absent!(missing, "copy created missing source {missing:?}");
        hics_fm_test_fs::assert_absent!(
            target.join("missing"),
            "missing source produced a destination in {target:?}"
        );
        Ok(())
    }

    #[tokio::test]
    async fn paste_cancelled_before_mutation_preserves_sources_and_destination()
    -> Result<(), Box<dyn Error>> {
        let temp = tempfile::tempdir()?;
        let first = temp.path().join("first");
        let second = temp.path().join("second");
        let target = temp.path().join("target");
        std::fs::write(&first, b"first source")?;
        std::fs::write(&second, b"second source")?;
        std::fs::create_dir(&target)?;
        let sources = capture_sources(vec![uri(&first)?, uri(&second)?]).await;
        let engine = engine(temp.path()).await?;
        let context = OpContext::new(DirGeneration(1));
        let cancellation = context.cancellation.clone();
        let mut cancelled = false;
        let report = run_batch(
            &engine,
            &LocalBackend,
            sources,
            uri(&target)?,
            context,
            BatchOptions::default(),
            &mut |report| {
                if report.phase == 2 {
                    cancellation.cancel();
                    cancelled = true;
                }
            },
        )
        .await;
        assert!(cancelled, "fixture must reach the mutation boundary after preflight");
        assert_eq!((report.phase, report.processed, report.copied), (4, 0, 0));
        assert_eq!(std::fs::read_dir(&target)?.count(), 0);
        assert_eq!(std::fs::read(&first)?, b"first source");
        assert_eq!(std::fs::read(&second)?, b"second source");
        assert!(
            engine.recovery_report().await?.pending.is_empty(),
            "failed preflight left pending recovery"
        );
        let records = std::fs::read_to_string(temp.path().join("state/undo.jsonl"))?;
        assert!(!records.contains("op.begin"), "rejected preflight journal contains op.begin");
        Ok(())
    }

    #[test]
    fn error_export_includes_late_rows_and_refuses_partial_clipboard_data() {
        let mut results = vec![json!({"status":"ok","detail":"not an error"}); 201];
        results.push(json!({"status":"error","uri":"file:///raw-%FF","detail":"denied"}));
        let mut report = json!({"summary":{"error":"Stopped"},"results":results});
        assert_eq!(report_errors(&report), "Stopped\nfile:///raw-%FF: denied");
        report["results"][201]["detail"] = Value::String("Ж".repeat(2 * 1024 * 1024));
        assert!(report_errors(&report).is_empty(), "oversized error detail must be rejected");
    }

    #[tokio::test]
    async fn ten_sources_one_unreadable_preserves_all_report_outcomes() -> Result<(), Box<dyn Error>>
    {
        let temp = tempfile::tempdir()?;
        let target = temp.path().join("destination");
        std::fs::create_dir(&target)?;
        let mut inputs = Vec::new();
        for index in 0..10u8 {
            let path = temp.path().join(index.to_string());
            std::fs::write(&path, [index])?;
            inputs.push(uri(&path)?);
        }
        let sources = capture_sources(inputs.clone()).await;
        let denied = temp.path().join("4");
        std::fs::set_permissions(&denied, std::fs::Permissions::from_mode(0o000))?;
        // Privileged runners bypass mode bits. Still require a real mid-batch failure.
        match std::fs::File::open(&denied) {
            Ok(_) => std::fs::remove_file(&denied)?,
            Err(e) => assert_eq!(e.kind(), std::io::ErrorKind::PermissionDenied),
        }
        let engine = engine(temp.path()).await?;
        let report = run_batch(
            &engine,
            &LocalBackend,
            sources,
            uri(&target)?,
            OpContext::new(DirGeneration(1)),
            BatchOptions::default(),
            &mut |_| {},
        )
        .await;
        assert_eq!((report.total, report.processed, report.copied, report.failed), (10, 10, 9, 1));
        let requested = inputs.iter().map(|source| Value::String(source.to_string())).collect();
        let saved = archive_report(report, requested, target.display().to_string());
        let rows = saved.get("results").and_then(|v| v.as_array()).ok_or("results")?;
        assert_eq!(rows.len(), 10);
        for (index, row) in (0..10u8).zip(rows) {
            let path = target.join(index.to_string());
            assert_eq!(row["uri"], inputs[usize::from(index)].as_str());
            if index == 4 {
                assert_eq!(row["status"], "error");
                assert!(
                    !row.get("detail")
                        .and_then(|v| v.as_str())
                        .ok_or("error reason")?
                        .trim()
                        .is_empty(),
                    "failure for {path:?} has no explanation"
                );
                hics_fm_test_fs::assert_absent!(
                    path,
                    "rejected transfer unexpectedly published {path:?}"
                );
            } else {
                assert_eq!(row["status"], "ok");
                assert_eq!(std::fs::read(path)?, [index]);
            }
        }
        Ok(())
    }

    #[test]
    fn sparse_progress_uses_whole_range_for_the_bar_and_only_data_for_speed() {
        const GB: u64 = 1_000_000_000;
        let progress = CopyProgress::default();
        let mut report = Report::default();
        let mut rates = TransferEstimate::default();
        let t = std::time::Instant::now();
        progress.begin(100 * GB);
        rates.observe(progress.snapshot(), t);
        progress.advance_extent(50 * GB, GB);
        report.transfer = progress.snapshot();
        let midpoint = report.snapshot_value(false);
        assert_eq!(midpoint["currentBytes"], "50000000000");
        assert_eq!(midpoint["currentTotalBytes"], "100000000000");
        let estimate = rates.observe(report.transfer, t + Duration::from_secs(2));
        assert_eq!(estimate.speed_bps, Some(500_000_000.0));
        assert_eq!(estimate.eta_seconds, Some(2.0));
        progress.advance_extent(100 * GB, 0);
        report.transfer = progress.snapshot();
        let end = report.snapshot_value(false);
        assert_eq!(end["currentBytes"], end["currentTotalBytes"]);
        assert_eq!(report.transfer.data_bytes, Some(GB));
        assert!(
            !rates.observe(report.transfer, t + Duration::from_secs(6)).stalled,
            "hole coverage must not be a stall"
        );
        progress.finalizing();
        report.transfer = progress.snapshot();
        assert_eq!(report.snapshot_value(false)["currentStage"], "finalizing");
        assert_eq!(report.copied, 0, "preparation must not count as publication");
    }

    #[test]
    fn aggregate_eta_counts_partial_sparse_files_without_claiming_commit() {
        let mut estimate = TransferEstimate::default();
        let mut r = Report { phase: 2, total: 10, ..Report::default() };
        let t = Instant::now();
        let start = r.progress_snapshot(&mut estimate, t);
        assert!(start["batchEtaSeconds"].is_null(), "ETA during warmup {start}");
        r.processed = 2;
        r.transfer = CopyProgressSnapshot {
            attempt: 2,
            logical_bytes: 50,
            total_bytes: Some(100),
            data_bytes: Some(1),
            stage: CopyStage::Data,
        };
        let next = r.progress_snapshot(&mut estimate, t + Duration::from_secs(2));
        assert_eq!(next["batchEtaSeconds"], 6.0);
        assert_eq!(next["processed"], 2);
        assert_eq!(next["currentBytes"], "50");
        r.pause = PauseStatus::Paused;
        let paused = r.progress_snapshot(&mut estimate, t + Duration::from_secs(3));
        assert!(paused["batchEtaSeconds"].is_null(), "paused ETA {paused}");
        r.pause = PauseStatus::Running;
        let resumed = r.progress_snapshot(&mut estimate, t + Duration::from_secs(4));
        assert!(resumed["batchEtaSeconds"].is_null(), "ETA reused after pause {resumed}");
        r.phase = 4;
        let cancelled = r.progress_snapshot(&mut estimate, t + Duration::from_secs(5));
        assert!(cancelled["batchEtaSeconds"].is_null(), "cancelled ETA {cancelled}");
    }
}
