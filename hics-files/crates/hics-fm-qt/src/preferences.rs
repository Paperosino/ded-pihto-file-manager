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
            let result = tokio::time::timeout(
                std::time::Duration::from_secs(2),
                tokio::task::spawn_blocking(move || {
                    let path = config_path().ok_or_else(|| {
                        Failure::new("read", "no absolute configuration directory")
                    })?;
                    match requested {
                        Some(change) => save_setting(&path, change).map(|values| (values, None)),
                        None => load_config(&path),
                    }
                }),
            )
            .await
            .unwrap_or_else(|_| Ok(Err(Failure::new("worker", "timeout"))))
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

fn decode(bytes: &[u8]) -> Result<DocumentMut, Failure> {
    let text = std::str::from_utf8(bytes).map_err(|error| Failure::new("invalid", error))?;
    let document = text.parse::<DocumentMut>().map_err(|error| {
        Failure::new("invalid", format!("TOML syntax error at {:?}", error.span()))
    })?;
    if document.get("version").and_then(toml_edit::Item::as_integer) != Some(1) {
        return Err(Failure::new("version", "unsupported or missing config version"));
    }
    if let Some(ops) = document.get("ops") {
        if ops.as_table_like().is_none() {
            return Err(Failure::new("invalid", "ops must be a TOML table"));
        }
        if let Some(copy) = ops.get("copy") {
            if copy.as_table_like().is_none()
                || copy.get("reflink").is_some_and(|item| item.as_bool().is_none())
            {
                return Err(Failure::new("invalid", "ops.copy.reflink must be a boolean"));
            }
            if copy
                .get("batch_durability")
                .is_some_and(|item| !matches!(item.as_str(), Some("normal" | "strict")))
            {
                return Err(Failure::new(
                    "invalid",
                    "ops.copy.batch_durability must be strict or normal",
                ));
            }
        }
    }
    if let Some(search) = document.get("search") {
        let table = search
            .as_table_like()
            .ok_or_else(|| Failure::new("invalid", "search must be a table"))?;
        if table.get("respect_gitignore").is_some_and(|v| v.as_bool().is_none()) {
            return Err(Failure::new("invalid", "search.respect_gitignore must be a boolean"));
        }
        if let Some(index) = table.get("index") {
            let flags = index
                .as_table_like()
                .ok_or_else(|| Failure::new("invalid", "search.index must be a table"))?;
            if flags.get("enabled").is_some_and(|v| v.as_bool().is_none()) {
                return Err(Failure::new("invalid", "search.index.enabled must be a boolean"));
            }
        }
    }
    if let Some(view) = document.get("view") {
        let Some(table) = view.as_table_like() else {
            return Err(Failure::new("invalid", "view must be a TOML table"));
        };
        if table
            .get("size_units")
            .is_some_and(|item| item.as_str().and_then(SizeUnits::parse).is_none())
        {
            return Err(Failure::new("invalid", "view.size_units must be si, iec or bytes"));
        }
        if table.get("single_click_open").is_some_and(|item| item.as_bool().is_none()) {
            return Err(Failure::new("invalid", "view.single_click_open must be a boolean"));
        }
        if table.get("hover_preview").is_some_and(|item| item.as_bool().is_none()) {
            return Err(Failure::new("invalid", "view.hover_preview must be a boolean"));
        }
    }
    if let Some(interaction) = document.get("interaction") {
        let Some(table) = interaction.as_table_like() else {
            return Err(Failure::new("invalid", "interaction must be a TOML table"));
        };
        if table
            .get("autoscroll_max_px_s")
            .is_some_and(|item| !matches!(item.as_integer(), Some(40..=2000)))
        {
            return Err(Failure::new(
                "invalid",
                "interaction.autoscroll_max_px_s must be 40..2000",
            ));
        }
        if table
            .get("drag_open_folder_ms")
            .is_some_and(|item| !matches!(item.as_integer(), Some(600..=900)))
        {
            return Err(Failure::new(
                "invalid",
                "interaction.drag_open_folder_ms must be 600..900",
            ));
        }
        if table.get("rename_select_basename_only").is_some_and(|item| item.as_bool().is_none()) {
            return Err(Failure::new(
                "invalid",
                "interaction.rename_select_basename_only must be a boolean",
            ));
        }
    }
    if let Some(a11y) = document.get("a11y") {
        let Some(table) = a11y.as_table_like() else {
            return Err(Failure::new("invalid", "a11y must be a TOML table"));
        };
        if table.get("ui_scale").is_some_and(|item| {
            !item.as_integer().is_some_and(|n| i32::try_from(n).is_ok_and(valid_ui_scale))
        }) {
            return Err(Failure::new(
                "invalid",
                "a11y.ui_scale must be a percentage from 100 to 200 in 25 % steps",
            ));
        }
        if table.get("theme_mode").is_some_and(|v| !matches!(v.as_integer(), Some(0..=2))) {
            return Err(Failure::new("invalid", "a11y.theme_mode must be 0..2"));
        }
        for key in ["reduce_motion", "high_contrast", "compact_rows"] {
            if table.get(key).is_some_and(|item| item.as_bool().is_none()) {
                return Err(Failure::new("invalid", format!("a11y.{key} must be a boolean")));
            }
        }
    }
    if document
        .get(FAIL_TTL)
        .is_some_and(|v| v.as_integer().and_then(|n| u32::try_from(n).ok()).is_none())
    {
        return Err(Failure::new(
            "invalid",
            "thumbnail failure lifetime must be an unsigned day count",
        ));
    }
    let namespaced = document.get("org.hics.files.thumbs.cache_limit_mib");
    let nested = document.get("thumbs").and_then(|table| table.get("cache_limit_mib"));
    if (namespaced.is_some() && nested.is_some())
        || namespaced
            .or(nested)
            .is_some_and(|item| !item.as_integer().is_some_and(|n| (64..=8192).contains(&n)))
    {
        return Err(Failure::new(
            "invalid",
            "thumbnail cache budget must be specified once in 64..8192 MiB",
        ));
    }
    if document.get(WRITE_ALL).is_some_and(|v| v.as_bool().is_none()) {
        return Err(Failure::new("invalid", "thumbnail class switch must be a boolean"));
    }
    let namespaced_codec = document.get(L2_CODEC);
    let nested_codec = document.get("thumbs").and_then(|table| table.get("l2_codec"));
    if (namespaced_codec.is_some() && nested_codec.is_some())
        || namespaced_codec
            .or(nested_codec)
            .is_some_and(|item| !matches!(item.as_str(), Some("webp" | "avif")))
    {
        return Err(Failure::new(
            "invalid",
            "thumbnail L2 codec must be specified once as webp or avif",
        ));
    }
    Ok(document)
}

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

type Policies = (bool, bool, bool, i32, Option<SizeUnits>, i32, bool, bool, bool, i32, i32);
type LoadedConfig = (Policies, Option<String>);

fn load_config(path: &Path) -> Result<LoadedConfig, Failure> {
    let Some(bytes) = read(path)? else {
        return Ok((
            (false, false, true, 1200, None, 100, false, false, false, 0, 700),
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
    )
}

#[cfg(test)]
fn load(path: &Path) -> Result<bool, Failure> {
    load_policies(path).map(|policies| policies.0)
}

fn backup(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let parent = path.parent().ok_or_else(|| io::Error::other("no configuration parent"))?;
    // Never replace a previous recovery copy. A collision advances to the next name.
    for suffix in 0..1000 {
        let name = if suffix == 0 {
            "config.toml.bak".to_owned()
        } else {
            format!("config.toml.bak.{suffix}")
        };
        let candidate = parent.join(&name);
        // Reopening an unsupported version or repairing it must not create
        // another backup of identical bytes. Never reuse a link as a backup.
        if let Ok(metadata) = candidate.symlink_metadata() {
            if metadata.is_file()
                && metadata.len() == bytes.len() as u64
                && read(&candidate).ok().flatten().as_deref() == Some(bytes)
            {
                return Ok(());
            }
            continue;
        }
        let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
        temporary.write_all(bytes)?;
        temporary.as_file().sync_all()?;
        match temporary.persist_noclobber(parent.join(name)) {
            Ok(_) => {
                fs::File::open(parent)?.sync_all()?;
                return Ok(());
            },
            Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => {},
            Err(error) => return Err(error.error),
        }
    }
    Err(io::Error::other("configuration backup limit reached"))
}

#[cfg(test)]
fn save(path: &Path, enabled: bool) -> Result<(), Failure> {
    save_setting(path, Change::SingleClick(enabled)).map(|_| ())
}

// One read-modify-write queue for all config producers, including rename presets.
static CONFIG_WRITES: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn settings_table<'a>(
    document: &'a mut DocumentMut,
    path: &[&str],
) -> Result<&'a mut dyn toml_edit::TableLike, Failure> {
    let mut table: &mut dyn toml_edit::TableLike = document.as_table_mut();
    for key in path {
        table = table
            .entry(key)
            .or_insert(toml_edit::Item::Table(toml_edit::Table::new()))
            .as_table_like_mut()
            .ok_or_else(|| Failure::new("invalid", "Expected a settings table"))?;
    }
    Ok(table)
}
fn preserve_unknown(old: &DocumentMut, repaired: &mut DocumentMut) -> Result<(), Failure> {
    const KNOWN_TOP: &[&str] = &[
        "version",
        "ops",
        "search",
        "view",
        "interaction",
        "a11y",
        "kbd",
        "thumbs",
        "org.hics.files.thumbs.cache_limit_mib",
        "org.hics.files.thumbs.fail_ttl_days",
        "org.hics.files.thumbs.write_all_classes",
        "org.hics.files.thumbs.l2_codec",
    ];
    const KNOWN_KEYS: &[(&str, &[&str])] = &[
        ("ops", &["copy", "rename_presets"]),
        ("search", &["respect_gitignore", "index"]),
        ("view", &["size_units", "single_click_open", "hover_preview"]),
        (
            "interaction",
            &["autoscroll_max_px_s", "rename_select_basename_only", "drag_open_folder_ms"],
        ),
        ("a11y", &["ui_scale", "reduce_motion", "high_contrast", "compact_rows", "theme_mode"]),
        ("thumbs", &["cache_limit_mib", "l2_codec"]),
        ("kbd", &["disabled", "bindings"]),
    ];
    for (key, item) in old.iter() {
        if KNOWN_TOP.contains(&key) {
            continue;
        }
        repaired.insert(key, item.clone());
    }
    for (section, known) in KNOWN_KEYS {
        let Some(table) = old.get(section).and_then(toml_edit::Item::as_table_like) else {
            continue;
        };
        for (key, item) in table.iter() {
            if known.contains(&key) {
                continue;
            }
            settings_table(repaired, &[section])?.insert(key, item.clone());
        }
    }
    for (section, key, known) in
        [("ops", "copy", ["reflink"].as_slice()), ("search", "index", ["enabled"].as_slice())]
    {
        let Some(table) = old
            .get(section)
            .and_then(|item| item.get(key))
            .and_then(toml_edit::Item::as_table_like)
        else {
            continue;
        };
        for (name, item) in table.iter() {
            if known.contains(&name) {
                continue;
            }
            settings_table(repaired, &[section, key])?.insert(name, item.clone());
        }
    }
    // Rename presets are an array of tables carrying user data; copy the ops
    // table intact so unknown keys inside its entries survive repair.
    if let Some(ops) = old.get("ops") {
        repaired.insert("ops", ops.clone());
        if let Some(copy) = repaired
            .get_mut("ops")
            .and_then(|item| item.get_mut("copy"))
            .and_then(toml_edit::Item::as_table_like_mut)
        {
            // An invalid value would otherwise be copied back on every repair.
            if copy
                .get("batch_durability")
                .is_some_and(|item| !matches!(item.as_str(), Some("normal" | "strict")))
            {
                copy.remove("batch_durability");
            }
            if copy.get("reflink").is_some_and(|item| item.as_bool().is_none()) {
                copy.insert("reflink", toml_edit::value(false));
            }
        }
    }
    // kbd.disabled and kbd.bindings are maps keyed by action names; action keys
    // evolve across releases, so retain every existing entry on repair.
    if let Some(kbd) = old.get("kbd").and_then(toml_edit::Item::as_table_like) {
        for map in ["disabled", "bindings"] {
            let Some(table) = kbd.get(map).and_then(toml_edit::Item::as_table_like) else {
                continue;
            };
            for (name, item) in table.iter() {
                settings_table(repaired, &["kbd", map])?.insert(name, item.clone());
            }
        }
    }
    Ok(())
}

fn save_setting(path: &Path, change: Change) -> Result<Policies, Failure> {
    let _guard = CONFIG_WRITES
        .lock()
        .map_err(|_| Failure::new("write", "configuration queue unavailable"))?;
    let (section, key, mut setting) = change.setting();
    let parent = path.parent().ok_or_else(|| Failure::new("write", "no configuration parent"))?;
    fs::create_dir_all(parent).map_err(|error| Failure::new("write", error))?;
    let mut document = match read(path)? {
        None => DocumentMut::new(),
        Some(bytes) => match decode(&bytes) {
            Ok(document) => document,
            Err(_) => {
                // Only an explicit user change repairs a bad config. Preserve its exact bytes first,
                // and keep unknown top-level keys/tables for forward compatibility while known
                // settings are recreated from the user's explicit change.
                backup(path, &bytes).map_err(|error| Failure::new("write", error))?;
                let mut repaired = DocumentMut::new();
                if let Ok(text) = std::str::from_utf8(&bytes) {
                    if let Ok(old) = text.parse::<DocumentMut>() {
                        preserve_unknown(&old, &mut repaired)?;
                    }
                }
                repaired
            },
        },
    };
    if !document.contains_key("version") {
        document.insert("version", value(1));
    }
    if let Some(previous) =
        document.get(section).and_then(|table| table.get(key)).and_then(toml_edit::Item::as_value)
    {
        if let Some(next) = setting.as_value_mut() {
            *next.decor_mut() = previous.decor().clone();
        }
    }
    settings_table(&mut document, &[section])?.insert(key, setting);
    let encoded = document.to_string();
    if encoded.len() as u64 > MAX_CONFIG_BYTES {
        return Err(Failure::new("write", "updated config.toml would exceed 1 MiB"));
    }
    write_atomic(path, encoded.as_bytes()).map_err(|error| Failure::new("write", error))?;
    Ok(policies(&document))
}

fn rename_presets(change: Option<(String, Option<String>)>) -> Result<String, Failure> {
    let path =
        config_path().ok_or_else(|| Failure::new("read", "configuration directory unavailable"))?;
    rename_presets_at(&path, change)
}

fn rename_presets_at(
    path: &Path,
    change: Option<(String, Option<String>)>,
) -> Result<String, Failure> {
    let _guard = CONFIG_WRITES
        .lock()
        .map_err(|_| Failure::new("write", "configuration queue unavailable"))?;
    let mut document = match read(path)? {
        Some(bytes) => decode(&bytes)?,
        None => {
            let mut document = DocumentMut::new();
            document.insert("version", value(1));
            document
        },
    };
    if document.get("ops").is_some_and(|ops| ops.as_table_like().is_none()) {
        return Err(Failure::new("invalid", "ops must be a TOML table"));
    }
    if document
        .get("ops")
        .and_then(|ops| ops.get("rename_presets"))
        .is_some_and(|presets| presets.as_array().is_none())
    {
        return Err(Failure::new("invalid", "ops.rename_presets must be an array"));
    }
    let mut presets = document
        .get("ops")
        .and_then(|ops| ops.get("rename_presets"))
        .and_then(toml_edit::Item::as_array)
        .cloned()
        .unwrap_or_default();
    if let Some((name, spec)) = change {
        let name = name.trim();
        if name.is_empty() || name.len() > 256 {
            return Err(Failure::new("invalid", "Preset name must contain 1 to 256 bytes"));
        }
        let mut previous = None;
        presets.retain(|entry| {
            if entry
                .as_inline_table()
                .and_then(|table| table.get("name"))
                .and_then(toml_edit::Value::as_str)
                == Some(name)
            {
                previous = entry.as_inline_table().cloned();
                false
            } else {
                true
            }
        });
        if let Some(spec) = spec {
            if spec.len() > 65536 || presets.len() >= 64 {
                return Err(Failure::new("invalid", "Preset limit exceeded"));
            }
            let fields: serde_json::Map<String, serde_json::Value> =
                serde_json::from_str(&spec).map_err(|error| Failure::new("invalid", error))?;
            let mut settings = toml_edit::InlineTable::new();
            for (key, field) in fields {
                let value = match field {
                    serde_json::Value::String(text) => toml_edit::Value::from(text),
                    serde_json::Value::Bool(enabled) => toml_edit::Value::from(enabled),
                    serde_json::Value::Number(number) => toml_edit::Value::from(
                        number
                            .as_i64()
                            .ok_or_else(|| Failure::new("invalid", "Preset number out of range"))?,
                    ),
                    _ => return Err(Failure::new("invalid", "Invalid preset field")),
                };
                settings.insert(&key, value);
            }
            let mut entry = previous.unwrap_or_default();
            entry.insert("name", name.into());
            entry.insert("spec", settings.into());
            presets.push(entry);
        }
        settings_table(&mut document, &["ops"])?.insert("rename_presets", value(presets.clone()));
        let encoded = document.to_string();
        if encoded.len() as u64 > MAX_CONFIG_BYTES {
            return Err(Failure::new("write", "updated configuration exceeds 1 MiB"));
        }
        let parent =
            path.parent().ok_or_else(|| Failure::new("write", "no configuration parent"))?;
        fs::create_dir_all(parent).map_err(|error| Failure::new("write", error))?;
        write_atomic(path, encoded.as_bytes()).map_err(|error| Failure::new("write", error))?;
    }
    let mut output = Vec::new();
    for preset in presets.iter().take(64) {
        let table = preset
            .as_inline_table()
            .ok_or_else(|| Failure::new("invalid", "Invalid rename preset"))?;
        let name = table
            .get("name")
            .and_then(toml_edit::Value::as_str)
            .ok_or_else(|| Failure::new("invalid", "Missing preset name"))?;
        let settings = table
            .get("spec")
            .and_then(toml_edit::Value::as_inline_table)
            .ok_or_else(|| Failure::new("invalid", "Missing preset settings"))?;
        let mut fields = serde_json::Map::new();
        for (key, field) in settings.iter() {
            let field = if let Some(value) = field.as_str() {
                serde_json::json!(value)
            } else if let Some(value) = field.as_bool() {
                serde_json::json!(value)
            } else if let Some(value) = field.as_integer() {
                serde_json::json!(value)
            } else {
                return Err(Failure::new("invalid", "Invalid preset setting"));
            };
            fields.insert(key.into(), field);
        }
        output.push(serde_json::json!({"name":name,"spec":fields}));
    }
    serde_json::to_string(&output).map_err(|error| Failure::new("invalid", error))
}

pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let parent = path.parent().ok_or_else(|| io::Error::other("no configuration parent"))?;
    let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
    temporary.write_all(bytes)?;
    temporary.as_file().sync_all()?;
    temporary.persist(path).map_err(|error| error.error)?;
    Ok(())
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod l2_codec_tests {
    use super::*;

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
