//! Application-wide preferences. Disk access belongs to the runtime's blocking pool.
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
        #[qproperty(bool, can_cancel_save, cxx_name = "canCancelSave", READ, NOTIFY)]
        #[qproperty(QString, size_units, cxx_name = "sizeUnits", READ, NOTIFY)]
        #[qproperty(i32, scroll_limit, cxx_name = "scrollLimit", READ, NOTIFY)]
        #[qproperty(bool, single_click_open, cxx_name = "singleClickOpen", READ, NOTIFY)]
        #[qproperty(bool, auto_mount_removable, cxx_name = "autoMountRemovable", READ, NOTIFY)]
        #[qproperty(bool, offer_telemetry, cxx_name = "offerTelemetry", READ, CONSTANT)]
        #[qproperty(bool, telemetry_enabled, cxx_name = "telemetryEnabled", READ, NOTIFY)]
        #[qproperty(bool, telemetry_decided, cxx_name = "telemetryDecided", READ, NOTIFY)]
        #[qproperty(bool, hover_preview, cxx_name = "hoverPreview", READ, NOTIFY)]
        #[qproperty(i32, explicit_view_policy, cxx_name = "explicitViewPolicy", READ, NOTIFY)]
        #[qproperty(i32, list_thumbnail_size, cxx_name = "listThumbnailSize", READ, NOTIFY)]
        #[qproperty(i32, row_rules, cxx_name = "rowRules", READ, NOTIFY)]
        #[qproperty(i32, icon_caption, cxx_name = "iconCaption", READ, NOTIFY)]
        #[qproperty(bool, selection_boxes, cxx_name = "selectionBoxes", READ, NOTIFY)]
        #[qproperty(bool, qt_appearance, cxx_name = "qtAppearance", READ, NOTIFY)]
        #[qproperty(
            bool,
            rename_select_basename_only,
            cxx_name = "renameSelectBasenameOnly",
            READ,
            NOTIFY
        )]
        #[qproperty(QString, bindings_json, cxx_name = "bindingsJson", READ, NOTIFY)]
        /// Live accessibility preferences (REQ-A11Y-033/034/037/038).
        /// `a11y.reduce_motion` is the config fallback for platforms without a
        /// settings portal, and changes are published live to Theme/Motion.
        #[qproperty(i32, ui_scale, cxx_name = "uiScale", READ, NOTIFY)]
        #[qproperty(bool, reduce_motion, cxx_name = "reduceMotion", READ, NOTIFY)]
        #[qproperty(bool, high_contrast, cxx_name = "highContrast", READ, NOTIFY)]
        #[qproperty(i32, density, cxx_name = "density", READ, NOTIFY)]
        #[qproperty(i32, theme_mode, cxx_name = "themeMode", READ, NOTIFY)]
        #[qproperty(i32, drag_open_folder_ms, cxx_name = "dragOpenFolderMs", READ, NOTIFY)]
        #[qproperty(bool, ready, READ, NOTIFY)]
        #[qproperty(bool, busy, READ, NOTIFY)]
        #[qproperty(QString, error, READ, NOTIFY)]
        #[qproperty(QString, details, READ, NOTIFY)]
        #[qproperty(QString, view_state_error, cxx_name = "viewStateError", READ, NOTIFY)]
        #[qproperty(QString, view_state_folder_uri, cxx_name = "viewStateFolderUri", READ, NOTIFY)]
        #[qproperty(QString, rename_presets_json, cxx_name = "renamePresetsJson", READ, NOTIFY)]
        #[qproperty(QString, deleted_preset_name, cxx_name = "deletedPresetName", READ, NOTIFY)]
        type PreferencesModel = super::PreferencesModelRust;
        #[qinvokable]
        #[cxx_name = "readCrashReports"]
        fn read_crash_reports(self: Pin<&mut PreferencesModel>);
        #[qsignal]
        #[cxx_name = "crashReportsReady"]
        fn crash_reports_ready(
            self: Pin<&mut PreferencesModel>,
            rust_report: QString,
            native_report: QString,
        );
        #[qinvokable]
        #[cxx_name = "windowGeometry"]
        fn window_geometry(self: &PreferencesModel) -> QString;
        #[qinvokable]
        #[cxx_name = "rememberGeometry"]
        fn remember_geometry(
            self: Pin<&mut PreferencesModel>,
            width: i32,
            height: i32,
            maximized: bool,
        );
        #[qinvokable]
        #[cxx_name = "folderZoom"]
        fn folder_zoom(self: &PreferencesModel, location: &QString) -> i32;
        #[qinvokable]
        #[cxx_name = "setFolderZoom"]
        fn set_folder_zoom(self: Pin<&mut PreferencesModel>, location: &QString, pixels: i32);
        #[qsignal]
        #[cxx_name = "folderZoomChanged"]
        fn folder_zoom_changed(self: Pin<&mut PreferencesModel>, uri: QString, pixels: i32);
        #[qinvokable]
        #[cxx_name = "saveRenamePreset"]
        fn save_rename_preset(self: Pin<&mut PreferencesModel>, name: QString, spec: QString);
        #[qinvokable]
        #[cxx_name = "removeRenamePreset"]
        fn remove_rename_preset(self: Pin<&mut PreferencesModel>, name: QString);
        #[qinvokable]
        #[cxx_name = "reloadRenamePresets"]
        fn reload_rename_presets(self: Pin<&mut PreferencesModel>);
        #[qinvokable]
        #[cxx_name = "restoreRenamePreset"]
        fn restore_rename_preset(self: Pin<&mut PreferencesModel>);
        #[qinvokable]
        #[cxx_name = "cancelPreferenceSave"]
        fn cancel_preference_save(self: Pin<&mut PreferencesModel>);
        /// Load (or retry loading) config.toml asynchronously.
        #[qinvokable]
        fn initialize(self: Pin<&mut PreferencesModel>);
        /// Publish the new policy only after its atomic write has succeeded.
        #[qinvokable]
        #[cxx_name = "requestSizeUnits"]
        fn request_size_units(self: Pin<&mut PreferencesModel>, units: QString);
        #[qinvokable]
        #[cxx_name = "requestScrollLimit"]
        fn request_scroll_limit(self: Pin<&mut PreferencesModel>, pixels: i32);
        #[qinvokable]
        #[cxx_name = "requestDragOpenFolderMs"]
        fn request_drag_open_folder_ms(self: Pin<&mut PreferencesModel>, ms: i32);
        #[qinvokable]
        #[cxx_name = "requestSingleClickOpen"]
        fn request_single_click_open(self: Pin<&mut PreferencesModel>, enabled: bool);
        #[qinvokable]
        #[cxx_name = "requestAutoMountRemovable"]
        fn request_auto_mount_removable(self: Pin<&mut PreferencesModel>, enabled: bool);
        #[qsignal]
        #[cxx_name = "autoMountFailed"]
        fn auto_mount_failed(self: Pin<&mut PreferencesModel>);
        #[qinvokable]
        #[cxx_name = "requestTelemetry"]
        fn request_telemetry(self: Pin<&mut PreferencesModel>, enabled: bool);
        #[qinvokable]
        #[cxx_name = "requestHoverPreview"]
        fn request_hover_preview(self: Pin<&mut PreferencesModel>, enabled: bool);
        #[qinvokable]
        #[cxx_name = "requestListThumbnailSize"]
        fn request_list_thumbnail_size(self: Pin<&mut PreferencesModel>, size: i32);
        #[qinvokable]
        #[cxx_name = "requestRowRules"]
        fn request_row_rules(self: Pin<&mut PreferencesModel>, size: i32);
        #[qinvokable]
        #[cxx_name = "requestIconCaption"]
        fn request_icon_caption(self: Pin<&mut PreferencesModel>, choice: i32);
        #[qinvokable]
        #[cxx_name = "requestSelectionBoxes"]
        fn request_selection_boxes(self: Pin<&mut PreferencesModel>, enabled: bool);
        #[qinvokable]
        #[cxx_name = "requestQtAppearance"]
        fn request_qt_appearance(self: Pin<&mut PreferencesModel>, enabled: bool);
        #[qinvokable]
        #[cxx_name = "requestRenameSelectBasenameOnly"]
        fn request_rename_select_basename_only(self: Pin<&mut PreferencesModel>, enabled: bool);
        /// Interface scale in percent (100..200, 25 % steps); applied live.
        #[qinvokable]
        #[cxx_name = "requestUiScale"]
        fn request_ui_scale(self: Pin<&mut PreferencesModel>, percent: i32);
        #[qinvokable]
        #[cxx_name = "requestReduceMotion"]
        fn request_reduce_motion(self: Pin<&mut PreferencesModel>, enabled: bool);
        #[qinvokable]
        #[cxx_name = "requestHighContrast"]
        fn request_high_contrast(self: Pin<&mut PreferencesModel>, enabled: bool);
        #[qinvokable]
        #[cxx_name = "requestDensity"]
        fn request_density(self: Pin<&mut PreferencesModel>, enabled: i32);
        #[qinvokable]
        #[cxx_name = "requestThemeMode"]
        fn request_theme_mode(self: Pin<&mut PreferencesModel>, enabled: i32);
        #[qinvokable]
        #[cxx_name = "transferSettings"]
        fn transfer_settings(
            self: Pin<&mut PreferencesModel>,
            operation: QString,
            sections: i32,
            preview: QString,
        );
        #[qsignal]
        #[cxx_name = "transferFinished"]
        fn transfer_finished(
            self: Pin<&mut PreferencesModel>,
            operation: QString,
            ok: bool,
            result: QString,
        );
        #[qinvokable]
        #[cxx_name = "keyboardRequest"]
        fn keyboard_request(self: Pin<&mut PreferencesModel>, operation: QString, data: QString);
        #[qsignal]
        #[cxx_name = "keyboardFinished"]
        fn keyboard_finished(
            self: Pin<&mut PreferencesModel>,
            operation: QString,
            ok: bool,
            result: QString,
        );
    }
    impl cxx_qt::Threading for PreferencesModel {}
}

mod keyboard;
mod transfer;
mod window_profiles;
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use decode::*;
use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    pin::Pin,
};
use tokio_util::sync::CancellationToken;
use toml_edit::{DocumentMut, value};

use persistence::*;
static READER: std::sync::OnceLock<Reader> = std::sync::OnceLock::new();

const MAX_CONFIG_BYTES: u64 = 1024 * 1024;

/// Read once per job on a blocking worker. An unreadable policy must
/// never silently opt the user back into sharing extents.
static EXEC_REMEMBERED: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

const FAIL_TTL: &str = "org.hics.files.thumbs.fail_ttl_days";
const WRITE_ALL: &str = "org.hics.files.thumbs.write_all_classes";
const L2_CODEC: &str = "org.hics.files.thumbs.l2_codec";

/// Projection of one application-owned preference store, shared by all panels.
pub struct PreferencesModelRust {
    can_cancel_save: bool,
    write_token: CancellationToken,
    reading_reports: bool,
    bindings_json: QString,
    rename_presets_json: QString,
    deleted_preset_name: QString,
    deleted_preset: Option<(usize, toml_edit::Value)>,
    size_units: QString,
    scroll_limit: i32,
    single_click_open: bool,
    auto_mount_removable: bool,
    offer_telemetry: bool,
    telemetry_enabled: bool,
    telemetry_decided: bool,
    hover_preview: bool,
    explicit_view_policy: i32,
    list_thumbnail_size: i32,
    row_rules: i32,
    icon_caption: i32,
    selection_boxes: bool,
    qt_appearance: bool,
    rename_select_basename_only: bool,
    ui_scale: i32,
    reduce_motion: bool,
    high_contrast: bool,
    density: i32,
    theme_mode: i32,
    drag_open_folder_ms: i32,
    ready: bool,
    busy: bool,
    error: QString,
    details: QString,
    view_state_error: QString,
    view_state_folder_uri: QString,
}

#[derive(Clone, Copy)]
enum Change {
    SizeUnits(SizeUnits),
    ScrollLimit(i32),
    DragOpen(i32),
    SingleClick(bool),
    AutoMount(bool),
    Telemetry(bool),
    HoverPreview(bool),
    ListThumbnailSize(i32),
    RowRules(i32),
    IconCaption(i32),
    SelectionBoxes(bool),
    QtAppearance(bool),
    RenameSelection(bool),
    UiScale(i32),
    ReduceMotion(bool),
    HighContrast(bool),
    Density(i32),
    ThemeMode(i32),
}

#[derive(Debug)]
struct Failure {
    code: &'static str,
    details: String,
}

type Reader = fn(bool) -> io::Result<String>;

#[derive(Clone, Copy, Default)]
pub(crate) struct CopySettings {
    pub reflink: bool,
    pub normal_batch: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SizeUnits {
    Si,
    Iec,
    Bytes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DesktopPolicy {
    explicit_view_policy: i32,
    list_thumbnail_size: i32,
    row_rules: i32,
    icon_caption: i32,
    selection_boxes: bool,
    qt_appearance: bool,
    telemetry: Option<bool>,
    auto_mount: bool,
}

impl Default for DesktopPolicy {
    fn default() -> Self {
        Self {
            explicit_view_policy: 0,
            list_thumbnail_size: 0,
            row_rules: 0,
            icon_caption: 5,
            selection_boxes: false,
            qt_appearance: false,
            telemetry: None,
            auto_mount: false,
        }
    }
}

type Policies =
    (bool, bool, bool, i32, Option<SizeUnits>, i32, bool, bool, i32, i32, i32, DesktopPolicy);
type LoadedConfig = (Policies, Option<String>);

// Timing out a blocking writer could report failure before its rename commits.
async fn finish_worker<T>(
    task: tokio::task::JoinHandle<Result<T, Failure>>,
    writing: bool,
) -> Result<T, Failure> {
    if writing {
        task.await
    } else {
        tokio::time::timeout(std::time::Duration::from_secs(2), task)
            .await
            .unwrap_or_else(|_| Ok(Err(Failure::new("worker", "timeout"))))
    }
    .unwrap_or_else(|error| Err(Failure::new("worker", error)))
}

impl Drop for PreferencesModelRust {
    fn drop(&mut self) {
        self.write_token.cancel();
    }
}

impl Default for PreferencesModelRust {
    fn default() -> Self {
        Self {
            can_cancel_save: false,
            write_token: CancellationToken::new(),
            reading_reports: false,
            bindings_json: QString::from("{}"),
            rename_presets_json: QString::from("[]"),
            deleted_preset_name: QString::default(),
            deleted_preset: None,
            size_units: QString::default(),
            scroll_limit: 1200,
            single_click_open: false,
            auto_mount_removable: false,
            // Unrelated smoke scenes exercise an already onboarded window.
            offer_telemetry: !std::env::args_os().any(|a| a == "--smoke-test")
                || std::env::var("HICS_FM_SMOKE_PREFERENCES")
                    .is_ok_and(|phase| phase.starts_with("consent-")),
            telemetry_enabled: false,
            telemetry_decided: false,
            hover_preview: false,
            explicit_view_policy: 0,
            list_thumbnail_size: 0,
            row_rules: 0,
            icon_caption: 5,
            selection_boxes: false,
            qt_appearance: false,
            rename_select_basename_only: true,
            ui_scale: 100,
            reduce_motion: false,
            high_contrast: false,
            density: 0,
            theme_mode: 0,
            drag_open_folder_ms: 700,
            ready: false,
            busy: false,
            error: QString::default(),
            details: QString::default(),
            view_state_error: QString::default(),
            view_state_folder_uri: QString::default(),
        }
    }
}
impl Change {
    fn setting(self) -> (&'static str, &'static str, toml_edit::Item) {
        match self {
            Self::SizeUnits(units) => ("view", "size_units", value(units.name())),
            Self::DragOpen(ms) => ("interaction", "drag_open_folder_ms", value(i64::from(ms))),
            Self::ScrollLimit(n) => ("interaction", "autoscroll_max_px_s", value(i64::from(n))),
            Self::SingleClick(enabled) => ("view", "single_click_open", value(enabled)),
            Self::AutoMount(enabled) => ("storage", "auto_mount_removable", value(enabled)),
            Self::Telemetry(enabled) => ("telemetry", "enabled", value(enabled)),
            Self::HoverPreview(enabled) => ("view", "hover_preview", value(enabled)),
            Self::ListThumbnailSize(size) => {
                ("view", "list_thumbnail_size", value(i64::from(size)))
            },
            Self::RowRules(size) => ("view", "row_rules", value(i64::from(size))),
            Self::IconCaption(choice) => ("view", "icon_caption", value(i64::from(choice))),
            Self::SelectionBoxes(enabled) => ("view", "selection_boxes", value(enabled)),
            Self::QtAppearance(enabled) => ("view", "qt_appearance", value(enabled)),
            Self::RenameSelection(enabled) => {
                ("interaction", "rename_select_basename_only", value(enabled))
            },
            Self::UiScale(percent) => ("a11y", "ui_scale", value(i64::from(percent))),
            Self::ReduceMotion(enabled) => ("a11y", "reduce_motion", value(enabled)),
            Self::HighContrast(enabled) => ("a11y", "high_contrast", value(enabled)),
            Self::Density(enabled) => ("a11y", "density", value(i64::from(enabled))),
            Self::ThemeMode(enabled) => ("a11y", "theme_mode", value(i64::from(enabled))),
        }
    }
}
impl Failure {
    fn new(code: &'static str, details: impl ToString) -> Self {
        Self { code, details: details.to_string() }
    }
}

impl qobject::PreferencesModel {
    fn read_crash_reports(mut self: Pin<&mut Self>) {
        if self.reading_reports {
            return;
        }
        let Some(runtime) = crate::runtime_handle() else {
            self.crash_reports_ready(QString::from("!"), QString::from("!"));
            return;
        };
        self.as_mut().rust_mut().reading_reports = true;
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let (rust, native) = tokio::time::timeout(
                std::time::Duration::from_secs(2),
                tokio::task::spawn_blocking(|| (report_text(false), report_text(true))),
            )
            .await
            .unwrap_or_else(|_| Ok(("!".to_owned(), "!".to_owned())))
            .unwrap_or_else(|_| ("!".to_owned(), "!".to_owned()));
            if qt
                .queue(move |mut model| {
                    crate::require_gui_thread();
                    model.as_mut().rust_mut().reading_reports = false;
                    model.crash_reports_ready(
                        QString::from(rust.as_str()),
                        QString::from(native.as_str()),
                    );
                })
                .is_err()
            {
                tracing::debug!("crash viewer closed before delivery");
            }
        });
    }
    fn window_geometry(&self) -> QString {
        QString::from(serde_json::json!(crate::view_store::window_geometry()).to_string().as_str())
    }

    fn remember_geometry(self: Pin<&mut Self>, width: i32, height: i32, maximized: bool) {
        crate::view_store::remember_geometry(width, height, maximized);
    }

    fn folder_zoom(&self, location: &QString) -> i32 {
        let Ok(uri) = crate::model::canonical_location_uri(&location.to_string()) else {
            return 0;
        };
        let key = hics_fm_core::FolderKey { path: uri.as_str(), important: false };
        crate::view_store::store(|store| i32::from(store.resolve(&key).zoom))
    }

    fn set_folder_zoom(self: Pin<&mut Self>, location: &QString, pixels: i32) {
        let Ok(uri) = crate::model::canonical_location_uri(&location.to_string()) else {
            return;
        };
        let Ok(zoom) = u16::try_from(pixels) else { return };
        let key = hics_fm_core::FolderKey {
            path: uri.as_str(),
            important: crate::view_store::is_important_uri(&uri),
        };
        if crate::view_store::store(|store| remember_zoom(store, &key, zoom)) {
            crate::view_store::request_save();
            self.folder_zoom_changed(QString::from(uri.as_str()), pixels);
        }
    }

    fn save_rename_preset(mut self: Pin<&mut Self>, name: QString, spec: QString) {
        if *self.busy() || !*self.ready() {
            return;
        }
        self.as_mut()
            .start_presets(Some(PresetEdit::Write(name.to_string(), Some(spec.to_string()))));
    }
    fn remove_rename_preset(mut self: Pin<&mut Self>, name: QString) {
        if *self.busy() || !*self.ready() {
            return;
        }
        self.as_mut().start_presets(Some(PresetEdit::Write(name.to_string(), None)));
    }
    fn reload_rename_presets(mut self: Pin<&mut Self>) {
        if !*self.busy() && *self.ready() {
            self.as_mut().start_presets(None);
        }
    }

    fn restore_rename_preset(mut self: Pin<&mut Self>) {
        if *self.busy() || !*self.ready() {
            return;
        }
        if let Some((index, entry)) = self.rust().deleted_preset.clone() {
            self.as_mut().start_presets(Some(PresetEdit::Restore(index, entry)));
        }
    }
    fn cancel_preference_save(self: Pin<&mut Self>) {
        if self.rust().can_cancel_save {
            self.rust().write_token.cancel();
        }
    }

    fn begin_save(mut self: Pin<&mut Self>) -> CancellationToken {
        let token = CancellationToken::new();
        self.as_mut().rust_mut().write_token = token.clone();
        self.as_mut().rust_mut().can_cancel_save = true;
        self.as_mut().can_cancel_save_changed();
        token
    }

    fn end_save(mut self: Pin<&mut Self>) {
        if self.rust().can_cancel_save {
            self.as_mut().rust_mut().can_cancel_save = false;
            self.as_mut().can_cancel_save_changed();
        }
    }

    fn start_presets(mut self: Pin<&mut Self>, change: Option<PresetEdit>) {
        let Some(runtime) = crate::runtime_handle() else {
            return;
        };
        self.as_mut().rust_mut().busy = true;
        self.as_mut().busy_changed();
        let expected = self.rust().rename_presets_json.to_string();
        let writing = change.is_some();
        let token = writing.then(|| self.as_mut().begin_save());
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let task = tokio::task::spawn_blocking(move || {
                rename_presets(change, &expected, &|| {
                    token.as_ref().is_some_and(CancellationToken::is_cancelled)
                })
            });
            let result = finish_worker(task, writing).await;
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                model.as_mut().end_save();
                match result {
                    Err(error) if error.code == "cancelled" => {},
                    Ok(presets) => {
                        let name = presets
                            .deleted
                            .as_ref()
                            .and_then(|(_, v)| v.as_inline_table()?.get("name")?.as_str())
                            .unwrap_or_default();
                        model.as_mut().rust_mut().deleted_preset_name = QString::from(name);
                        model.as_mut().rust_mut().deleted_preset = presets.deleted;
                        model.as_mut().rust_mut().rename_presets_json =
                            QString::from(&presets.json);
                        model.as_mut().rust_mut().error = QString::default();
                        model.as_mut().rust_mut().details = QString::default();
                    },
                    Err(error) => {
                        model.as_mut().rust_mut().error = QString::from(error.code);
                        model.as_mut().rust_mut().details = QString::from(&error.details);
                    },
                }
                model.as_mut().rust_mut().busy = false;
                model.as_mut().rename_presets_json_changed();
                model.as_mut().deleted_preset_name_changed();
                model.as_mut().error_changed();
                model.as_mut().details_changed();
                model.as_mut().busy_changed();
            }));
        });
    }
    fn initialize(mut self: Pin<&mut Self>) {
        // Project the already completed startup read before config.toml's async
        // request. Its success/failure must never hide the independent views issue.
        self.as_mut().rust_mut().view_state_error =
            QString::from(crate::view_store::startup_error());
        self.as_mut().rust_mut().view_state_folder_uri = crate::view_store::views_path()
            .and_then(|path| crate::view_store::folder_uri(&path))
            .map(|uri| QString::from(&uri))
            .unwrap_or_default();
        self.as_mut().view_state_error_changed();
        self.as_mut().view_state_folder_uri_changed();
        if *self.busy() {
            return;
        }
        self.as_mut().start(None);
    }

    fn request_size_units(mut self: Pin<&mut Self>, units: QString) {
        if *self.busy() || !*self.ready() {
            return;
        }
        if let Some(unit) = SizeUnits::parse(&units.to_string()) {
            self.as_mut().start(Some(Change::SizeUnits(unit)));
        }
    }

    fn request_drag_open_folder_ms(mut self: Pin<&mut Self>, ms: i32) {
        if !*self.busy() && *self.ready() && (600..=900).contains(&ms) {
            self.as_mut().start(Some(Change::DragOpen(ms)));
        }
    }

    fn request_scroll_limit(mut self: Pin<&mut Self>, pixels: i32) {
        if !*self.busy() && *self.ready() && (40..=2000).contains(&pixels) {
            self.as_mut().start(Some(Change::ScrollLimit(pixels)));
        }
    }

    fn request_single_click_open(mut self: Pin<&mut Self>, enabled: bool) {
        if *self.busy() || !*self.ready() {
            return;
        }
        self.as_mut().start(Some(Change::SingleClick(enabled)));
    }

    fn request_auto_mount_removable(mut self: Pin<&mut Self>, enabled: bool) {
        if *self.ready() && !*self.busy() {
            self.as_mut().start(Some(Change::AutoMount(enabled)));
        }
    }

    fn request_telemetry(mut self: Pin<&mut Self>, enabled: bool) {
        if *self.ready() && !*self.busy() {
            self.as_mut().start(Some(Change::Telemetry(enabled)));
        }
    }

    fn request_hover_preview(mut self: Pin<&mut Self>, enabled: bool) {
        if *self.busy() || !*self.ready() {
            return;
        }
        self.as_mut().start(Some(Change::HoverPreview(enabled)));
    }
    fn request_list_thumbnail_size(mut self: Pin<&mut Self>, size: i32) {
        if !matches!(size, 0 | 32 | 48 | 64) || *self.busy() || !*self.ready() {
            return;
        }
        self.as_mut().start(Some(Change::ListThumbnailSize(size)));
    }
    fn request_row_rules(mut self: Pin<&mut Self>, size: i32) {
        if !matches!(size, 0..=31) || *self.busy() || !*self.ready() {
            return;
        }
        self.as_mut().start(Some(Change::RowRules(size)));
    }
    fn request_icon_caption(mut self: Pin<&mut Self>, choice: i32) {
        if !matches!(choice, 0..=5) || *self.busy() || !*self.ready() {
            return;
        }
        self.as_mut().start(Some(Change::IconCaption(choice)));
    }

    fn request_selection_boxes(mut self: Pin<&mut Self>, enabled: bool) {
        if *self.busy() || !*self.ready() {
            return;
        }
        self.as_mut().start(Some(Change::SelectionBoxes(enabled)));
    }
    fn request_qt_appearance(mut self: Pin<&mut Self>, enabled: bool) {
        if *self.busy() || !*self.ready() {
            return;
        }
        self.as_mut().start(Some(Change::QtAppearance(enabled)));
    }

    fn request_rename_select_basename_only(mut self: Pin<&mut Self>, enabled: bool) {
        if *self.busy() || !*self.ready() {
            return;
        }
        self.as_mut().start(Some(Change::RenameSelection(enabled)));
    }

    fn request_ui_scale(mut self: Pin<&mut Self>, percent: i32) {
        if *self.busy() || !*self.ready() || !valid_ui_scale(percent) {
            return;
        }
        self.as_mut().start(Some(Change::UiScale(percent)));
    }

    fn request_reduce_motion(mut self: Pin<&mut Self>, enabled: bool) {
        if *self.busy() || !*self.ready() {
            return;
        }
        self.as_mut().start(Some(Change::ReduceMotion(enabled)));
    }

    fn request_high_contrast(mut self: Pin<&mut Self>, enabled: bool) {
        if *self.busy() || !*self.ready() {
            return;
        }
        self.as_mut().start(Some(Change::HighContrast(enabled)));
    }

    fn request_density(mut self: Pin<&mut Self>, enabled: i32) {
        if !(0..=2).contains(&enabled) || *self.busy() || !*self.ready() {
            return;
        }
        self.as_mut().start(Some(Change::Density(enabled)));
    }

    fn request_theme_mode(mut self: Pin<&mut Self>, enabled: i32) {
        if !(0..=2).contains(&enabled) || *self.busy() || !*self.ready() {
            return;
        }
        self.as_mut().start(Some(Change::ThemeMode(enabled)));
    }

    fn start(mut self: Pin<&mut Self>, requested: Option<Change>) {
        let Some(runtime) = crate::runtime_handle() else {
            self.as_mut()
                .finish(Err(Failure::new("runtime", "runtime unavailable")), requested.is_none());
            return;
        };
        self.as_mut().rust_mut().busy = true;
        self.as_mut().busy_changed();
        let token = requested.map(|_| self.as_mut().begin_save());
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let task = tokio::task::spawn_blocking(move || {
                let path = config_path()
                    .ok_or_else(|| Failure::new("read", "no absolute configuration directory"))?;
                match requested {
                    Some(change) => save_setting_until(&path, change, &|| {
                        token.as_ref().is_some_and(CancellationToken::is_cancelled)
                    })
                    .map(|values| (values, None)),
                    None => load_config(&path),
                }
            });
            let result = finish_worker(task, requested.is_some()).await;
            // The Qt queue's weak owner prevents callbacks into a destroyed engine.
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                model.as_mut().end_save();
                model.as_mut().finish(result, requested.is_none())
            }));
        });
    }

    fn finish(mut self: Pin<&mut Self>, result: Result<LoadedConfig, Failure>, loading: bool) {
        let previously_enabled = *self.auto_mount_removable();
        match result {
            Err(error) if error.code == "cancelled" => {},
            Ok((
                (
                    single_click,
                    hover_preview,
                    rename_basename,
                    speed,
                    units,
                    ui_scale,
                    reduce_motion,
                    high_contrast,
                    density,
                    theme_mode,
                    drag_open_folder_ms,
                    DesktopPolicy {
                        telemetry,
                        auto_mount,
                        selection_boxes,
                        qt_appearance,
                        list_thumbnail_size,
                        row_rules,
                        icon_caption,
                        explicit_view_policy,
                    },
                ),
                bindings,
            )) => {
                let name = QString::from(units.map_or("", SizeUnits::name));
                if &name != self.size_units() {
                    self.as_mut().rust_mut().size_units = name;
                    self.as_mut().size_units_changed();
                }
                if let Some(json) = bindings {
                    self.as_mut().rust_mut().bindings_json = QString::from(&json);
                    self.as_mut().bindings_json_changed();
                }
                self.as_mut().rust_mut().scroll_limit = speed;
                self.as_mut().rust_mut().single_click_open = single_click;
                self.as_mut().rust_mut().auto_mount_removable = auto_mount;
                self.as_mut().rust_mut().telemetry_enabled = telemetry.unwrap_or(false);
                self.as_mut().rust_mut().telemetry_decided = telemetry.is_some();
                self.as_mut().rust_mut().hover_preview = hover_preview;
                self.as_mut().rust_mut().explicit_view_policy = explicit_view_policy;
                self.as_mut().rust_mut().list_thumbnail_size = list_thumbnail_size;
                self.as_mut().rust_mut().row_rules = row_rules;
                self.as_mut().rust_mut().icon_caption = icon_caption;
                self.as_mut().rust_mut().selection_boxes = selection_boxes;
                self.as_mut().rust_mut().qt_appearance = qt_appearance;
                self.as_mut().rust_mut().rename_select_basename_only = rename_basename;
                self.as_mut().rust_mut().ui_scale = ui_scale;
                self.as_mut().rust_mut().reduce_motion = reduce_motion;
                self.as_mut().rust_mut().high_contrast = high_contrast;
                self.as_mut().rust_mut().density = density;
                self.as_mut().rust_mut().theme_mode = theme_mode;
                self.as_mut().rust_mut().drag_open_folder_ms = drag_open_folder_ms;
                self.as_mut().rust_mut().error = QString::default();
                self.as_mut().rust_mut().details = QString::default();
            },
            Err(error) => {
                tracing::warn!(target: "hics_files", component = "preferences", code = %error.code, "hics preferences {}:", error.code);
                // Failed saves retain the committed policy. Invalid loads use the documented default.
                if loading {
                    self.as_mut().rust_mut().scroll_limit = 1200;
                    self.as_mut().rust_mut().single_click_open = false;
                    self.as_mut().rust_mut().auto_mount_removable = false;
                    self.as_mut().rust_mut().telemetry_enabled = false;
                    self.as_mut().rust_mut().telemetry_decided = false;
                    self.as_mut().rust_mut().hover_preview = false;
                    self.as_mut().rust_mut().explicit_view_policy = 0;
                    self.as_mut().rust_mut().list_thumbnail_size = 0;
                    self.as_mut().rust_mut().row_rules = 0;
                    self.as_mut().rust_mut().icon_caption = 5;
                    self.as_mut().rust_mut().selection_boxes = false;
                    self.as_mut().rust_mut().qt_appearance = false;
                    self.as_mut().rust_mut().rename_select_basename_only = true;
                    self.as_mut().rust_mut().ui_scale = 100;
                    self.as_mut().rust_mut().reduce_motion = false;
                    self.as_mut().rust_mut().high_contrast = false;
                    self.as_mut().rust_mut().density = 0;
                    self.as_mut().rust_mut().theme_mode = 0;
                    self.as_mut().rust_mut().drag_open_folder_ms = 700;
                }
                self.as_mut().rust_mut().error = QString::from(error.code);
                self.as_mut().rust_mut().details = QString::from(&error.details);
            },
        }
        self.as_mut().rust_mut().ready = true;
        self.as_mut().rust_mut().busy = false;
        self.as_mut().scroll_limit_changed();
        if *self.auto_mount_removable() != previously_enabled {
            let qt = self.qt_thread();
            crate::mount_signals::configure(*self.auto_mount_removable(), move || {
                crate::delivery(qt.queue(|model| {
                    crate::require_gui_thread();
                    if *model.auto_mount_removable() {
                        model.auto_mount_failed();
                    }
                }));
            });
            self.as_mut().auto_mount_removable_changed();
        }
        self.as_mut().single_click_open_changed();
        self.as_mut().telemetry_enabled_changed();
        self.as_mut().telemetry_decided_changed();
        self.as_mut().hover_preview_changed();
        self.as_mut().explicit_view_policy_changed();
        self.as_mut().list_thumbnail_size_changed();
        self.as_mut().row_rules_changed();
        self.as_mut().icon_caption_changed();
        self.as_mut().selection_boxes_changed();
        self.as_mut().qt_appearance_changed();
        self.as_mut().rename_select_basename_only_changed();
        self.as_mut().ui_scale_changed();
        self.as_mut().reduce_motion_changed();
        self.as_mut().high_contrast_changed();
        self.as_mut().density_changed();
        self.as_mut().theme_mode_changed();
        self.as_mut().drag_open_folder_ms_changed();
        self.as_mut().error_changed();
        self.as_mut().details_changed();
        self.as_mut().ready_changed();
        self.as_mut().busy_changed();
        if loading {
            self.as_mut().start_presets(None);
        }
    }
}

impl SizeUnits {
    fn parse(name: &str) -> Option<Self> {
        match name {
            "si" => Some(Self::Si),
            "iec" => Some(Self::Iec),
            "bytes" => Some(Self::Bytes),
            _ => None,
        }
    }
    fn name(self) -> &'static str {
        match self {
            Self::Si => "si",
            Self::Iec => "iec",
            Self::Bytes => "bytes",
        }
    }
}

// Use the same URI and single locked read-modify-write as the other view fields.
// ViewState stores icon pixels, not indices into a particular QML theme.
fn remember_zoom(
    store: &mut hics_fm_core::ViewStore,
    key: &hics_fm_core::FolderKey<'_>,
    zoom: u16,
) -> bool {
    let state = {
        let mut settings = store.resolve(key);
        settings.zoom = zoom;
        settings
    };
    store.remember_if_changed(key, &state)
}

/// Register the application's validated, read-only crash viewer before starting Qt.
///
/// # Errors
/// A second registration cannot replace an active reader.
pub fn install_report_reader(reader: fn(bool) -> io::Result<String>) -> io::Result<()> {
    READER.set(reader).map_err(|_| io::ErrorKind::AlreadyExists.into())
}

fn report_text(native: bool) -> String {
    match READER.get().map(|read| read(native)) {
        Some(Ok(text)) => text.trim_end().to_owned(),
        Some(Err(e)) if e.kind() == io::ErrorKind::NotFound => String::new(),
        _ => "!".into(),
    }
}

pub(crate) fn config_path() -> Option<PathBuf> {
    // Reuse the existing XDG policy rather than introducing a second home resolver.
    crate::view_store::views_path().map(|path| path.with_file_name("config.toml"))
}

fn read(path: &Path) -> Result<Option<Vec<u8>>, Failure> {
    Ok(read_pinned(path)?.map(|(_, bytes)| bytes))
}

fn read_pinned(path: &Path) -> Result<Option<(fs::File, Vec<u8>)>, Failure> {
    let (parent, file) = match crate::view_store::pinned::open_input(path) {
        Ok(pair) => pair,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(Failure::new("read", error)),
    };
    if !file.metadata().map_err(|error| Failure::new("read", error))?.is_file() {
        return Err(Failure::new("read", "config.toml must be a regular file"));
    }
    let mut bytes = Vec::new();
    file.take(MAX_CONFIG_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| Failure::new("read", error))?;
    if bytes.len() as u64 > MAX_CONFIG_BYTES {
        return Err(Failure::new("too_large", "config.toml exceeds 1 MiB"));
    }
    Ok(Some((parent, bytes)))
}

pub(crate) fn remember_exec_double_click(value: &str) {
    let encoded = match value {
        "open" => 1,
        "launch" => 2,
        _ => 0,
    };
    EXEC_REMEMBERED.store(encoded, std::sync::atomic::Ordering::Relaxed);
}

/// A configured value wins; without one the session remembers the first answer.
pub(crate) fn resolve_exec_double_click(configured: Option<&str>, remembered: u8) -> &'static str {
    match configured {
        Some("open") => "open",
        Some("launch") => "launch",
        Some("ask") => "ask",
        _ => match remembered {
            1 => "open",
            2 => "launch",
            _ => "ask",
        },
    }
}

/// `view.exec_double_click` controls how an executable double-click is handled.
pub(crate) fn exec_double_click() -> &'static str {
    let configured = config_path()
        .and_then(|path| read(&path).ok().flatten())
        .and_then(|bytes| decode(&bytes).ok())
        .and_then(|doc| {
            doc.get("view")
                .and_then(|view| view.get("exec_double_click"))
                .and_then(toml_edit::Item::as_str)
                .map(str::to_owned)
        });
    resolve_exec_double_click(configured.as_deref(), remembered_exec_mode())
}

fn remembered_exec_mode() -> u8 {
    EXEC_REMEMBERED.load(std::sync::atomic::Ordering::Relaxed)
}

pub(crate) fn copy_settings() -> CopySettings {
    let Some(path) = config_path() else { return CopySettings::default() };
    let bytes = match read(&path) {
        Ok(None) => return CopySettings { reflink: true, normal_batch: false },
        Ok(Some(bytes)) => bytes,
        Err(_) => return CopySettings::default(),
    };
    copy_settings_from(&bytes)
}

mod decode;

fn copy_settings_from(bytes: &[u8]) -> CopySettings {
    let Ok(doc) = decode(bytes) else { return CopySettings::default() };
    let copy = doc.get("ops").and_then(|ops| ops.get("copy"));
    CopySettings {
        reflink: copy
            .and_then(|c| c.get("reflink"))
            .and_then(toml_edit::Item::as_bool)
            .unwrap_or(true),
        normal_batch: copy
            .and_then(|c| c.get("batch_durability"))
            .and_then(toml_edit::Item::as_str)
            == Some("normal"),
    }
}

pub(crate) fn show_gps(path: Option<&Path>) -> bool {
    path.and_then(|p| read(p).ok().flatten())
        .and_then(|bytes| decode(&bytes).ok())
        .and_then(|doc| {
            doc.get("org.hics.files.meta.show_gps")
                .or_else(|| doc.get("meta")?.get("show_gps"))?
                .as_bool()
        })
        .unwrap_or(false)
}

pub(crate) fn thumbnail_memory_mib(path: Option<&Path>) -> usize {
    path.and_then(|p| read(p).ok().flatten())
        .and_then(|bytes| decode(&bytes).ok())
        .and_then(|doc| {
            doc.get("org.hics.files.thumbs.memory_budget_mib")
                .or_else(|| doc.get("thumbs")?.get("memory_budget_mib"))?
                .as_integer()
        })
        .and_then(|n| usize::try_from(n).ok())
        .filter(|n| (4..=8192).contains(n))
        .unwrap_or(192)
}

/// Selected private L2 codec from `thumbs.l2_codec` or its namespaced spelling.
///
/// The default is `webp`; an invalid or unreadable configuration keeps the
/// documented default and never changes the shared TMS PNG format.
pub(crate) fn thumbnail_l2_codec(path: Option<&Path>) -> &'static str {
    let value = path
        .and_then(|p| read(p).ok().flatten())
        .and_then(|bytes| decode(&bytes).ok())
        .and_then(|doc| {
            doc.get(L2_CODEC)
                .or_else(|| doc.get("thumbs")?.get("l2_codec"))?
                .as_str()
                .map(str::to_owned)
        });
    match value.as_deref() {
        Some("avif") => "avif",
        _ => hics_fm_backend_local::ThumbnailCache::l2_default_codec(),
    }
}

pub(crate) fn thumbnail_budget(path: Option<&Path>) -> u64 {
    let value = path
        .and_then(|p| read(p).ok().flatten())
        .and_then(|bytes| decode(&bytes).ok())
        .and_then(|doc| {
            doc.get("org.hics.files.thumbs.cache_limit_mib")
                .or_else(|| doc.get("thumbs")?.get("cache_limit_mib"))?
                .as_integer()
        });
    hics_fm_meta::thumbnail_budget(value)
}

/// Called on a preview worker on a cache miss. Never open the user's file in tests.
pub(crate) fn thumbnail_policy(path: Option<&Path>) -> hics_fm_backend_local::FailPolicy {
    let mut policy = hics_fm_backend_local::FailPolicy::default();
    let Some(bytes) = path.and_then(|p| read(p).ok().flatten()) else { return policy };
    let Ok(doc) = decode(&bytes) else { return policy };
    if let Some(days) =
        doc.get(FAIL_TTL).and_then(toml_edit::Item::as_integer).and_then(|v| u32::try_from(v).ok())
    {
        policy.ttl_days = days;
    }
    if let Some(all) = doc.get(WRITE_ALL).and_then(toml_edit::Item::as_bool) {
        policy.write_all_classes = all;
    }
    policy
}

// Quoted top-level TOML keys preserve the full namespace without deep nesting.
/// Quick View may lower the decoder ceiling, never raise it.
pub(crate) fn preview_max_pixels(path: Option<&Path>) -> u64 {
    const MAX: u64 = 128_000_000;
    let Some(bytes) = path.and_then(|p| read(p).ok().flatten()) else { return MAX };
    let Ok(doc) = decode(&bytes) else { return MAX };
    doc.get("thumbs")
        .and_then(|v| v.get("preview_max_pixels"))
        .or_else(|| doc.get("org.hics.files.thumbs.preview_max_pixels"))
        .and_then(toml_edit::Item::as_integer)
        .and_then(|n| u64::try_from(n).ok())
        .filter(|n| (1..=MAX).contains(n))
        .unwrap_or(MAX)
}

#[cfg(test)]
fn load_policies(path: &Path) -> Result<Policies, Failure> {
    load_config(path).map(|config| config.0)
}

fn valid_ui_scale(percent: i32) -> bool {
    (100..=200).contains(&percent) && percent % 25 == 0
}

fn load_config(path: &Path) -> Result<LoadedConfig, Failure> {
    let Some((parent, bytes)) = read_pinned(path)? else {
        return Ok((
            (
                false,
                false,
                true,
                1200,
                None,
                100,
                false,
                false,
                0,
                0,
                700,
                DesktopPolicy::default(),
            ),
            Some("{}".into()),
        ));
    };
    let document = decode(&bytes).map_err(|error| {
        if error.code == "version"
            && let Err(reason) = backup_in(&parent, &bytes)
        {
            return Failure::new("backup", reason);
        }
        error
    })?;
    Ok((policies(&document), Some(keyboard::bindings(&document)?)))
}

mod persistence;

#[cfg(test)]
fn load(path: &Path) -> Result<bool, Failure> {
    load_policies(path).map(|policies| policies.0)
}

#[cfg(test)]
mod tests;
