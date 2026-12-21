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
    let state = hics_fm_core::ViewState { zoom, ..store.resolve(key) };
    store.remember_if_changed(key, &state)
}

impl qobject::PreferencesModel {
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
            let result = tokio::task::spawn_blocking(move || rename_presets(change))
                .await
                .unwrap_or_else(|error| Err(Failure::new("worker", error)));
            let _ = qt.queue(move |mut model| {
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
            });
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
            let result = tokio::task::spawn_blocking(move || {
                let path = config_path()
                    .ok_or_else(|| Failure::new("read", "no absolute configuration directory"))?;
                match requested {
                    Some(change) => save_setting(&path, change).map(|values| (values, None)),
                    None => load_config(&path),
                }
            })
            .await
            .unwrap_or_else(|error| Err(Failure::new("worker", error)));
            // The Qt queue's weak owner prevents callbacks into a destroyed engine.
            let _ = qt.queue(move |mut model| {
                crate::require_gui_thread();
                model.as_mut().finish(result, requested.is_none())
            });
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
                eprintln!("hics preferences {}: {}", error.code, error.details);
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
pub(crate) fn allow_reflink() -> bool {
    let Some(path) = config_path() else { return false };
    let bytes = match read(&path) {
        Ok(None) => return true,
        Ok(Some(bytes)) => bytes,
        Err(_) => return false,
    };
    let Ok(doc) = decode(&bytes) else { return false };
    doc.get("ops")
        .and_then(|ops| ops.get("copy"))
        .and_then(|copy| copy.get("reflink"))
        .and_then(toml_edit::Item::as_bool)
        .unwrap_or(true)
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

pub(crate) fn thumbnail_budget(path: Option<&Path>) -> u64 {
    let value = path
        .and_then(|p| read(p).ok().flatten())
        .and_then(|bytes| decode(&bytes).ok())
        .and_then(|doc| {
            doc.get("org.hics.files.thumbs.cache_limit_mib")
                .or_else(|| doc.get("thumbs")?.get("cache_limit_mib"))?
                .as_integer()
        });
    hics_fm_meta::thumbs::budget(value)
}

/// Called on a preview worker on a cache miss. Never open the user's file in tests.
pub(crate) fn thumbnail_policy(path: Option<&Path>) -> hics_fm_core::FailPolicy {
    let mut policy = hics_fm_core::FailPolicy::default();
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
const FAIL_TTL: &str = "org.hics.files.thumbs.fail_ttl_days";
const WRITE_ALL: &str = "org.hics.files.thumbs.write_all_classes";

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
fn preserve_unknown(old: &DocumentMut, repaired: &mut DocumentMut) {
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
        ("thumbs", &["cache_limit_mib"]),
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
            repaired[section][key] = item.clone();
        }
    }
    for (section, key, known) in
        [("ops", "copy", &["reflink"][..]), ("search", "index", &["enabled"][..])]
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
            repaired[section][key][name] = item.clone();
        }
    }
    // Rename presets are an array of tables carrying user data; copy the ops
    // table intact so unknown keys inside its entries survive repair.
    if let Some(ops) = old.get("ops") {
        repaired["ops"] = ops.clone();
    }
    // kbd.disabled and kbd.bindings are maps keyed by action names; action keys
    // evolve across releases, so retain every existing entry on repair.
    if let Some(kbd) = old.get("kbd").and_then(toml_edit::Item::as_table_like) {
        for map in ["disabled", "bindings"] {
            let Some(table) = kbd.get(map).and_then(toml_edit::Item::as_table_like) else {
                continue;
            };
            for (name, item) in table.iter() {
                repaired["kbd"][map][name] = item.clone();
            }
        }
    }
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
                        preserve_unknown(&old, &mut repaired);
                    }
                }
                repaired
            },
        },
    };
    if !document.contains_key("version") {
        document["version"] = value(1);
    }
    if let Some(previous) =
        document.get(section).and_then(|table| table.get(key)).and_then(toml_edit::Item::as_value)
    {
        if let Some(next) = setting.as_value_mut() {
            *next.decor_mut() = previous.decor().clone();
        }
    }
    document[section][key] = setting;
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
            document["version"] = value(1);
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
        document["ops"]["rename_presets"] = value(presets.clone());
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
mod tests {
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
        store.remember(
            &a,
            &ViewState {
                column_widths: [300, 0, 0, 0],
                sort_descending: true,
                ..ViewState::default()
            },
        );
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
            document["future"]["option"].as_str(),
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
            document["view"]["single_click_open"].as_bool(),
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
            (false, false, true, 1200, None, 100, false, false, false, 0, 700)
        );
        fs::write(
            &path,
            "version = 1\n[view]\nsingle_click_open = true\n[interaction]\nrename_select_basename_only = true # selection\nfuture_option = 42\n",
        )?;
        assert_eq!(
            save_setting(&path, Change::RenameSelection(false))
                .map_err(|failure| failure.details)?,
            (true, false, false, 1200, None, 100, false, false, false, 0, 700)
        );
        assert_eq!(
            load_policies(&path).map_err(|failure| failure.details)?,
            (true, false, false, 1200, None, 100, false, false, false, 0, 700)
        );
        save(&path, false).map_err(|failure| failure.details)?;
        assert_eq!(
            load_policies(&path).map_err(|failure| failure.details)?,
            (false, false, false, 1200, None, 100, false, false, false, 0, 700)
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
                (true, false, true, 1200, Some(unit), 100, false, false, false, 0, 700)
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
        assert_eq!(document["future"]["option"].as_str(), Some("untouched"));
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

    include!("preferences_display_tests.rs");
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
}
