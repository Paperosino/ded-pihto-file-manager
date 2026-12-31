//! Application-owned places projection: bounded worker reads, event-driven refresh.
mod tags;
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
        #[qproperty(QString, import_preview, cxx_name = "importPreview", READ, NOTIFY)]
        #[qproperty(bool, can_undo_import, cxx_name = "canUndoImport", READ, NOTIFY)]
        #[qproperty(QString, import_result, cxx_name = "importResult", READ, NOTIFY)]
        #[qproperty(QString, entries, READ, NOTIFY)]
        #[qproperty(QString, volumes, READ, NOTIFY)]
        #[qproperty(QString, error, READ, NOTIFY)]
        #[qproperty(QString, watch_error, cxx_name = "watchError", READ, NOTIFY)]
        #[qproperty(QString, tag_snapshot, cxx_name = "tagSnapshot", READ, NOTIFY)]
        #[qproperty(i32, collapsed, READ, NOTIFY)]
        #[qproperty(bool, section_error, cxx_name = "sectionError", READ, NOTIFY)]
        #[qproperty(bool, editing_bookmarks, cxx_name = "editingBookmarks", READ, NOTIFY)]
        #[qproperty(bool, edit_stopping, cxx_name = "editStopping", READ, NOTIFY)]
        #[qproperty(bool, busy, READ, NOTIFY)]
        #[qproperty(bool, ready, READ, NOTIFY)]
        type PlacesModel = super::PlacesModelRust;
        #[qinvokable]
        #[cxx_name = "scanTags"]
        fn scan_tags(self: Pin<&mut PlacesModel>, root: QString, hidden: bool);
        #[qinvokable]
        #[cxx_name = "toggleSection"]
        fn toggle_section(self: Pin<&mut PlacesModel>, bit: i32);
        #[qinvokable]
        fn initialize(self: Pin<&mut PlacesModel>);
        #[qinvokable]
        fn refresh(self: Pin<&mut PlacesModel>);
        #[qsignal]
        #[cxx_name = "bookmarkEditCancelled"]
        fn bookmark_edit_cancelled(self: Pin<&mut PlacesModel>);
        #[qinvokable]
        #[cxx_name = "cancelBookmarkEdit"]
        fn cancel_bookmark_edit(self: Pin<&mut PlacesModel>);
        #[qinvokable]
        #[cxx_name = "confirmImport"]
        fn confirm_import(self: Pin<&mut PlacesModel>);
        #[qinvokable]
        #[cxx_name = "undoImport"]
        fn undo_import(self: Pin<&mut PlacesModel>);
        #[qinvokable]
        #[cxx_name = "retargetBookmark"]
        fn retarget_bookmark(
            self: Pin<&mut PlacesModel>,
            id: &QString,
            previous: &QString,
            uri: &QString,
            bind: bool,
        );
        #[qinvokable]
        #[cxx_name = "transferGroups"]
        fn transfer_groups(self: Pin<&mut PlacesModel>, exporting: bool);
        #[qinvokable]
        #[cxx_name = "importBookmarks"]
        fn import_bookmarks(self: Pin<&mut PlacesModel>);
        #[qinvokable]
        #[cxx_name = "remoteFavorite"]
        fn remote_favorite(self: &PlacesModel, uri: &QString) -> QString;
        #[qinvokable]
        #[cxx_name = "pinFavorite"]
        fn pin_favorite(self: Pin<&mut PlacesModel>, uri: &QString);
        #[qinvokable]
        #[cxx_name = "bookmarkTitle"]
        fn bookmark_title(self: &PlacesModel, uri: &QString) -> QString;
        #[qinvokable]
        #[cxx_name = "bindBookmark"]
        fn bind_bookmark(
            self: Pin<&mut PlacesModel>,
            id: &QString,
            uri: &QString,
            label: &QString,
            section: &QString,
        );
        #[qinvokable]
        #[cxx_name = "addBookmark"]
        fn add_bookmark(self: Pin<&mut PlacesModel>, uri: &QString, label: &QString);
        #[qinvokable]
        #[cxx_name = "renameBookmark"]
        fn rename_bookmark(self: Pin<&mut PlacesModel>, id: &QString, label: &QString);
        #[qinvokable]
        #[cxx_name = "removeBookmark"]
        fn remove_bookmark(self: Pin<&mut PlacesModel>, id: &QString);
        #[qinvokable]
        #[cxx_name = "moveBookmark"]
        fn move_bookmark(self: Pin<&mut PlacesModel>, id: &QString, delta: i32);
    }
    impl cxx_qt::Threading for PlacesModel {}
}
use crate::{
    bookmarks::{self, Change},
    view_store,
};
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use hics_fm_core::Uri;
use serde_json::{Value, json};
use std::{io, os::unix::ffi::OsStringExt, path::PathBuf, pin::Pin};
use tokio_util::sync::CancellationToken;

/// Qt projection, owned once by the application root rather than each panel.
#[derive(Default)]
pub struct PlacesModelRust {
    import_preview: QString,
    can_undo_import: bool,
    receipt: bookmarks::Receipt,
    import_result: QString,
    entries: QString,
    volumes: QString,
    error: QString,
    watch_error: QString,
    tag_snapshot: QString,
    tag_token: CancellationToken,
    collapsed: i32,
    section_error: bool,
    busy: bool,
    editing_bookmarks: bool,
    edit_stopping: bool,
    edit_token: CancellationToken,
    ready: bool,
    dirty: bool,
    mutation_error: bool,
    cancellation: Option<CancellationToken>,
}
impl Drop for PlacesModelRust {
    fn drop(&mut self) {
        self.edit_token.cancel();
        self.tag_token.cancel();
        if let Some(token) = &self.cancellation {
            token.cancel();
        }
    }
}

impl crate::QtProfile {
    /// Read the places projection without installing a process-wide Qt session.
    ///
    /// # Errors
    /// Returns snapshot read and bookmark format errors.
    pub fn places_json(&self) -> io::Result<String> {
        snapshot(self).map(|(entries, _)| entries)
    }
}
impl qobject::PlacesModel {
    fn set_entries(mut self: Pin<&mut Self>, value: QString) {
        if self.rust().entries != value {
            self.as_mut().rust_mut().entries = value;
            self.as_mut().entries_changed();
        }
    }
    fn set_volumes(mut self: Pin<&mut Self>, value: QString) {
        if self.rust().volumes != value {
            self.as_mut().rust_mut().volumes = value;
            self.as_mut().volumes_changed();
        }
    }
    fn set_error(mut self: Pin<&mut Self>, value: QString) {
        if self.rust().error != value {
            self.as_mut().rust_mut().error = value;
            self.as_mut().error_changed();
        }
    }
    fn set_watch_error(mut self: Pin<&mut Self>, value: QString) {
        if self.rust().watch_error != value {
            self.as_mut().rust_mut().watch_error = value;
            self.as_mut().watch_error_changed();
        }
    }
    fn set_busy(mut self: Pin<&mut Self>, value: bool) {
        if self.rust().busy != value {
            self.as_mut().rust_mut().busy = value;
            self.as_mut().busy_changed();
        }
    }
    fn set_ready(mut self: Pin<&mut Self>, value: bool) {
        if self.rust().ready != value {
            self.as_mut().rust_mut().ready = value;
            self.as_mut().ready_changed();
        }
    }
    fn initialize(mut self: Pin<&mut Self>) {
        if self.rust().cancellation.is_some() {
            return;
        }
        let token = CancellationToken::new();
        self.as_mut().rust_mut().cancellation = Some(token.clone());
        let Some(runtime) = crate::runtime_handle() else {
            self.as_mut().set_error(QString::from("runtime"));
            return;
        };
        let devices = self.qt_thread();
        let stop = token.child_token();
        runtime.spawn(async move {
            let mut changes = hics_fm_vfs::mounts::changes();
            loop {
                let cancel = hics_fm_storage::Cancellable::new();
                let worker = cancel.clone();
                let result = tokio::select! {
                    () = stop.cancelled() => {
                        hics_fm_storage::cancel(&cancel);
                        return;
                    }
                    result = tokio::task::spawn_blocking(move || hics_fm_storage::mounted_places(&worker)) => result,
                };
                match result {
                    Ok(Ok(rows)) => crate::delivery(devices.queue(move |mut model| {
                        crate::require_gui_thread();
                        model.as_mut().set_volumes(QString::from(&rows));
                    })),
                    Ok(Err(_)) => tracing::debug!(target:"hics_files", component="places", "volume discovery unavailable"),
                    Err(error) => tracing::warn!(target:"hics_files", component="places", %error, "volume worker failed"),
                }
                tokio::select! {
                    () = stop.cancelled() => return,
                    result = changes.changed() => if result.is_err() { return; },
                }
                crate::delivery(devices.queue(|mut model| {
                    crate::require_gui_thread();
                    model.as_mut().refresh();
                }));

            }
        });
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let result = watch(token, || {
                crate::delivery(qt.queue(|mut model| {
                    crate::require_gui_thread();
                    model.as_mut().refresh()
                }));
            })
            .await;
            if result.is_err() {
                crate::delivery(qt.queue(|mut model| {
                    crate::require_gui_thread();
                    model.as_mut().set_watch_error(QString::from("watch"))
                }));
            }
        });
        self.as_mut().refresh();
    }
    fn refresh(mut self: Pin<&mut Self>) {
        if *self.busy() {
            self.as_mut().rust_mut().dirty = true;
            return;
        }
        self.as_mut().start(None);
    }
    fn retarget_bookmark(
        self: Pin<&mut Self>,
        id: &QString,
        previous: &QString,
        uri: &QString,
        bind: bool,
    ) {
        self.start(Some(Change::Retarget {
            id: id.to_string(),
            previous: previous.to_string(),
            uri: uri.to_string(),
            bind,
        }));
    }
    fn transfer_groups(self: Pin<&mut Self>, exporting: bool) {
        self.start(Some(Change::Transfer { export: exporting }));
    }
    fn import_bookmarks(self: Pin<&mut Self>) {
        self.start(Some(Change::Preview));
    }
    fn confirm_import(self: Pin<&mut Self>) {
        let expected = self.rust().import_preview.to_string();
        if !expected.is_empty() {
            self.start(Some(Change::Import(expected)));
        }
    }
    fn undo_import(self: Pin<&mut Self>) {
        let receipt = self.rust().receipt.clone();
        if !receipt.is_empty() {
            self.start(Some(Change::UndoImport(receipt)));
        }
    }
    fn remote_favorite(&self, uri: &QString) -> QString {
        remote_target(&uri.to_string()).map_or_else(QString::default, |s| QString::from(&s))
    }
    fn pin_favorite(mut self: Pin<&mut Self>, uri: &QString) {
        if let Some(change) = favorite(&uri.to_string()) {
            self.start(Some(change));
        } else {
            self.as_mut().set_error(QString::from("request"));
        }
    }
    fn bookmark_title(&self, uri: &QString) -> QString {
        match favorite(&uri.to_string()) {
            Some(Change::Add { label, .. }) => QString::from(&label),
            _ => QString::default(),
        }
    }
    fn bind_bookmark(
        mut self: Pin<&mut Self>,
        id: &QString,
        uri: &QString,
        label: &QString,
        section: &QString,
    ) {
        let label = if label.to_string().trim().is_empty() {
            self.bookmark_title(uri).to_string()
        } else {
            label.to_string()
        };
        self.as_mut().start(Some(Change::Bind {
            id: id.to_string(),
            uri: uri.to_string(),
            label,
            section: section.to_string(),
        }));
    }
    fn add_bookmark(mut self: Pin<&mut Self>, uri: &QString, label: &QString) {
        self.as_mut().start(Some(Change::Add { uri: uri.to_string(), label: label.to_string() }));
    }
    fn rename_bookmark(mut self: Pin<&mut Self>, id: &QString, label: &QString) {
        self.as_mut().start(Some(Change::Rename { id: id.to_string(), label: label.to_string() }));
    }
    fn remove_bookmark(mut self: Pin<&mut Self>, id: &QString) {
        self.as_mut().start(Some(Change::Remove { id: id.to_string() }));
    }
    fn move_bookmark(mut self: Pin<&mut Self>, id: &QString, delta: i32) {
        self.as_mut().start(Some(Change::Move { id: id.to_string(), delta }));
    }
    fn scan_tags(mut self: Pin<&mut Self>, root: QString, hidden: bool) {
        self.rust().tag_token.cancel();
        let token = CancellationToken::new();
        self.as_mut().rust_mut().tag_token = token.clone();
        let root = root.to_string();
        self.as_mut().rust_mut().tag_snapshot = QString::default();
        self.as_mut().tag_snapshot_changed();
        if root.is_empty() {
            return;
        }
        let Some(runtime) = crate::runtime_handle() else { return };
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let report = tags::scan(root, hidden, token.clone()).await;
            if token.is_cancelled() {
                return;
            }
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                if token.is_cancelled() {
                    return;
                }
                model.as_mut().rust_mut().tag_snapshot = QString::from(&report);
                model.as_mut().tag_snapshot_changed();
            }));
        });
    }
    fn toggle_section(self: Pin<&mut Self>, bit: i32) {
        if self.rust().ready && matches!(bit, 1 | 2 | 4 | 8 | 16) {
            self.request(None, Some(bit));
        }
    }
    fn start(self: Pin<&mut Self>, change: Option<Change>) {
        self.request(change, None);
    }
    pub fn cancel_bookmark_edit(mut self: Pin<&mut Self>) {
        if self.rust().editing_bookmarks && !self.rust().edit_stopping {
            self.rust().edit_token.cancel();
            self.as_mut().rust_mut().edit_stopping = true;
            self.as_mut().edit_stopping_changed();
        }
    }

    fn request(mut self: Pin<&mut Self>, change: Option<Change>, toggle: Option<i32>) {
        if *self.busy() {
            return;
        }
        let Some(runtime) = crate::runtime_handle() else {
            self.as_mut().set_error(QString::from("runtime"));
            return;
        };
        self.as_mut().set_busy(true);
        let qt = self.qt_thread();
        let mutating = change.is_some();
        let writing = mutating || toggle.is_some();
        let importing =
            matches!(change, Some(Change::Import(_) | Change::Preview | Change::UndoImport(_)));
        if mutating {
            self.as_mut().rust_mut().import_preview = QString::default();
            self.as_mut().import_preview_changed();
            self.as_mut().rust_mut().import_result = QString::default();
            self.as_mut().import_result_changed();
        }
        let token = self
            .rust()
            .cancellation
            .as_ref()
            .map(CancellationToken::child_token)
            .unwrap_or_default();
        if writing {
            self.as_mut().rust_mut().edit_token = token.clone();
            self.as_mut().rust_mut().editing_bookmarks = true;
            self.as_mut().editing_bookmarks_changed();
        }
        runtime.spawn(async move {
            let result = tokio::task::spawn_blocking(move || {
                let check = || {
                    if token.is_cancelled() {
                        return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
                    }
                    Ok(())
                };
                check()?;
                let profile = profile()?;
                let [.., marks] = &paths_for(profile);
                let mask = section_state(marks, toggle, &check);
                if toggle.is_some() {
                    if mask.as_ref().is_err_and(|e| e.kind() == io::ErrorKind::Interrupted) {
                        check()?;
                    }
                    return Ok((None, None, mask));
                }
                let notice = match change {
                    Some(change) => bookmarks::change_until(marks, change, &check)?,
                    None => None,
                };
                Ok((Some(snapshot(profile)?), notice, mask))
            })
            .await
            .map_err(io::Error::other)
            .and_then(|result| result);
            crate::delivery(qt.queue(move |mut model| {
                crate::require_gui_thread();
                if writing {
                    model.as_mut().rust_mut().editing_bookmarks = false;
                    if model.rust().edit_stopping {
                        model.as_mut().rust_mut().edit_stopping = false;
                        model.as_mut().edit_stopping_changed();
                    }
                    model.as_mut().editing_bookmarks_changed();
                }
                match result {
                    Err(error) if error.kind() == io::ErrorKind::Interrupted
                        && writing && model.rust().edit_token.is_cancelled() => {
                            model.as_mut().bookmark_edit_cancelled();
                        },
                    Ok((entries, notice, mask)) => {
                        if model.rust().section_error != mask.is_err() {
                            model.as_mut().rust_mut().section_error = mask.is_err();
                            model.as_mut().section_error_changed();
                        }
                        if let Ok(bits) = mask
                            && bits != model.rust().collapsed {
                                model.as_mut().rust_mut().collapsed = bits;
                                model.as_mut().collapsed_changed();
                            }
                        let Some((entries, saved_error)) = entries else {
                            model.as_mut().set_busy(false);
                            if model.rust().dirty {
                                model.as_mut().rust_mut().dirty = false;
                                model.as_mut().refresh();
                            }
                            return;
                        };
                        if let Some(report) = notice {
                            let text=match report {
                                bookmarks::Report::Preview(json,counts)=>{
                                    model.as_mut().rust_mut().import_preview=QString::from(&json);
                                    model.as_mut().import_preview_changed();
                                    if counts.starts_with("0,"){counts}else{String::new()}
                                },
                                bookmarks::Report::Imported(counts,receipt)=>{
                                    model.as_mut().rust_mut().receipt=receipt;
                                    model.as_mut().rust_mut().can_undo_import=true;
                                    model.as_mut().can_undo_import_changed();
                                    counts
                                },
                                bookmarks::Report::Undone(removed,kept)=>{
                                    model.as_mut().rust_mut().receipt.clear();
                                    model.as_mut().rust_mut().can_undo_import=false;
                                    model.as_mut().can_undo_import_changed();
                                    format!("undo,{removed},{kept}")
                                }
                            };
                            model.as_mut().rust_mut().import_result = QString::from(&text);
                            model.as_mut().import_result_changed();
                        }
                        model.as_mut().set_entries(QString::from(&entries));
                        if mutating || !model.rust().mutation_error {
                            model.as_mut().rust_mut().mutation_error = false;
                            model.as_mut().set_error(QString::from(if saved_error { "saved" } else { "" }));
                        }
                    },
                    Err(error) => {
                        // Technical diagnostic excludes URI/labels from untrusted configuration.
                        tracing::warn!(target: "hics_files", component = "places", cause = ?error.kind(), "hics places request failed");
                        if mutating {
                            model.as_mut().rust_mut().mutation_error = true;
                        }
                        model.as_mut().set_error(QString::from(if importing {
                            "import"
                        } else if error.kind() == io::ErrorKind::AlreadyExists {
                            "duplicate"
                        } else if error.kind() == io::ErrorKind::InvalidInput {
                            "label"
                        } else if error.kind() == io::ErrorKind::QuotaExceeded {
                            "limit"
                        } else {
                            "request"
                        }));
                    },
                }
                model.as_mut().set_ready(true);
                model.as_mut().set_busy(false);
                if model.rust().dirty {
                    model.as_mut().rust_mut().dirty = false;
                    model.as_mut().refresh();
                }
            }));
        });
    }
}
// One version byte and a bit per section. Reject unknown versions rather
// than overwriting newer preferences when downgrading.
fn section_state(
    parent: &std::path::Path,
    toggle: Option<i32>,
    check: &dyn Fn() -> io::Result<()>,
) -> io::Result<i32> {
    let path = parent.with_file_name("places-sections");
    if toggle.is_some_and(|bit| !matches!(bit, 1 | 2 | 4 | 8 | 16)) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let edit = toggle.map(|_| bookmarks::Edit::begin(&path, 2)).transpose()?;
    let data = match &edit {
        Some(doc) => doc.read()?,
        None => match crate::view_store::pinned::Document::existing(&path, 2) {
            Ok(doc) => doc.read()?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => return Err(e),
        },
    };
    let mut bits = match data.as_deref() {
        Some([1, v @ 0..=31]) => i32::from(*v),
        None => 0,
        _ => return Err(io::ErrorKind::InvalidData.into()),
    };
    if let (Some(bit), Some(doc)) = (toggle, edit) {
        bits ^= bit;
        doc.publish(&[1, u8::try_from(bits).map_err(io::Error::other)?], check)?;
    }
    Ok(bits)
}

fn paths_for(profile: &crate::QtProfile) -> [PathBuf; 3] {
    let base = profile.search.config_root();
    [
        base.join("user-dirs.dirs"),
        base.join("user-dirs.locale"),
        base.join("hics-fm/bookmarks.toml"),
    ]
}
fn profile() -> io::Result<&'static crate::QtProfile> {
    crate::qt_profile::current()
        .ok_or_else(|| io::Error::other("missing XDG configuration directory"))
}
pub(crate) fn local_path(uri: &str) -> Option<PathBuf> {
    let uri = Uri::parse(uri).ok()?;
    let bytes = crate::model::local_uri_bytes(&uri).ok()?;
    Some(PathBuf::from(std::ffi::OsString::from_vec(bytes.to_vec())))
}
// REQ-SRC-102. A routable server bookmark is not proof of connectivity.
// Do not contact a server (or ask for credentials) during sidebar refresh.
fn remote_target(text: &str) -> Option<String> {
    let (scheme, tail) = text.split_once("://")?;
    if matches!(scheme, "file" | "archive" | "search")
        || !hics_fm_storage::valid_server_address(text)
        || bookmarks::canonical_uri(text).is_err()
    {
        return None;
    }
    Some(format!("{}://{tail}", scheme.to_ascii_lowercase()))
}

fn archive_target(text: &str) -> bool {
    text.starts_with("archive://")
        && hics_fm_backend_archive::Address::parse(text, 2).is_ok()
        && Uri::parse(text).is_ok()
}

fn favorite(text: &str) -> Option<Change> {
    let address = bookmarks::canonical_uri(text).ok()?;
    let (uri, title) = if address.starts_with("file://") || archive_target(&address) {
        let local = Uri::parse(&address).ok()?;
        let path = local.path_bytes();
        let name = path.split(|&v| v == b'/').rfind(|leaf| !leaf.is_empty()).unwrap_or(b"/");
        let name = if local.is_archive() && address.ends_with("!/") {
            name.strip_suffix(b"!").unwrap_or(name)
        } else {
            name
        };
        let label = String::from_utf8_lossy(name).into_owned();
        (address, label)
    } else {
        let server = remote_target(&address)?;
        let (_, tail) = server.split_once("://")?;
        let title = tail.trim_end_matches('/').to_owned();
        (server, title)
    };
    let mut label = String::new();
    for c in title.chars().filter(|c| !c.is_control()) {
        if label.len() + c.len_utf8() > 256 {
            break;
        }
        label.push(c);
    }
    if label.trim().is_empty() {
        label = uri.chars().take(64).collect();
    }
    Some(Change::Add { uri, label })
}

fn row(id: &str, uri: &str, label: &str, icon: &str, group: &str, kind: &str) -> Value {
    let available = local_path(uri).is_some_and(|path| path.is_dir())
        || archive_target(uri)
        || remote_target(uri).is_some();
    let badge = if available {
        ""
    } else if uri.starts_with("file://") {
        "unavailable"
    } else {
        "backend"
    };
    json!({"id":id,"uri":uri,"label":label,"icon":icon,"group":group,"kind":kind,
        "badge":badge,"available":available,"bookmarkId":"","bookmarkIndex":-1})
}
fn system_rows(home: Option<&[u8]>, body: &[u8], locale: &[u8]) -> Vec<Value> {
    let mut rows = vec![row("root", "file:///", "", "hard_drive", "places", "system")];
    let Some(home) = home.filter(|home| view_store::path_uri(home).is_some()) else { return rows };
    if let Some(uri) = view_store::path_uri(home) {
        rows.insert(0, row("home", &uri, "", "home", "places", "system"));
    }
    let localized = !locale.trim_ascii().is_empty() && std::str::from_utf8(locale).is_ok();
    for (key, suffix) in view_store::USER_DIRS {
        let mut path = home.to_vec();
        if !path.ends_with(b"/") {
            path.push(b'/');
        }
        path.extend_from_slice(suffix);
        let mut configured = false;
        for line in body.split(|byte| *byte == b'\n') {
            let mut pair = line.splitn(2, |byte| *byte == b'=');
            let (Some(key_name), Some(assignment)) = (pair.next(), pair.next()) else { continue };
            if key_name.trim_ascii() == key.as_bytes()
                && let Some(value) = view_store::user_dir_value(assignment, Some(home))
                    .filter(|value| view_store::path_uri(value).is_some())
            {
                path = value;
                configured = true;
            }
        }
        let Some(uri) = view_store::path_uri(&path) else { continue };
        // xdg-user-dirs disables an item by pointing it to HOME. Avoid eight copies.
        if view_store::path_uri(home).as_deref() == Some(&uri) {
            continue;
        }
        let label = if localized && configured {
            PathBuf::from(std::ffi::OsString::from_vec(path))
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| String::from_utf8_lossy(suffix).into_owned())
        } else {
            String::from_utf8_lossy(suffix).into_owned()
        };
        let icon = match key {
            "XDG_DESKTOP_DIR" => "desktop_windows",
            "XDG_DOCUMENTS_DIR" => "description",
            "XDG_DOWNLOAD_DIR" => "download",
            "XDG_MUSIC_DIR" => "music_note",
            "XDG_PICTURES_DIR" => "image",
            "XDG_VIDEOS_DIR" => "video_library",
            "XDG_PUBLICSHARE_DIR" => "folder_shared",
            _ => "folder",
        };
        // Same canonical URI retains the stable first system identity.
        if rows.iter().any(|row| row.get("uri").and_then(|v| v.as_str()) == Some(uri.as_str())) {
            continue;
        }
        rows.push(row(key, &uri, &label, icon, "places", "xdg"));
    }
    rows
}
/// Read the same places as the sidebar without starting a GUI or watcher.
///
/// # Errors
/// Returns configuration and snapshot read errors.
pub fn places_json() -> io::Result<String> {
    profile()?.places_json()
}

// Do not use row(): its availability check visits the target. Search scopes
// can be offline mounts and are opened only by the explicit VFS list call.
fn saved_rows(
    paths: &crate::SearchPaths,
    links: &mut std::collections::BTreeSet<String>,
) -> Result<Vec<Value>, hics_fm_search::SearchError> {
    use hics_fm_search::saved;
    let mut rows = Vec::new();
    for search in saved::list(paths)? {
        let uri = saved::saved_uri(&search.id)?;
        links.insert(uri.to_string());
        if search.show_in_places {
            rows.push(json!({
                "id":format!("saved:{}",search.id), "uri":uri.as_str(),
                "label":search.name, "icon":"search", "group":"places", "kind":"saved",
                "badge":"", "available":true, "bookmarkId":"", "bookmarkIndex":-1
            }));
        }
    }
    Ok(rows)
}

fn snapshot(profile: &crate::QtProfile) -> io::Result<(String, bool)> {
    let home = view_store::home_bytes();
    let [dirs, locale_file, marks] = &paths_for(profile);
    let body = view_store::read_bounded(dirs, 64 * 1024)?.unwrap_or_default();
    let locale = view_store::read_bounded(locale_file, 256)?.unwrap_or_default();
    let mut rows = system_rows(home.as_deref(), &body, &locale);
    for (index, bookmark) in bookmarks::load(marks)?.into_iter().enumerate() {
        if let Some(row) = rows.iter_mut().find(|row| {
            bookmark.binding.is_none()
                && bookmark.section.is_empty()
                && row.get("bookmarkId").and_then(|v| v.as_str()) == Some("")
                && row.get("uri").and_then(|v| v.as_str()) == Some(bookmark.uri.as_str())
        }) {
            let fields =
                row.as_object_mut().ok_or_else(|| io::Error::other("invalid bookmark row"))?;
            fields.insert("bookmarkId".into(), json!(bookmark.id));
            fields.insert("bookmarkIndex".into(), json!(index));
            fields.insert("label".into(), json!(bookmark.label));
            continue;
        }
        let resolved = match &bookmark.binding {
            Some(binding) => binding.resolve(&bookmark.uri).unwrap_or_default(),
            None => bookmark.uri.clone(),
        };
        let mut item =
            row(&bookmark.id, &resolved, &bookmark.label, &bookmark.icon, "bookmarks", "bookmark");
        let fields =
            item.as_object_mut().ok_or_else(|| io::Error::other("invalid bookmark row"))?;
        fields.insert("bookmarkId".into(), json!(bookmark.id));
        fields.insert("bookmarkIndex".into(), json!(index));
        fields.insert("storedUri".into(), json!(bookmark.uri));
        fields.insert("volumeBound".into(), json!(bookmark.binding.is_some()));
        fields.insert("section".into(), json!(bookmark.section));
        rows.push(item);
    }
    let mut links = std::collections::BTreeSet::new();
    let saved = saved_rows(&profile.search, &mut links);
    let saved_error = saved.is_err();
    match saved {
        Ok(items) => {
            // A bookmark refers to the definition, even when its native row is hidden.
            for item in &mut rows {
                if item["kind"] == "bookmark"
                    && item["uri"].as_str().is_some_and(|uri| links.contains(uri))
                {
                    item["available"] = json!(true);
                    item["badge"] = json!("");
                    item["icon"] = json!("search");
                }
            }
            rows.extend(items);
        },
        Err(error) => {
            tracing::warn!(target: "hics_files", component = "places", kind = ?std::mem::discriminant(&error), "saved searches unavailable")
        },
    }
    Ok((serde_json::to_string(&rows).map_err(io::Error::other)?, saved_error))
}
async fn watch(token: CancellationToken, notify: impl Fn()) -> io::Result<()> {
    use view_store::important_places_watch::Observation;
    loop {
        let prepare = tokio::task::spawn_blocking(|| {
            let [dirs, locale_file, marks] = paths_for(profile()?);
            Ok::<_, io::Error>((
                Observation::open(&dirs)?,
                Observation::open(&locale_file)?,
                Observation::open(&marks)?,
                Observation::open(&marks.with_file_name("searches.toml"))?,
            ))
        });
        let (dirs, locale, bookmarks, searches) = prepare.await.map_err(io::Error::other)??;
        if token.is_cancelled() {
            return Ok(());
        }
        // Watch-before-read closes the startup/atomic-replacement observation gap.
        notify();
        tokio::select! {
            _ = token.cancelled() => return Ok(()),
            result = dirs.changed() => result?,
            result = locale.changed() => result?,
            result = bookmarks.changed() => result?,
            result = searches.changed() => result?,
        }
        // Re-register all ancestors after rename/removal; no file-only watcher is lost.
    }
}

#[test]
fn section_state_is_bounded_and_never_redirects() -> io::Result<()> {
    use std::{fs, os::unix::fs::symlink};
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("bookmarks.toml");
    let data = temp.path().join("places-sections");
    let update = |bit| section_state(&path, bit, &|| Ok(()));
    assert_eq!(update(None)?, 0);
    assert_eq!(fs::read_dir(temp.path())?.count(), 0);
    assert_eq!(update(Some(16))?, 16);
    assert_eq!(update(Some(16))?, 0);
    assert_eq!(update(Some(8))?, 8);
    let cancelled = section_state(&path, Some(2), &|| Err(io::ErrorKind::Interrupted.into()));
    assert!(
        matches!(cancelled, Err(e) if e.kind() == io::ErrorKind::Interrupted),
        "cancelled section update did not return Interrupted"
    );
    assert_eq!(fs::read(&data)?, [1, 8]);
    assert_eq!(update(Some(2))?, 10);
    assert_eq!(fs::read(&data)?, [1, 10]);
    fs::write(&data, [1, 10, 0])?;
    assert!(update(Some(4)).is_err(), "oversized state accepted");
    fs::rename(&data, &path)?;
    symlink(&path, &data)?;
    assert!(update(None).is_err(), "redirected section read");
    assert!(update(Some(2)).is_err(), "redirected section write");
    assert_eq!(fs::read(&path)?, [1, 10, 0]);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn named_binding_before_default_survives_snapshot() -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let config = temp.path().join("config");
        let paths = crate::SearchPaths::new(&config, &temp.path().join("cache"))?;
        let profile = crate::QtProfile::new(paths, temp.path().join("state"))?;
        std::fs::create_dir_all(config.join("hics-fm"))?;
        std::fs::write(
            config.join("hics-fm/bookmarks.toml"),
            r#"version=1
[[bookmark]]
id="team"
uri="file:///absent-shared"
label="Project"
section="Work"
order=10
[[bookmark]]
id="plain"
uri="file:///absent-shared"
label="Personal"
order=20
"#,
        )?;
        let rows: Vec<serde_json::Value> = serde_json::from_str(&super::snapshot(&profile)?.0)?;
        let labels: Vec<_> = rows
            .iter()
            .filter(|row| row["uri"] == "file:///absent-shared")
            .map(|row| (row["bookmarkId"].as_str(), row["label"].as_str()))
            .collect();
        assert_eq!(labels, [(Some("team"), Some("Project")), (Some("plain"), Some("Personal"))]);
        Ok(())
    }

    #[test]
    fn saved_places_are_lazy_and_isolated() -> Result<(), Box<dyn std::error::Error>> {
        use std::fs;
        let temp = tempfile::tempdir()?;
        let config = temp.path().join("config");
        let cache = temp.path().join("cache");
        let paths = crate::SearchPaths::new(&config, &cache)?;
        let profile = crate::QtProfile::new(paths, temp.path().join("state"))?;
        let dir = config.join("hics-fm");
        fs::create_dir_all(&dir)?;
        let path = dir.join("searches.toml");
        let definition = r#"[[search]]
id="a"
name="Test"
scope="subtree:/missing #root"
query="needle"
icon="custom"
show_in_places=true
"#;
        let hidden = definition.replace(r#"id="a""#, r#"id="b""#).replace("true", "false");
        fs::write(&path, format!("{definition}{hidden}"))?;
        let rows = saved_rows(&profile.search, &mut Default::default())?;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["uri"], "search:///.hics-saved/61");
        assert!(rows[0].get("scope").is_none(), "scope leaked to sidebar");
        assert!(rows[0].get("query").is_none(), "query leaked to sidebar");
        assert_eq!(rows[0]["available"], true);
        hics_fm_test_fs::assert_absent!(cache);
        let marks = dir.join("bookmarks.toml");
        let target = "search:///.hics-saved/62";
        crate::bookmarks::change(
            &marks,
            crate::bookmarks::Change::Bind {
                id: String::new(),
                uri: target.into(),
                label: "Query".into(),
                section: "Team".into(),
            },
        )?;
        let link = || -> Result<Value, Box<dyn std::error::Error>> {
            let entries: Vec<Value> = serde_json::from_str(&snapshot(&profile)?.0)?;
            Ok(entries
                .into_iter()
                .find(|r| r["uri"] == target && r["section"] == "Team")
                .ok_or("lost bookmark")?)
        };
        assert_eq!(link()?["available"], true);
        let before = fs::read(&marks)?;
        fs::write(&path, definition)?;
        assert_eq!(link()?["available"], false);
        assert_eq!(fs::read(&marks)?, before);
        hics_fm_test_fs::assert_absent!(cache);
        fs::write(&path, "[[invalid")?;
        let (json, failed) = snapshot(&profile)?;
        assert!(failed, "malformed definition not reported");
        let retained: Vec<Value> = serde_json::from_str(&json)?;
        assert!(retained.iter().any(|r| r["id"] == "root"), "missing system rows");
        assert!(retained.iter().all(|r| r["kind"] != "saved"), "stale searches retained");
        Ok(())
    }

    #[test]
    fn favorite_routes_preserve_archive_and_remote_bytes() -> io::Result<()> {
        assert!(
            matches!(favorite("archive:///tmp/A%20B.zip!/"),
            Some(Change::Add { label, .. }) if label == "A B.zip"),
            "archive delimiter leaked into bookmark title"
        );
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("bookmarks.toml");
        let cases = [
            ("/tmp/My Folder", "file:///tmp/My%20Folder"),
            ("archive:///tmp/A%20B.zip!/sub/", "archive:///tmp/A%20B.zip!/sub/"),
            ("SFTP://example.invalid/a%20b", "sftp://example.invalid/a%20b"),
        ];
        for (input, _) in cases {
            bookmarks::change(&path, favorite(input).ok_or_else(|| io::Error::other(input))?)?;
        }
        let stored = bookmarks::load(&path)?;
        assert_eq!(stored.len(), cases.len(), "a target was lost");
        for (item, (_, expected)) in stored.iter().zip(cases) {
            assert_eq!(item.uri, expected, "bookmark identity changed");
            if !expected.starts_with("file:") {
                assert_eq!(
                    row("id", expected, "name", "", "bookmarks", "bookmark")["available"],
                    true,
                    "supported backend marked unavailable"
                );
            }
        }
        for uri in [
            "sftp://name:secret@host/share",
            "sftp://host/?auth=secret",
            "sftp://host/%2E%2E/sub",
            "sftp://name%40host/share",
            "archive:///tmp/bad.zip!/../x",
            "unknown://host/items",
        ] {
            assert!(favorite(uri).is_none(), "unsafe favorite accepted");
        }
        Ok(())
    }

    #[test]
    fn xdg_bytes_defaults_localized_names_and_no_creation() {
        let rows = system_rows(Some(b"/nonexistent-home"), b"XDG_DOCUMENTS_DIR=\"$HOME/\xd0\x94\xd0\xbe\xd0\xba\xd1\x83\xd0\xbc\xd0\xb5\xd0\xbd\xd1\x82\xd1\x8b\"\nXDG_MUSIC_DIR=\"$HOME/\xff\"", b"ru_RU\n");
        assert!(
            rows.iter().any(|r| r["uri"] == "file:///nonexistent-home/%FF"),
            "raw FF home entry missing from XDG places: {rows:?}"
        );
        assert!(
            rows.iter().any(|r| r["label"] == "Документы"),
            "Russian Documents label missing: {rows:?}"
        );
        assert!(
            rows.iter().all(|r| r["available"] == false || r["id"] == "root"),
            "nonexistent home produced an available non-root place: {rows:?}"
        );
        let rows = system_rows(Some(b"/nonexistent-home"), b"", b"");
        assert!(
            rows.iter().any(|r| r["label"] == "Documents"),
            "English fallback for Documents missing: {rows:?}"
        );
    }
}
