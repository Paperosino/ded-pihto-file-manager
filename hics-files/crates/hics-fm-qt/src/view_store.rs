//! Persistence for per-folder view state (REQ-VIEW-001/006).
//!
//! The store lives in `$XDG_CONFIG_HOME/hics-fm/views.json`. Writing is atomic — a
//! temporary file plus `rename` — so a crash cannot leave a half-written file that fails
//! to parse on the next start. The caller debounces: this module only performs one write.
#[cfg(test)]
use std::fs;
use std::{io, path::PathBuf};

use hics_fm_core::{EntryId, ViewMode, ViewState};
#[path = "important_places_watch.rs"]
pub(crate) mod important_places_watch;
use document::*;
pub use important_places_watch::ImportantPlacesWatch;
use locations::*;
pub(crate) use locations::{home_bytes, path_uri, read_bounded, user_dir_value};
use opaque::{Fragment, JsonObject, object, raw_object};
use tab_views::validated_views;

pub(crate) mod pinned;
pub(crate) mod workspaces;

pub(crate) const USER_DIRS: [(&str, &[u8]); 8] = [
    ("XDG_DESKTOP_DIR", b"Desktop"),
    ("XDG_DOCUMENTS_DIR", b"Documents"),
    ("XDG_DOWNLOAD_DIR", b"Downloads"),
    ("XDG_MUSIC_DIR", b"Music"),
    ("XDG_PICTURES_DIR", b"Pictures"),
    ("XDG_VIDEOS_DIR", b"Videos"),
    ("XDG_PUBLICSHARE_DIR", b"Public"),
    ("XDG_TEMPLATES_DIR", b"Templates"),
];
const USER_DIRS_BUDGET: usize = 64 * 1024;
const VIEWS_BUDGET: usize = 64 * 1024 * 1024;

const TREE_ROOTS: usize = 64;

mod opaque;
const TREE_NODES: usize = 256;
const TREE_BYTES: usize = 128 * 1024;

pub(crate) mod action_presets;
pub(crate) mod context_menus;
mod document;
pub(crate) mod folder_art;
mod sidebar_width;
pub(crate) mod toolbar;
pub(crate) use sidebar_width::{places_width, set_places_width};

const PICKER_LIMIT: usize = 32;
static STORE: std::sync::OnceLock<std::sync::Mutex<RuntimeStore>> = std::sync::OnceLock::new();
static INITIALIZED: tokio::sync::OnceCell<()> = tokio::sync::OnceCell::const_new();
// Snapshot the first startup result only; subsequent writes/retries cannot turn
// this into a live persistence-error channel.
static STARTUP_ERROR: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();

static PENDING: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
// Shared by the debounce worker and shutdown. Advance only after publication.
static SAVED: tokio::sync::Mutex<u64> = tokio::sync::Mutex::const_new(0);

mod locations;
type Records = std::collections::BTreeMap<String, JsonObject>;

/// Logical client size. Window placement belongs to the compositor.
#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
pub(crate) struct WindowGeometry {
    width: i32,
    height: i32,
    maximized: bool,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(default)]
struct Session {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    archive_encodings: Vec<(String, usize)>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    picker_folders: Vec<(String, String)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    window: Option<WindowGeometry>,
    #[serde(skip_serializing_if = "String::is_empty")]
    primary: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    tabs: Option<(usize, Vec<String>)>,
    #[serde(skip_serializing_if = "serde_json::Value::is_null")]
    tab_views: serde_json::Value,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tab_policies: Vec<u8>,
    split: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    primary_percent: Option<i32>,
    #[serde(skip_serializing_if = "serde_json::Value::is_null")]
    toolbar: serde_json::Value,
    #[serde(skip_serializing_if = "serde_json::Value::is_null")]
    context_menus: serde_json::Value,
    #[serde(skip_serializing_if = "serde_json::Value::is_null")]
    action_presets: serde_json::Value,
    #[serde(skip_serializing_if = "serde_json::Value::is_null")]
    folder_art: serde_json::Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    places_width: Option<i32>,
    use_modes: bool,
    trees: std::collections::BTreeMap<String, Vec<String>>,
}

struct RuntimeStore {
    workspace: String,
    missing_at_load: bool,
    session: Session,
    views: hics_fm_core::ViewStore,
    protected: std::collections::BTreeSet<String>,
}

impl WindowGeometry {
    fn valid(self) -> bool {
        (640..=32768).contains(&self.width) && (480..=32768).contains(&self.height)
    }
}

impl Session {
    fn validate(&mut self) {
        self.archive_encodings.retain(|(k, v)| k.len() <= 16384 && matches!(*v, 1..=5));
        self.archive_encodings.truncate(500);
        let mut seen = std::collections::BTreeSet::new();
        self.picker_folders.retain(|(category, uri)| {
            valid_picker_entry(category, uri) && seen.insert(category.clone())
        });
        self.picker_folders.truncate(PICKER_LIMIT);
        self.primary_percent = self.primary_percent.filter(|n| (20..=80).contains(n));
        if !self.toolbar.is_null() && !toolbar::valid(&self.toolbar) {
            self.toolbar = serde_json::Value::Null;
        }
        if !self.folder_art.is_null() && !folder_art::valid(&self.folder_art) {
            self.folder_art = serde_json::Value::Null;
        }
        if !self.action_presets.is_null() && !action_presets::valid(&self.action_presets) {
            self.action_presets = serde_json::Value::Null;
        }
        if !self.context_menus.is_null() && !context_menus::valid(&self.context_menus) {
            self.context_menus = serde_json::Value::Null;
        }
        self.places_width = sidebar_width::validate(self.places_width);
        self.window = self.window.filter(|geometry| geometry.valid());
        self.tabs = self.tabs.take().and_then(valid_tabs);
        if !tab_views::valid_policies(
            self.tabs.as_ref().map_or(0, |t| t.1.len()),
            &self.tab_policies,
        ) {
            self.tab_policies.clear();
        }
        self.tab_views = validated_views(&self.tabs, self.tab_views.take());
        self.primary = canonical_folder_key(&self.primary).unwrap_or_default();
        self.split = canonical_folder_key(&self.split).unwrap_or_default();
        self.trees.retain(|root, nodes| {
            if canonical_folder_key(root).as_ref() != Some(root) {
                return false;
            }
            let prefix = format!("{}/", root.trim_end_matches('/'));
            nodes.retain(|v| {
                v.starts_with(&prefix) && canonical_folder_key(v).as_ref() == Some(v) && v != root
            });
            nodes.truncate(TREE_NODES);
            !nodes.is_empty() && nodes.iter().map(String::len).sum::<usize>() <= TREE_BYTES
        });
        while self.trees.len() > TREE_ROOTS {
            self.trees.pop_last();
        }
    }
}

impl Session {
    fn record_picker(&mut self, category: &str, uri: &str) -> bool {
        if !valid_picker_entry(category, uri)
            || self.picker_folders.first().is_some_and(|(k, v)| k == category && v == uri)
        {
            return false;
        }
        self.picker_folders.retain(|(key, _)| key != category);
        self.picker_folders.insert(0, (category.to_owned(), uri.to_owned()));
        self.picker_folders.truncate(PICKER_LIMIT);
        true
    }
}
impl RuntimeStore {
    fn with_places(protected: std::collections::BTreeSet<String>) -> Self {
        let mut views = hics_fm_core::ViewStore::default();
        // The resolver produces at most nine distinct keys; the production limit is 5000.
        views.set_important_paths(protected.iter().cloned());
        Self {
            workspace: String::new(),
            views,
            protected,
            session: Session::default(),
            missing_at_load: false,
        }
    }
    fn install(self, slot: &std::sync::OnceLock<std::sync::Mutex<Self>>) -> io::Result<()> {
        // On first startup, publish the worker's store directly. Constructing the
        // fallback here would resolve Home and rebuild all protected paths again.
        let Err(pending) = slot.set(std::sync::Mutex::new(self)) else { return Ok(()) };
        // A host may already have accessed the in-memory fallback before retry.
        let existing = slot.get().ok_or_else(|| io::Error::other("missing view store"))?;
        let mut current = existing.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if !current.views.is_empty() || current.views.global().differs(&ViewState::default()) {
            return Err(io::Error::other("initialize view state before constructing QML"));
        }
        *current = pending.into_inner().unwrap_or_else(std::sync::PoisonError::into_inner);
        Ok(())
    }
    fn fresh_target<'a>(&self, target: &'a str) -> Option<&'a str> {
        // HOME is serialized as an empty primary even in a restored multi-tab session.
        (self.missing_at_load && self.session.primary.is_empty() && self.session.tabs.is_none())
            .then_some(target)
    }
    fn memory_default() -> Self {
        Self::with_places(important_places(home_bytes().as_deref(), &[]))
    }
}

/// Start the application-owned, event-driven XDG user-directory observer.
pub(crate) async fn start_important_places_watch() -> io::Result<ImportantPlacesWatch> {
    important_places_watch::start().await
}

/// Only an explicit Qt profile enables persistence.
#[must_use]
pub fn views_path() -> Option<PathBuf> {
    let config = crate::qt_profile::current()?.search.config_root().join("hics-fm");
    let Some(name) = std::env::var_os("HICS_FM_VIEW_STORE_FILE") else {
        return Some(config.join("views.json"));
    };
    let name = PathBuf::from(name);
    let valid = name.components().count() == 1
        && name
            .file_name()
            .and_then(|value| value.to_str())
            .is_some_and(|value| value.starts_with("views-") && value.ends_with(".json"));
    if valid { Some(config.join(name)) } else { Some(config.join("views.json")) }
}

/// Legacy UTF-8 path keys migrate without changing the underlying filesystem path.
/// Canonical URI keys can also preserve Linux names that are not Unicode.
fn canonical_folder_key(path: &str) -> Option<String> {
    if path.starts_with("archive://") {
        hics_fm_backend_archive::Address::parse(path, 2).ok()?;
        return Some(hics_fm_core::Uri::parse(path).ok()?.to_string());
    }
    if path.starts_with("search://") {
        return Some(hics_fm_core::Uri::parse(path).ok()?.to_string());
    }
    let uri = if path.starts_with("file://") {
        hics_fm_core::Uri::parse(path)
    } else {
        hics_fm_core::Uri::from_absolute_bytes(path.as_bytes())
    };
    uri.ok().map(|uri| folder_key(&uri))
}

/// Write the state atomically.
/// Write the file including the global default and the override bits.
pub fn save_with(
    entries: &[(String, ViewState)],
    global: &ViewState,
    overrides: &[(String, u16)],
) -> io::Result<()> {
    let Some(path) = views_path() else {
        return Err(io::Error::new(io::ErrorKind::NotFound, "no configuration directory"));
    };
    let session =
        runtime_store().lock().unwrap_or_else(std::sync::PoisonError::into_inner).session.clone();
    write_at(&path, entries, global, overrides, Some(&session))
}

#[cfg(test)]
fn save_at(
    path: &std::path::Path,
    entries: &[(String, ViewState)],
    global: &ViewState,
    overrides: &[(String, u16)],
) -> io::Result<()> {
    write_at(path, entries, global, overrides, None)
}
fn write_at(
    path: &std::path::Path,
    entries: &[(String, ViewState)],
    global: &ViewState,
    overrides: &[(String, u16)],
    session: Option<&Session>,
) -> io::Result<()> {
    // Re-read on the blocking worker: retain unknown values from the current
    // document, and refuse to overwrite an invalid or unsupported replacement.
    let edit = pinned::Document::open(path, true)?;
    let original = edit.read()?;
    let mut document = match original {
        Some(body) => decode_document(&body)?,
        None => JsonObject::new(),
    };
    merge_document(&mut document, entries, global, overrides)?;
    if let Some(session) = session {
        if session == &Session::default() {
            document.remove("paneSession");
        } else {
            document.insert("paneSession".into(), Fragment::typed(session)?);
        }
    }
    let encoded = opaque::encode(&document)?.into_bytes();
    if encoded.len() > VIEWS_BUDGET {
        return Err(invalid("view configuration exceeds byte budget"));
    }
    edit.publish(&encoded)
}

/// Encode the entries as the file's JSON document.
#[cfg(test)]
fn encode(entries: &[(String, ViewState)]) -> io::Result<String> {
    encode_with(entries, &ViewState::default(), &[])
}

/// Encode the file including the global default and each folder's override bits
/// (REQ-VIEW-003).
#[cfg(test)]
fn encode_with(
    entries: &[(String, ViewState)],
    global: &ViewState,
    overrides: &[(String, u16)],
) -> io::Result<String> {
    let mut document = JsonObject::new();
    merge_document(&mut document, entries, global, overrides)?;
    opaque::encode(&document)
}

fn invalid(error: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error.to_string())
}

mod tab_views;
#[cfg(test)]
fn parse(body: &str) -> io::Result<Vec<(String, ViewState)>> {
    let document = decode_document(body.as_bytes())?;
    let views = document.get("views").map(|raw| object(raw.get())).transpose()?.unwrap_or_default();
    views.into_iter().map(|(path, raw)| Ok((path, parse_state(raw.get())?))).collect()
}

fn mode_name(mode: ViewMode) -> &'static str {
    match mode {
        ViewMode::Icons => "icons",
        ViewMode::Tree => "tree",
        ViewMode::Gallery => "gallery",
        ViewMode::Columns => "columns",
        _ => "details",
    }
}

pub(crate) fn window_geometry() -> Option<WindowGeometry> {
    runtime_store().lock().unwrap_or_else(std::sync::PoisonError::into_inner).session.window
}

pub(crate) fn remember_geometry(width: i32, height: i32, maximized: bool) {
    let next = WindowGeometry { width, height, maximized };
    if !next.valid() {
        return;
    }
    let mut store = runtime_store().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if store.session.window != Some(next) {
        store.session.window = Some(next);
        request_save();
    }
}

fn valid_picker_entry(category: &str, uri: &str) -> bool {
    (1..=48).contains(&category.len())
        && category.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.'))
        && uri.len() <= 12 * 1024
        && uri.starts_with("file://")
        && crate::model::canonical_location_uri(uri).is_ok_and(|parsed| parsed.as_str() == uri)
}

pub(crate) fn picker_folder(category: &str) -> String {
    runtime_store()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .session
        .picker_folders
        .iter()
        .find(|(k, _)| k == category)
        .map(|(_, uri)| uri.clone())
        .unwrap_or_default()
}

pub(crate) fn remember_picker_folder(category: &str, uri: &hics_fm_core::Uri) {
    if runtime_store()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .session
        .record_picker(category, uri.as_str())
    {
        request_save();
    }
}

// Keep duplicate tabs and their exact order. Reject a corrupt set as a unit
// so dropping an invalid URI cannot silently change the selected index.
fn valid_tabs((active, mut paths): (usize, Vec<String>)) -> Option<(usize, Vec<String>)> {
    if paths.is_empty() || paths.len() > 128 || active >= paths.len() {
        return None;
    }
    let mut budget = 128_usize * 1024;
    for path in &mut paths {
        *path = canonical_folder_key(path)?;
        budget = budget.checked_sub(path.len())?;
    }
    Some((active, paths))
}

pub(crate) use tab_views::{remember_tabs, tabs_json};

pub(crate) fn fresh_window_target() -> Option<&'static str> {
    let target = crate::file_manager::window_folder()?;
    runtime_store().lock().unwrap_or_else(std::sync::PoisonError::into_inner).fresh_target(target)
}

pub(crate) fn primary_folder() -> String {
    runtime_store()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .session
        .primary
        .clone()
}

pub(crate) fn set_primary_folder(value: String) {
    let mut state = runtime_store().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if state.session.primary != value {
        state.session.primary = value;
        request_save();
    }
}

pub(crate) fn primary_percent() -> i32 {
    runtime_store()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .session
        .primary_percent
        .unwrap_or(50)
}

pub(crate) fn set_primary_percent(value: i32) {
    if !(20..=80).contains(&value) {
        return;
    }
    let mut state = runtime_store().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let next = (value != 50).then_some(value);
    if state.session.primary_percent != next {
        state.session.primary_percent = next;
        request_save();
    }
}

pub(crate) fn split_folder() -> String {
    runtime_store().lock().unwrap_or_else(std::sync::PoisonError::into_inner).session.split.clone()
}

pub(crate) fn set_split_folder(value: String) {
    let mut state = runtime_store().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if state.session.split != value {
        state.session.split = value;
        request_save();
    }
}

pub(crate) fn expanded(root: &hics_fm_core::Uri) -> Vec<hics_fm_core::Uri> {
    let state = runtime_store().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    state
        .session
        .trees
        .get(&folder_key(root))
        .into_iter()
        .flatten()
        .filter_map(|v| hics_fm_core::Uri::parse(v).ok())
        .filter(|uri| crate::model::local_uri_bytes(uri).is_ok())
        .collect()
}

pub(crate) fn remember_tree(root: &hics_fm_core::Uri, nodes: &[hics_fm_core::Uri]) {
    let key = folder_key(root);
    let mut budget = TREE_BYTES;
    let mut paths: Vec<_> = nodes.iter().map(ToString::to_string).collect();
    paths.sort_unstable_by_key(String::len);
    paths.truncate(TREE_NODES);
    paths.retain(|v| {
        if v.len() > budget {
            return false;
        }
        budget -= v.len();
        true
    });
    paths.sort_unstable();
    let mut state = runtime_store().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let trees = &mut state.session.trees;
    if trees.get(&key).is_some_and(|old| *old == paths) {
        return;
    }
    if paths.is_empty() {
        if trees.remove(&key).is_none() {
            return;
        }
    } else {
        if trees.len() >= TREE_ROOTS && !trees.contains_key(&key) {
            trees.pop_first();
        }
        trees.insert(key, paths);
    }
    request_save();
}

pub(crate) fn mode_preference(uri: &hics_fm_core::Uri, change: Option<(ViewMode, bool)>) -> String {
    let path = folder_key(uri);
    let mut state = runtime_store().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let key = hics_fm_core::FolderKey { path: &path, important: state.protected.contains(&path) };
    if let Some((mode, global)) = change {
        if global {
            let mut defaults = state.views.global().clone();
            defaults.mode = mode;
            state.views.set_global(&defaults);
        }
        let mut local = state.views.resolve(&key);
        local.mode = mode;
        state.views.remember(&key, &local);
        state.session.use_modes = true;
        request_save();
    }
    if !state.session.use_modes {
        return String::new();
    }
    match state.views.resolve(&key).mode {
        ViewMode::Details => "list",
        mode => mode_name(mode),
    }
    .to_owned()
}

/// Memory-only startup diagnostic. Empty after successful startup (or before initialization).
pub(crate) fn startup_error() -> &'static str {
    // A successful explicit retry before constructing QML supersedes the failure.
    if INITIALIZED.get().is_some() {
        return "";
    }
    STARTUP_ERROR.get().and_then(Option::as_deref).unwrap_or_default()
}

fn startup_diagnostic(error: &io::Error) -> String {
    // Parser errors may quote arbitrary config values. Only application-owned
    // fixed messages enter the UI; OS failures retain kind/errno for diagnosis.
    let message = error.to_string();
    let reason = match message.as_str() {
        "view configuration exceeds byte budget"
        | "view configuration must be a regular file"
        | "invalid view mode"
        | "unsupported override bits"
        | "unsupported view state version"
        | "invalid folder key"
        | "conflicting unknown fields in folder aliases"
        | "initialize view state before constructing QML" => message.as_str(),
        _ => "view-state initialization failed",
    };
    format!("views.json: {reason}; kind={:?}; errno={:?}", error.kind(), error.raw_os_error())
}

/// Canonical file URI without filesystem resolution or lossy UTF-8 conversion.
pub(crate) fn folder_uri(path: &std::path::Path) -> Option<String> {
    use std::os::unix::ffi::OsStrExt;
    hics_fm_core::Uri::from_absolute_bytes(path.parent()?.as_os_str().as_bytes())
        .ok()
        .map(|uri| uri.to_string())
}

fn runtime_store() -> &'static std::sync::Mutex<RuntimeStore> {
    STORE.get_or_init(|| std::sync::Mutex::new(RuntimeStore::memory_default()))
}

/// Canonical persistent key; a trailing slash does not create a second Home record.
/// Raw path bytes and every component are preserved; no filesystem resolution occurs.
pub(crate) fn folder_key(uri: &hics_fm_core::Uri) -> String {
    if uri.is_virtual() {
        return uri.to_string();
    }
    let bytes = uri.local_bytes();
    hics_fm_core::Uri::from_absolute_bytes(trim_path(bytes))
        .map(|uri| uri.to_string())
        .unwrap_or_else(|_| uri.to_string())
}

/// Memory-only exact canonical URI classification, safe for QML model admission.
pub(crate) fn is_important_uri(uri: &hics_fm_core::Uri) -> bool {
    let key = folder_key(uri);
    runtime_store()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .protected
        .contains(&key)
}

pub(crate) use workspaces::initial_workspace;
use workspaces::read_store;

fn read_store_at(
    path: Option<PathBuf>,
    protected: std::collections::BTreeSet<String>,
) -> io::Result<RuntimeStore> {
    let mut runtime = RuntimeStore::with_places(protected);
    let Some(path) = path else { return Ok(runtime) };
    let body = match pinned::Document::open(&path, false) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        result => result?.read()?,
    };
    let Some(body) = body else {
        runtime.missing_at_load = true;
        return Ok(runtime);
    };
    import_document(&mut runtime, &body)?;
    Ok(runtime)
}

/// Load disk state on a blocking worker before constructing QML objects.
/// On failure the file is preserved, memory defaults remain available and saves stay
/// disabled. The application must report the error and continue, not abort startup.
/// Retry before editing preferences or restart after repairing the source file.
pub(crate) async fn initialize() -> io::Result<()> {
    let result = INITIALIZED
        .get_or_try_init(|| async {
            let loaded =
                tokio::task::spawn_blocking(read_store).await.map_err(io::Error::other)??;
            loaded.install(&STORE)
        })
        .await
        .map(|_| ());
    STARTUP_ERROR.get_or_init(|| result.as_ref().err().map(startup_diagnostic));
    result
}

/// Publish only protection policy; preferences, LRU ages and open pages stay intact.
fn apply_important_places(protected: std::collections::BTreeSet<String>) -> io::Result<()> {
    let mut current = runtime_store().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if !current.views.set_important_paths(protected.iter().cloned()) {
        return Err(io::Error::other("invalid important places policy"));
    }
    current.protected = protected;
    Ok(())
}

/// Memory-only store access. Initialization and explicit XDG reload own disk I/O.
pub fn store<T>(with: impl FnOnce(&mut hics_fm_core::ViewStore) -> T) -> T {
    let mut guard = runtime_store().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    with(&mut guard.views)
}

/// Queue an atomic write of the store.
/// REQ-VIEW-006: debounce two seconds, with disk I/O on the blocking pool.
pub fn request_save() {
    let Some(runtime) = crate::runtime_handle() else { return };
    let generation = PENDING.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
    runtime.spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        if let Err(error) = write_generation(generation).await {
            tracing::warn!(target: "hics_files", component = "view_store", detail = %error, "hics view-state save failed");
        }
    });
}

async fn publish_once(
    saved: &'static tokio::sync::Mutex<u64>,
    pending: &std::sync::atomic::AtomicU64,
    generation: u64,
    write: impl FnOnce() -> io::Result<()> + Send + 'static,
) -> io::Result<()> {
    let mut committed = saved.lock().await;
    if *committed == generation || pending.load(std::sync::atomic::Ordering::SeqCst) != generation {
        return Ok(());
    }
    tokio::task::spawn_blocking(move || {
        // Keep the lock in the worker even if the caller times out. A queued
        // flush must see the real outcome before deciding whether to retry.
        write()?;
        *committed = generation;
        Ok(())
    })
    .await
    .map_err(io::Error::other)?
}

async fn write_generation(generation: u64) -> io::Result<()> {
    if INITIALIZED.get().is_none() {
        return Ok(());
    }
    publish_once(&SAVED, &PENDING, generation, || {
        let (entries, global, overrides) = store(|store| {
            let mut entries = Vec::new();
            let mut overrides = Vec::new();
            for (path, state, bits) in store.snapshot() {
                overrides.push((path.clone(), bits.bits()));
                entries.push((path, state));
            }
            (entries, store.global().clone(), overrides)
        });
        save_with(&entries, &global, &overrides)
    })
    .await
}

/// Producers have stopped. Join the latest generation without inventing
/// another edit. An already committed debounce must not rewrite views.json.
pub(crate) async fn flush(timeout: std::time::Duration) -> io::Result<()> {
    let generation = PENDING.load(std::sync::atomic::Ordering::SeqCst);
    if generation == 0 {
        return Ok(());
    }
    tokio::time::timeout(timeout, write_generation(generation)).await.map_err(|_| {
        io::Error::new(io::ErrorKind::TimedOut, format!("view-state shutdown deadline exceeded (generation {generation}, remaining budget {timeout:?})"))
    })?
}

pub(crate) fn archive_encoding(key: &str, change: Option<usize>) -> usize {
    let mut store = runtime_store().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let choices = &mut store.session.archive_encodings;
    if let Some(value) = change {
        choices.retain(|(k, _)| k != key);
        if value != 0 && key.len() <= 16384 {
            choices.insert(0, (key.to_owned(), value));
            choices.truncate(500);
        }
        drop(store);
        request_save();
        return value;
    }
    let Some(index) = choices.iter().position(|(k, _)| k == key) else { return 0 };
    let Some(items) = choices.get_mut(..=index) else { return 0 };
    items.rotate_right(1);
    items.first().map_or(0, |x| x.1)
}

/// Exercise the production views.json parser on untrusted bytes.
#[cfg(feature = "fuzz")]
pub fn fuzz_views(data: &[u8]) {
    // Malformed fuzz input is expected. Only a panic is a parser failure here.
    drop(decode_document(data));
}

/// Exercise the production pane session decoder and validator on untrusted bytes.
#[cfg(feature = "fuzz")]
pub fn fuzz_session(data: &[u8]) {
    if let Ok(mut session) = serde_json::from_slice::<Session>(data) {
        session.validate();
    }
}

#[cfg(test)]
mod tests {
    //! tests module for view_store.
    use super::*;

    #[tokio::test]
    async fn shutdown_joins_a_published_generation_and_retries_only_failures() -> io::Result<()> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static SAVED_TEST: tokio::sync::Mutex<u64> = tokio::sync::Mutex::const_new(0);
        let pending = AtomicU64::new(1);
        let reject = || Err(io::Error::other("unexpected duplicate publication"));
        static WRITES: AtomicU64 = AtomicU64::new(0);
        let write = || {
            WRITES.fetch_add(1, Ordering::SeqCst);
            Ok(())
        };
        let (writer, flush) = tokio::join!(
            publish_once(&SAVED_TEST, &pending, 1, write),
            publish_once(&SAVED_TEST, &pending, 1, write)
        );
        writer?;
        flush?;
        assert_eq!(
            WRITES.load(Ordering::SeqCst),
            1,
            "two waiters must share one write for generation 1"
        );
        pending.store(3, Ordering::SeqCst);
        publish_once(&SAVED_TEST, &pending, 2, reject).await?;
        let error =
            publish_once(&SAVED_TEST, &pending, 3, || Err(io::ErrorKind::PermissionDenied.into()))
                .await;
        assert_eq!(error.err().map(|e| e.kind()), Some(io::ErrorKind::PermissionDenied));
        assert_eq!(*SAVED_TEST.lock().await, 1, "failed generation 3 marked durable");
        publish_once(&SAVED_TEST, &pending, 3, || Ok(())).await?;
        assert_eq!(*SAVED_TEST.lock().await, 3, "retry did not publish generation 3");
        Ok(())
    }

    #[test]
    fn startup_diagnostic_never_echoes_config_values_and_preserves_safe_causes()
    -> Result<(), Box<dyn std::error::Error>> {
        let failure = decode_document(br#"{"global":{"zoom":"private-config-value"}}"#)
            .err()
            .ok_or("wrong typed view state must fail")?;
        let diagnostic = startup_diagnostic(&failure);
        assert!(diagnostic.contains("InvalidData"), "config diagnostic omitted InvalidData");
        assert!(
            !diagnostic.contains("private-config-value"),
            "diagnostic leaked private config value"
        );
        assert!(diagnostic.len() < 256, "diagnostic exceeded 255 bytes: {}", diagnostic.len());
        assert!(
            startup_diagnostic(&invalid("unsupported view state version"))
                .contains("unsupported view state version"),
            "startup error lost unsupported version reason"
        );
        assert!(
            startup_diagnostic(&io::Error::from_raw_os_error(libc::EACCES))
                .contains("PermissionDenied"),
            "startup error omitted PermissionDenied"
        );
        assert!(
            startup_diagnostic(&invalid("x".repeat(VIEWS_BUDGET))).len() < 256,
            "budget warning exceeded 255 bytes"
        );
        Ok(())
    }

    #[test]
    fn startup_folder_uri_preserves_non_unicode_and_reserved_path_bytes() {
        use std::os::unix::ffi::OsStringExt;
        let path = PathBuf::from(std::ffi::OsString::from_vec(
            b"/var/config/a \xff#%/views.json".to_vec(),
        ));
        assert_eq!(folder_uri(&path).as_deref(), Some("file:///var/config/a%20%FF%23%25"));
    }

    fn sample() -> Vec<(String, ViewState)> {
        vec![
            ("/home/anna/work".to_owned(), {
                let mut settings = ViewState::default();
                settings.mode = ViewMode::Details;
                settings.zoom = 48;
                settings.sort_field = 2;
                settings.secondary_sort = -2;
                settings.group_field = 2;
                settings.collapsed_groups = Vec::new();
                settings.saved_filter = Some(("*.txt".to_owned(), 1, true));
                settings.property_column = "field:year".into();
                settings.detail_columns = [true, false];
                settings.sort_descending = true;
                settings.show_hidden = true;
                settings.scroll = Some((EntryId(11), -64));
                settings.column_widths = [320, 90, 140, 60];
                settings.used = 0;
                settings
            }),
            ("/srv/data".to_owned(), ViewState::default()),
        ]
    }

    #[test]
    fn atomic_save_does_not_follow_the_old_predictable_temporary_symlink()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("views.json");
        let victim = root.path().join("unrelated");
        fs::write(&victim, b"keep unrelated data")?;
        let predictable = path.with_extension(format!("tmp.{}", std::process::id()));
        std::os::unix::fs::symlink(&victim, &predictable)?;
        fs::write(&path, b"{}")?;
        save_at(&path, &sample(), &ViewState::default(), &[])?;
        assert_eq!(fs::read(&victim)?, b"keep unrelated data");
        let published = fs::read_to_string(&path)?;
        assert_eq!(parse(&published)?.len(), 2);
        assert_eq!(fs::read_link(&predictable)?, victim);
        Ok(())
    }

    #[test]
    fn a_round_trip_preserves_every_field() -> io::Result<()> {
        let encoded = encode(&sample())?;
        let parsed = parse(&encoded)?;
        assert_eq!(parsed.len(), 2);
        let (path, state) = parsed.first().cloned().unwrap_or_default();
        assert_eq!(path, "/home/anna/work");
        assert_eq!(state.mode, ViewMode::Details);
        assert_eq!(state.zoom, 48);
        assert_eq!(state.sort_field, 2);
        assert_eq!(state.secondary_sort, -2);
        assert_eq!(state.group_field, 2);
        assert_eq!(state.saved_filter, Some(("*.txt".to_owned(), 1, true)));
        assert_eq!(state.detail_columns, [true, false]);
        assert_eq!(state.property_column, "field:year");
        assert!(state.sort_descending, "decoded view lost descending order");
        assert!(state.show_hidden, "decoded view lost show-hidden flag");
        assert_eq!(state.scroll, Some((EntryId(11), -64)));
        assert_eq!(state.column_widths, [320, 90, 140, 60], "widths survive the file");
        Ok(())
    }

    #[test]
    fn a_path_with_quotes_and_newlines_round_trips() -> io::Result<()> {
        let entries = vec![("/a/\"q\"\nb".to_owned(), ViewState::default())];
        let parsed = parse(&encode(&entries)?)?;
        assert_eq!(parsed.first().map(|(path, _)| path.as_str()), Some("/a/\"q\"\nb"));
        Ok(())
    }

    #[test]
    fn a_malformed_file_yields_no_entries_instead_of_panicking() -> io::Result<()> {
        for body in ["", "not json", "{\"views\":{", "{\"views\":{\"a\":{}"] {
            assert!(parse(body).is_err(), "malformed view document accepted");
        }
        assert!(parse("{\"views\":{}}")?.is_empty(), "empty views document produced rows");
        Ok(())
    }

    #[test]
    fn implicit_environment_cannot_enable_view_persistence() {
        assert_eq!(views_path(), None);
        assert!(crate::operations::journal_path().is_err(), "unexpected ambient journal");
        assert_eq!(crate::preferences::config_path(), None);
    }

    #[test]
    fn history_directory_is_private() -> io::Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path().join("hics-fm");
        fs::create_dir(&dir)?;
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755))?;
        pinned::parent(&dir, false)?;
        assert_eq!(dir.metadata()?.permissions().mode() & 0o777, 0o700);
        fs::remove_dir(&dir)?;
        std::os::unix::fs::symlink(tmp.path(), &dir)?;
        assert!(pinned::parent(&dir, false).is_err(), "followed a replaced history directory");
        Ok(())
    }

    #[test]
    fn split_width_round_trips_and_rejects_bad_percentages() -> serde_json::Result<()> {
        for value in [None, Some(0), Some(19), Some(20), Some(57), Some(80), Some(81)] {
            let session = Session { primary_percent: value, ..Session::default() };
            let mut read: Session = serde_json::from_slice(&serde_json::to_vec(&session)?)?;
            read.validate();
            assert_eq!(read.primary_percent, value.filter(|v| (20..=80).contains(v)));
        }
        Ok(())
    }

    #[test]
    fn restored_tabs_keep_duplicates_and_reject_invalid_sets() {
        let a = "file:///a".to_owned();
        let b = "file:///b".to_owned();
        let tabs = (2, vec![a.clone(), b, a.clone()]);
        assert_eq!(valid_tabs(tabs.clone()), Some(tabs));
        assert_eq!(valid_tabs((2, vec![a.clone(), a.clone()])), None);
        assert_eq!(valid_tabs((0, vec![a.clone(), "relative".to_owned()])), None);
        assert_eq!(valid_tabs((0, vec![a; 129])), None);
    }

    #[test]
    fn metadata_group_criteria_round_trip() -> io::Result<()> {
        for group in [8, 9] {
            let mut rows = sample();
            rows[0].1.group_field = group;
            rows[0].1.collapsed_groups = vec!["tag:work".into(), "mime:image/png".into()];
            assert_eq!(parse(&encode(&rows)?)?[0].1.collapsed_groups, rows[0].1.collapsed_groups);
            rows[0].1.collapsed_groups = vec!["x".into(); 257];
            assert!(
                parse(&encode(&rows)?)?[0].1.collapsed_groups.is_empty(),
                "over-budget group keys must be discarded"
            );
            assert_eq!(parse(&encode(&rows)?)?[0].1.group_field, group);
        }
        Ok(())
    }

    #[test]
    fn migrate_unversioned_view_profile() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("views.json");
        let source = include_bytes!("../tests/fixtures/views-unversioned.json");
        fs::write(&path, source)?;
        let loaded = read_store_at(Some(path.clone()), Default::default())?;
        assert_eq!(fs::read(&path)?.as_slice(), source.as_slice());
        let snapshot = loaded.views.snapshot();
        let [(key, state, bits)] = snapshot.as_slice() else {
            return Err(invalid("expected one legacy folder"));
        };
        assert_eq!(key, "file:///var/tmp/dpfm/view-flush1/home");
        assert_eq!(state.column_widths, [0, 137, 0, 0]);
        assert_eq!(state.used, 3);
        assert_eq!(bits.bits(), 16);
        let entries = [(key.clone(), state.clone())];
        let overrides = [(key.clone(), bits.bits())];
        save_at(&path, &entries, loaded.views.global(), &overrides)?;
        let first = fs::read(&path)?;
        let saved: serde_json::Value = serde_json::from_slice(&first).map_err(invalid)?;
        assert_eq!(saved["version"], 1);
        let restored = read_store_at(Some(path.clone()), Default::default())?;
        assert_eq!(restored.views.snapshot(), snapshot);
        assert_eq!(restored.views.global(), loaded.views.global());
        save_at(&path, &entries, restored.views.global(), &overrides)?;
        assert_eq!(fs::read(&path)?, first);
        Ok(())
    }

    #[test]
    fn migrate_legacy_alias_preserves_opaque_fields() -> io::Result<()> {
        let migrated = decode_document(br#"{"views":{"/a b":{"future":1.00}}}"#)?;
        assert_eq!(migrated.get("version").map(Fragment::get), Some("1"));
        let views = object(migrated.get("views").ok_or_else(|| invalid("missing views"))?.get())?;
        assert_eq!(views.len(), 1);
        let record =
            object(views.get("file:///a%20b").ok_or_else(|| invalid("missing URI"))?.get())?;
        assert_eq!(record.get("future").map(Fragment::get), Some("1.00"));
        Ok(())
    }

    #[test]
    fn new_window_target_preserves_saved_home_tabs() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("config/views-1.json");
        let read = || read_store_at(Some(path.clone()), Default::default());
        let target = "file:///requested";
        assert_eq!(read_store_at(None, Default::default())?.fresh_target(target), None);
        assert_eq!(read()?.fresh_target(target), Some(target));
        fs::create_dir(tmp.path().join("config"))?;
        assert_eq!(read()?.fresh_target(target), Some(target));
        fs::write(&path, br#"{"version":1,"views":{}}"#)?;
        assert_eq!(read()?.fresh_target(target), None);
        let tabs = (1, vec!["file:///other".to_owned(), "file:///home/user".to_owned()]);
        let session = Session { tabs: Some(tabs.clone()), ..Session::default() };
        write_at(&path, &[], &ViewState::default(), &[], Some(&session))?;
        let restored = read()?;
        assert!(restored.session.primary.is_empty(), "HOME must use the empty primary");
        assert_eq!(restored.fresh_target(target), None);
        assert_eq!(restored.session.tabs, Some(tabs));
        Ok(())
    }

    #[test]
    fn legacy_tab_profile_round_trip_preserves_duplicate_slots() -> io::Result<()> {
        use serde_json::json;
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("views.json");
        let tabs = json!([1, ["file:///a", "file:///a"]]);
        let read =
            || read_store_at(Some(path.clone()), Default::default()).map(|store| store.session);
        fs::write(&path, json!({"version":1,"paneSession":{"tabs":tabs}}).to_string())?;
        let mut legacy = read()?;
        assert_eq!(legacy.tabs, Some((1, vec!["file:///a".into(), "file:///a".into()])));
        assert!(legacy.tab_views.is_null(), "legacy profile acquired extra settings");
        legacy.tab_views = json!([["icons", 4], ["list", 1]]);
        write_at(&path, &[], &ViewState::default(), &[], Some(&legacy))?;
        assert_eq!(read()?, legacy);
        legacy.tab_views = json!([["icons", 3], ["list", 40]]);
        write_at(&path, &[], &ViewState::default(), &[], Some(&legacy))?;
        assert_eq!(read()?, legacy);
        for broken in [
            json!(false),
            json!([null]),
            json!([null, null, null]),
            json!([null, ["invalid", 0]]),
            json!([null, ["icons", 5]]),
            json!([["list", -1], null]),
            json!([["tree", 1, 2], null]),
            json!([["columns", "1"], null]),
            json!([{}, null]),
        ] {
            fs::write(
                &path,
                json!({"version":1,"paneSession":{"tabs":tabs,"tab_views":broken}}).to_string(),
            )?;
            let restored = read()?;
            assert_eq!(restored.tabs, legacy.tabs);
            assert!(restored.tab_views.is_null(), "accepted invalid settings {broken}");
        }
        Ok(())
    }

    #[test]
    fn legacy_paths_migrate_once_without_percent_decoding_literal_names() {
        assert_eq!(canonical_folder_key("/tmp/a %FF"), Some("file:///tmp/a%20%25FF".into()));
        assert_eq!(
            canonical_folder_key("file:///tmp/a%20%25FF"),
            Some("file:///tmp/a%20%25FF".into())
        );
        assert_eq!(canonical_folder_key("file:///tmp/raw-%FF"), Some("file:///tmp/raw-%FF".into()));
        assert_eq!(canonical_folder_key("relative"), None);
    }

    #[test]
    fn configured_places_are_exact_external_raw_and_never_shell_evaluated() {
        let body = b"XDG_DOCUMENTS_DIR=\"/mnt/archive/docs\"\nXDG_DOWNLOAD_DIR=\"$HOME/Downloads with spaces\"\nXDG_DESKTOP_DIR=\"$HOME\"\nXDG_MUSIC_DIR=\"$(touch /tmp/must-never-run)\"\nXDG_PICTURES_DIR=\"/raw-\xff\"\n";
        let places = important_places(Some(b"/home/raw-\xfe"), body);
        assert!(places.len() <= 9, "important places exceeded nine entries: {}", places.len());
        assert!(places.contains("file:///mnt/archive/docs"), "archive documents not protected");
        assert!(
            places.contains("file:///home/raw-%FE/Downloads%20with%20spaces"),
            "percent-encoded Downloads not protected"
        );
        assert!(places.contains("file:///raw-%FF"), "raw FF URI dropped");
        assert!(
            !places.contains("file:///mnt/archive/docs/child"),
            "archive child inherited exact protection"
        );
        assert!(
            !places.contains("file:///home/raw-%FE/child"),
            "raw FE child inherited exact protection"
        );
        assert!(
            !places.iter().any(|place| place.contains("touch")),
            "shell text became a protected place"
        );
        assert!(
            places.contains("file:///home/raw-%FE/Music"),
            "invalid setting retains the safe standard default"
        );
    }
    #[test]
    fn persisted_ages_and_legacy_uri_priority_survive_loading()
    -> Result<(), Box<dyn std::error::Error>> {
        let body = serde_json::json!({"views":{
            "/home/user": {"zoom":16,"used":u64::MAX},
            "file:///home/user": {"zoom":48,"used":42,"overrides":2},
            "file:///raw-%FF": {"zoom":24,"used":9},
            "file:///raw-%EF%BF%BD": {"zoom":32}
        }});
        let mut runtime = RuntimeStore::with_places(["file:///home/user".into()].into());
        import_document(&mut runtime, body.to_string().as_bytes())?;
        let entries = runtime.views.snapshot();
        assert_eq!(entries.len(), 3);
        let home = entries
            .iter()
            .find(|(path, _, _)| path == "file:///home/user")
            .ok_or("home state missing")?;
        assert_eq!(home.1.zoom, 48);
        assert_eq!(
            home.1.used, 42,
            "canonical URI record wins over older spelling, not its larger age"
        );
        assert_eq!(home.2, hics_fm_core::ViewOverrides::ZOOM);
        let (states, bits): (Vec<_>, Vec<_>) = entries
            .into_iter()
            .map(|(path, state, bits)| ((path.clone(), state), (path, bits.bits())))
            .unzip();
        let encoded = encode_with(&states, runtime.views.global(), &bits)?;
        let decoded = parse(&encoded)?;
        assert!(
            decoded.iter().any(|(path, state)| path == "file:///raw-%FF" && state.used == 9),
            "raw FF entry lost usage count 9"
        );
        assert!(
            decoded.iter().any(|(path, state)| path == "file:///raw-%EF%BF%BD" && state.used == 0),
            "replacement character URI aliased raw byte identity"
        );
        let max = {
            let mut settings = ViewState::default();
            settings.used = u64::MAX;
            settings
        };
        assert_eq!(parse(&encode(&[("file:///max".into(), max)])?)?[0].1.used, u64::MAX);
        Ok(())
    }
    #[test]
    fn a_corrupt_database_is_preserved_and_defaults_stay_available()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("views.json");
        let invalid = b"{broken user preferences";
        fs::write(&path, invalid)?;
        assert!(
            read_store_at(Some(path.clone()), Default::default()).is_err(),
            "invalid store reopened as usable"
        );
        assert_eq!(
            fs::read(&path)?,
            invalid.to_vec(),
            "loading must not truncate or quarantine silently"
        );
        let defaults = RuntimeStore::memory_default();
        assert!(defaults.views.is_empty(), "fallback loaded untrusted view state");
        assert_eq!(defaults.views.global(), &ViewState::default());
        // A read failure never reaches initialize's commit, so INITIALIZED stays
        // unset and request_save refuses to publish an empty replacement file.
        assert_eq!(
            canonical_folder_key("file:///home/user///").as_deref(),
            Some("file:///home/user")
        );
        Ok(())
    }
    #[test]
    fn reading_configuration_is_bounded() -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("user-dirs.dirs");
        fs::write(&path, b"123456789")?;
        assert!(read_bounded(&path, 8).is_err(), "bounded read exceeded eight bytes");
        assert_eq!(read_bounded(&path, 9)?, Some(b"123456789".to_vec()));
        Ok(())
    }

    #[test]
    fn malformed_known_values_and_versions_never_replace_source() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("views.json");
        let mut cases = vec![
            serde_json::json!({"global":[],"views":[]}),
            serde_json::json!({"version":999}),
            serde_json::json!({"version":0}),
            serde_json::json!({"version":null}),
            serde_json::json!({"version":"1"}),
            serde_json::json!({"views":{"/good":{},"/bad":[]}}),
            serde_json::json!({"views":{"relative":{}}}),
        ];
        for (key, value) in [
            ("mode", serde_json::json!("future")),
            ("zoom", serde_json::json!(-1)),
            ("zoom", serde_json::json!(65536)),
            ("sortField", serde_json::json!(2147483648u64)),
            ("showHidden", serde_json::json!(1)),
            ("sortDescending", serde_json::json!(null)),
            ("used", serde_json::json!(-1)),
            ("widths", serde_json::json!([1, 2, 3])),
            ("widths", serde_json::json!([1, 2, 3, 4, 5])),
            ("widths", serde_json::json!([1, 2, 3, "4"])),
            ("scroll", serde_json::json!([1, 2, 3])),
            ("scroll", serde_json::json!([-1, 0])),
            ("overrides", serde_json::json!(32)),
        ] {
            let mut record = serde_json::json!({});
            record[key] = value;
            cases.push(serde_json::json!({"views":{"/bad":record}}));
        }
        for document in cases {
            let bytes = document.to_string();
            fs::write(&path, &bytes)?;
            assert!(read_store_at(Some(path.clone()), Default::default()).is_err(), "{document}");
            assert!(
                save_at(&path, &sample_entries(), &ViewState::default(), &[]).is_err(),
                "{document}"
            );
            assert_eq!(fs::read(&path)?, bytes.as_bytes(), "{document}");
        }
        Ok(())
    }

    fn sample_entries() -> Vec<(String, ViewState)> {
        vec![("file:///kept".into(), {
            let mut settings = ViewState::default();
            settings.zoom = 48;
            settings
        })]
    }

    #[test]
    fn ordinary_edit_preserves_unknown_values_and_aliases_without_resurrecting_removed_records()
    -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("views.json");
        let source = serde_json::json!({
            "futureRoot": [null,true,{"escaped":"\u{0000}\n"}],
            "global": {"futureGlobal":{"zoom":999},"zoom":16},
            "views": {
                "/kept": {"legacyExtra":[1,2],"zoom":12,"used":999},
                "file:///kept": {"futureFolder":{"zoom":3,"widths":[1,2,3,4]},"zoom":32,"used":7},
                "file:///evicted": {"futureEvicted":"must not resurrect"}
            }
        });
        fs::write(&path, source.to_string())?;
        let loaded = read_store_at(Some(path.clone()), Default::default())?;
        let kept = loaded
            .views
            .snapshot()
            .into_iter()
            .find(|(key, _, _)| key == "file:///kept")
            .ok_or_else(|| invalid("kept record missing"))?;
        assert_eq!(kept.1.zoom, 32);
        assert_eq!(kept.1.used, 7);
        assert_eq!(loaded.views.global().zoom, 16);
        save_at(&path, &sample_entries(), loaded.views.global(), &[("file:///kept".into(), 2)])?;
        let saved: serde_json::Value =
            serde_json::from_slice(&fs::read(&path)?).map_err(invalid)?;
        assert_eq!(saved["version"], 1);
        assert_eq!(saved["futureRoot"], source["futureRoot"]);
        assert_eq!(saved["global"]["futureGlobal"], source["global"]["futureGlobal"]);
        assert_eq!(
            saved["views"]["file:///kept"]["futureFolder"],
            source["views"]["file:///kept"]["futureFolder"]
        );
        assert_eq!(
            saved["views"]["file:///kept"]["legacyExtra"],
            source["views"]["/kept"]["legacyExtra"]
        );
        assert_eq!(saved["views"]["file:///kept"]["zoom"], 48);
        assert_eq!(
            saved
                .get("views")
                .and_then(|v| v.as_object())
                .ok_or_else(|| invalid("views object missing"))?
                .len(),
            1
        );
        assert!(
            decode_document(br#"{"views":{"/a":{"future":1},"file:///a":{"future":2}}}"#).is_err(),
            "different future values collapsed across URI aliases"
        );
        Ok(())
    }

    #[test]
    fn duplicate_keys_in_schema_objects_preserve_the_ambiguous_source() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("views.json");
        for source in [
            r#"{"views":[],"views":{}}"#,
            r#"{"future":1,"future":2}"#,
            r#"{"global":{"zoom":1,"zoom":2}}"#,
            r#"{"global":{"future":1,"future":2}}"#,
            r#"{"views":{"/kept":[],"/kept":{}}}"#,
            r#"{"views":{"/kept":{"zoom":1,"zoom":2}}}"#,
            r#"{"views":{"/kept":{"future":1,"future":2}}}"#,
        ] {
            fs::write(&path, source)?;
            assert!(read_store_at(Some(path.clone()), Default::default()).is_err(), "{source}");
            assert!(
                save_at(&path, &sample_entries(), &ViewState::default(), &[]).is_err(),
                "{source}"
            );
            assert_eq!(fs::read(&path)?, source.as_bytes());
        }
        // An opaque future value is never interpreted, including its own keys.
        let source = br#"{"future":{"repeated":1,"repeated":2}}"#;
        fs::write(&path, source)?;
        save_at(&path, &[], &ViewState::default(), &[])?;
        let saved = decode_document(&fs::read(&path)?)?;
        assert_eq!(
            saved.get("future").map(|raw| raw.get()),
            Some(r#"{"repeated":1,"repeated":2}"#)
        );
        Ok(())
    }

    #[test]
    fn opaque_numbers_and_private_looking_objects_survive_actual_disk_edit() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("views.json");
        let source = br#"{
          "futureRoot":{"counter":1267650600228229401496703205377,"decimal":0.123456789012345678901234567890123456789},
          "global":{"futureGlobal":{"$serde_json::private::Number":"123.00"}},
          "views":{"file:///kept":{"widths":[0,137,0,0],"futureFolder":{"$serde_json::private::RawValue":"[1,2]","big":1e9999,"nested":[-9999999999999999999999999999999999999999]}}}
        }"#;
        fs::write(&path, source)?;
        let loaded = read_store_at(Some(path.clone()), Default::default())?;
        let before = decode_document(source)?;
        let entries = vec![("file:///kept".into(), {
            let mut settings = ViewState::default();
            settings.column_widths = [0, 184, 0, 0];
            settings
        })];
        save_at(&path, &entries, loaded.views.global(), &[("file:///kept".into(), 16)])?;
        let after = decode_document(&fs::read(&path)?)?;
        assert_eq!(
            before.get("futureRoot").map(|value| value.get()),
            after.get("futureRoot").map(|value| value.get())
        );
        let before_global = before.get("global").ok_or_else(|| invalid("missing global"))?;
        let after_global = after.get("global").ok_or_else(|| invalid("missing global"))?;
        assert_eq!(
            object(before_global.get())?.get("futureGlobal").map(|raw| raw.get()),
            object(after_global.get())?.get("futureGlobal").map(|raw| raw.get())
        );
        let before_records = canonical_records(&before)?;
        let after_records = canonical_records(&after)?;
        let before_kept =
            before_records.get("file:///kept").ok_or_else(|| invalid("missing kept"))?;
        let after_kept =
            after_records.get("file:///kept").ok_or_else(|| invalid("missing kept"))?;
        assert_eq!(
            before_kept.get("futureFolder").map(|raw| raw.get()),
            after_kept.get("futureFolder").map(|raw| raw.get())
        );
        let restarted = read_store_at(Some(path), Default::default())?;
        let kept = restarted
            .views
            .snapshot()
            .into_iter()
            .find(|(key, _, _)| key == "file:///kept")
            .ok_or_else(|| invalid("missing restarted kept"))?;
        assert_eq!(kept.1.column_widths, [0, 184, 0, 0]);
        assert!(
            decode_document(br#"{"views":{"/a":{"extra":1},"file:///a":{"extra":1.0}}}"#).is_err(),
            "integer and floating extension fields conflated"
        );
        Ok(())
    }

    #[test]
    fn full_core_ranges_and_sparse_legacy_defaults_remain_supported() -> io::Result<()> {
        let value = serde_json::json!({"zoom":u16::MAX,"sortField":i32::MIN,"widths":[0,65535,1,2],"scroll":[u64::MAX,i32::MIN],"used":u64::MAX,"overrides":0});
        let parsed = parse_state(&value.to_string())?;
        assert_eq!(parsed.zoom, u16::MAX);
        assert_eq!(parsed.sort_field, i32::MIN);
        assert_eq!(parsed.scroll, Some((EntryId(u64::MAX), i32::MIN)));
        assert_eq!(parse_state("{}")?, ViewState::default());
        Ok(())
    }

    #[test]
    fn output_budget_is_checked_before_atomic_publication() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("views.json");
        let mut document = JsonObject::new();
        merge_document(&mut document, &[], &ViewState::default(), &[])?;
        document.insert("padding".into(), Fragment::typed(&"")?);
        let overhead = opaque::encode(&document)?.len();
        document.insert("padding".into(), Fragment::typed(&"x".repeat(VIEWS_BUDGET - overhead))?);
        let source = opaque::encode(&document)?;
        assert_eq!(source.len(), VIEWS_BUDGET);
        fs::write(&path, &source)?;
        save_at(&path, &[], &ViewState::default(), &[])?;
        assert_eq!(fs::metadata(&path)?.len(), VIEWS_BUDGET as u64);
        let changed = {
            let mut settings = ViewState::default();
            settings.used = 10;
            settings
        };
        assert!(
            save_at(&path, &[], &changed, &[]).is_err(),
            "conflicting view merge silently saved"
        );
        assert_eq!(fs::read(&path)?, source.as_bytes());
        Ok(())
    }

    #[test]
    fn non_regular_input_is_rejected_without_a_blocking_fifo_open() -> io::Result<()> {
        use std::os::unix::ffi::OsStrExt;
        let root = tempfile::tempdir()?;
        let path = root.path().join("fifo");
        let cpath = std::ffi::CString::new(path.as_os_str().as_bytes()).map_err(invalid)?;
        rustix::fs::mkfifoat(
            rustix::fs::CWD,
            cpath.as_c_str(),
            rustix::fs::Mode::from_bits_retain(0o600),
        )
        .map_err(io::Error::from)?;
        assert!(read_bounded(&path, VIEWS_BUDGET).is_err(), "oversized view store accepted");
        assert!(
            read_bounded(root.path(), VIEWS_BUDGET).is_err(),
            "directory accepted as view store"
        );
        Ok(())
    }

    #[test]
    fn picker_history_round_trips_by_category() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("views.json");
        fs::write(&path, br#"{"views":{},"foreign":42}"#)?;
        let mut session = Session::default();
        let raw = hics_fm_core::Uri::from_absolute_bytes(b"/raw-\xff")?;
        assert!(session.record_picker("documents", "file:///first"), "first choice not recorded");
        assert!(session.record_picker("images", raw.as_str()), "non-Unicode directory rejected");
        assert!(session.record_picker("documents", "file:///last"), "category not updated");
        assert!(!session.record_picker("documents", "file:///last"), "duplicate caused write");
        for (key, value) in [
            ("", "file:///test"),
            ("../", "file:///test"),
            ("images", "file:///a/../b"),
            ("images", "sftp://invalid/"),
        ] {
            assert!(!session.record_picker(key, value), "accepted invalid history");
        }
        write_at(&path, &[], &ViewState::default(), &[], Some(&session))?;
        let restored = read_store_at(Some(path.clone()), Default::default())?;
        assert_eq!(
            restored.session.picker_folders,
            vec![("documents".into(), "file:///last".into()), ("images".into(), raw.to_string())]
        );
        assert_eq!(serde_json::from_slice::<serde_json::Value>(&fs::read(path)?)?["foreign"], 42);
        for i in 0..=PICKER_LIMIT {
            assert!(
                session.record_picker(&format!("category-{i}"), "file:///tmpdir"),
                "missing category"
            );
        }
        assert_eq!(session.picker_folders.len(), PICKER_LIMIT);
        assert_eq!(session.picker_folders.last().map(|(key, _)| key.as_str()), Some("category-1"));
        Ok(())
    }
}
