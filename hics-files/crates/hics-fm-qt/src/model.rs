//! CXX-Qt controller using a C++ projection cache to keep model data() outside FFI.
#[path = "refresh.rs"]
mod refresh;
#[path = "watch_model.rs"]
mod watch_model;
#[cxx_qt::bridge(namespace = "hics")]
mod qobject {
    struct SelectionChange {
        row: i32,
        selected: bool,
    }
    struct UiRow {
        name: String,
        uri: String,
        directory: bool,
        id: u64,
        /// Logical size in bytes; -1 when the backend did not report one.
        size: i64,
        /// Modification time in seconds since the epoch; 0 when unknown.
        modified: i64,
        /// The entry's kind as a stable identifier (REQ-META-002): directory, file,
        /// symlink, special or unknown. Named `kind_id` because `class` is a C++ keyword.
        kind_id: String,
        /// The name as a hex byte dump when it is not valid UTF-8 (REQ-META-001), else
        /// empty. Shown in the tooltip so the exact bytes are never lost to the display.
        name_hex: String,
        /// MIME type by file name from `mime.cache` (REQ-META-025), empty when the
        /// database knows nothing about it or is unavailable.
        mime: String,
        /// Material Symbol for the file, chosen by MIME (REQ-META-027).
        icon: String,
        /// Link count when the file has more than one name (REQ-META-013), else empty.
        link_badge: String,
        /// Bytes actually allocated on disk; -1 when the backend did not report it.
        ///
        /// Distinct from `size` for a sparse file, which can hold terabytes logically and
        /// megabytes on disk (REQ-META-004).
        allocated: i64,
    }
    struct RowInsertion {
        row: i32,
        entry: UiRow,
    }
    #[namespace = ""]
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qqmlapplicationengine.h");
        type QQmlApplicationEngine = cxx_qt_lib::QQmlApplicationEngine;
    }
    unsafe extern "C++" {
        include!("folder_model_shim.h");
        include!("application.h");
        include!("gl_setup.h");
        include!("messages.h");
        /// Translate a Rust-side message code through the Qt catalog
        /// (context `Hics::Files::Errors`, REQ-I18N-002).
        fn hics_message(code: &QString, arguments: &QString) -> QString;
        include!("relative_time.h");
        fn roots_ready(engine: &QQmlApplicationEngine) -> bool;
        fn load_ui(engine: Pin<&mut QQmlApplicationEngine>);
        /// Ask Qt for the desktop OpenGL profile required by the SDF membrane probe.
        fn prepare_blob_probe_graphics();
        fn run_gui_test(
            engine: Pin<&mut QQmlApplicationEngine>,
            output: &QString,
            expected: i32,
        ) -> i32;
        type FolderModelShim;
    }
    extern "RustQt" {
        #[qobject]
        #[base = FolderModelShim]
        #[qml_element]
        #[qproperty(QString, location)]
        #[qproperty(QString, error)]
        /// Reason the current filter pattern could not be applied; empty when it applied.
        #[qproperty(QString, filter_error, cxx_name = "filterError")]
        #[qproperty(bool, busy)]
        #[qproperty(bool, refreshing)]
        #[qproperty(bool, watching)]
        #[qproperty(QString, watch_mechanism, cxx_name = "watchMechanism")]
        #[qproperty(QString, watch_error, cxx_name = "watchError")]
        #[qproperty(bool, creating_directory, cxx_name = "creatingDirectory")]
        #[qproperty(QString, creation_error, cxx_name = "creationError")]
        #[qproperty(QString, rename_name, cxx_name = "renameName")]
        #[qproperty(bool, rename_escaped, cxx_name = "renameEscaped")]
        #[qproperty(bool, rename_directory, cxx_name = "renameDirectory")]
        #[qproperty(bool, sorting)]
        #[qproperty(bool, type_ahead_searching, cxx_name = "typeAheadSearching")]
        #[qproperty(QString, type_ahead_match, cxx_name = "typeAheadMatch")]
        #[qproperty(QString, type_ahead_error, cxx_name = "typeAheadError")]
        #[qproperty(bool, sort_descending, cxx_name = "sortDescending")]
        #[qproperty(i32, sort_field, cxx_name = "sortField")]
        #[qproperty(bool, mix_directories, cxx_name = "mixDirectories")]
        #[qproperty(bool, show_hidden, cxx_name = "showHidden")]
        #[qproperty(i32, selected_count, cxx_name = "selectedCount")]
        #[qproperty(bool, can_back, cxx_name = "canBack")]
        #[qproperty(bool, can_forward, cxx_name = "canForward")]
        #[qproperty(bool, trashing, cxx_name = "trashing")]
        #[qproperty(i32, trash_total, cxx_name = "trashTotal")]
        #[qproperty(i32, trash_done, cxx_name = "trashDone")]
        #[qproperty(QString, trash_error, cxx_name = "trashError")]
        type FolderModel = super::FolderModelRust;
        #[qinvokable]
        #[cxx_name = "prepareRename"]
        fn prepare_rename(self: Pin<&mut FolderModel>) -> bool;
        #[qinvokable]
        #[cxx_name = "renameEntry"]
        fn rename_entry(self: Pin<&mut FolderModel>, name: &QString);
        #[qinvokable]
        #[cxx_name = "createDirectory"]
        fn create_directory(self: Pin<&mut FolderModel>, name: &QString);
        /// Move the current selection to the freedesktop trash (REQ-OPS-060).
        #[qinvokable]
        #[cxx_name = "trashSelection"]
        fn trash_selection(self: Pin<&mut FolderModel>);
        /// Cancel a running trash job; already moved objects stay in the trash.
        #[qinvokable]
        #[cxx_name = "cancelTrash"]
        fn cancel_trash(self: Pin<&mut FolderModel>);
        /// Permanently delete the selection. Only reachable after explicit confirmation
        /// (REQ-OPS-062); never bound to the plain Delete key.
        #[qinvokable]
        #[cxx_name = "deleteSelectionPermanently"]
        fn delete_selection_permanently(self: Pin<&mut FolderModel>);
        /// Move the selection into `destination` (an absolute directory URI string).
        /// Same-filesystem moves are one rename; cross-filesystem moves copy, verify, then
        /// remove the source (REQ-OPS-040/041).
        #[qinvokable]
        #[cxx_name = "moveSelectionTo"]
        fn move_selection_to(self: Pin<&mut FolderModel>, destination: &QString);
        #[qinvokable]
        #[cxx_name = "clearCreationError"]
        fn clear_creation_error(self: Pin<&mut FolderModel>);
        #[qinvokable]
        fn refresh(self: Pin<&mut FolderModel>);
        #[qinvokable]
        #[cxx_name = "stopWatching"]
        fn stop_watching(self: Pin<&mut FolderModel>);
        #[qinvokable]
        #[cxx_name = "setWatchActivity"]
        fn set_watch_activity(self: Pin<&mut FolderModel>, state: i32);
        #[qinvokable]
        #[cxx_name = "touchWatcher"]
        fn touch_watcher(self: Pin<&mut FolderModel>);
        #[qinvokable]
        #[cxx_name = "flushRefresh"]
        fn flush_refresh(self: Pin<&mut FolderModel>);
        #[qinvokable]
        #[cxx_name = "refreshDirectory"]
        fn refresh_directory(self: Pin<&mut FolderModel>, directory: &QString);
        /// Apply a directory filter (spec §09 level 1): needle, mode 0..3, case flag.
        #[qinvokable]
        #[cxx_name = "setFilter"]
        fn set_filter(
            self: Pin<&mut FolderModel>,
            needle: &QString,
            mode: i32,
            case_sensitive: bool,
        );
        /// Remember the column widths for this folder (REQ-VIEW-031).
        #[qinvokable]
        #[cxx_name = "setColumnWidths"]
        fn set_column_widths(self: &FolderModel, widths_json: &QString);
        /// Auto-fit one column to its widest visible cell (REQ-VIEW-031).
        #[qinvokable]
        #[cxx_name = "autoFitColumn"]
        fn auto_fit_column(self: &FolderModel, index: i32) -> i32;
        /// Set the global view default that untouched folders follow (REQ-VIEW-003).
        #[qinvokable]
        #[cxx_name = "setGlobalView"]
        fn set_global_view(self: &FolderModel, mode: i32, zoom: u16, show_hidden: bool);
        /// Remove the filter and show every entry again.
        #[qinvokable]
        #[cxx_name = "clearFilter"]
        fn clear_filter(self: Pin<&mut FolderModel>);
        #[qinvokable]
        #[cxx_name = "openDirectory"]
        fn open_directory(self: Pin<&mut FolderModel>, path: &QString) -> bool;
        #[qinvokable]
        #[cxx_name = "openRow"]
        fn open_row(self: Pin<&mut FolderModel>, row: i32);
        #[qinvokable]
        #[cxx_name = "rowUri"]
        fn row_uri(self: &FolderModel, row: i32) -> QString;
        #[qinvokable]
        #[cxx_name = "selectedSourcesJson"]
        fn selected_sources_json(self: &FolderModel) -> QString;
        #[qinvokable]
        #[cxx_name = "selectedUrisJson"]
        fn selected_uris_json(self: &FolderModel) -> QString;
        /// Whether the row is a directory, for the quick view (REQ-SEL-015).
        /// Rebuild the tree root from the current listing (called when the tree view opens
        /// or the folder changes).
        #[qinvokable]
        #[cxx_name = "treeReset"]
        fn tree_reset(self: &FolderModel);
        /// Expand a directory row in tree mode, returning whether its listing is needed
        /// (REQ-VIEW-040/042). The caller lists `path` and calls `treeSetChildren`.
        #[qinvokable]
        #[cxx_name = "treeExpand"]
        fn tree_expand(self: &FolderModel, path: &QString) -> bool;
        /// Collapse a directory row in tree mode.
        #[qinvokable]
        #[cxx_name = "treeCollapse"]
        fn tree_collapse(self: &FolderModel, path: &QString);
        /// Deliver a directory's children (or an empty list, or a failure) to the tree.
        #[qinvokable]
        #[cxx_name = "treeSetChildren"]
        fn tree_set_children(
            self: &FolderModel,
            path: &QString,
            names_json: &QString,
            failed: bool,
        );
        /// The flattened tree as JSON, one object per row.
        #[qinvokable]
        #[cxx_name = "treeRowsJson"]
        fn tree_rows_json(self: &FolderModel) -> QString;
        /// Which folders are open, as paths relative to the current root (REQ-VIEW-041).
        #[qinvokable]
        #[cxx_name = "treeExpandedPathsJson"]
        fn tree_expanded_paths_json(self: &FolderModel) -> QString;
        /// The folder's remembered column widths, JSON, for the header (REQ-VIEW-031).
        #[qinvokable]
        #[cxx_name = "columnWidthsJson"]
        fn column_widths_json(self: &FolderModel) -> QString;
        #[qinvokable]
        #[cxx_name = "isDirectoryRow"]
        fn is_directory_row(self: &FolderModel, row: i32) -> bool;
        #[qinvokable]
        #[cxx_name = "rowName"]
        fn row_name(self: &FolderModel, row: i32) -> QString;
        /// Names of the selected rows in display order, for confirmation dialogs.
        #[qinvokable]
        #[cxx_name = "selectedNamesJson"]
        fn selected_names_json(self: &FolderModel) -> QString;
        #[qinvokable]
        #[cxx_name = "goHome"]
        fn go_home(self: Pin<&mut FolderModel>);
        #[qinvokable]
        #[cxx_name = "goUp"]
        fn go_up(self: Pin<&mut FolderModel>);
        #[qinvokable]
        #[cxx_name = "goBack"]
        fn go_back(self: Pin<&mut FolderModel>);
        #[qinvokable]
        #[cxx_name = "goForward"]
        fn go_forward(self: Pin<&mut FolderModel>);
        #[qinvokable]
        #[cxx_name = "selectRow"]
        fn select_row(self: Pin<&mut FolderModel>, row: i32, modifiers: i32);
        #[qinvokable]
        #[cxx_name = "selectAll"]
        fn select_all(self: Pin<&mut FolderModel>);
        #[qinvokable]
        #[cxx_name = "anchorRange"]
        fn anchor_range(self: Pin<&mut FolderModel>, row: i32);
        #[qinvokable]
        #[cxx_name = "invertSelection"]
        fn invert_selection(self: Pin<&mut FolderModel>);
        #[qinvokable]
        #[cxx_name = "clearSelection"]
        fn clear_selection(self: Pin<&mut FolderModel>);
        #[qinvokable]
        #[cxx_name = "findTypeAhead"]
        fn find_type_ahead(
            self: Pin<&mut FolderModel>,
            prefix: &QString,
            current: i32,
            reverse: bool,
            include_current: bool,
        );
        #[qinvokable]
        #[cxx_name = "clearTypeAhead"]
        fn clear_type_ahead(self: Pin<&mut FolderModel>);
        #[qinvokable]
        #[cxx_name = "toggleHidden"]
        fn toggle_hidden(self: Pin<&mut FolderModel>, current: i32) -> i32;
        #[qinvokable]
        #[cxx_name = "toggleSort"]
        fn toggle_sort(self: Pin<&mut FolderModel>);
        #[qinvokable]
        #[cxx_name = "sortBy"]
        fn sort_by(self: Pin<&mut FolderModel>, field: i32, descending: bool);
        #[qinvokable]
        #[cxx_name = "setFoldersFirst"]
        fn set_folders_first(self: Pin<&mut FolderModel>, enabled: bool);
        #[qinvokable]
        #[cxx_name = "cancelSort"]
        fn cancel_sort(self: Pin<&mut FolderModel>);
        #[qinvokable]
        #[cxx_name = "rowIdentity"]
        fn row_identity(self: &FolderModel, row: i32) -> QString;
        #[qinvokable]
        #[cxx_name = "rowForIdentity"]
        fn row_for_identity(self: &FolderModel, identity: &QString) -> i32;
    }
    // SAFETY: inherited methods are called only on the Qt thread, with owned batch data.
    unsafe extern "RustQt" {
        #[qsignal]
        #[cxx_name = "refreshAboutToApply"]
        fn refresh_about_to_apply(self: Pin<&mut FolderModel>);
        #[qsignal]
        #[cxx_name = "refreshApplied"]
        fn refresh_applied(self: Pin<&mut FolderModel>);
        #[qsignal]
        #[cxx_name = "entryEditFinished"]
        fn entry_edit_finished(self: Pin<&mut FolderModel>);
        #[qsignal]
        #[cxx_name = "directoryCreated"]
        fn directory_created(self: Pin<&mut FolderModel>, row: i32);
        #[qsignal]
        #[cxx_name = "typeAheadFound"]
        fn type_ahead_found(self: Pin<&mut FolderModel>, row: i32);
        #[qsignal]
        #[cxx_name = "sortAboutToApply"]
        fn sort_about_to_apply(self: Pin<&mut FolderModel>);
        #[qsignal]
        #[cxx_name = "sortApplied"]
        fn sort_applied(self: Pin<&mut FolderModel>);
        #[inherit]
        fn reorder_rows(self: Pin<&mut FolderModel>, identities: &[u64]) -> bool;
        #[inherit]
        fn clear_rows(self: Pin<&mut FolderModel>);
        #[inherit]
        fn update_rows(self: Pin<&mut FolderModel>, updates: &[RowInsertion]) -> bool;
        #[inherit]
        fn patch_rows(
            self: Pin<&mut FolderModel>,
            removed: &[i32],
            inserted: &[RowInsertion],
        ) -> bool;
        #[inherit]
        fn update_selection(self: Pin<&mut FolderModel>, changes: &[SelectionChange]);
        #[inherit]
        fn append_rows(self: Pin<&mut FolderModel>, rows: &[UiRow]);
    }
    impl cxx_qt::Threading for FolderModel {}
}

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use hics_fm_backend_local::LocalBackend;
use hics_fm_core::{
    DirGeneration, EntryId, EntryName, EntrySort, NavigationHistory, Selection, SortEntry,
    SortField, Uri,
};
use hics_fm_vfs::{
    DirEntry, EntryKind, Follow, ListOptions, OpContext, StatSync, VfsBackend, VfsError, stat_batch,
};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::{os::unix::ffi::OsStrExt, path::Path, pin::Pin};
use tokio_util::sync::CancellationToken;

#[derive(Clone)]
struct RenameTarget {
    id: EntryId,
    identity: Option<hics_fm_vfs::LocalIdentity>,
    parent: Uri,
    source: Uri,
    name: EntryName,
}
struct TypeAheadRequest {
    prefix: String,
    current: Option<EntryId>,
    reverse: bool,
    include_current: bool,
    serial: u64,
}
#[derive(Default)]
pub struct FolderModelRust {
    /// Expansion state for tree mode; built on first use so browsing never pays for it.
    tree: std::sync::OnceLock<std::sync::Mutex<hics_fm_core::TreeState>>,
    location: QString,
    error: QString,
    busy: bool,
    refreshing: bool,
    watching: bool,
    watch_mechanism: QString,
    watch_activity: hics_fm_vfs::PollState,
    watch_access: u64,
    watch_state_sender: Option<tokio::sync::watch::Sender<(hics_fm_vfs::PollState, u64)>>,
    watch_error: QString,
    watch_serial: u64,
    watch_cancellation: CancellationToken,
    refresh_pending: bool,
    refresh_serial: u64,
    entry_serial: u64,
    refresh_cancellation: CancellationToken,
    creating_directory: bool,
    creation_error: QString,
    rename_name: QString,
    rename_escaped: bool,
    rename_directory: bool,
    rename_target: Option<RenameTarget>,
    creation_serial: u64,
    creation_cancellation: CancellationToken,
    pending_created: Option<(Uri, EntryName, u64)>,
    sorting: bool,
    type_ahead_searching: bool,
    type_ahead_match: QString,
    type_ahead_identity: Option<EntryId>,
    type_ahead_error: QString,
    type_ahead_serial: u64,
    type_ahead_pending: Option<TypeAheadRequest>,
    type_ahead_cancellation: CancellationToken,
    sort_descending: bool,
    sort_field: i32,
    mix_directories: bool,
    sort_cancellation: CancellationToken,
    show_hidden: bool,
    filter_error: QString,
    /// Directory filter (spec §09 level 1). It narrows the visible projection without
    /// touching `entries`, so clearing it needs no reload.
    filter: hics_fm_core::DirFilter,
    projecting: bool,
    pending_navigation: Option<Uri>,
    visible: Vec<usize>,
    selected_count: i32,
    selection: Selection,
    row_by_id: BTreeMap<EntryId, i32>,
    can_back: bool,
    can_forward: bool,
    trashing: bool,
    trash_total: i32,
    trash_done: i32,
    trash_error: QString,
    trash_serial: u64,
    trash_cancellation: CancellationToken,
    history: NavigationHistory,
    generation: u64,
    cancellation: CancellationToken,
    entries: Arc<Vec<DirEntry>>,
    uri: Option<Uri>,
}
impl Drop for FolderModelRust {
    fn drop(&mut self) {
        self.watch_cancellation.cancel();
        self.refresh_cancellation.cancel();
        self.cancellation.cancel();
        self.creation_cancellation.cancel();
        self.sort_cancellation.cancel();
        self.type_ahead_cancellation.cancel();
        self.trash_cancellation.cancel();
    }
}

impl qobject::FolderModel {
    pub fn clear_creation_error(mut self: Pin<&mut Self>) {
        if !self.rust().creating_directory {
            self.as_mut().rust_mut().rename_target = None;
            self.as_mut().set_rename_escaped(false);
            self.set_creation_error(QString::default());
        }
    }
    pub fn prepare_rename(mut self: Pin<&mut Self>) -> bool {
        if self.rust().creating_directory || self.rust().busy || self.rust().selection.len() != 1 {
            return false;
        }
        let row = self
            .rust()
            .selection
            .ids()
            .next()
            .and_then(|id| self.rust().row_by_id.get(&id).copied());
        let Some(entry) = row.and_then(|row| self.entry_at_row(row)).cloned() else {
            return false;
        };
        let Some(parent) = self.rust().uri.clone() else {
            return false;
        };
        let Ok(source) = child_uri(&parent, &entry.name) else {
            return false;
        };
        let display = QString::from(entry.name.edit_text().as_ref());
        let escaped = entry.name.needs_escaped_edit();
        let directory = entry.kind == EntryKind::Directory;
        self.as_mut().rust_mut().rename_target = Some(RenameTarget {
            id: entry.id,
            identity: entry.local_identity,
            parent: parent.clone(),
            source,
            name: entry.name,
        });
        self.as_mut().set_rename_escaped(escaped);
        self.as_mut().set_rename_name(display);
        self.as_mut().set_rename_directory(directory);
        self.rust().uri.as_ref() == Some(&parent) && !self.rust().busy
    }
    pub fn rename_entry(mut self: Pin<&mut Self>, name: &QString) {
        if self.rust().creating_directory || self.rust().busy {
            return;
        }
        let Some(target) = self.rust().rename_target.clone() else {
            self.as_mut().set_creation_error(message(codes::FOLDER_MOVED_OUT, &[""]));
            return;
        };
        if self.rust().uri.as_ref() != Some(&target.parent) {
            let name = target.name.display_one_line().into_owned();
            self.set_creation_error(message(codes::FOLDER_MOVED_OUT, &[&name]));
            return;
        }
        let desired = if target.name.needs_escaped_edit() {
            match EntryName::from_escaped_text(&name.to_string()) {
                Ok(name) => name,
                Err(_) => {
                    self.set_creation_error(message(codes::INVALID_BYTE_NAME, &[]));
                    return;
                },
            }
        } else {
            match EntryName::new(name.to_string().into_bytes()) {
                Ok(name) => name,
                Err(_) => {
                    self.set_creation_error(QString::from(
                        "Имя не может быть пустым, «.», «..» или содержать / и NUL.",
                    ));
                    return;
                },
            }
        };
        if desired == target.name {
            self.as_mut().clear_creation_error();
            self.entry_edit_finished();
            return;
        }
        let Some(identity) = target.identity else {
            self.set_creation_error(message(codes::MISSING_SOURCE_IDENTITY, &[]));
            return;
        };
        self.start_namespace_change(desired, Some((target.source, identity)));
    }
    pub fn create_directory(mut self: Pin<&mut Self>, name: &QString) {
        if self.rust().creating_directory || self.rust().busy {
            return;
        }
        self.as_mut().rust_mut().rename_target = None;
        let name = match EntryName::new(name.to_string().into_bytes()) {
            Ok(name) => name,
            Err(_) => {
                self.set_creation_error(QString::from(
                    "Имя не может быть пустым, «.», «..» или содержать / и NUL.",
                ));
                return;
            },
        };
        self.start_namespace_change(name, None);
    }
    fn start_namespace_change(
        mut self: Pin<&mut Self>,
        name: EntryName,
        source: Option<(Uri, hics_fm_vfs::LocalIdentity)>,
    ) {
        if name.contains_bidi_controls() {
            self.set_creation_error(message(codes::BIDI_CONTROLS_IN_NAME, &[]));
            return;
        }
        let Some(parent) = self.rust().uri.clone() else {
            return;
        };
        if name.as_bytes().len() > 255 {
            self.set_creation_error(QString::from(&format!(
                "Имя длиннее 255 байт: {} байт, {} символов.",
                name.as_bytes().len(),
                name.display().chars().count()
            )));
            return;
        }
        let target = match child_uri(&parent, &name) {
            Ok(uri) => uri,
            Err(error) => {
                self.set_creation_error(QString::from(&error.to_string()));
                return;
            },
        };
        let Some(runtime) = crate::RUNTIME.get() else {
            self.set_creation_error(message(codes::RUNTIME_UNAVAILABLE, &[]));
            return;
        };
        let Some(serial) = self.rust().creation_serial.checked_add(1) else {
            self.set_creation_error(internal_state("creation_serial_exhausted"));
            return;
        };
        let mut context = OpContext::new(DirGeneration(self.rust().generation));
        context.deadline = Some(std::time::Instant::now() + std::time::Duration::from_secs(30));
        self.as_mut().rust_mut().creation_serial = serial;
        self.as_mut().rust_mut().creation_cancellation = context.cancellation.clone();
        self.as_mut().set_creating_directory(true);
        self.as_mut().set_creation_error(QString::default());
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let renaming = source.is_some();
            let result = crate::operations::execute(source, target, context).await;
            let _ = qt.queue(move |mut model| {
                if model.rust().creation_serial != serial {
                    return;
                }
                let error = match &result {
                    Ok(_) => String::new(),
                    Err(hics_fm_ops::OperationError::Backend(VfsError::Io { source, .. }))
                        if source.kind() == std::io::ErrorKind::AlreadyExists =>
                    {
                        "Объект с таким именем уже существует. Выберите другое имя.".into()
                    },
                    Err(hics_fm_ops::OperationError::Backend(VfsError::PermissionDenied { .. })) => {
                        if renaming {
                            "Нет прав на переименование в этом каталоге.".into()
                        } else {
                            "Нет прав на создание папки в этом каталоге.".into()
                        }
                    },
                    Err(hics_fm_ops::OperationError::Backend(VfsError::SourceChanged { .. })) if renaming => {
                        "Исходный объект изменился или его идентичность не подтверждена. Переименование не выполнялось. Черновик сохранён; отмените ввод, обновите каталог и выберите объект заново.".into()
                    },
                    Err(hics_fm_ops::OperationError::Backend(VfsError::NotFound { .. })) if renaming => {
                        "Элемент больше не существует. Отмените редактирование и обновите каталог."
                            .into()
                    },
                    Err(hics_fm_ops::OperationError::Uncertain { op, detail }) => format!("Результат операции {op} не подтверждён. Файлы могли измениться. Отмените редактирование и обновите каталог. {detail}"),
                    Err(hics_fm_ops::OperationError::Worker(error)) => format!("Движок не подтвердил результат. Отмените редактирование и обновите каталог. {error}"),
                    Err(hics_fm_ops::OperationError::RecoveryRequired) => "Журнал требует восстановления. Новое изменение файлов не запускалось.".into(),
                    Err(hics_fm_ops::OperationError::Journal(error)) => format!("Журнал операций недоступен; изменение файлов не запускалось. {error}"),
                    Err(error) => format!(
                        "{}: {error}",
                        if renaming {
                            "Не удалось переименовать"
                        } else {
                            "Не удалось создать папку"
                        }
                    ),
                };
                model.as_mut().set_creation_error(QString::from(&error));
                model.as_mut().set_creating_directory(false);
                if model.rust().creation_serial != serial {
                    return;
                }
                if result.is_ok() && model.rust().uri.as_ref() == Some(&parent) {
                    if name.is_hidden() {
                        model.as_mut().set_show_hidden(true);
                    }
                    if model.rust().creation_serial != serial
                        || model.rust().uri.as_ref() != Some(&parent)
                    {
                        return;
                    }
                    // The committed rename is ours, so its old row disappearing is expected.
                    // Uncommitted drafts still retain the stale-target protection in refresh.
                    model.as_mut().rust_mut().rename_target = None;
                    // An already-running read predates this commit and cannot consume the hint.
                    let after_generation = model.rust().generation;
                    model.as_mut().rust_mut().pending_created =
                        Some((parent.clone(), name, after_generation));
                    model.refresh();
                }
            });
        });
    }

    pub fn open_directory(mut self: Pin<&mut Self>, path: &QString) -> bool {
        let text = path.to_string();
        let parsed = if text.starts_with("file://") {
            Uri::parse(&text)
        } else {
            Uri::from_absolute_bytes(text.as_bytes())
        };
        match parsed {
            Ok(uri) => {
                self.start_listing(uri);
                true
            },
            Err(error) => {
                self.as_mut().set_error(QString::from(&error.to_string()));
                false
            },
        }
    }
    pub fn go_home(mut self: Pin<&mut Self>) {
        match std::env::var_os("HOME")
            .and_then(|home| Uri::from_absolute_bytes(home.as_bytes()).ok())
        {
            Some(uri) => self.start_listing(uri),
            None => self.as_mut().set_error(message(codes::HOME_NOT_ABSOLUTE, &[])),
        }
    }
    pub fn go_up(self: Pin<&mut Self>) {
        let uri = self.rust().uri.as_ref().and_then(|uri| {
            Path::new(std::ffi::OsStr::from_bytes(uri.local_bytes()))
                .parent()
                .and_then(|parent| Uri::from_absolute_bytes(parent.as_os_str().as_bytes()).ok())
        });
        if let Some(uri) = uri {
            self.start_listing(uri);
        }
    }
    /// Whether the row is a directory (REQ-SEL-015: the quick view says which it is).
    pub fn is_directory_row(&self, row: i32) -> bool {
        self.entry_at_row(row).is_some_and(|entry| entry.kind == EntryKind::Directory)
    }

    pub fn row_uri(&self, row: i32) -> QString {
        let uri = self.entry_at_row(row).and_then(|entry| {
            let mut bytes = self.rust().uri.as_ref()?.local_bytes().to_vec();
            if !bytes.ends_with(b"/") {
                bytes.push(b'/');
            }
            bytes.extend(entry.name.as_bytes());
            Uri::from_absolute_bytes(&bytes).ok()
        });
        QString::from(&uri.map(|uri| uri.to_string()).unwrap_or_default())
    }
    pub fn selected_uris_json(&self) -> QString {
        let Some(parent) = self.rust().uri.as_ref() else {
            return QString::from("[]");
        };
        let mut uris = Vec::new();
        let mut bytes = 0_usize;
        let mut rows: Vec<_> = self
            .rust()
            .selection
            .ids()
            .filter_map(|id| self.rust().row_by_id.get(&id).copied())
            .collect();
        if rows.len() > 10_000 {
            return QString::default();
        }
        rows.sort_unstable();
        for row in rows {
            let Some(entry) = self.entry_at_row(row) else {
                return QString::default();
            };
            let Ok(uri) = child_uri(parent, &entry.name) else {
                return QString::default();
            };
            bytes += uri.as_str().len() + 4;
            if uris.len() >= 10_000 || bytes > 4 * 1024 * 1024 {
                return QString::default();
            }
            uris.push(uri.to_string());
        }
        QString::from(&serde_json::to_string(&uris).unwrap_or_default())
    }
    pub fn selected_sources_json(&self) -> QString {
        let Some(parent) = self.rust().uri.as_ref() else {
            return QString::from("[]");
        };
        let mut rows: Vec<_> = self
            .rust()
            .selection
            .ids()
            .filter_map(|id| self.rust().row_by_id.get(&id).copied())
            .collect();
        if rows.len() > 10_000 {
            return QString::default();
        }
        rows.sort_unstable();
        let mut sources = Vec::with_capacity(rows.len());
        let mut bytes = 0usize;
        for row in rows {
            let Some(entry) = self.entry_at_row(row) else {
                return QString::default();
            };
            let Ok(uri) = child_uri(parent, &entry.name) else {
                return QString::default();
            };
            bytes += uri.as_str().len();
            if bytes > crate::copy_sources::MAX_BYTES {
                return QString::default();
            }
            sources.push(crate::copy_sources::Source { uri, expected: entry.local_identity });
        }
        QString::from(&crate::copy_sources::encode(&sources).unwrap_or_default())
    }
    /// Move every selected object to the freedesktop trash.
    ///
    /// This is the default Delete action (REQ-OPS-060): permanent removal is a separate
    /// explicit command. The job runs on the Rust runtime and the blocking pool; the
    /// folder is re-read only after all objects have been processed, so a partially
    /// finished batch still shows an accurate directory.
    pub fn trash_selection(mut self: Pin<&mut Self>) {
        if self.rust().trashing || self.rust().busy {
            return;
        }
        let Some(parent) = self.rust().uri.clone() else {
            return;
        };
        let mut paths = Vec::new();
        // Collect the ids first: building paths may need to report an error through `self`.
        let selected: Vec<EntryId> = self.rust().selection.ids().collect();
        for id in selected {
            let Some(row) = self.rust().row_by_id.get(&id).copied() else { continue };
            let Some(entry) = self.entry_at_row(row) else { continue };
            let Ok(uri) = child_uri(&parent, &entry.name) else { continue };
            let Some(path) = local_path_of(&uri) else {
                self.as_mut().set_trash_error(QString::from(
                    "Выбранный объект не является локальным файлом; корзина доступна только для локальных путей.",
                ));
                return;
            };
            paths.push(path);
        }
        if paths.is_empty() {
            self.as_mut().set_trash_error(message(codes::NOTHING_TO_TRASH, &[]));
            return;
        }
        let Some(runtime) = crate::RUNTIME.get() else {
            self.as_mut().set_trash_error(message(codes::RUNTIME_UNAVAILABLE, &[]));
            return;
        };
        let Some(serial) = self.rust().trash_serial.checked_add(1) else {
            self.as_mut().set_trash_error(internal_state("trash_serial_exhausted"));
            return;
        };
        let cancellation = CancellationToken::new();
        self.as_mut().rust_mut().trash_serial = serial;
        self.as_mut().rust_mut().trash_cancellation = cancellation.clone();
        self.as_mut().set_trashing(true);
        self.as_mut().set_trash_total(i32::try_from(paths.len()).unwrap_or(i32::MAX));
        self.as_mut().set_trash_done(0);
        self.as_mut().set_trash_error(QString::default());
        let generation = self.rust().generation;
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let mut done = 0i32;
            let mut failures: Vec<String> = Vec::new();
            for path in paths {
                if cancellation.is_cancelled() {
                    failures.push(String::from("Операция отменена"));
                    break;
                }
                let attempt = path.clone();
                let outcome = tokio::task::spawn_blocking(move || {
                    hics_fm_backend_local::trash::trash(&attempt)
                })
                .await;
                match outcome {
                    Ok(Ok(_)) => done += 1,
                    Ok(Err(error)) => failures.push(format!(
                        "{}: {}",
                        path.display(),
                        describe_trash_error(&error)
                    )),
                    Err(error) => failures.push(format!("{}: {}", path.display(), error)),
                }
                let report = (done, failures.join("\n"));
                let _ = qt.queue(move |mut model: Pin<&mut qobject::FolderModel>| {
                    if model.rust().trash_serial != serial {
                        return;
                    }
                    model.as_mut().set_trash_done(report.0);
                    if !report.1.is_empty() {
                        model.as_mut().set_trash_error(QString::from(&report.1));
                    }
                });
            }
            let summary = failures.join("\n");
            let _ = qt.queue(move |mut model: Pin<&mut qobject::FolderModel>| {
                if model.rust().trash_serial != serial {
                    return;
                }
                model.as_mut().set_trashing(false);
                if !summary.is_empty() {
                    model.as_mut().set_trash_error(QString::from(&summary));
                }
                // Re-read the directory only if the user is still looking at it.
                if model.rust().generation == generation && done > 0 {
                    if model.rust().busy || model.rust().refreshing {
                        // A listing or refresh is still in flight; mark the directory for a
                        // re-read once it settles instead of dropping the update.
                        model.as_mut().rust_mut().refresh_pending = true;
                    } else {
                        model.as_mut().refresh();
                    }
                }
            });
        });
    }

    /// Permanently delete the selected objects. The caller must have confirmed first.
    pub fn delete_selection_permanently(mut self: Pin<&mut Self>) {
        if self.rust().trashing || self.rust().busy {
            return;
        }
        let Some(parent) = self.rust().uri.clone() else {
            return;
        };
        let selected: Vec<EntryId> = self.rust().selection.ids().collect();
        let mut targets = Vec::new();
        for id in selected {
            let Some(row) = self.rust().row_by_id.get(&id).copied() else { continue };
            let Some(entry) = self.entry_at_row(row) else { continue };
            if entry.kind == EntryKind::Directory {
                // Deleting a directory tree without a journaled transaction would be
                // unrecoverable; the trash path exists for exactly that case.
                self.as_mut().set_trash_error(QString::from(
                    "Папки удаляются только через корзину: безвозвратное удаление папок пока не поддерживается.",
                ));
                return;
            }
            let Ok(uri) = child_uri(&parent, &entry.name) else { continue };
            targets.push(uri);
        }
        if targets.is_empty() {
            return;
        }
        let Some(runtime) = crate::RUNTIME.get() else {
            self.as_mut().set_trash_error(message(codes::RUNTIME_UNAVAILABLE, &[]));
            return;
        };
        let Some(serial) = self.rust().trash_serial.checked_add(1) else {
            self.as_mut().set_trash_error(internal_state("trash_serial_exhausted"));
            return;
        };
        let cancellation = CancellationToken::new();
        self.as_mut().rust_mut().trash_serial = serial;
        self.as_mut().rust_mut().trash_cancellation = cancellation.clone();
        self.as_mut().set_trashing(true);
        self.as_mut().set_trash_total(i32::try_from(targets.len()).unwrap_or(i32::MAX));
        self.as_mut().set_trash_done(0);
        self.as_mut().set_trash_error(QString::default());
        let generation = self.rust().generation;
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let mut done = 0i32;
            let mut failures: Vec<String> = Vec::new();
            for uri in targets {
                if cancellation.is_cancelled() {
                    failures.push(String::from("Операция отменена"));
                    break;
                }
                let attempt = uri.clone();
                let outcome =
                    tokio::task::spawn_blocking(move || remove_entry_by_path(&attempt)).await;
                match outcome {
                    Ok(Ok(())) => done += 1,
                    Ok(Err(error)) => failures.push(format!("{uri}: {error}")),
                    Err(error) => failures.push(format!("{uri}: {error}")),
                }
            }
            let summary = failures.join("\n");
            let _ = qt.queue(move |mut model: Pin<&mut qobject::FolderModel>| {
                if model.rust().trash_serial != serial {
                    return;
                }
                model.as_mut().set_trash_done(done);
                model.as_mut().set_trashing(false);
                if !summary.is_empty() {
                    model.as_mut().set_trash_error(QString::from(&summary));
                }
                if model.rust().generation == generation && done > 0 {
                    if model.rust().busy || model.rust().refreshing {
                        // A listing or refresh is still in flight; mark the directory for a
                        // re-read once it settles instead of dropping the update.
                        model.as_mut().rust_mut().refresh_pending = true;
                    } else {
                        model.as_mut().refresh();
                    }
                }
            });
        });
    }

    /// Move every selected object into `destination`.
    ///
    /// The job runs on the blocking pool one object at a time and reports progress
    /// through the same `trashing`/`trashTotal`/`trashDone`/`trashError` properties the
    /// trash flow uses, because both are "objects leave this folder" operations.
    pub fn move_selection_to(mut self: Pin<&mut Self>, destination: &QString) {
        if self.rust().trashing || self.rust().busy {
            // Say why nothing happened instead of silently ignoring the request.
            self.as_mut().set_trash_error(message(codes::DIRECTORY_BUSY, &[]));
            return;
        }
        let destination_text = destination.to_string();
        let parsed = if destination_text.starts_with("file://") {
            Uri::parse(&destination_text)
        } else {
            Uri::from_absolute_bytes(destination_text.as_bytes())
        };
        let Ok(destination_uri) = parsed else {
            self.as_mut().set_trash_error(message(codes::INVALID_DESTINATION, &[]));
            return;
        };
        let Some(parent) = self.rust().uri.clone() else {
            return;
        };
        let mut targets = Vec::new();
        let selected: Vec<EntryId> = self.rust().selection.ids().collect();
        for id in selected {
            let Some(row) = self.rust().row_by_id.get(&id).copied() else { continue };
            let Some(entry) = self.entry_at_row(row) else { continue };
            let Ok(source) = child_uri(&parent, &entry.name) else { continue };
            let Ok(target) = child_uri(&destination_uri, &entry.name) else { continue };
            targets.push((source, target));
        }
        if targets.is_empty() {
            self.as_mut().set_trash_error(message(codes::NOTHING_TO_MOVE, &[]));
            return;
        }
        let Some(runtime) = crate::RUNTIME.get() else {
            self.as_mut().set_trash_error(message(codes::RUNTIME_UNAVAILABLE, &[]));
            return;
        };
        let Some(serial) = self.rust().trash_serial.checked_add(1) else {
            self.as_mut().set_trash_error(internal_state("move_serial_exhausted"));
            return;
        };
        let cancellation = CancellationToken::new();
        self.as_mut().rust_mut().trash_serial = serial;
        self.as_mut().rust_mut().trash_cancellation = cancellation.clone();
        self.as_mut().set_trashing(true);
        self.as_mut().set_trash_total(i32::try_from(targets.len()).unwrap_or(i32::MAX));
        self.as_mut().set_trash_done(0);
        self.as_mut().set_trash_error(QString::default());
        let generation = self.rust().generation;
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let backend = hics_fm_backend_local::LocalBackend;
            let mut done = 0i32;
            let mut failures: Vec<String> = Vec::new();
            for (source, target) in targets {
                if cancellation.is_cancelled() {
                    failures.push(message(codes::OPERATION_CANCELLED, &[]).to_string());
                    break;
                }
                // No-clobber pre-check; the backend still refuses atomically on a race.
                let target_path = local_path_of(&target);
                if target_path.as_ref().is_some_and(|path| path.symlink_metadata().is_ok()) {
                    failures.push(
                        message(codes::DESTINATION_EXISTS, &[&source.to_string()]).to_string(),
                    );
                    continue;
                }
                let context = OpContext::new(DirGeneration(generation));
                match backend.move_entry(&source, &target, context.child()).await {
                    // REQ-OPS-041: a directory that cannot cross a filesystem by rename is
                    // copied as a whole tree, verified, and only then removed.
                    Err(VfsError::Unsupported {
                        op: "move directory across filesystems", ..
                    }) => {
                        match move_directory_across_filesystems(
                            &source,
                            &target,
                            DirGeneration(generation),
                        )
                        .await
                        {
                            Ok(()) => done += 1,
                            Err(error) => failures.push(format!("{source}: {error}")),
                        }
                    },
                    Ok(_) => done += 1,
                    Err(error) => {
                        failures.push(format!("{source}: {}", describe_move_error(&error)))
                    },
                }
            }
            let summary = failures.join("\n");
            let _ = qt.queue(move |mut model: Pin<&mut qobject::FolderModel>| {
                if model.rust().trash_serial != serial {
                    return;
                }
                model.as_mut().set_trash_done(done);
                model.as_mut().set_trashing(false);
                if !summary.is_empty() {
                    model.as_mut().set_trash_error(QString::from(&summary));
                }
                if model.rust().generation == generation && done > 0 {
                    if model.rust().busy || model.rust().refreshing {
                        model.as_mut().rust_mut().refresh_pending = true;
                    } else {
                        model.as_mut().refresh();
                    }
                }
            });
        });
    }

    /// Cancel a running trash job. Objects already moved stay in the trash.
    pub fn cancel_trash(self: Pin<&mut Self>) {
        if !self.rust().trashing {
            return;
        }
        self.rust().trash_cancellation.cancel();
    }

    pub fn selected_names_json(&self) -> QString {
        let mut names = Vec::new();
        let mut rows: Vec<i32> = self
            .rust()
            .selection
            .ids()
            .filter_map(|id| self.rust().row_by_id.get(&id).copied())
            .collect();
        rows.sort_unstable();
        for row in rows.into_iter().take(50) {
            if let Some(name) = self.entry_at_row(row) {
                names.push(name.name.display_one_line().into_owned());
            }
        }
        QString::from(&serde_json::to_string(&names).unwrap_or_else(|_| String::from("[]")))
    }

    pub fn row_name(&self, row: i32) -> QString {
        QString::from(
            &self
                .entry_at_row(row)
                .map(|entry| entry.name.display_one_line().into_owned())
                .unwrap_or_default(),
        )
    }
    pub fn open_row(self: Pin<&mut Self>, row: i32) {
        let uri = self
            .entry_at_row(row)
            .filter(|entry| entry.kind == EntryKind::Directory)
            .and_then(|entry| {
                let mut bytes = self.rust().uri.as_ref()?.local_bytes().to_vec();
                if !bytes.ends_with(b"/") {
                    bytes.push(b'/');
                }
                bytes.extend(entry.name.as_bytes());
                Uri::from_absolute_bytes(&bytes).ok()
            });
        if let Some(uri) = uri {
            self.start_listing(uri);
        }
    }
    pub fn go_back(mut self: Pin<&mut Self>) {
        let uri = self.as_mut().rust_mut().history.back();
        if let Some(uri) = uri {
            self.start_listing(uri);
        }
    }
    pub fn go_forward(mut self: Pin<&mut Self>) {
        let uri = self.as_mut().rust_mut().history.forward();
        if let Some(uri) = uri {
            self.start_listing(uri);
        }
    }
    pub fn select_row(mut self: Pin<&mut Self>, row: i32, modifiers: i32) {
        if self.rust().busy || self.rust().projecting {
            return;
        }
        let Some(id) = self.entry_at_row(row).map(|entry| entry.id) else {
            return;
        };
        let before = self.rust().selection.ids().collect();
        if modifiers & 2 != 0 {
            let order: Vec<_> = self.visible_order();
            if modifiers & 1 != 0 {
                self.as_mut().rust_mut().selection.add_range(id, &order);
            } else {
                self.as_mut().rust_mut().selection.select_range(id, &order);
            }
        } else if modifiers & 1 != 0 {
            self.as_mut().rust_mut().selection.toggle(id);
        } else {
            self.as_mut().rust_mut().selection.replace(id);
        }
        self.publish_selection(before);
    }
    pub fn anchor_range(mut self: Pin<&mut Self>, row: i32) {
        if self.rust().busy || self.rust().projecting {
            return;
        }
        if let Some(id) = self.entry_at_row(row).map(|entry| entry.id) {
            self.as_mut().rust_mut().selection.anchor_if_absent(id);
        }
    }
    pub fn select_all(mut self: Pin<&mut Self>) {
        if self.rust().busy || self.rust().projecting {
            return;
        }
        let before = self.rust().selection.ids().collect();
        let order: Vec<_> = self.visible_order();
        self.as_mut().rust_mut().selection.select_all(&order);
        self.publish_selection(before);
    }
    pub fn invert_selection(mut self: Pin<&mut Self>) {
        if self.rust().busy || self.rust().projecting {
            return;
        }
        let before = self.rust().selection.ids().collect();
        let order = self.visible_order();
        self.as_mut().rust_mut().selection.invert(&order);
        self.publish_selection(before);
    }
    pub fn clear_selection(mut self: Pin<&mut Self>) {
        if self.rust().projecting {
            return;
        }
        let before = self.rust().selection.ids().collect();
        self.as_mut().rust_mut().selection.clear();
        self.publish_selection(before);
    }
    fn publish_selection(mut self: Pin<&mut Self>, before: BTreeSet<EntryId>) {
        let after: BTreeSet<_> = self.rust().selection.ids().collect();
        let changes: Vec<_> = before
            .symmetric_difference(&after)
            .filter_map(|id| {
                self.rust()
                    .row_by_id
                    .get(id)
                    .map(|row| qobject::SelectionChange { row: *row, selected: after.contains(id) })
            })
            .collect();
        self.as_mut().update_selection(&changes);
        // dataChanged subscribers may synchronously change selection again.
        let current_count = i32::try_from(self.rust().selection.len()).unwrap_or(i32::MAX);
        self.as_mut().set_selected_count(current_count);
    }
    pub fn row_identity(&self, row: i32) -> QString {
        QString::from(
            &self.entry_at_row(row).map(|entry| entry.id.0.to_string()).unwrap_or_default(),
        )
    }
    pub fn row_for_identity(&self, identity: &QString) -> i32 {
        identity
            .to_string()
            .parse::<u64>()
            .ok()
            .and_then(|id| self.rust().row_by_id.get(&EntryId(id)).copied())
            .unwrap_or(-1)
    }
    pub fn clear_type_ahead(mut self: Pin<&mut Self>) {
        self.rust().type_ahead_cancellation.cancel();
        self.as_mut().rust_mut().type_ahead_pending = None;
        self.as_mut().rust_mut().type_ahead_identity = None;
        self.as_mut().set_type_ahead_match(QString::default());
        self.as_mut().set_type_ahead_error(QString::default());
    }
    pub fn find_type_ahead(
        mut self: Pin<&mut Self>,
        prefix: &QString,
        current: i32,
        reverse: bool,
        include_current: bool,
    ) {
        if self.rust().busy || self.rust().sorting || self.rust().projecting {
            return;
        }
        let text = prefix.to_string();
        if text.is_empty() {
            self.clear_type_ahead();
            return;
        }
        if text.len() > 16 * 1024 {
            self.as_mut().clear_type_ahead();
            self.set_type_ahead_error(message(codes::SEARCH_TEXT_TOO_LONG, &[]));
            return;
        }
        let Some(serial) = self.rust().type_ahead_serial.checked_add(1) else {
            return;
        };
        let current = self.entry_at_row(current).map(|entry| entry.id);
        self.as_mut().rust_mut().type_ahead_serial = serial;
        self.rust().type_ahead_cancellation.cancel();
        self.as_mut().rust_mut().type_ahead_identity = None;
        self.as_mut().set_type_ahead_match(QString::default());
        self.as_mut().set_type_ahead_error(QString::default());
        let request = TypeAheadRequest { prefix: text, current, reverse, include_current, serial };
        if self.rust().type_ahead_searching {
            self.as_mut().rust_mut().type_ahead_pending = Some(request);
        } else {
            self.launch_type_ahead(request);
        }
    }
    fn launch_type_ahead(mut self: Pin<&mut Self>, request: TypeAheadRequest) {
        let Some(runtime) = crate::RUNTIME.get() else {
            self.set_type_ahead_error(message(codes::RUNTIME_UNAVAILABLE, &[]));
            return;
        };
        let entries = Arc::clone(&self.rust().entries);
        let visible = self.rust().visible.clone();
        let generation = self.rust().generation;
        let current = request
            .current
            .and_then(|id| self.rust().row_by_id.get(&id))
            .and_then(|row| usize::try_from(*row).ok());
        let cancellation = CancellationToken::new();
        self.as_mut().rust_mut().type_ahead_cancellation = cancellation.clone();
        self.as_mut().set_type_ahead_searching(true);
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let mut context = OpContext::new(DirGeneration(generation));
            context.cancellation = cancellation.clone();
            context.deadline = Some(std::time::Instant::now() + std::time::Duration::from_secs(30));
            let serial = request.serial;
            let result = tokio::task::spawn_blocking(move || {
                crate::type_ahead::search(
                    &entries,
                    &visible,
                    &request.prefix,
                    current,
                    request.reverse,
                    request.include_current,
                    &context,
                )
            })
            .await;
            let _ = qt.queue(move |mut model| {
                if !cancellation.is_cancelled()
                    && model.rust().generation == generation
                    && model.rust().type_ahead_serial == serial
                {
                    match result {
                        Ok(Ok(Some((id, name)))) => {
                            let row = model.rust().row_by_id.get(&id).copied();
                            if let Some(row) = row {
                                model.as_mut().rust_mut().type_ahead_identity = Some(id);
                                model.as_mut().set_type_ahead_match(QString::from(&name));
                                // A property subscriber may navigate, cancel or replace the request.
                                if !cancellation.is_cancelled()
                                    && model.rust().generation == generation
                                    && model.rust().type_ahead_serial == serial
                                {
                                    model.as_mut().type_ahead_found(row);
                                }
                            }
                        },
                        Ok(Ok(None)) => {},
                        Ok(Err(error)) => {
                            model.as_mut().set_type_ahead_error(QString::from(&error.to_string()))
                        },
                        Err(error) => {
                            model.as_mut().set_type_ahead_error(QString::from(&error.to_string()))
                        },
                    }
                }
                // Always release admission, including cancelled/old-generation completions.
                let pending = model.as_mut().rust_mut().type_ahead_pending.take();
                if let Some(pending) = pending {
                    model.launch_type_ahead(pending);
                } else {
                    model.as_mut().set_type_ahead_searching(false);
                }
            });
        });
    }
    pub fn cancel_sort(mut self: Pin<&mut Self>) {
        self.rust().sort_cancellation.cancel();
        self.as_mut().set_sorting(false);
    }
    pub fn toggle_sort(self: Pin<&mut Self>) {
        let field = self.rust().sort_field;
        let descending = !self.rust().sort_descending;
        self.sort_by(field, descending);
    }
    pub fn sort_by(self: Pin<&mut Self>, field: i32, descending: bool) {
        let mixed = self.rust().mix_directories;
        self.request_sort(field, descending, mixed);
    }
    pub fn set_folders_first(self: Pin<&mut Self>, enabled: bool) {
        let field = self.rust().sort_field;
        let descending = self.rust().sort_descending;
        self.request_sort(field, descending, !enabled);
    }
    fn request_sort(mut self: Pin<&mut Self>, field: i32, descending: bool, mixed: bool) {
        self.as_mut().clear_type_ahead();
        let Some(sort_field) = decode_sort_field(field) else {
            return;
        };
        if self.rust().busy
            || self.rust().sorting
            || self.rust().projecting
            || self.rust().refreshing
        {
            return;
        }
        let Some(runtime) = crate::RUNTIME.get() else {
            self.set_error(message(codes::RUNTIME_UNAVAILABLE, &[]));
            return;
        };
        let uri = self.rust().uri.clone();
        let entries = Arc::clone(&self.rust().entries);
        let mut visible = self.rust().visible.clone();
        let generation = self.rust().generation;
        self.rust().sort_cancellation.cancel();
        let cancellation = CancellationToken::new();
        self.as_mut().rust_mut().sort_cancellation = cancellation.clone();
        self.as_mut().set_sorting(true);
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let mut context = OpContext::new(DirGeneration(generation));
            context.cancellation = cancellation.clone();
            context.deadline = Some(std::time::Instant::now() + std::time::Duration::from_secs(30));
            let enriched = enrich_sort_metadata(entries, uri, sort_field, context).await;
            if cancellation.is_cancelled() {
                return;
            }
            let entries = match enriched {
                Ok(entries) => entries,
                Err(error) => {
                    let _ = qt.queue(move |mut model| {
                        if !cancellation.is_cancelled() && model.rust().generation == generation {
                            model.as_mut().set_error(QString::from(&error.to_string()));
                            model.as_mut().set_sorting(false);
                        }
                    });
                    return;
                },
            };
            let published_entries = Arc::clone(&entries);
            let worker_token = cancellation.clone();
            let result = tokio::task::spawn_blocking(move || {
                if worker_token.is_cancelled() {
                    return None;
                }
                sort_indices(
                    &entries,
                    &mut visible,
                    EntrySort { field: sort_field, descending, directories_first: !mixed },
                );
                if worker_token.is_cancelled() {
                    return None;
                }
                let by_id = visible
                    .iter()
                    .enumerate()
                    .map(|(row, source)| i32::try_from(row).map(|row| (entries[*source].id, row)))
                    .collect::<Result<BTreeMap<_, _>, _>>();
                let identities: Vec<_> =
                    visible.iter().map(|source| entries[*source].id.0).collect();
                Some((visible, by_id, identities))
            })
            .await;
            if cancellation.is_cancelled() {
                return;
            }
            let _ = qt.queue(move |mut model| {
                if cancellation.is_cancelled() || model.rust().generation != generation {
                    return;
                }
                match result {
                    Ok(Some((visible, Ok(by_id), identities))) => {
                        model.as_mut().sort_about_to_apply();
                        if cancellation.is_cancelled() || model.rust().generation != generation {
                            return;
                        }
                        let old_map =
                            std::mem::replace(&mut model.as_mut().rust_mut().row_by_id, by_id);
                        let old_visible =
                            std::mem::replace(&mut model.as_mut().rust_mut().visible, visible);
                        model.as_mut().rust_mut().projecting = true;
                        let applied = model.as_mut().reorder_rows(&identities);
                        model.as_mut().rust_mut().projecting = false;
                        if applied {
                            model.as_mut().rust_mut().entries = published_entries;
                            model.as_mut().set_mix_directories(mixed);
                            model.as_mut().set_error(QString::default());
                            model.as_mut().set_sort_field(field);
                            model.as_mut().set_sort_descending(descending);
                            // The new sort is now this folder's view state (REQ-VIEW-001).
                            model.as_mut().remember_view();
                            model.as_mut().sort_applied();
                        } else {
                            model.as_mut().rust_mut().row_by_id = old_map;
                            model.as_mut().rust_mut().visible = old_visible;
                            model.as_mut().set_error(internal_state("sort_projection"));
                        }
                    },
                    Ok(Some((_, Err(error), _))) => {
                        model.as_mut().set_error(QString::from(&error.to_string()))
                    },
                    Err(error) => model.as_mut().set_error(QString::from(&error.to_string())),
                    Ok(None) => {},
                }
                model.as_mut().set_sorting(false);
                let pending = model.as_mut().rust_mut().pending_navigation.take();
                if let Some(uri) = pending {
                    model.start_listing(uri);
                }
            });
        });
    }
    fn entry_at_row(&self, row: i32) -> Option<&DirEntry> {
        if self.rust().projecting {
            return None;
        }
        let source = self.rust().visible.get(usize::try_from(row).ok()?)?;
        self.rust().entries.get(*source)
    }
    /// Set the filter needle and re-evaluate the visible projection.
    ///
    /// Spec §09: the filter works on the entries already loaded and never touches the
    /// disk. The source order is kept, so the current sort survives (REQ-SEARCH-009).
    pub fn set_filter(mut self: Pin<&mut Self>, needle: &QString, mode: i32, case_sensitive: bool) {
        let text = needle.to_string();
        self.as_mut().rust_mut().filter.set_mode(match mode {
            1 => hics_fm_core::MatchMode::Glob,
            2 => hics_fm_core::MatchMode::Regex,
            3 => hics_fm_core::MatchMode::Fuzzy,
            _ => hics_fm_core::MatchMode::Plain,
        });
        self.as_mut().rust_mut().filter.set_case_sensitive(case_sensitive);
        self.as_mut().rust_mut().filter.set_needle(&text);
        self.as_mut().apply_filter();
    }

    /// Clear the filter and show every entry again.
    pub fn clear_filter(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().filter.clear();
        self.as_mut().apply_filter();
    }

    /// Rebuild the visible projection with the current filter applied.
    ///
    /// A pattern that cannot be applied leaves the previous projection in place and
    /// reports the reason, rather than emptying the list (REQ-SEARCH-011).
    fn apply_filter(mut self: Pin<&mut Self>) {
        let before: Vec<EntryId> = self.rust().selection.ids().collect();
        // The display name is a temporary, so it is materialised before the borrow.
        let names: Vec<String> = self
            .rust()
            .entries
            .iter()
            .map(|entry| entry.name.display_one_line().into_owned())
            .collect();
        // The projection must respect the same visibility rule the unfiltered list uses:
        // a hidden entry the model holds but does not show must not appear because a
        // filter is active.
        let show_hidden = self.rust().show_hidden;
        // `sources` maps a filter position back to the entry index, because the filter
        // only sees the entries the user can actually see.
        let mut sources = Vec::with_capacity(self.rust().entries.len());
        let mut list = Vec::with_capacity(self.rust().entries.len());
        // `path:` and `in:` need the full path, which the model can build from its own URI.
        let parent_path = self.rust().uri.as_ref().map(|uri| uri.local_bytes().to_vec());
        let mut paths: Vec<String> = Vec::with_capacity(self.rust().entries.len());
        for entry in self.rust().entries.iter() {
            let mut bytes = parent_path.clone().unwrap_or_default();
            if !bytes.ends_with(b"/") {
                bytes.push(b'/');
            }
            bytes.extend_from_slice(entry.name.as_bytes());
            paths.push(String::from_utf8_lossy(&bytes).into_owned());
        }
        for (index, (entry, name)) in self.rust().entries.iter().zip(names.iter()).enumerate() {
            if !show_hidden && entry.name.is_hidden() {
                continue;
            }
            sources.push(index);
            list.push(hics_fm_core::FilterEntry {
                id: entry.id,
                name: name.as_str(),
                size: entry.size,
                modified: entry.modified.map(|time| time.sec),
                kind: match entry.kind {
                    EntryKind::Directory => hics_fm_core::EntryClass::Directory,
                    EntryKind::Symlink => hics_fm_core::EntryClass::Symlink,
                    EntryKind::File => hics_fm_core::EntryClass::File,
                    _ => hics_fm_core::EntryClass::Special,
                },
                // The path is the parent plus the name; it is built here rather than kept
                // per row so a filtered listing does not carry a second string per entry.
                path: paths.get(index).map(String::as_str),
            });
        }
        let previous = std::mem::take(&mut self.as_mut().rust_mut().visible);
        match self.as_mut().rust_mut().filter.apply(&list) {
            Ok(visible) => {
                let kept: Vec<usize> = visible
                    .iter()
                    .filter_map(|index| usize::try_from(*index).ok())
                    .filter_map(|index| sources.get(index).copied())
                    .collect();
                // Republish the projection: rows, the id→row map and the count all follow
                // the filtered list, so selection and keyboard navigation stay consistent.
                let Some(uri) = self.rust().uri.clone() else {
                    self.as_mut().rust_mut().visible = previous;
                    return;
                };
                let kept_len = kept.len();
                let mut rows = Vec::with_capacity(kept_len);
                let mut by_id = BTreeMap::new();
                for (row, source) in kept.iter().enumerate() {
                    let Some(entry) = self.rust().entries.get(*source) else { continue };
                    let (Ok(row_index), Ok(entry_uri)) =
                        (i32::try_from(row), child_uri(&uri, &entry.name))
                    else {
                        continue;
                    };
                    // One constructor for rows, so a new column cannot be added in one
                    // place and forgotten in the other.
                    let _ = entry_uri;
                    match make_row(&uri, entry) {
                        Ok(row) => rows.push(row),
                        Err(_) => continue,
                    }
                    by_id.insert(entry.id, row_index);
                }
                self.as_mut().rust_mut().visible = kept;
                self.as_mut().rust_mut().row_by_id = by_id;
                // `count` is derived from the published rows, so republishing is enough.
                self.as_mut().clear_rows();
                self.as_mut().append_rows(&rows);
                self.as_mut().set_filter_error(QString::default());
                let present: BTreeSet<EntryId> = self
                    .rust()
                    .visible
                    .iter()
                    .filter_map(|source| self.rust().entries.get(*source).map(|entry| entry.id))
                    .collect();
                self.as_mut().rust_mut().selection.reconcile(&present);
                self.as_mut().publish_selection(before.into_iter().collect());
            },
            Err(error) => {
                // Keep the previous result: an unusable pattern must not blank the list.
                self.as_mut().rust_mut().visible = previous;
                self.as_mut().set_filter_error(QString::from(match error {
                    hics_fm_core::FilterError::RegexUnavailable => {
                        "Regular expressions are not available in this build."
                    },
                    hics_fm_core::FilterError::InvalidGlob => "The glob pattern is not valid.",
                }));
            },
        }
    }

    fn visible_order(&self) -> Vec<EntryId> {
        self.rust()
            .visible
            .iter()
            .filter_map(|source| self.rust().entries.get(*source))
            .map(|entry| entry.id)
            .collect()
    }
    pub fn toggle_hidden(mut self: Pin<&mut Self>, current: i32) -> i32 {
        if self.rust().projecting || self.rust().sorting || self.rust().refreshing {
            return current;
        }
        self.as_mut().clear_type_ahead();
        let next = !self.rust().show_hidden;
        let identity = self.entry_at_row(current).map(|entry| entry.id);
        let mut visible: Vec<_> = self
            .rust()
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| next || !entry.name.is_hidden())
            .map(|(source, _)| source)
            .collect();
        sort_indices(
            &self.rust().entries,
            &mut visible,
            EntrySort {
                field: decode_sort_field(self.rust().sort_field).unwrap_or_default(),
                descending: self.rust().sort_descending,
                directories_first: !self.rust().mix_directories,
            },
        );
        let Some(uri) = self.rust().uri.as_ref() else {
            self.set_show_hidden(next);
            return current;
        };
        let by_id: Result<BTreeMap<_, _>, _> = visible
            .iter()
            .enumerate()
            .map(|(row, source)| {
                i32::try_from(row).map(|row| (self.rust().entries[*source].id, row))
            })
            .collect();
        let by_id = match by_id {
            Ok(map) => map,
            Err(error) => {
                self.set_error(QString::from(&error.to_string()));
                return current;
            },
        };
        let count = match i32::try_from(visible.len()) {
            Ok(count) => count,
            Err(error) => {
                self.set_error(QString::from(&error.to_string()));
                return current;
            },
        };
        let removed: Result<Vec<_>, _> = self
            .rust()
            .visible
            .iter()
            .enumerate()
            .filter(|(_, source)| !by_id.contains_key(&self.rust().entries[**source].id))
            .map(|(row, _)| i32::try_from(row))
            .collect();
        let removed = match removed {
            Ok(rows) => rows,
            Err(error) => {
                self.set_error(QString::from(&error.to_string()));
                return current;
            },
        };
        let inserted: Result<Vec<_>, _> = visible
            .iter()
            .filter_map(|source| {
                let entry = &self.rust().entries[*source];
                if self.rust().row_by_id.contains_key(&entry.id) {
                    return None;
                }
                by_id.get(&entry.id).map(|row| {
                    make_row(uri, entry).map(|entry| qobject::RowInsertion { row: *row, entry })
                })
            })
            .collect();
        let inserted = match inserted {
            Ok(rows) => rows,
            Err(error) => {
                self.set_error(QString::from(&error.to_string()));
                return current;
            },
        };
        let cursor = identity
            .and_then(|id| by_id.get(&id).copied())
            .unwrap_or_else(|| if count == 0 { -1 } else { current.max(0).min(count - 1) });
        let present = by_id.keys().copied().collect();
        let old_map = std::mem::replace(&mut self.as_mut().rust_mut().row_by_id, by_id);
        let old_visible = std::mem::replace(&mut self.as_mut().rust_mut().visible, visible);
        self.as_mut().rust_mut().projecting = true;
        let applied = self.as_mut().patch_rows(&removed, &inserted);
        self.as_mut().rust_mut().projecting = false;
        if !applied {
            self.as_mut().rust_mut().row_by_id = old_map;
            self.as_mut().rust_mut().visible = old_visible;
            self.as_mut().set_error(internal_state("visibility_projection_patch"));
            let pending = self.as_mut().rust_mut().pending_navigation.take();
            if let Some(uri) = pending {
                self.start_listing(uri);
                return -1;
            }
            return current;
        }
        self.as_mut().rust_mut().selection.reconcile(&present);
        let selected = i32::try_from(self.rust().selection.len()).unwrap_or(i32::MAX);
        self.as_mut().set_selected_count(selected);
        self.as_mut().set_show_hidden(next);
        // Remember the change for this folder (REQ-VIEW-001); the disk write is debounced.
        self.as_mut().remember_view();
        let pending = self.as_mut().rust_mut().pending_navigation.take();
        if let Some(uri) = pending {
            self.start_listing(uri);
            return -1;
        }
        cursor
    }
    /// Apply the remembered view state for `uri`, or its nearest ancestor's (REQ-VIEW-002).
    ///
    /// Called before the first batch arrives so the listing is drawn in the right mode and
    /// sort from the start, rather than being re-sorted after it appears.
    fn apply_remembered_view(mut self: Pin<&mut Self>, uri: &Uri) {
        let path = String::from_utf8_lossy(uri.local_bytes()).into_owned();
        let home = std::env::var("HOME").unwrap_or_default();
        let important = !home.is_empty() && (path == home || path.starts_with(&format!("{home}/")));
        let key = hics_fm_core::FolderKey { path: &path, important };
        let state = crate::view_store::store(|store| store.resolve(&key));
        self.as_mut().rust_mut().sort_field = state.sort_field;
        self.as_mut().rust_mut().sort_descending = state.sort_descending;
        self.as_mut().rust_mut().show_hidden = state.show_hidden;
        self.as_mut().set_show_hidden(state.show_hidden);
        self.as_mut().set_sort_descending(state.sort_descending);
    }

    /// Record the current view state for the folder being shown (REQ-VIEW-001/006).
    ///
    /// The write is debounced by the caller; this only updates the in-memory store.
    /// Rebuild the tree root from the current listing, keeping the open set.
    pub fn tree_reset(&self) {
        let state = self.rust();
        let Some(root) = state.uri.clone() else { return };
        // The tree follows the visible projection, so hidden entries and filtered-out rows
        // do not appear in it either.
        let children = state
            .visible
            .iter()
            .filter_map(|source| state.entries.get(*source))
            .map(|entry| {
                (
                    entry.id,
                    entry.name.display_one_line().into_owned(),
                    entry.kind == EntryKind::Directory,
                )
            })
            .collect();
        let mut fresh = hics_fm_core::TreeState::new(root.clone(), children);
        let expanded = tree_state(state).expanded_uris();
        fresh.restore_expanded(&expanded);
        let _ = state.tree.set(std::sync::Mutex::new(fresh));
    }

    /// Open a directory row in the tree; `true` means its listing has to be fetched.
    pub fn tree_expand(&self, path: &QString) -> bool {
        let Ok(uri) = Uri::parse(&path.to_string()) else { return false };
        tree_state(self.rust()).begin_expand(&uri)
    }

    /// Close a directory row in the tree.
    pub fn tree_collapse(&self, path: &QString) {
        if let Ok(uri) = Uri::parse(&path.to_string()) {
            tree_state(self.rust()).collapse(&uri);
        }
    }

    /// Deliver a directory's children; `failed` stops the loading indicator.
    pub fn tree_set_children(&self, path: &QString, names_json: &QString, failed: bool) {
        let Ok(uri) = Uri::parse(&path.to_string()) else { return };
        let mut state = tree_state(self.rust());
        if failed {
            state.set_failed(&uri);
            return;
        }
        let names: Vec<String> = serde_json::from_str(&names_json.to_string()).unwrap_or_default();
        let children = names
            .into_iter()
            .enumerate()
            .map(|(index, name)| {
                let directory = uri_child_is_directory(&uri, &name, self.rust());
                (hics_fm_core::EntryId(u64::try_from(index).unwrap_or(0)), name, directory)
            })
            .collect();
        state.set_children(&uri, children);
    }

    /// The flattened tree as a JSON array of rows.
    pub fn tree_rows_json(&self) -> QString {
        let Some(root) = self.rust().uri.clone() else { return QString::from("[]") };
        let state = tree_state(self.rust());
        let rows: Vec<serde_json::Value> = state
            .rows(&root)
            .into_iter()
            .map(|row| {
                serde_json::json!({
                    "name": row.name,
                    "depth": row.depth,
                    "directory": row.directory,
                    "expanded": row.expanded,
                    "loading": row.loading,
                    "empty": row.empty,
                    "uri": child_uri_str(&row.parent, &row.name),
                })
            })
            .collect();
        QString::from(&serde_json::Value::Array(rows).to_string())
    }

    /// The open folders as paths relative to the tree root.
    pub fn tree_expanded_paths_json(&self) -> QString {
        let Some(root) = self.rust().uri.clone() else { return QString::from("[]") };
        let state = tree_state(self.rust());
        let paths = serde_json::to_value(state.expanded_paths(&root)).unwrap_or_default();
        QString::from(&paths.to_string())
    }

    /// The current folder's remembered column widths as a JSON array.
    pub fn column_widths_json(&self) -> QString {
        let Some(uri) = self.rust().uri.as_ref() else { return QString::default() };
        let path = String::from_utf8_lossy(uri.local_bytes()).into_owned();
        let home = std::env::var("HOME").unwrap_or_default();
        let important = !home.is_empty() && (path == home || path.starts_with(&format!("{home}/")));
        let key = hics_fm_core::FolderKey { path: &path, important };
        let widths = crate::view_store::store(|store| store.resolve(&key).column_widths);
        let text = widths.iter().map(u16::to_string).collect::<Vec<_>>().join(",");
        QString::from(&format!("[{text}]"))
    }

    /// Remember the column widths for the current folder.
    pub fn set_column_widths(&self, widths_json: &QString) {
        let text = widths_json.to_string();
        let parsed: Vec<u16> = serde_json::from_str::<Vec<u16>>(&text).unwrap_or_default();
        let mut widths = [0u16; hics_fm_core::COLUMN_COUNT];
        for (slot, value) in widths.iter_mut().zip(parsed) {
            *slot = value;
        }
        let Some(uri) = self.rust().uri.clone() else { return };
        let path = String::from_utf8_lossy(uri.local_bytes()).into_owned();
        let home = std::env::var("HOME").unwrap_or_default();
        let important = !home.is_empty() && (path == home || path.starts_with(&format!("{home}/")));
        let key = hics_fm_core::FolderKey { path: &path, important };
        let state = hics_fm_core::ViewState {
            sort_field: self.rust().sort_field,
            sort_descending: self.rust().sort_descending,
            show_hidden: self.rust().show_hidden,
            column_widths: widths,
            ..hics_fm_core::ViewState::default()
        };
        let changed = crate::view_store::store(|store| store.remember_if_changed(&key, &state));
        if changed {
            crate::view_store::request_save();
        }
    }

    /// Auto-fit one column: the widest visible cell at a nominal glyph advance.
    ///
    /// The exact width comes from the font in QML; this returns a pixel estimate from the
    /// longest string, which is what the header can compute without measuring every row.
    pub fn auto_fit_column(&self, index: i32) -> i32 {
        let widest = self
            .rust()
            .visible
            .iter()
            .filter_map(|source| self.rust().entries.get(*source))
            .map(|entry| {
                let name = entry.name.display_one_line().into_owned();
                match index {
                    // Size and date are short and fixed by the format; the name is the
                    // column that actually grows with its content.
                    0 => name.chars().count(),
                    // A size cell is at most "999,99 МиБ": a dozen glyphs.
                    1 => 12,
                    _ => 12,
                }
            })
            .max()
            .unwrap_or(0);
        // Roughly eight pixels per glyph plus the header arrow and padding.
        i32::from(hics_fm_core::auto_fit_width(widest as f64 * 8.0, 32.0))
    }

    /// Set the global view default that every untouched folder follows (REQ-VIEW-003).
    ///
    /// Folders that chose their own value keep it; the caller re-opens a folder to see the
    /// new default take effect.
    pub fn set_global_view(&self, mode: i32, zoom: u16, show_hidden: bool) {
        let global = hics_fm_core::ViewState {
            mode: match mode {
                1 => hics_fm_core::ViewMode::Details,
                2 => hics_fm_core::ViewMode::Tree,
                _ => hics_fm_core::ViewMode::Icons,
            },
            zoom,
            show_hidden,
            ..hics_fm_core::ViewState::default()
        };
        crate::view_store::store(|store| store.set_global(&global));
        crate::view_store::request_save();
    }

    fn remember_view(self: Pin<&mut Self>) {
        let Some(uri) = self.rust().uri.clone() else { return };
        let path = String::from_utf8_lossy(uri.local_bytes()).into_owned();
        let home = std::env::var("HOME").unwrap_or_default();
        let important = !home.is_empty() && (path == home || path.starts_with(&format!("{home}/")));
        let key = hics_fm_core::FolderKey { path: &path, important };
        let state = hics_fm_core::ViewState {
            sort_field: self.rust().sort_field,
            sort_descending: self.rust().sort_descending,
            show_hidden: self.rust().show_hidden,
            ..hics_fm_core::ViewState::default()
        };
        let changed = crate::view_store::store(|store| store.remember_if_changed(&key, &state));
        if changed {
            crate::view_store::request_save();
        }
    }

    fn start_listing(mut self: Pin<&mut Self>, uri: Uri) {
        self.as_mut().apply_remembered_view(&uri);
        if self.rust().pending_created.as_ref().is_some_and(|(parent, _, _)| parent != &uri) {
            self.as_mut().rust_mut().pending_created = None;
        }
        self.as_mut().clear_type_ahead();
        if self.rust().projecting {
            self.as_mut().rust_mut().pending_navigation = Some(uri);
            return;
        }
        let Some(runtime) = crate::RUNTIME.get() else {
            self.set_error(message(codes::RUNTIME_UNAVAILABLE, &[]));
            return;
        };
        self.rust().sort_cancellation.cancel();
        self.as_mut().set_sorting(false);
        self.rust().cancellation.cancel();
        let Some(generation) = self.rust().generation.checked_add(1) else {
            self.set_error(internal_state("directory_generation_exhausted"));
            return;
        };
        self.as_mut().rust_mut().history.visit(uri.clone());
        let can_back = self.rust().history.can_back();
        let can_forward = self.rust().history.can_forward();
        self.as_mut().set_can_back(can_back);
        self.as_mut().set_can_forward(can_forward);
        let context = OpContext::new(DirGeneration(generation));
        self.as_mut().rust_mut().cancellation = context.cancellation.clone();
        self.as_mut().rust_mut().generation = generation;
        self.rust().refresh_cancellation.cancel();
        self.as_mut().rust_mut().refresh_pending = false;
        self.as_mut().set_refreshing(false);
        self.as_mut().rust_mut().entry_serial = 0;
        self.as_mut().rust_mut().uri = Some(uri.clone());
        self.as_mut().rust_mut().entries = Arc::new(Vec::new());
        self.as_mut().rust_mut().visible.clear();
        self.as_mut().rust_mut().selection.clear();
        self.as_mut().rust_mut().row_by_id.clear();
        self.as_mut().set_selected_count(0);
        self.as_mut().clear_rows();
        self.as_mut().set_busy(true);
        self.as_mut().set_location(QString::from(location_text(&uri)));
        self.as_mut().set_error(QString::default());
        self.as_mut().start_watching(uri.clone());
        let qt_thread = self.qt_thread();
        let descending = self.rust().sort_descending;
        let field = decode_sort_field(self.rust().sort_field).unwrap_or_default();
        let sort = EntrySort { field, descending, directories_first: !self.rust().mix_directories };
        runtime.spawn(async move {
            let result = collect(&uri, context, sort, false).await;
            match result {
                Ok(entries) => {
                    let mut iter = entries.into_iter();
                    loop {
                        let batch: Vec<_> = iter.by_ref().take(1024).collect();
                        if batch.is_empty() {
                            break;
                        }
                        let rows = match batch
                            .iter()
                            .map(|entry| make_row(&uri, entry))
                            .collect::<Result<Vec<_>, _>>()
                        {
                            Ok(rows) => rows,
                            Err(_) => return,
                        };
                        let (ack, received) = tokio::sync::oneshot::channel();
                        if qt_thread
                            .queue(move |mut model| {
                                if model.rust().generation == generation {
                                    let offset = model.rust().entries.len();
                                    let serial = batch
                                        .iter()
                                        .map(|entry| entry.id.0)
                                        .max()
                                        .unwrap_or(0)
                                        .max(model.rust().entry_serial);
                                    model.as_mut().rust_mut().entry_serial = serial;
                                    let mut projected = Vec::new();
                                    for ((index, entry), row) in batch.iter().enumerate().zip(rows)
                                    {
                                        if !model.rust().show_hidden && entry.name.is_hidden() {
                                            continue;
                                        }
                                        if let Ok(position) =
                                            i32::try_from(model.rust().visible.len())
                                        {
                                            model
                                                .as_mut()
                                                .rust_mut()
                                                .row_by_id
                                                .insert(entry.id, position);
                                            model.as_mut().rust_mut().visible.push(offset + index);
                                            projected.push(row);
                                        }
                                    }
                                    if let Some(entries) =
                                        Arc::get_mut(&mut model.as_mut().rust_mut().entries)
                                    {
                                        entries.extend(batch);
                                        model.as_mut().append_rows(&projected);
                                    } else {
                                        model
                                            .as_mut()
                                            .set_error(internal_state("directory_snapshot_shared"));
                                        model.as_mut().set_busy(false);
                                    }
                                }
                                let _ = ack.send(());
                            })
                            .is_err()
                        {
                            return;
                        }
                        if received.await.is_err() {
                            return;
                        }
                    }
                    let _ = qt_thread.queue(move |mut model| {
                        if model.rust().generation == generation {
                            model.as_mut().set_busy(false);
                            if model.rust().generation != generation {
                                return;
                            }
                            if let Some((_, name, _)) = model
                                .as_mut()
                                .rust_mut()
                                .pending_created
                                .take_if(|(_, _, after)| generation > *after)
                            {
                                let row = model
                                    .rust()
                                    .visible
                                    .iter()
                                    .position(|&index| model.rust().entries[index].name == name)
                                    .and_then(|row| i32::try_from(row).ok());
                                if let Some(row) = row {
                                    model.as_mut().select_row(row, 0);
                                    if model.rust().generation == generation {
                                        model.as_mut().directory_created(row);
                                    }
                                }
                            }
                        }
                    });
                },
                Err(error) => {
                    let message = error.to_string();
                    let _ = qt_thread.queue(move |mut model| {
                        if model.rust().generation == generation {
                            model.as_mut().set_error(QString::from(&message));
                            model.as_mut().set_busy(false);
                        }
                    });
                },
            }
        });
    }
}

async fn collect(
    uri: &Uri,
    context: OpContext,
    sort: EntrySort,
    refresh: bool,
) -> Result<Vec<DirEntry>, VfsError> {
    let mut options = ListOptions::default();
    options.include_hidden = true;
    // Size and modification-time columns need the metadata for every entry, not only when
    // sorting by one of those fields.
    options.stat_all = true;
    options.stat_sync = if refresh { StatSync::Refresh } else { StatSync::Cached };
    let mut stream = LocalBackend.list(uri, options, context)?;
    let mut entries = Vec::new();
    let mut complete = false;
    while let Some(batch) = stream.next().await {
        let batch = batch?;
        complete |= batch.complete;
        entries.extend(batch.entries);
    }
    stream.close().await.map_err(|error| VfsError::InvalidInput(error.to_string()))?;
    if !complete {
        return Err(VfsError::Cancelled);
    }
    tokio::task::spawn_blocking(move || {
        entries.sort_by(|a, b| compare_entries(sort, a, b));
        entries
    })
    .await
    .map_err(|error| VfsError::InvalidInput(error.to_string()))
}

pub(crate) fn engine_ready(engine: &cxx_qt_lib::QQmlApplicationEngine) -> bool {
    qobject::roots_ready(engine)
}
pub(crate) fn smoke(
    engine: Pin<&mut cxx_qt_lib::QQmlApplicationEngine>,
    output: &QString,
    expected: i32,
) -> i32 {
    qobject::run_gui_test(engine, output, expected)
}

pub(crate) fn load(engine: Pin<&mut cxx_qt_lib::QQmlApplicationEngine>) {
    qobject::load_ui(engine);
}

/// Ask Qt for the desktop OpenGL profile used by the SDF membrane probe.
pub(crate) fn prepare_blob_probe_graphics() {
    qobject::prepare_blob_probe_graphics();
}

/// Convert a local `file://` URI to a filesystem path without losing raw bytes.
fn local_path_of(uri: &Uri) -> Option<std::path::PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let bytes = uri.local_bytes();
    if bytes.is_empty() {
        return None;
    }
    Some(std::path::PathBuf::from(std::ffi::OsString::from_vec(bytes.to_vec())))
}

/// Guarded permanent deletion of one entry from an already listed directory.
///
/// The parent directory is pinned first and the leaf is unlinked through that descriptor,
/// never through the pathname from the old listing: a parent renamed, replaced or swapped
/// for a symlink after the listing cannot redirect the deletion. The leaf itself is pinned
/// with `O_PATH|O_NOFOLLOW` so a symlink is removed as a link and its referent is untouched,
/// and the entry type is re-observed so a file name reused by a directory is refused
/// instead of being unlinked.
fn remove_entry_by_path(uri: &Uri) -> Result<(), VfsError> {
    let bytes = uri.local_bytes();
    let Some(at) = bytes.iter().rposition(|byte| *byte == b'/') else {
        return Err(VfsError::InvalidInput("permanent delete requires an absolute path".into()));
    };
    let parent = if at == 0 {
        std::path::Path::new("/")
    } else {
        std::path::Path::new(std::ffi::OsStr::from_bytes(&bytes[..at]))
    };
    let name = &bytes[at + 1..];
    if name.is_empty() || name == b"." || name == b".." {
        return Err(VfsError::InvalidInput("permanent delete requires a child name".into()));
    }
    let name = std::ffi::CString::new(name.to_vec())
        .map_err(|error| VfsError::InvalidInput(error.to_string()))?;
    delete_entry_in(parent, &name).map_err(|error| VfsError::from_io(error, uri))
}

/// Whether a statx mode describes a directory.
fn is_directory(mode: u16) -> bool {
    u32::from(mode) & libc::S_IFMT == libc::S_IFDIR
}

/// Open `parent` and delete its `name` child through descriptors.
fn delete_entry_in(parent: &Path, name: &std::ffi::CStr) -> std::io::Result<()> {
    use std::os::fd::{AsRawFd, FromRawFd};
    // A directory descriptor has no protected_regular rules; opening it as read-only is
    // enough because the child is opened relative to it.
    let directory = std::fs::File::open(parent)?;
    // SAFETY: live owned directory descriptor and a NUL-terminated single component. The
    // returned descriptor is owned by `leaf` exactly once.
    let leaf_fd = unsafe {
        libc::openat(
            directory.as_raw_fd(),
            name.as_ptr(),
            libc::O_PATH | libc::O_NOFOLLOW | libc::O_CLOEXEC,
        )
    };
    if leaf_fd < 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: openat returned a fresh owned descriptor.
    let leaf = unsafe { std::fs::File::from_raw_fd(leaf_fd) };
    let mut observed = std::mem::MaybeUninit::<libc::statx>::uninit();
    // SAFETY: live leaf descriptor and an uninitialized output written on success only.
    let status = unsafe {
        libc::statx(
            leaf.as_raw_fd(),
            c"".as_ptr(),
            libc::AT_EMPTY_PATH | libc::AT_SYMLINK_NOFOLLOW,
            libc::STATX_TYPE,
            observed.as_mut_ptr(),
        )
    };
    if status != 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: successful statx initialized the structure.
    let observed = unsafe { observed.assume_init() };
    if is_directory(observed.stx_mode) {
        // Files and links only here: a directory must never be removed by this path.
        return Err(std::io::Error::from_raw_os_error(libc::EISDIR));
    }
    drop(leaf);
    // SAFETY: live owned directory descriptor and a NUL-terminated component; without
    // AT_REMOVEDIR the call removes the entry itself and never follows it.
    let status = unsafe { libc::unlinkat(directory.as_raw_fd(), name.as_ptr(), 0) };
    if status == 0 { Ok(()) } else { Err(std::io::Error::last_os_error()) }
}

/// Human-readable reason for a failed move (REQ-OPS-041/043).
fn describe_move_error(error: &VfsError) -> QString {
    match error {
        VfsError::Unsupported { op, .. } if *op == "move directory across filesystems" => {
            message(codes::MOVE_DIRECTORY_ACROSS_FILESYSTEMS, &[])
        },
        VfsError::Published { source, .. } => message(codes::MOVE_PARTIAL, &[&source.to_string()]),
        VfsError::InvalidInput(_) => message(codes::MOVE_REFUSED, &[error_message(error)]),
        other => describe_trash_error(other),
    }
}

/// Localized reason for a failed trash attempt (REQ-OPS-063, REQ-I18N-002).
///
/// The backend returns a structured error; the sentence is chosen by code and translated
/// in the Qt catalog, so no display text lives in Rust.
fn describe_trash_error(error: &VfsError) -> QString {
    match error {
        VfsError::PermissionDenied { .. } => message(codes::TRASH_PERMISSION, &[]),
        VfsError::NotFound { .. } => message(codes::TRASH_MISSING, &[]),
        VfsError::InvalidInput(_) => message(codes::TRASH_REFUSED, &[error_message(error)]),
        VfsError::Io { source, .. } => match source.raw_os_error() {
            Some(libc::EROFS) => message(codes::TRASH_READ_ONLY, &[]),
            Some(libc::EBUSY) => message(codes::TRASH_BUSY, &[]),
            Some(libc::EACCES) => message(codes::TRASH_NO_ACCESS, &[]),
            Some(libc::EXDEV) => message(codes::TRASH_OTHER_FILESYSTEM, &[]),
            _ => message(codes::TRASH_REFUSED, &[&source.to_string()]),
        },
        other => message(codes::TRASH_REFUSED, &[&other.to_string()]),
    }
}

/// The backend's own detail for an error, used as a parameter, never as UI text.
fn error_message(error: &VfsError) -> &str {
    match error {
        VfsError::InvalidInput(message) => message,
        VfsError::Unsupported { op, .. } => op,
        // Other variants carry no message of their own; they are described by code.
        _ => "",
    }
}

fn child_uri(uri: &Uri, name: &EntryName) -> Result<Uri, hics_fm_core::UriError> {
    let mut path = uri.local_bytes().to_vec();
    if !path.ends_with(b"/") {
        path.push(b'/');
    }
    path.extend_from_slice(name.as_bytes());
    Uri::from_absolute_bytes(&path)
}

/// Access the tree state kept alongside the model's Rust state.
///
/// The state is per model instance so two panels opening different trees do not share
/// expansion.
fn tree_state(state: &FolderModelRust) -> std::sync::MutexGuard<'_, hics_fm_core::TreeState> {
    let cell = state.tree.get_or_init(|| {
        let root = state.uri.clone();
        let children = root
            .as_ref()
            .map(|_uri| {
                state
                    .visible
                    .iter()
                    .filter_map(|source| state.entries.get(*source))
                    .map(|entry| {
                        (
                            entry.id,
                            entry.name.display_one_line().into_owned(),
                            entry.kind == EntryKind::Directory,
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        std::sync::Mutex::new(match root {
            Some(uri) => hics_fm_core::TreeState::new(uri, children),
            None => hics_fm_core::TreeState::default(),
        })
    });
    cell.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A child's URI as text, for the tree's JSON.
fn child_uri_str(parent: &Uri, name: &str) -> String {
    let mut path = parent.local_bytes().to_vec();
    if !path.ends_with(b"/") {
        path.push(b'/');
    }
    path.extend_from_slice(name.as_bytes());
    Uri::from_absolute_bytes(&path).map(|uri| uri.as_str().to_owned()).unwrap_or_default()
}

/// Whether a child name is a directory, judged from the listing that produced it.
fn uri_child_is_directory(parent: &Uri, name: &str, state: &FolderModelRust) -> bool {
    if state.uri.as_ref() != Some(parent) {
        // A deeper level: the name came from a listing the model does not hold, so the
        // caller's own listing is authoritative and this says "not known to be a folder".
        return false;
    }
    state
        .entries
        .iter()
        .find(|entry| entry.name.display_one_line() == name)
        .is_some_and(|entry| entry.kind == EntryKind::Directory)
}

fn make_row(uri: &Uri, entry: &DirEntry) -> Result<qobject::UiRow, hics_fm_core::UriError> {
    // REQ-I18N-025: a displayed name is isolated (FSI…PDI) so its digits cannot jump
    // against a right-to-left layout. The `uri` stays raw: it is the identity used for
    // every operation, and isolation characters must never reach it (REQ-I18N-028).
    let display = entry.name.display_one_line();
    // REQ-META-026: the name answers for the common case; only a file without a name-based
    // type is opened and read, and only its first eight kilobytes.
    let mime = hics_fm_core::mime_by_name(&display).unwrap_or_else(|| {
        if entry.kind != EntryKind::File {
            return String::new();
        }
        let mut bytes = uri.local_bytes().to_vec();
        if !bytes.ends_with(b"/") {
            bytes.push(b'/');
        }
        bytes.extend_from_slice(entry.name.as_bytes());
        use std::os::unix::ffi::OsStringExt;
        let path = std::path::PathBuf::from(std::ffi::OsString::from_vec(bytes));
        hics_fm_core::mime_for_path(&path)
    });
    Ok(qobject::UiRow {
        name: hics_fm_core::isolate_name(&display),
        uri: child_uri(uri, &entry.name)?.to_string(),
        directory: entry.kind == EntryKind::Directory,
        id: entry.id.0,
        // A directory has no meaningful size of its own; -1 lets the view show a dash
        // instead of a misleading zero.
        size: match (entry.size, entry.kind) {
            (Some(size), EntryKind::File) => i64::try_from(size).unwrap_or(-1),
            _ => -1,
        },
        modified: entry.modified.map_or(0, |time| time.sec),
        name_hex: hics_fm_core::malformed_name(entry.name.as_bytes())
            .map(|malformed| malformed.hex)
            .unwrap_or_default(),
        // REQ-META-025: the type comes from the shared database by name, with no syscall.
        mime: mime.clone(),
        // REQ-META-027: the icon follows the type, so an image never shows a document glyph.
        icon: match entry.kind {
            EntryKind::Directory => "folder",
            EntryKind::Symlink => "link",
            EntryKind::Special => "settings_input_component",
            _ => hics_fm_core::symbol_for(&mime, false),
        }
        .to_owned(),
        // REQ-META-002: the type column names symlinks and special files as what they
        // are, rather than folding them into "File".
        kind_id: match entry.kind {
            EntryKind::Directory => hics_fm_core::EntryType::Directory,
            EntryKind::File => hics_fm_core::EntryType::File,
            EntryKind::Symlink => hics_fm_core::EntryType::Symlink,
            EntryKind::Special => hics_fm_core::EntryType::Special,
            _ => hics_fm_core::EntryType::Unknown,
        }
        .id()
        .to_owned(),
        // REQ-META-013: a file with another name somewhere is flagged, because deleting
        // this one does not delete the data.
        link_badge: hics_fm_core::link_badge(entry.nlink, entry.kind == EntryKind::Directory)
            .unwrap_or_default(),
        // REQ-META-004: how much the file really occupies, which differs from its logical
        // size for a sparse file. -1 means the backend did not report it.
        allocated: match (entry.allocated, entry.kind) {
            (Some(bytes), EntryKind::File) => i64::try_from(bytes).unwrap_or(-1),
            _ => -1,
        },
    })
}

fn decode_sort_field(field: i32) -> Option<SortField> {
    match field {
        0 => Some(SortField::Name),
        1 => Some(SortField::Size),
        2 => Some(SortField::Modified),
        _ => None,
    }
}
fn compare_entries(sort: EntrySort, left: &DirEntry, right: &DirEntry) -> std::cmp::Ordering {
    fn key(entry: &DirEntry) -> SortEntry<'_> {
        SortEntry {
            name: entry.name.as_bytes(),
            directory: entry.kind == EntryKind::Directory,
            size: entry.size,
            modified: entry.modified.map(|time| (time.sec, time.nsec)),
            id: entry.id,
        }
    }
    sort.compare(key(left), key(right))
}
fn sort_indices(entries: &[DirEntry], visible: &mut [usize], sort: EntrySort) {
    visible.sort_by(|a, b| compare_entries(sort, &entries[*a], &entries[*b]));
}
async fn enrich_sort_metadata(
    entries: Arc<Vec<DirEntry>>,
    uri: Option<Uri>,
    field: SortField,
    context: OpContext,
) -> Result<Arc<Vec<DirEntry>>, VfsError> {
    if field == SortField::Name {
        return Ok(entries);
    }
    let uri = uri.ok_or_else(|| VfsError::InvalidInput("No directory to sort".into()))?;
    let mut entries = tokio::task::spawn_blocking(move || entries.as_ref().clone())
        .await
        .map_err(|error| VfsError::InvalidInput(error.to_string()))?;
    let mut start = 0;
    while start < entries.len() {
        context.check()?;
        let end = (start + 1024).min(entries.len());
        let mut indices = Vec::new();
        let mut targets = Vec::new();
        for (index, entry) in entries.iter().enumerate().take(end).skip(start) {
            if (field == SortField::Size && entry.size.is_some())
                || (field == SortField::Modified && entry.modified.is_some())
            {
                continue;
            }
            let mut bytes = uri.local_bytes().to_vec();
            if !bytes.ends_with(b"/") {
                bytes.push(b'/');
            }
            bytes.extend(entry.name.as_bytes());
            targets.push(
                Uri::from_absolute_bytes(&bytes)
                    .map_err(|error| VfsError::InvalidInput(error.to_string()))?,
            );
            indices.push(index);
        }
        let metadata = stat_batch(
            Arc::new(LocalBackend),
            targets,
            Follow::NoFollow,
            StatSync::Cached,
            context.child(),
            std::num::NonZeroUsize::new(8)
                .ok_or_else(|| VfsError::InvalidInput("invalid metadata concurrency".into()))?,
        )
        .await?;
        for (index, metadata) in indices.into_iter().zip(metadata) {
            entries[index].size = metadata.size;
            entries[index].modified = metadata.mtime;
        }
        start = end;
    }
    context.check()?;
    Ok(Arc::new(entries))
}

// A reusable address must never substitute bytes or put control characters into a
// single-line editor. Human-readable UTF-8 paths stay paths; other paths use URI escapes.
fn location_text(uri: &Uri) -> &str {
    std::str::from_utf8(uri.local_bytes())
        .ok()
        .filter(|path| !hics_fm_core::needs_text_escaping(path))
        .unwrap_or(uri.as_str())
}

#[cfg(test)]
mod location_tests {
    use super::*;
    #[test]
    fn reusable_locations_preserve_raw_bytes_and_escape_controls()
    -> Result<(), Box<dyn std::error::Error>> {
        for path in [b"/folder-\xff\n".as_slice(), b"/line\nbreak", b"/tab\tname"] {
            let uri = Uri::from_absolute_bytes(path)?;
            assert_eq!(location_text(&uri), uri.as_str());
            assert_eq!(Uri::parse(location_text(&uri))?.local_bytes(), path);
            assert!(!location_text(&uri).chars().any(char::is_control));
        }
        let normal = Uri::from_absolute_bytes("/Новая папка/100%".as_bytes())?;
        assert_eq!(location_text(&normal), "/Новая папка/100%");
        Ok(())
    }
}

/// Stable message codes reported to the Qt layer.
///
/// The Rust side never carries display text (REQ-I18N-002): a code plus positional
/// parameters goes to `hics_message`, which produces the localized sentence from the
/// catalog context `Hics::Files::Errors`.
pub(crate) mod codes {
    pub(crate) const INVALID_BYTE_NAME: &str = "invalid_byte_name";
    pub(crate) const MISSING_SOURCE_IDENTITY: &str = "missing_source_identity";
    pub(crate) const BIDI_CONTROLS_IN_NAME: &str = "bidi_controls_in_name";
    pub(crate) const RUNTIME_UNAVAILABLE: &str = "runtime_unavailable";
    pub(crate) const HOME_NOT_ABSOLUTE: &str = "home_not_absolute";
    pub(crate) const NOTHING_TO_TRASH: &str = "nothing_to_trash";
    pub(crate) const NOTHING_TO_MOVE: &str = "nothing_to_move";
    pub(crate) const INVALID_DESTINATION: &str = "invalid_destination";
    pub(crate) const SEARCH_TEXT_TOO_LONG: &str = "search_text_too_long";
    pub(crate) const DIRECTORY_BUSY: &str = "directory_busy";
    pub(crate) const FOLDER_MOVED_OUT: &str = "folder_moved_out";
    pub(crate) const DESTINATION_EXISTS: &str = "destination_exists";
    pub(crate) const TRASH_REFUSED: &str = "trash_refused";
    pub(crate) const OPERATION_CANCELLED: &str = "operation_cancelled";
    pub(crate) const MOVE_DIRECTORY_ACROSS_FILESYSTEMS: &str = "move_directory_across_filesystems";
    pub(crate) const TRASH_PERMISSION: &str = "trash_permission";
    pub(crate) const TRASH_MISSING: &str = "trash_missing";
    pub(crate) const TRASH_READ_ONLY: &str = "trash_read_only";
    pub(crate) const TRASH_BUSY: &str = "trash_busy";
    pub(crate) const TRASH_NO_ACCESS: &str = "trash_no_access";
    pub(crate) const TRASH_OTHER_FILESYSTEM: &str = "trash_other_filesystem";
    pub(crate) const MOVE_PARTIAL: &str = "move_partial";
    pub(crate) const MOVE_REFUSED: &str = "move_refused";
    pub(crate) const INTERNAL_STATE: &str = "internal_state";
}

/// Localized text for a message code, with optional positional parameters.
pub(crate) fn message(code: &str, arguments: &[&str]) -> QString {
    let joined = arguments.join("\u{1f}");
    qobject::hics_message(&QString::from(code), &QString::from(&joined))
}

/// Localized text for an internal diagnostic, shown after a generic sentence.
pub(crate) fn internal_state(key: &str) -> QString {
    message(codes::INTERNAL_STATE, &[key])
}

/// Move a directory tree to another filesystem by copying it wholesale, then removing the
/// source (REQ-OPS-041).
///
/// The tree executor in `hics-fm-ops` already enumerates the source, copies every entry
/// with durable receipts, preserves directory metadata post-order and stops on a changed
/// source. Reusing it means a directory move inherits the copy path's safety instead of
/// growing a second, weaker traversal.
///
/// The source is removed **only** after the executor reports every step kept. A failed or
/// cancelled tree copy leaves the destination partial and the source complete, which is
/// reported as an explicit failure, never as "nothing happened".
async fn move_directory_across_filesystems(
    source: &Uri,
    target: &Uri,
    generation: DirGeneration,
) -> Result<(), String> {
    use hics_fm_vfs::{Follow, StatSync};
    let backend = hics_fm_backend_local::LocalBackend;
    let context = OpContext::new(generation);
    let observed = backend
        .stat(source, Follow::NoFollow, StatSync::Refresh, context.child())
        .await
        .map_err(|error| error.to_string())?;
    let identity =
        observed.local_identity.ok_or_else(|| "no identity for the source".to_owned())?;
    let plan = hics_fm_ops::plan_tree_ref(
        &backend,
        source.clone(),
        identity,
        hics_fm_ops::TreeLimits::default(),
        context.child(),
    )
    .await
    .map_err(|error| error.to_string())?;

    // The destination's parent directory, derived from its bytes (no `Uri::parent`).
    let target_bytes = target.local_bytes();
    let split = target_bytes
        .iter()
        .rposition(|byte| *byte == b'/')
        .filter(|at| *at > 0)
        .ok_or_else(|| "the destination names no parent".to_owned())?;
    let target_parent =
        Uri::from_absolute_bytes(&target_bytes[..split]).map_err(|error| error.to_string())?;
    let parent_identity = backend
        .stat(&target_parent, Follow::NoFollow, StatSync::Refresh, context.child())
        .await
        .map_err(|error| error.to_string())?
        .local_identity
        .ok_or_else(|| "no identity for the destination parent".to_owned())?;

    // REQ-OPS-027: check free space *before* copying anything, so a move that cannot fit
    // fails with numbers instead of dying halfway through. An unknown space reading is an
    // error the caller reports, never a silent "assume it fits".
    let space = backend
        .filesystem_space(&target_parent, context.child())
        .await
        .map_err(|error| format!("cannot read free space at the destination: {error}"))?;
    if space.read_only {
        return Err("the destination filesystem is read-only".to_owned());
    }
    let required = required_bytes(&plan, space.allocation_unit)
        .ok_or_else(|| "cannot estimate the size of the source tree".to_owned())?;
    if required > space.available_bytes {
        return Err(format!(
            "not enough space at the destination: {required} bytes needed, {} available",
            space.available_bytes
        ));
    }

    let engine = crate::operations::engine().await.map_err(|error| error.to_string())?;
    let receipts = engine
        .copy_tree(
            &plan,
            target.clone(),
            parent_identity,
            hics_fm_vfs::CopyFileOptions::private_data(),
            context.child(),
        )
        .await
        .map_err(|error| error.to_string())?;
    // Every planned step must have a kept receipt; anything less is a partial copy and the
    // source stays untouched.
    if receipts.len() != plan.steps.len() {
        return Err("the directory copy did not complete; the source was left in place".to_owned());
    }
    // Only now is the source removed, and it must go bottom-up: the executor copied the
    // tree but deleted nothing. `remove_dir_all` walks the tree itself and refuses to
    // follow a symlink, so a link inside the source is unlinked rather than followed.
    let source_path =
        local_path_of(source).ok_or_else(|| "the source is not a local path".to_owned())?;
    // Re-check the source is still the directory that was planned: a swap after the copy
    // must not delete whatever replaced it.
    let still_directory = std::fs::symlink_metadata(&source_path)
        .is_ok_and(|meta| meta.is_dir() && !meta.file_type().is_symlink());
    if !still_directory {
        return Err("the source changed during the copy; it was left in place".to_owned());
    }
    std::fs::remove_dir_all(&source_path)
        .map_err(|error| format!("the copy completed but the source could not be removed: {error}"))
}

/// Bytes the planned tree will occupy at the destination, rounded up to whole allocation
/// units (REQ-OPS-027).
///
/// Directories and symlinks take a unit each in the worst case; a regular file takes its
/// size rounded to the unit. `None` means the estimate is unknown — a file whose size the
/// planner could not read — and the caller must refuse rather than guess.
fn required_bytes(plan: &hics_fm_ops::TreePlan, allocation_unit: u64) -> Option<u128> {
    let units =
        plan.entries.iter().map(|node| (node.entry.kind, node.entry.size)).collect::<Vec<_>>();
    required_units(&units, allocation_unit)
}

/// The estimator's arithmetic, separated so it can be tested without building a plan.
///
/// `entries` pairs each planned item's kind with its logical size.
fn required_units(
    entries: &[(hics_fm_vfs::EntryKind, Option<u64>)],
    allocation_unit: u64,
) -> Option<u128> {
    if allocation_unit == 0 {
        return None;
    }
    let unit = u128::from(allocation_unit);
    entries.iter().try_fold(0_u128, |sum, (kind, size)| {
        let bytes = match kind {
            hics_fm_vfs::EntryKind::File => {
                let size = u128::from((*size)?);
                size.div_ceil(unit) * unit
            },
            // A directory or a symlink needs at least one unit for its own entry.
            _ => unit,
        };
        sum.checked_add(bytes)
    })
}

#[cfg(test)]
mod space_tests {
    use super::*;

    #[test]
    fn the_estimate_rounds_each_file_up_to_a_whole_allocation_unit() {
        use hics_fm_vfs::EntryKind::{Directory, File, Symlink};
        // 4096-byte units: 1 byte -> one unit, 4097 bytes -> two units, and a directory
        // and a symlink take one unit each for their own entry: 1+2+1+1 = 5 units.
        let entries = [(File, Some(1)), (File, Some(4097)), (Directory, None), (Symlink, None)];
        assert_eq!(required_units(&entries, 4096), Some(5 * 4096));
    }

    #[test]
    fn an_unknown_file_size_refuses_to_guess() {
        use hics_fm_vfs::EntryKind::File;
        // A file whose size could not be read must not be counted as zero: the caller
        // refuses the move instead of starting one that may not fit (REQ-OPS-027).
        assert_eq!(required_units(&[(File, None)], 4096), None);
    }

    #[test]
    fn a_zero_allocation_unit_makes_the_estimate_unknown() {
        use hics_fm_vfs::EntryKind::Directory;
        assert_eq!(required_units(&[(Directory, None)], 0), None);
    }

    #[test]
    fn an_empty_plan_needs_nothing() {
        assert_eq!(required_units(&[], 4096), Some(0));
    }
}
