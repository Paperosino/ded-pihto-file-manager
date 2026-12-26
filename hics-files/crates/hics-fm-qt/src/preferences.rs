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
        #[qproperty(QString, size_units, cxx_name = "sizeUnits", READ, NOTIFY)]
        #[qproperty(i32, scroll_limit, cxx_name = "scrollLimit", READ, NOTIFY)]
        #[qproperty(bool, single_click_open, cxx_name = "singleClickOpen", READ, NOTIFY)]
        #[qproperty(bool, offer_telemetry, cxx_name = "offerTelemetry", READ, CONSTANT)]
        #[qproperty(bool, telemetry_enabled, cxx_name = "telemetryEnabled", READ, NOTIFY)]
        #[qproperty(bool, telemetry_decided, cxx_name = "telemetryDecided", READ, NOTIFY)]
        #[qproperty(bool, hover_preview, cxx_name = "hoverPreview", READ, NOTIFY)]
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
        #[qproperty(bool, compact_rows, cxx_name = "compactRows", READ, NOTIFY)]
        #[qproperty(i32, theme_mode, cxx_name = "themeMode", READ, NOTIFY)]
        #[qproperty(i32, drag_open_folder_ms, cxx_name = "dragOpenFolderMs", READ, NOTIFY)]
        #[qproperty(bool, ready, READ, NOTIFY)]
        #[qproperty(bool, busy, READ, NOTIFY)]
        #[qproperty(QString, error, READ, NOTIFY)]
        #[qproperty(QString, details, READ, NOTIFY)]
        #[qproperty(QString, view_state_error, cxx_name = "viewStateError", READ, NOTIFY)]
        #[qproperty(QString, view_state_folder_uri, cxx_name = "viewStateFolderUri", READ, NOTIFY)]
        #[qproperty(QString, rename_presets_json, cxx_name = "renamePresetsJson", READ, NOTIFY)]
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
        #[cxx_name = "requestTelemetry"]
        fn request_telemetry(self: Pin<&mut PreferencesModel>, enabled: bool);
        #[qinvokable]
        #[cxx_name = "requestHoverPreview"]
        fn request_hover_preview(self: Pin<&mut PreferencesModel>, enabled: bool);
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
        #[cxx_name = "requestCompactRows"]
        fn request_compact_rows(self: Pin<&mut PreferencesModel>, enabled: bool);
        #[qinvokable]
        #[cxx_name = "requestThemeMode"]
        fn request_theme_mode(self: Pin<&mut PreferencesModel>, enabled: i32);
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
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use std::{
    fs,
    io::{self, Read, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    pin::Pin,
};
use toml_edit::{DocumentMut, value};

/// Projection of one application-owned preference store, shared by all panels.
pub struct PreferencesModelRust {
    reading_reports: bool,
    bindings_json: QString,
    rename_presets_json: QString,
    size_units: QString,
    scroll_limit: i32,
    single_click_open: bool,
    offer_telemetry: bool,
    telemetry_enabled: bool,
    telemetry_decided: bool,
    hover_preview: bool,
    rename_select_basename_only: bool,
    ui_scale: i32,
    reduce_motion: bool,
    high_contrast: bool,
    compact_rows: bool,
    theme_mode: i32,
    drag_open_folder_ms: i32,
    ready: bool,
    busy: bool,
    error: QString,
    details: QString,
    view_state_error: QString,
    view_state_folder_uri: QString,
}

impl Default for PreferencesModelRust {
    fn default() -> Self {
        Self {
            reading_reports: false,
            bindings_json: QString::from("{}"),
            rename_presets_json: QString::from("[]"),
            size_units: QString::default(),
            scroll_limit: 1200,
            single_click_open: false,
            // Unrelated smoke scenes exercise an already onboarded window.
            offer_telemetry: !std::env::args_os().any(|a| a == "--smoke-test")
                || std::env::var("HICS_FM_SMOKE_PREFERENCES")
                    .is_ok_and(|phase| phase.starts_with("consent-")),
            telemetry_enabled: false,
            telemetry_decided: false,
            hover_preview: false,
            rename_select_basename_only: true,
            ui_scale: 100,
            reduce_motion: false,
            high_contrast: false,
            compact_rows: false,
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

#[derive(Clone, Copy)]
enum Change {
    SizeUnits(SizeUnits),
    ScrollLimit(i32),
    DragOpen(i32),
    SingleClick(bool),
    Telemetry(bool),
    HoverPreview(bool),
    RenameSelection(bool),
    UiScale(i32),
    ReduceMotion(bool),
    HighContrast(bool),
    CompactRows(bool),
    ThemeMode(i32),
}
impl Change {
    fn setting(self) -> (&'static str, &'static str, toml_edit::Item) {
        match self {
            Self::SizeUnits(units) => ("view", "size_units", value(units.name())),
            Self::DragOpen(ms) => ("interaction", "drag_open_folder_ms", value(i64::from(ms))),
            Self::ScrollLimit(n) => ("interaction", "autoscroll_max_px_s", value(i64::from(n))),
            Self::SingleClick(enabled) => ("view", "single_click_open", value(enabled)),
            Self::Telemetry(enabled) => ("telemetry", "enabled", value(enabled)),
            Self::HoverPreview(enabled) => ("view", "hover_preview", value(enabled)),
            Self::RenameSelection(enabled) => {
                ("interaction", "rename_select_basename_only", value(enabled))
            },
            Self::UiScale(percent) => ("a11y", "ui_scale", value(i64::from(percent))),
            Self::ReduceMotion(enabled) => ("a11y", "reduce_motion", value(enabled)),
            Self::HighContrast(enabled) => ("a11y", "high_contrast", value(enabled)),
            Self::CompactRows(enabled) => ("a11y", "compact_rows", value(enabled)),
            Self::ThemeMode(enabled) => ("a11y", "theme_mode", value(i64::from(enabled))),
        }
    }
}

#[derive(Debug)]
struct Failure {
    code: &'static str,
    details: String,
}
impl Failure {
    fn new(code: &'static str, details: impl ToString) -> Self {
        Self { code, details: details.to_string() }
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

type Reader = fn(bool) -> io::Result<String>;
static READER: std::sync::OnceLock<Reader> = std::sync::OnceLock::new();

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
        self.as_mut().start_presets(Some((name.to_string(), Some(spec.to_string()))));
    }
    fn remove_rename_preset(mut self: Pin<&mut Self>, name: QString) {
        if *self.busy() || !*self.ready() {
            return;
        }
        self.as_mut().start_presets(Some((name.to_string(), None)));
    }
    fn start_presets(mut self: Pin<&mut Self>, change: Option<(String, Option<String>)>) {
        let Some(runtime) = crate::runtime_handle() else {
            return;
        };
        self.as_mut().rust_mut().busy = true;
        self.as_mut().busy_changed();
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let result = tokio::time::timeout(
                std::time::Duration::from_secs(2),
                tokio::task::spawn_blocking(move || rename_presets(change)),
            )
            .await
            .unwrap_or_else(|_| Ok(Err(Failure::new("worker", "timeout"))))
            .unwrap_or_else(|error| Err(Failure::new("worker", error)));
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                match result {
                    Ok(presets) => {
                        model.as_mut().rust_mut().rename_presets_json = QString::from(&presets);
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

    fn request_compact_rows(mut self: Pin<&mut Self>, enabled: bool) {
        if *self.busy() || !*self.ready() {
            return;
        }
        self.as_mut().start(Some(Change::CompactRows(enabled)));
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
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let task = tokio::task::spawn_blocking(move || {
                let path = config_path()
                    .ok_or_else(|| Failure::new("read", "no absolute configuration directory"))?;
                match requested {
                    Some(change) => save_setting(&path, change).map(|values| (values, None)),
                    None => load_config(&path),
                }
            });
            // Dropping a blocking task on timeout cannot cancel an atomic rename.
            // Never report a failed consent change while it can still commit.
            let result = if matches!(requested, Some(Change::Telemetry(_))) {
                task.await
            } else {
                tokio::time::timeout(std::time::Duration::from_secs(2), task)
                    .await
                    .unwrap_or_else(|_| Ok(Err(Failure::new("worker", "timeout"))))
            }
            .unwrap_or_else(|error| Err(Failure::new("worker", error)));
            // The Qt queue's weak owner prevents callbacks into a destroyed engine.
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                model.as_mut().finish(result, requested.is_none())
            }));
        });
    }

    fn finish(mut self: Pin<&mut Self>, result: Result<LoadedConfig, Failure>, loading: bool) {
        match result {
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
                    compact_rows,
                    theme_mode,
                    drag_open_folder_ms,
                    telemetry,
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
                self.as_mut().rust_mut().telemetry_enabled = telemetry.unwrap_or(false);
                self.as_mut().rust_mut().telemetry_decided = telemetry.is_some();
                self.as_mut().rust_mut().hover_preview = hover_preview;
                self.as_mut().rust_mut().rename_select_basename_only = rename_basename;
                self.as_mut().rust_mut().ui_scale = ui_scale;
                self.as_mut().rust_mut().reduce_motion = reduce_motion;
                self.as_mut().rust_mut().high_contrast = high_contrast;
                self.as_mut().rust_mut().compact_rows = compact_rows;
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
                    self.as_mut().rust_mut().telemetry_enabled = false;
                    self.as_mut().rust_mut().telemetry_decided = false;
                    self.as_mut().rust_mut().hover_preview = false;
                    self.as_mut().rust_mut().rename_select_basename_only = true;
                    self.as_mut().rust_mut().ui_scale = 100;
                    self.as_mut().rust_mut().reduce_motion = false;
                    self.as_mut().rust_mut().high_contrast = false;
                    self.as_mut().rust_mut().compact_rows = false;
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
        self.as_mut().single_click_open_changed();
        self.as_mut().telemetry_enabled_changed();
        self.as_mut().telemetry_decided_changed();
        self.as_mut().hover_preview_changed();
        self.as_mut().rename_select_basename_only_changed();
        self.as_mut().ui_scale_changed();
        self.as_mut().reduce_motion_changed();
        self.as_mut().high_contrast_changed();
        self.as_mut().compact_rows_changed();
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

pub(crate) fn config_path() -> Option<PathBuf> {
    // Reuse the existing XDG policy rather than introducing a second home resolver.
    crate::view_store::views_path().map(|path| path.with_file_name("config.toml"))
}

const MAX_CONFIG_BYTES: u64 = 1024 * 1024;

fn read(path: &Path) -> Result<Option<Vec<u8>>, Failure> {
    // A config path may be a FIFO or device. Open without waiting for a writer,
    // then validate the opened descriptor (not a racy path metadata snapshot).
    // Symlinks to regular files remain readable, as before.
    let file = match fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(path)
    {
        Ok(file) => file,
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
    Ok(Some(bytes))
}

/// Read once per job on a blocking worker. An unreadable policy must
/// never silently opt the user back into sharing extents.
static EXEC_REMEMBERED: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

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

#[derive(Clone, Copy, Default)]
pub(crate) struct CopySettings {
    pub reflink: bool,
    pub normal_batch: bool,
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

const FAIL_TTL: &str = "org.hics.files.thumbs.fail_ttl_days";
const WRITE_ALL: &str = "org.hics.files.thumbs.write_all_classes";
const L2_CODEC: &str = "org.hics.files.thumbs.l2_codec";

mod decode;
use decode::*;

#[cfg(test)]
fn load_policies(path: &Path) -> Result<Policies, Failure> {
    load_config(path).map(|config| config.0)
}

fn valid_ui_scale(percent: i32) -> bool {
    (100..=200).contains(&percent) && percent % 25 == 0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SizeUnits {
    Si,
    Iec,
    Bytes,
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

type Policies =
    (bool, bool, bool, i32, Option<SizeUnits>, i32, bool, bool, bool, i32, i32, Option<bool>);
type LoadedConfig = (Policies, Option<String>);

fn load_config(path: &Path) -> Result<LoadedConfig, Failure> {
    let Some(bytes) = read(path)? else {
        return Ok((
            (false, false, true, 1200, None, 100, false, false, false, 0, 700, None),
            Some("{}".into()),
        ));
    };
    let document = decode(&bytes).map_err(|error| {
        if error.code == "version" {
            if let Err(reason) = backup(path, &bytes) {
                return Failure::new("backup", reason);
            }
        }
        error
    })?;
    Ok((policies(&document), Some(keyboard::bindings(&document)?)))
}

fn policies(document: &DocumentMut) -> Policies {
    let a11y = document.get("a11y");
    (
        document
            .get("view")
            .and_then(|table| table.get("single_click_open"))
            .and_then(toml_edit::Item::as_bool)
            .unwrap_or(false),
        document
            .get("view")
            .and_then(|table| table.get("hover_preview"))
            .and_then(toml_edit::Item::as_bool)
            .unwrap_or(false),
        document
            .get("interaction")
            .and_then(|table| table.get("rename_select_basename_only"))
            .and_then(toml_edit::Item::as_bool)
            .unwrap_or(true),
        document
            .get("interaction")
            .and_then(|table| table.get("autoscroll_max_px_s"))
            .and_then(toml_edit::Item::as_integer)
            .and_then(|n| i32::try_from(n).ok())
            .unwrap_or(1200),
        document
            .get("view")
            .and_then(|view| view.get("size_units"))
            .and_then(toml_edit::Item::as_str)
            .and_then(SizeUnits::parse),
        a11y.and_then(|table| table.get("ui_scale"))
            .and_then(toml_edit::Item::as_integer)
            .and_then(|n| i32::try_from(n).ok())
            .filter(|n| valid_ui_scale(*n))
            .unwrap_or(100),
        a11y.and_then(|table| table.get("reduce_motion"))
            .and_then(toml_edit::Item::as_bool)
            .unwrap_or(false),
        a11y.and_then(|table| table.get("high_contrast"))
            .and_then(toml_edit::Item::as_bool)
            .unwrap_or(false),
        a11y.and_then(|table| table.get("compact_rows"))
            .and_then(toml_edit::Item::as_bool)
            .unwrap_or(false),
        a11y.and_then(|table| table.get("theme_mode"))
            .and_then(toml_edit::Item::as_integer)
            .and_then(|v| i32::try_from(v).ok())
            .unwrap_or(0),
        document
            .get("interaction")
            .and_then(|t| t.get("drag_open_folder_ms"))
            .and_then(toml_edit::Item::as_integer)
            .and_then(|n| i32::try_from(n).ok())
            .unwrap_or(700),
        document.get("telemetry").and_then(|table| {
            let enabled = table.get("enabled")?.as_bool()?;
            // A legacy true alone never acknowledges this disclosure.
            (!enabled
                || table.get("consent_version").and_then(toml_edit::Item::as_integer) == Some(1))
            .then_some(enabled)
        }),
    )
}

#[cfg(test)]
fn load(path: &Path) -> Result<bool, Failure> {
    load_policies(path).map(|policies| policies.0)
}

mod persistence;
pub(crate) use persistence::write_atomic;
use persistence::*;

#[cfg(test)]
mod tests {
    //! tests module for preferences.
    use super::*;
    type TestResult = Result<(), Box<dyn std::error::Error>>;

    #[test]
    fn thumbnail_budget_validates_both_config_spellings() -> TestResult {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("prefs.toml");
        for key in ["thumbs.cache_limit_mib", r#""org.hics.files.thumbs.cache_limit_mib""#] {
            for n in [32, 64, 768, 8192, 9000] {
                let body = format!("version=1\n{key}={n}\n");
                let valid = (64..=8192).contains(&n);
                assert_eq!(decode(body.as_bytes()).is_ok(), valid, "config {body}");
                std::fs::write(&path, body)?;
                assert_eq!(
                    thumbnail_budget(Some(&path)),
                    if valid { n << 20 } else { 512 << 20 },
                    "budget {key} {n}"
                );
            }
        }
        Ok(())
    }
    #[test]
    fn folder_zoom_preserves_fields_and_respects_inheritance_and_capacity() {
        use hics_fm_core::{FolderKey, ViewState, ViewStore};
        let mut store = ViewStore::new(2);
        let a = FolderKey { path: "file:///a", important: false };
        let b = FolderKey { path: "file:///b", important: false };
        let child = FolderKey { path: "file:///a/%FF", important: false };
        store.remember(&a, &{
            let mut settings = ViewState::default();
            settings.column_widths = [300, 0, 0, 0];
            settings.sort_descending = true;
            settings
        });
        assert!(remember_zoom(&mut store, &a, 48), "zoom 48 not recorded for first folder");
        assert!(!remember_zoom(&mut store, &a, 48), "identical zoom caused redundant write");
        let restored = store.resolve(&a);
        assert_eq!(restored.column_widths[0], 300);
        assert!(restored.sort_descending, "zoom change discarded descending order");
        assert_eq!(store.resolve(&child).zoom, 48);
        assert_eq!(store.resolve(&b).zoom, 0);
        assert!(remember_zoom(&mut store, &child, 32), "child override 32 not recorded");
        assert_eq!(store.resolve(&a).zoom, 48);
        assert_eq!(store.resolve(&child).zoom, 32);
        assert!(remember_zoom(&mut store, &b, 16), "second folder zoom 16 not recorded");
        assert_eq!(store.len(), 2);
        assert_eq!(store.resolve(&child).zoom, 32);
    }

    #[test]
    fn invalid_config_repair_preserves_unknown_keys() -> TestResult {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("config.toml");
        let original = "version=1\n[future]\noption='untouched'\n[view]\nsize_units='invalid'\nfuture_nested=7\n[kbd.bindings]\n\"future.action\"=[\"Ctrl+Shift+F\"]\n[ops.copy]\nfuture_copy=1\n[search.index]\nfuture_index=2\n[[ops.rename_presets]]\nfuture_meta=1\n";
        std::fs::write(&path, original)?;
        save(&path, true).map_err(|error| format!("{error:?}"))?;
        let text = std::fs::read_to_string(&path)?;
        let document = text.parse::<DocumentMut>()?;
        assert_eq!(
            document.get("future").and_then(|v| v.get("option")).and_then(|v| v.as_str()),
            Some("untouched"),
            "repair must preserve unknown top-level keys: {text}"
        );
        assert_eq!(
            document["view"]["future_nested"].as_integer(),
            Some(7),
            "repair must preserve unknown keys inside known tables: {text}"
        );
        assert_eq!(
            document["kbd"]["bindings"]["future.action"][0].as_str(),
            Some("Ctrl+Shift+F"),
            "repair must preserve unknown action bindings: {text}"
        );
        assert_eq!(
            document["ops"]["copy"]["future_copy"].as_integer(),
            Some(1),
            "repair must preserve unknown keys under ops.copy: {text}"
        );
        assert_eq!(
            document["search"]["index"]["future_index"].as_integer(),
            Some(2),
            "repair must preserve unknown keys under search.index: {text}"
        );
        assert!(
            text.contains("future_meta"),
            "repair must preserve unknown keys inside rename presets: {text}"
        );
        assert_eq!(
            document.get("view").and_then(|v| v.get("single_click_open")).and_then(|v| v.as_bool()),
            Some(true),
            "explicit change must be applied: {text}"
        );
        Ok(())
    }

    #[test]
    fn rename_preset_update_preserves_unknown_fields() -> TestResult {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("config.toml");
        std::fs::write(
            &path,
            "version=1\n[ops]\nrename_presets = [{ name = \"P\", spec = { pattern = \"x\" }, future_meta = 1 }]\n",
        )?;
        rename_presets_at(&path, Some(("P".into(), Some(r#"{"pattern":"y"}"#.into()))))
            .map_err(|error| format!("{error:?}"))?;
        let text = std::fs::read_to_string(&path)?;
        let document = text.parse::<DocumentMut>()?;
        assert_eq!(
            document["ops"]["rename_presets"][0]["future_meta"].as_integer(),
            Some(1),
            "updated preset must preserve unknown fields: {text}"
        );
        assert_eq!(
            document["ops"]["rename_presets"][0]["spec"]["pattern"].as_str(),
            Some("y"),
            "updated preset must carry the new spec: {text}"
        );
        Ok(())
    }

    #[test]
    fn rename_selection_defaults_and_shared_writes_preserve_other_policy() -> TestResult {
        let root = tempfile::tempdir()?;
        let path = root.path().join("config.toml");
        assert!(
            PreferencesModelRust::default().rename_select_basename_only,
            "basename selection default disabled"
        );
        assert_eq!(
            load_policies(&path).map_err(|failure| failure.details)?,
            (false, false, true, 1200, None, 100, false, false, false, 0, 700, None)
        );
        fs::write(
            &path,
            "version = 1\n[view]\nsingle_click_open = true\n[interaction]\nrename_select_basename_only = true # selection\nfuture_option = 42\n",
        )?;
        assert_eq!(
            save_setting(&path, Change::RenameSelection(false))
                .map_err(|failure| failure.details)?,
            (true, false, false, 1200, None, 100, false, false, false, 0, 700, None)
        );
        assert_eq!(
            load_policies(&path).map_err(|failure| failure.details)?,
            (true, false, false, 1200, None, 100, false, false, false, 0, 700, None)
        );
        save(&path, false).map_err(|failure| failure.details)?;
        assert_eq!(
            load_policies(&path).map_err(|failure| failure.details)?,
            (false, false, false, 1200, None, 100, false, false, false, 0, 700, None)
        );
        let text = fs::read_to_string(&path)?;
        assert!(text.contains("# selection"), "rename policy write lost selection comment");
        assert!(text.contains("future_option = 42"), "rename policy write removed future_option");
        for invalid in [
            "version = 1\ninteraction = false\n",
            "version = 1\n[interaction]\nrename_select_basename_only = 'false'\n",
        ] {
            assert!(
                decode(invalid.as_bytes()).is_err(),
                "invalid preference accepted: {invalid:?}"
            );
        }
        Ok(())
    }

    #[test]
    fn size_policy_roundtrips_and_survives_other_edits() -> TestResult {
        let root = tempfile::tempdir()?;
        let path = root.path().join("config.toml");
        fs::write(&path, "version=1\n[view]\nsize_units='si' # unit\nkeep=7\n")?;
        for unit in [SizeUnits::Bytes, SizeUnits::Iec, SizeUnits::Si] {
            save_setting(&path, Change::SizeUnits(unit)).map_err(|e| e.details)?;
            save(&path, true).map_err(|e| e.details)?;
            assert_eq!(
                load_policies(&path).map_err(|e| e.details)?,
                (true, false, true, 1200, Some(unit), 100, false, false, false, 0, 700, None)
            );
            let text = fs::read_to_string(&path)?;
            assert!(
                text.contains("# unit") && text.contains("keep=7"),
                "unit {unit:?} lost adjacent settings: {text}"
            );
        }
        for bad in ["12", "'unknown'", "false"] {
            let config = format!("version=1\n[view]\nsize_units={bad}");
            assert!(decode(config.as_bytes()).is_err(), "accepted invalid view.size_units={bad}");
        }
        Ok(())
    }

    #[test]
    fn unknown_keys_survive_roundtrip() -> TestResult {
        let root = tempfile::tempdir()?;
        let path = root.path().join("config.toml");
        fs::write(
            &path,
            "# keep this comment\nversion = 1\n[view]\nzoom = 48\nsingle_click_open = false # click policy\n[future]\noption = 'untouched'\n",
        )?;
        save(&path, true).map_err(|failure| failure.details)?;
        assert!(
            load(&path).map_err(|failure| failure.details)?,
            "enabled click policy did not reload"
        );
        let text = fs::read_to_string(&path)?;
        assert!(text.contains("# keep this comment"), "saving policy removed unrelated comment");
        assert!(text.contains("# click policy"), "saving policy lost click comment");
        let document = text.parse::<DocumentMut>()?;
        assert_eq!(document["view"]["zoom"].as_integer(), Some(48));
        assert_eq!(
            document.get("future").and_then(|v| v.get("option")).and_then(|v| v.as_str()),
            Some("untouched")
        );
        save(&path, false).map_err(|failure| failure.details)?;
        assert!(
            !load(&path).map_err(|failure| failure.details)?,
            "disabled click policy reloaded as enabled"
        );
        Ok(())
    }

    #[test]
    fn explicit_repair_keeps_exact_bad_bytes_and_existing_backup() -> TestResult {
        for invalid in [
            b"version = 9\n".as_slice(),
            b"invalid\xff",
            b"version = 1\n[view]\nsingle_click_open = 1\n",
        ] {
            let root = tempfile::tempdir()?;
            let path = root.path().join("config.toml");
            fs::write(&path, invalid)?;
            fs::write(root.path().join("config.toml.bak"), b"older backup")?;
            assert!(load(&path).is_err(), "damaged config accepted before repair");
            assert_eq!(fs::read(&path)?, invalid, "reading must not mutate the config");
            if invalid.starts_with(b"version = 9") {
                assert_eq!(fs::read(root.path().join("config.toml.bak.1"))?, invalid);
                assert!(load(&path).is_err(), "damaged config unexpectedly readable during backup");
                hics_fm_test_fs::assert_absent!(root.path().join("config.toml.bak.2"));
            }
            save(&path, true).map_err(|failure| failure.details)?;
            assert_eq!(fs::read(root.path().join("config.toml.bak"))?, b"older backup");
            assert_eq!(fs::read(root.path().join("config.toml.bak.1"))?, invalid);
            assert!(
                load(&path).map_err(|failure| failure.details)?,
                "repaired config did not restore enabled policy"
            );
        }
        Ok(())
    }

    #[test]
    fn non_regular_configs_are_refused_without_waiting_for_a_fifo_writer() -> TestResult {
        use std::{
            ffi::CString,
            os::unix::{ffi::OsStrExt, fs::symlink},
        };
        let root = tempfile::tempdir()?;
        let fifo = root.path().join("fifo.toml");
        let name = CString::new(fifo.as_os_str().as_bytes())?;
        rustix::fs::mkfifoat(
            rustix::fs::CWD,
            name.as_c_str(),
            rustix::fs::Mode::from_bits_retain(0o600),
        )
        .map_err(io::Error::from)?;
        let failure = load(&fifo).err().ok_or("FIFO config was accepted")?;
        assert_eq!(failure.code, "read");
        let failure = load(root.path()).err().ok_or("directory config was accepted")?;
        assert_eq!(failure.code, "read");
        let regular = root.path().join("regular.toml");
        fs::write(&regular, "version = 1\n[view]\nsingle_click_open = true\n")?;
        let link = root.path().join("linked.toml");
        symlink(&regular, &link)?;
        assert!(
            load(&link).map_err(|failure| failure.details)?,
            "valid policy inaccessible via {link:?}"
        );
        Ok(())
    }

    #[test]
    fn display_policy_roundtrip_and_validation() -> TestResult {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("settings.toml");
        for mode in [1, 2, 0] {
            save_setting(&path, Change::ThemeMode(mode)).map_err(|e| e.details)?;
            save_setting(&path, Change::CompactRows(true)).map_err(|e| e.details)?;
            let settings = load_policies(&path).map_err(|e| e.details)?;
            assert!(settings.8, "compact rows lost after saving mode {mode}");
            assert_eq!(settings.9, mode, "theme lost after writing compact rows");
        }
        for bad in ["theme_mode=-1", "theme_mode=3", "theme_mode=true", "compact_rows=1"] {
            std::fs::write(&path, format!("version=1\n[a11y]\n{bad}\n"))?;
            assert!(load_policies(&path).is_err(), "accepted invalid setting {bad}");
        }
        Ok(())
    }

    #[test]
    fn drag_open_interval() -> TestResult {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("settings.toml");
        assert_eq!(load_policies(&path).map_err(|e| e.details)?.10, 700, "default delay");
        for ms in [599, 600, 700, 900, 901] {
            std::fs::write(&path, format!("version=1\n[interaction]\ndrag_open_folder_ms={ms}\n"))?;
            let result = load_policies(&path);
            if (600..=900).contains(&ms) {
                assert_eq!(result.map_err(|e| e.details)?.10, ms, "configured delay");
            } else {
                assert!(result.is_err(), "accepted {ms} ms");
            }
        }
        Ok(())
    }
    #[test]
    fn telemetry_requires_a_boolean_and_survives_restart_and_revocation() -> TestResult {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("config.toml");
        assert_eq!(load_policies(&path).map_err(|e| e.details)?.11, None);
        for bad in ["telemetry=true", "telemetry.enabled=1", "telemetry.enabled='true'"] {
            fs::write(&path, format!("version=1\n{bad}"))?;
            assert!(load_policies(&path).is_err(), "accepted {bad}");
        }
        fs::write(&path, "version=1\n[telemetry]\nenabled=true\nother=42\n")?;
        assert_eq!(load_policies(&path).map_err(|e| e.details)?.11, None);
        for answer in [false, true, false] {
            save_setting(&path, Change::Telemetry(answer)).map_err(|e| e.details)?;
            save_setting(&path, Change::HoverPreview(true)).map_err(|e| e.details)?;
            assert_eq!(load_policies(&path).map_err(|e| e.details)?.11, Some(answer));
            assert!(fs::read_to_string(&path)?.contains("other=42"), "lost unrelated option");
        }
        Ok(())
    }

    #[test]
    fn hover_default_and_persistence() -> TestResult {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("settings.toml");
        assert!(!load_policies(&path).map_err(|e| e.details)?.1, "hover must default off");
        save_setting(&path, Change::HoverPreview(true)).map_err(|e| e.details)?;
        assert!(load_policies(&path).map_err(|e| e.details)?.1, "saved hover policy lost");
        save_setting(&path, Change::HoverPreview(false)).map_err(|e| e.details)?;
        assert!(!load_policies(&path).map_err(|e| e.details)?.1, "hover must turn off");
        Ok(())
    }

    #[test]
    fn setting_growth_cannot_publish_a_config_that_exceeds_the_read_limit() -> TestResult {
        let root = tempfile::tempdir()?;
        let path = root.path().join("config.toml");
        let prefix = "version = 1\n[view]\nsingle_click_open = true\n#";
        let original = format!("{prefix}{}\n", "x".repeat(1024 * 1024 - prefix.len() - 1));
        assert_eq!(original.len() as u64, MAX_CONFIG_BYTES);
        fs::write(&path, &original)?;
        assert!(
            load(&path).map_err(|failure| failure.details)?,
            "initial enabled policy missing near size cap"
        );
        save(&path, true).map_err(|failure| failure.details)?;
        assert_eq!(fs::read(&path)?, original.as_bytes());
        let failure = save(&path, false).err().ok_or("oversized update was accepted")?;
        assert_eq!(failure.code, "write");
        assert_eq!(
            fs::read(&path)?,
            original.as_bytes(),
            "rejected growth must leave the exact original bytes intact"
        );
        assert!(
            load(&path).map_err(|failure| failure.details)?,
            "rejected growth changed saved policy"
        );
        Ok(())
    }

    #[test]
    fn failed_io_does_not_report_a_saved_policy_or_replace_original_bytes() -> TestResult {
        let root = tempfile::tempdir()?;
        let path = root.path().join("config.toml");
        assert!(
            !load(&path).map_err(|failure| failure.details)?,
            "failed write enabled preference"
        );
        fs::create_dir(&path)?;
        assert!(
            write_atomic(&path, b"version = 1\n").is_err(),
            "atomic write unexpectedly succeeded on invalid target"
        );
        assert_eq!(
            fs::read_dir(root.path())?.count(),
            1,
            "failed rename cleans only its own temporary file"
        );
        assert!(save(&path, true).is_err(), "saving over directory returned success");
        assert!(path.is_dir(), "save replaced directory {path:?}");
        fs::remove_dir(&path)?;
        let too_large = vec![b'#'; 1024 * 1024 + 1];
        fs::write(&path, &too_large)?;
        assert!(save(&path, true).is_err(), "unwritable config reported success");
        assert_eq!(fs::read(&path)?, too_large);
        Ok(())
    }

    #[test]
    fn quick_view_pixel_limit_cannot_raise_decoder_ceiling() -> TestResult {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("config.toml");
        for key in ["thumbs.preview_max_pixels", r#""org.hics.files.thumbs.preview_max_pixels""#] {
            for value in [-1_i64, 0, 1, 10_000_000, 128_000_000, 128_000_001] {
                std::fs::write(&path, format!("version=1\n{key}={value}\n"))?;
                let expected = if (1..=128_000_000).contains(&value) { value } else { 128_000_000 };
                assert_eq!(preview_max_pixels(Some(&path)), u64::try_from(expected)?);
            }
        }
        Ok(())
    }

    #[test]
    fn exec_double_click_config_wins_over_the_session_answer() -> TestResult {
        for (configured, remembered, expected) in [
            (Some("launch"), 0, "launch"),
            (Some("open"), 2, "open"),
            (Some("ask"), 1, "ask"),
            (None, 0, "ask"),
            (None, 1, "open"),
            (None, 2, "launch"),
            (Some("invalid"), 1, "open"),
            (Some("invalid"), 0, "ask"),
        ] {
            assert_eq!(
                exec_double_click_for_test(configured, remembered),
                expected,
                "mode for config {configured:?} remembered {remembered}"
            );
        }
        Ok(())
    }

    #[test]
    fn remembering_a_double_click_answer_changes_the_default_answer_only() -> TestResult {
        remember_exec_double_click("open");
        assert_eq!(exec_double_click_for_remembered_test(), "open", "open was not remembered");
        remember_exec_double_click("launch");
        assert_eq!(
            exec_double_click_for_remembered_test(),
            "launch",
            "launch did not replace the session answer"
        );
        remember_exec_double_click("invalid");
        assert_eq!(
            exec_double_click_for_remembered_test(),
            "ask",
            "invalid session answer must fall back to asking"
        );
        Ok(())
    }

    fn exec_double_click_for_test(configured: Option<&str>, remembered: u8) -> &'static str {
        super::resolve_exec_double_click(configured, remembered)
    }

    fn exec_double_click_for_remembered_test() -> &'static str {
        // Isolate from any real user configuration while keeping the session atom.
        super::resolve_exec_double_click(None, super::remembered_exec_mode())
    }

    #[test]
    fn copy_settings_require_explicit_normal_and_repair_invalid_policy() -> TestResult {
        let absent = copy_settings_from(b"version=1\n");
        assert!(absent.reflink && !absent.normal_batch, "missing policy weakened durability");
        for (mode, normal) in [("strict", false), ("normal", true)] {
            let config =
                format!("version=1\n[ops.copy]\nbatch_durability='{mode}'\nreflink=false\n");
            let settings = copy_settings_from(config.as_bytes());
            assert_eq!(settings.normal_batch, normal, "unexpected policy for {mode}");
            assert!(!settings.reflink, "independent copy lost for {mode}");
        }
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("config.toml");
        let invalid =
            b"version=1\n[ops.copy]\nbatch_durability=true\nreflink='unknown'\nfuture=42\n";
        let safe = copy_settings_from(invalid);
        assert!(!safe.reflink && !safe.normal_batch, "invalid config enabled copy optimization");
        std::fs::write(&path, invalid)?;
        save(&path, true).map_err(|error| format!("{error:?}"))?;
        let repaired = std::fs::read(&path)?;
        let document = decode(&repaired).map_err(|error| format!("{error:?}"))?;
        assert_eq!(document["ops"]["copy"]["future"].as_integer(), Some(42), "lost future key");
        let policy = copy_settings_from(&repaired);
        assert!(!policy.reflink && !policy.normal_batch, "repair enabled copy optimization");
        assert_eq!(
            std::fs::read(temp.path().join("config.toml.bak"))?,
            invalid,
            "lost original config"
        );
        Ok(())
    }

    #[test]
    fn checked_table_paths_keep_unknown_inline_keys_and_refuse_scalar() -> TestResult {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "version=1\nview={future=42, single_click_open=false}\n")?;
        save_setting(&path, Change::SingleClick(true)).map_err(|e| e.details)?;
        let document = decode(&std::fs::read(&path)?).map_err(|e| e.details)?;
        let section = document.get("view").ok_or("lost view")?;
        assert_eq!(section.get("future").and_then(|v| v.as_integer()), Some(42), "unknown key");
        assert_eq!(
            section.get("single_click_open").and_then(|v| v.as_bool()),
            Some(true),
            "live field"
        );
        let mut invalid = "version=1\nview=7\n".parse::<DocumentMut>()?;
        let before = invalid.to_string();
        assert!(settings_table(&mut invalid, &["view"]).is_err(), "scalar is not a section");
        assert_eq!(invalid.to_string(), before, "rejected path mutated document");
        Ok(())
    }

    #[test]
    fn l2_codec_defaults_to_webp_and_selects_both_spellings()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("config.toml");
        assert_eq!(thumbnail_l2_codec(Some(&path)), "webp", "missing config must use webp");
        assert_eq!(thumbnail_l2_codec(None), "webp", "absent path must use webp");
        for (body, expected) in [
            ("version=1\n[thumbs]\nl2_codec=\"avif\"\n", "avif"),
            ("version=1\n\"org.hics.files.thumbs.l2_codec\"=\"avif\"\n", "avif"),
            ("version=1\n[thumbs]\nl2_codec=\"webp\"\n", "webp"),
        ] {
            std::fs::write(&path, body)?;
            assert_eq!(
                thumbnail_l2_codec(Some(&path)),
                expected,
                "codec selection for config {body:?}"
            );
            assert!(decode(body.as_bytes()).is_ok(), "valid L2 codec config rejected: {body:?}");
        }
        Ok(())
    }

    #[test]
    fn l2_codec_rejects_invalid_values_and_duplicate_spellings()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("config.toml");
        for body in [
            "version=1\n[thumbs]\nl2_codec=\"png\"\n",
            "version=1\n[thumbs]\nl2_codec=1\n",
            "version=1\n\"org.hics.files.thumbs.l2_codec\"=\"avif\"\n[thumbs]\nl2_codec=\"webp\"\n",
        ] {
            assert!(decode(body.as_bytes()).is_err(), "invalid L2 codec config accepted: {body:?}");
            std::fs::write(&path, body)?;
            assert_eq!(
                thumbnail_l2_codec(Some(&path)),
                "webp",
                "invalid L2 codec must fall back to the default for {body:?}"
            );
        }
        assert!(decode(b"version=1\n[thumbs]\nl2_codec=\"webp\"\n").is_ok(), "webp refused");
        assert!(decode(b"version=1\n[thumbs]\nl2_codec=\"avif\"\n").is_ok(), "avif refused");
        Ok(())
    }
}
