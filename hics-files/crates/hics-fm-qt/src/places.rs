//! Application-owned places projection: bounded worker reads, event-driven refresh.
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
        #[qproperty(QString, import_result, cxx_name = "importResult", READ, NOTIFY)]
        #[qproperty(QString, entries, READ, NOTIFY)]
        #[qproperty(QString, error, READ, NOTIFY)]
        #[qproperty(QString, watch_error, cxx_name = "watchError", READ, NOTIFY)]
        #[qproperty(bool, busy, READ, NOTIFY)]
        #[qproperty(bool, ready, READ, NOTIFY)]
        type PlacesModel = super::PlacesModelRust;
        #[qinvokable]
        fn initialize(self: Pin<&mut PlacesModel>);
        #[qinvokable]
        fn refresh(self: Pin<&mut PlacesModel>);
        #[qinvokable]
        #[cxx_name = "importBookmarks"]
        fn import_bookmarks(self: Pin<&mut PlacesModel>);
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
    import_result: QString,
    entries: QString,
    error: QString,
    watch_error: QString,
    busy: bool,
    ready: bool,
    dirty: bool,
    mutation_error: bool,
    cancellation: Option<CancellationToken>,
}
impl Drop for PlacesModelRust {
    fn drop(&mut self) {
        if let Some(token) = &self.cancellation {
            token.cancel();
        }
    }
}
fn config_paths() -> io::Result<[PathBuf; 3]> {
    let bookmarks = view_store::views_path()
        .ok_or_else(|| io::Error::other("missing XDG configuration directory"))?
        .with_file_name("bookmarks.toml");
    let base = bookmarks
        .parent()
        .and_then(|p| p.parent())
        .ok_or_else(|| io::Error::other("missing configuration parent"))?;
    Ok([base.join("user-dirs.dirs"), base.join("user-dirs.locale"), bookmarks])
}
fn local_path(uri: &str) -> Option<PathBuf> {
    let uri = Uri::parse(uri).ok()?;
    let bytes = crate::model::local_uri_bytes(&uri).ok()?;
    Some(PathBuf::from(std::ffi::OsString::from_vec(bytes.to_vec())))
}
fn row(id: &str, uri: String, label: String, icon: &str, group: &str, kind: &str) -> Value {
    let available = local_path(&uri).is_some_and(|path| path.is_dir());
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
    let mut rows =
        vec![row("root", "file:///".into(), String::new(), "hard_drive", "places", "system")];
    let Some(home) = home.filter(|home| view_store::path_uri(home).is_some()) else { return rows };
    if let Some(uri) = view_store::path_uri(home) {
        rows.insert(0, row("home", uri, String::new(), "home", "places", "system"));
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
            let Some(at) = line.iter().position(|byte| *byte == b'=') else { continue };
            if line[..at].trim_ascii() == key.as_bytes() {
                if let Some(value) = view_store::user_dir_value(&line[at + 1..], Some(home))
                    .filter(|value| view_store::path_uri(value).is_some())
                {
                    path = value;
                    configured = true;
                }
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
        if rows.iter().any(|row| row["uri"] == uri) {
            continue;
        }
        rows.push(row(key, uri, label, icon, "places", "xdg"));
    }
    rows
}
/// Read the same places as the sidebar without starting a GUI or watcher.
///
/// # Errors
/// Returns configuration and snapshot read errors.
pub fn places_json() -> io::Result<String> {
    snapshot(&config_paths()?)
}

fn snapshot(paths: &[PathBuf; 3]) -> io::Result<String> {
    let home = view_store::home_bytes();
    let body = view_store::read_bounded(&paths[0], 64 * 1024)?.unwrap_or_default();
    let locale = view_store::read_bounded(&paths[1], 256)?.unwrap_or_default();
    let mut rows = system_rows(home.as_deref(), &body, &locale);
    for (index, bookmark) in bookmarks::load(&paths[2])?.into_iter().enumerate() {
        if let Some(row) = rows.iter_mut().find(|row| row["uri"] == bookmark.uri) {
            row["bookmarkId"] = json!(bookmark.id);
            row["bookmarkIndex"] = json!(index);
            row["label"] = json!(bookmark.label);
            continue;
        }
        let mut item = row(
            &bookmark.id,
            bookmark.uri,
            bookmark.label,
            &bookmark.icon,
            "bookmarks",
            "bookmark",
        );
        item["bookmarkId"] = json!(bookmark.id);
        item["bookmarkIndex"] = json!(index);
        rows.push(item);
    }
    serde_json::to_string(&rows).map_err(io::Error::other)
}
impl qobject::PlacesModel {
    fn set_entries(mut self: Pin<&mut Self>, value: QString) {
        if self.rust().entries != value {
            self.as_mut().rust_mut().entries = value;
            self.as_mut().entries_changed();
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
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let result = watch(token, || {
                let _ = qt.queue(|mut model| {
                    crate::require_gui_thread();
                    model.as_mut().refresh()
                });
            })
            .await;
            if result.is_err() {
                let _ = qt.queue(|mut model| {
                    crate::require_gui_thread();
                    model.as_mut().set_watch_error(QString::from("watch"))
                });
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
    fn import_bookmarks(self: Pin<&mut Self>) {
        self.start(Some(Change::Import));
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
    fn start(mut self: Pin<&mut Self>, change: Option<Change>) {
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
        let importing = matches!(change, Some(Change::Import));
        if mutating {
            self.as_mut().rust_mut().import_result = QString::default();
            self.as_mut().import_result_changed();
        }
        let token = self.rust().cancellation.clone().unwrap_or_default();
        runtime.spawn(async move {
            let result = tokio::task::spawn_blocking(move || {
                if token.is_cancelled() {
                    return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
                }
                let paths = config_paths()?;
                let notice = match change {
                    Some(change) => bookmarks::change(&paths[2], change)?,
                    None => None,
                };
                Ok((snapshot(&paths)?, notice))
            })
            .await
            .map_err(io::Error::other)
            .and_then(|result| result);
            let _ = qt.queue(move |mut model| {
                crate::require_gui_thread();
                match result {
                    Ok((entries, notice)) => {
                        if let Some(text) = notice {
                            model.as_mut().rust_mut().import_result = QString::from(&text);
                            model.as_mut().import_result_changed();
                        }
                        model.as_mut().set_entries(QString::from(&entries));
                        if mutating || !model.rust().mutation_error {
                            model.as_mut().rust_mut().mutation_error = false;
                            model.as_mut().set_error(QString::default());
                        }
                    },
                    Err(error) => {
                        // Technical diagnostic excludes URI/labels from untrusted configuration.
                        eprintln!("hics places request failed: {:?}", error.kind());
                        if mutating {
                            model.as_mut().rust_mut().mutation_error = true;
                        }
                        model.as_mut().set_error(QString::from(if importing {
                            "import"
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
            });
        });
    }
}
async fn watch(token: CancellationToken, notify: impl Fn()) -> io::Result<()> {
    use view_store::important_places_watch::Observation;
    loop {
        let prepare = tokio::task::spawn_blocking(|| {
            let paths = config_paths()?;
            Ok::<_, io::Error>((
                Observation::open(&paths[0])?,
                Observation::open(&paths[1])?,
                Observation::open(&paths[2])?,
            ))
        });
        let (dirs, locale, bookmarks) = prepare.await.map_err(io::Error::other)??;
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
        }
        // Re-register all ancestors after rename/removal; no file-only watcher is lost.
    }
}
#[cfg(test)]
mod tests {
    use super::*;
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
