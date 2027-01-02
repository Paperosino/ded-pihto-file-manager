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
        #[qproperty(QString, update_guard, cxx_name = "updateGuard")]
        #[qproperty(QString, conflict_table, cxx_name = "conflictTable")]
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
        #[qproperty(QString, name_review, cxx_name = "nameReview")]
        #[qproperty(QString, map_status, cxx_name = "mapStatus")]
        #[qproperty(bool, saving_map, cxx_name = "savingMap")]
        type CopyJob = super::CopyJobRust;
        #[qinvokable]
        #[cxx_name = "reviewNames"]
        fn review_names(self: Pin<&mut CopyJob>, snapshot: &QString, profile: &QString);
        #[qinvokable]
        #[cxx_name = "saveNameMap"]
        fn save_name_map(self: Pin<&mut CopyJob>);
        #[qinvokable]
        #[cxx_name = "reviewConflicts"]
        fn review_conflicts(self: Pin<&mut CopyJob>, enabled: bool);
        #[qinvokable]
        #[cxx_name = "compareConflict"]
        fn compare_conflict(
            self: Pin<&mut CopyJob>,
            sources: &QString,
            target: &QString,
            index: i32,
        );
        #[qinvokable]
        #[cxx_name = "rememberConflicts"]
        fn remember_conflicts(self: Pin<&mut CopyJob>, indices: &QString);
        #[qinvokable]
        #[cxx_name = "sameConflictFolder"]
        fn same_conflict_folder(self: &CopyJob) -> bool;
        #[qinvokable]
        #[cxx_name = "sameConflict"]
        fn same_conflict(self: &CopyJob, index: i32) -> bool;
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
use conflicts::{ConflictPolicy, Resolution};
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
#[path = "copy_portability.rs"]
mod portability;
#[path = "copy_preflight.rs"]
mod preflight;

#[derive(Default)]
pub struct CopyJobRust {
    // Exact request that produced a warning, consumed by the next start only.
    space_prompt: Option<SpacePrompt>,
    name_review: QString,
    map_status: QString,
    saving_map: bool,
    name_map: Option<Arc<Value>>,
    name_token: CancellationToken,
    update_guard: QString,
    conflict_exceptions: QString,
    hardlink_ready: bool,
    hardlink_scanned: QString,
    link_request: Option<(String, String, Uri, hics_fm_vfs::LocalIdentity)>,
    conflict_rows: QString,
    observed_conflicts: Option<Arc<conflicts::Scan>>,
    remembered_conflicts: Option<Arc<conflicts::Scan>>,
    conflict_table: QString,
    table_probe: CancellationToken,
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
    observations: BTreeMap<usize, (Resolution, conflicts::Observation)>,
    mode: LinkMode,
    short: bool,
}

#[derive(Clone, Default)]
struct BatchOptions {
    resolutions: BTreeMap<usize, (Resolution, conflicts::Observation)>,
    exceptions: std::collections::BTreeSet<usize>,
    hardlinks: bool,
    symbolic_links: bool,
    allow_low_space: bool,
    keep_both: bool,
}
#[derive(Clone, Copy)]
struct ConflictNaming<'a> {
    reserved: Option<&'a std::collections::BTreeSet<Vec<u8>>>,
    keep_both: bool,
    max_name_bytes: usize,
}
impl Drop for CopyJobRust {
    fn drop(&mut self) {
        self.name_token.cancel();
        self.detail_probe.cancel();
        self.table_probe.cancel();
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
        if self.total > 1
            && self.processed > 0
            && let Some(fields) = snapshot.as_object_mut()
        {
            fields.insert("batchEtaSeconds".into(), json!(eta));
        }
        snapshot
    }
    fn snapshot_value(&self, rows: bool) -> Value {
        // The preview is capped at 200 names. Check the full final report for uncertainty.
        let unconfirmed = self.uncertain_direct.is_some()
            || self
                .rows
                .iter()
                .any(|row| row.get("uncertain").and_then(Value::as_bool) == Some(true));
        json!({"unconfirmed":unconfirmed,"symbolicLinks":self.symbolic_links,"hardlinks":self.hardlinks,"copyWindows":self.windows,"windowItems":self.window_items,"bytesTotal":self.bytes_total.map(|n|n.to_string()),"uncertainDirect":self.uncertain_direct.as_ref().map(|(uri,count)|json!({"uri":uri,"bytes":count.to_string()})),"currentIsTree":self.current_is_tree,"checkedSources":self.checked_sources,"pauseStatus":match self.pause { PauseStatus::Running=>"running",PauseStatus::Requested=>"requested",PauseStatus::Paused=>"paused",_=>"unknown" },"currentSpeedBps":self.estimate.speed_bps,"currentEtaSeconds":self.estimate.eta_seconds,"currentStalled":self.estimate.stalled,"currentBytes":self.transfer.logical_bytes.to_string(),"currentTotalBytes":self.transfer.total_bytes.map(|n|n.to_string()),"currentStage":match self.transfer.stage { CopyStage::Preparing=>"preparing",CopyStage::Data=>"data",CopyStage::Finalizing=>"finalizing",_=>"unknown" },"requiredBytes":self.required_bytes.map(|n|n.to_string()),"availableBytes":self.available_bytes.map(|n|n.to_string()),"spaceWarningKind":self.space_warning_kind,"directCopies":self.direct_copies,"copySafety":self.copy_safety,"phase":self.phase,"total":self.total,"processed":self.processed,"unprocessed":self.total.saturating_sub(self.processed),"copied":self.copied,"failed":self.failed,"skipped":self.skipped,"errors":self.failed.saturating_sub(self.skipped),"warnings":self.warnings,"bytes":self.bytes.to_string(),"current":self.current,"error":self.error,"rows":if rows { self.rows.iter().take(200).map(|row| json!({"name":row["name"],"status":row["status"],"detail":row.get("detail").and_then(|v| v.as_str()).unwrap_or_default().chars().take(512).collect::<String>()})).collect::<Vec<_>>() } else { Vec::new() },"truncated":self.processed>200})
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
            if matches!(
                row.get("status").and_then(|v| v.as_str()),
                Some("error" | "cancelled" | "skipped")
            ) {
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
    // Restored reports contain arbitrary diagnostics. Only fixed catalog messages
    // are safe to publish. Never interpolate a backend cause into clipboard text.
    let safe = std::cell::LazyCell::new(|| {
        let mut messages = [
            "copy_denied",
            "copy_nfs_denied",
            "copy_conflict",
            "copy_changed",
            "copy_recursive",
            "copy_cancelled",
            "copy_target_changed",
            "copy_source_identity",
            "copy_target_identity",
            "copy_target_kind",
            "copy_folder_identity",
            "copy_limit",
            "copy_readonly",
            "copy_special",
            "copy_invalid_name",
            "copy_exhausted",
            "vfs.worker",
        ]
        .into_iter()
        .map(|code| crate::model::message(code, &[]).to_string())
        .collect::<std::collections::HashSet<_>>();
        // A preflight failure wraps the same VFS guidance as a failed transfer.
        for code in [
            "vfs.permission_denied",
            "vfs.not_found",
            "vfs.io",
            "vfs.timeout",
            "vfs.source_changed",
            "vfs.destination_changed",
            "vfs.EROFS",
            "vfs.ENAMETOOLONG",
            "vfs.unsupported",
            "vfs.backend_unavailable",
        ] {
            let guidance = crate::model::message(code, &[]).to_string();
            let detail = crate::model::message("vfs_diagnostic", &[&guidance, code]).to_string();
            messages.insert(crate::model::message("copy_source_failed", &[&detail]).to_string());
            messages.insert(detail);
        }
        messages
    });
    let append = |text: &mut String, value: &str| {
        text.push_str(if safe.contains(value) { value } else { "[…]" });
    };
    let mut original_bytes = reason.len();
    if !reason.is_empty() {
        append(&mut text, reason);
    }
    for row in archive.get("results").and_then(|v| v.as_array()).into_iter().flatten() {
        if cancelled() {
            return String::new();
        }
        if !matches!(row.get("status").and_then(Value::as_str), Some("error" | "skipped")) {
            continue;
        }
        let uri = row.get("uri").and_then(Value::as_str).unwrap_or_default();
        let detail = row.get("detail").and_then(Value::as_str).unwrap_or_default();
        original_bytes += usize::from(!text.is_empty()) + uri.len() + 2 + detail.len();
        if original_bytes > LIMIT {
            return String::new();
        }
        if !text.is_empty() {
            text.push('\n');
        }
        if !uri.chars().any(char::is_control)
            && Uri::parse(uri).is_ok_and(|source| source.as_str() == uri)
        {
            text.push_str(uri);
        } else {
            text.push_str("[…]");
        }
        text.push_str(": ");
        append(&mut text, detail);
        if text.len() > LIMIT {
            return String::new();
        }
    }
    // The last diagnostic (or a summary without rows) has no next iteration
    // to discard the accumulated text if the load was cancelled during formatting.
    if cancelled() { String::new() } else { text }
}

fn archive_report(report: Report, requested: Vec<Value>, target: String) -> Value {
    let mut summary = report.snapshot_value(false);
    if let Value::Object(fields) = &mut summary {
        fields.remove("rows");
        fields.remove("truncated");
        fields.remove("unconfirmed"); // Derived from results when reading version 1.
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
#[path = "copy_job_tests.rs"]
mod tests;
