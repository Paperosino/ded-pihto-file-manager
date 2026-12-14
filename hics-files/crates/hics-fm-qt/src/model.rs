//! CXX-Qt controller using a C++ projection cache to keep model data() outside FFI.
#[path = "refresh.rs"]
mod refresh;
#[path = "watch_model.rs"]
mod watch_model;
#[cxx_qt::bridge(namespace = "hics")]
pub(crate) mod qobject {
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
        /// Unix time; availability is independent of its signed value.
        modified: i64,
        modified_available: bool,
        modified_nsec: u32,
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
        /// Localized MIME description, prepared only on a worker; raw MIME remains separate.
        type_description: String,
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
        /// Worker-only localized database lookup; UI thread calls are refused.
        fn hics_mime_description(mime: &QString) -> QString;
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
        #[qproperty(QString, listing_failure, cxx_name = "listingFailure")]
        /// Reason the current filter pattern could not be applied; empty when it applied.
        #[qproperty(QString, filter_error, cxx_name = "filterError")]
        /// Where the reported filter error starts in the *displayed* needle, counted in
        /// UTF-16 code units the way QML's JavaScript strings are (REQ-SEARCH-002); -1
        /// when the failure points at no particular text.
        #[qproperty(i32, filter_error_start, cxx_name = "filterErrorStart")]
        /// Length of the highlighted range, in the same units; 0 when there is none.
        #[qproperty(i32, filter_error_length, cxx_name = "filterErrorLength")]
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
        #[qproperty(i32, secondary_sort, cxx_name = "secondarySort")]
        #[qproperty(i32, sort_field, cxx_name = "sortField")]
        #[qproperty(bool, mix_directories, cxx_name = "mixDirectories")]
        #[qproperty(bool, show_hidden, cxx_name = "showHidden")]
        #[qproperty(i32, selected_count, cxx_name = "selectedCount")]
        #[qproperty(
            i32,
            retained_selection_count,
            cxx_name = "retainedSelectionCount",
            READ,
            NOTIFY
        )]
        #[qproperty(QString, selection_revision, cxx_name = "selectionRevision", READ, NOTIFY)]
        #[qproperty(QString, selection_lead_uri, cxx_name = "selectionLeadUri", READ, NOTIFY)]
        /// How many entries the folder holds in total, hidden and filtered ones included.
        ///
        /// The status line reports the selection against `<count>` entries, so a filter
        /// that hides rows has to say how many it is hiding: REQ-SEL-024 requires the
        /// "N of M" wording, and `M` must be the folder, not the projection, or a hidden
        /// row would silently stop counting as "not selected".
        #[qproperty(i32, total_count, cxx_name = "totalCount")]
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
        #[cxx_name = "prepareTreeRename"]
        fn prepare_tree_rename(self: Pin<&mut FolderModel>, snapshot: &QString) -> bool;
        #[qinvokable]
        #[cxx_name = "renameEntry"]
        fn rename_entry(self: Pin<&mut FolderModel>, name: &QString);
        #[qinvokable]
        #[cxx_name = "createDirectory"]
        fn create_directory(self: Pin<&mut FolderModel>, name: &QString);
        #[qinvokable]
        #[cxx_name = "createFile"]
        fn create_file(self: Pin<&mut FolderModel>, name: &QString);
        /// Move the current selection to the freedesktop trash (REQ-OPS-060).
        #[qinvokable]
        #[cxx_name = "trashSelection"]
        fn trash_selection(self: Pin<&mut FolderModel>);
        #[qinvokable]
        #[cxx_name = "trashTreeSources"]
        fn trash_tree_sources(self: Pin<&mut FolderModel>, sources_json: &QString);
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
        /// Consume an immutable, identity-bearing selection snapshot.
        #[qinvokable]
        #[cxx_name = "moveSourcesTo"]
        fn move_sources_to(
            self: Pin<&mut FolderModel>,
            sources_json: &QString,
            destination: &QString,
        );
        #[qinvokable]
        #[cxx_name = "deleteSourcesPermanently"]
        fn delete_sources_permanently(self: Pin<&mut FolderModel>, sources_json: &QString);
        /// Explicit Tree projection intent; an initialized cache is not an active view.
        #[qinvokable]
        #[cxx_name = "deleteTreeSourcesPermanently"]
        fn delete_tree_sources_permanently(self: Pin<&mut FolderModel>, sources_json: &QString);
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
        /// Current directory filter, owned by this model rather than the shared bar.
        #[qinvokable]
        #[cxx_name = "filterStateJson"]
        fn filter_state_json(self: &FolderModel) -> QString;
        /// Remember the column widths for this folder (REQ-VIEW-031).
        #[qinvokable]
        #[cxx_name = "setColumnWidths"]
        fn set_column_widths(self: &FolderModel, widths_json: &QString);
        /// Auto-fit one column to its widest visible cell (REQ-VIEW-031).
        #[qinvokable]
        #[cxx_name = "autoFitColumn"]
        fn auto_fit_column(self: &FolderModel, index: i32) -> i32;
        #[qinvokable]
        #[cxx_name = "splitFolder"]
        fn split_folder(self: &FolderModel) -> QString;
        #[qinvokable]
        #[cxx_name = "rememberSplit"]
        fn remember_split(self: &FolderModel, path: &QString);
        #[qinvokable]
        #[cxx_name = "preferredMode"]
        fn preferred_mode(self: &FolderModel) -> QString;
        #[qinvokable]
        #[cxx_name = "rememberMode"]
        fn remember_mode(self: &FolderModel, mode: &QString, global: bool);
        /// Set the global view default that untouched folders follow (REQ-VIEW-003).
        #[qinvokable]
        #[cxx_name = "setGlobalView"]
        fn set_global_view(self: &FolderModel, mode: i32, zoom: u16, show_hidden: bool);
        /// Remove the filter and show every entry again.
        #[qinvokable]
        #[cxx_name = "clearFilter"]
        fn clear_filter(self: Pin<&mut FolderModel>);
        /// Normalize a local path/file URI without filesystem access.
        #[qinvokable]
        #[cxx_name = "canonicalLocation"]
        fn canonical_location(self: &FolderModel, path: &QString) -> QString;
        /// Restore only visible entries whose captured physical identity still matches.
        #[qinvokable]
        #[cxx_name = "restoreSelectionSources"]
        fn restore_selection_sources(self: Pin<&mut FolderModel>, sources_json: &QString) -> i32;
        #[qinvokable]
        #[cxx_name = "openDirectory"]
        fn open_directory(self: Pin<&mut FolderModel>, path: &QString) -> bool;
        #[qinvokable]
        #[cxx_name = "beginSelectionPreview"]
        fn begin_selection_preview(self: Pin<&mut FolderModel>, additive: bool) -> bool;
        #[qinvokable]
        #[cxx_name = "finishSelectionPreview"]
        fn finish_selection_preview(self: Pin<&mut FolderModel>, commit: bool);
        #[qinvokable]
        #[cxx_name = "loadProjection"]
        fn load_projection(self: Pin<&mut FolderModel>, path: &QString) -> bool;
        #[qinvokable]
        #[cxx_name = "beginSelectionNavigation"]
        fn begin_selection_navigation(self: Pin<&mut FolderModel>, path: &QString) -> bool;
        #[cxx_name = "shareSelectionContext"]
        fn share_selection_context(self: Pin<&mut FolderModel>, owner: &FolderModel);
        #[cxx_name = "copyFilter"]
        fn copy_filter(self: Pin<&mut FolderModel>, owner: &FolderModel);
        #[cxx_name = "syncSelectionContext"]
        fn sync_selection_context(self: Pin<&mut FolderModel>);
        #[qinvokable]
        #[cxx_name = "treeSelectUri"]
        fn tree_select_uri(self: Pin<&mut FolderModel>, path: &QString, modifiers: i32);
        #[qinvokable]
        #[cxx_name = "treeAnchorRange"]
        fn tree_anchor_range(self: Pin<&mut FolderModel>, path: &QString);
        /// Cursor-only user navigation; never changes the selected receipts or anchor.
        #[qinvokable]
        #[cxx_name = "treeMoveSelectionCursor"]
        fn tree_move_selection_cursor(self: Pin<&mut FolderModel>, path: &QString);
        #[qinvokable]
        #[cxx_name = "treeSelectSources"]
        fn tree_select_sources(self: Pin<&mut FolderModel>, sources: &QString) -> i32;
        #[qinvokable]
        #[cxx_name = "treeSelectAll"]
        fn tree_select_all(self: Pin<&mut FolderModel>);
        #[qinvokable]
        #[cxx_name = "treeInvertSelection"]
        fn tree_invert_selection(self: Pin<&mut FolderModel>);
        #[qinvokable]
        #[cxx_name = "treeClearSelection"]
        fn tree_clear_selection(self: Pin<&mut FolderModel>);
        #[qinvokable]
        #[cxx_name = "treeSelectedSourcesJson"]
        fn tree_selected_sources_json(self: &FolderModel) -> QString;
        #[qinvokable]
        #[cxx_name = "treeSelectedUrisJson"]
        fn tree_selected_uris_json(self: &FolderModel) -> QString;
        #[qinvokable]
        #[cxx_name = "treeSelectedCount"]
        fn tree_selected_count(self: &FolderModel) -> i32;
        #[qinvokable]
        #[cxx_name = "treeSelectionLeadUri"]
        fn tree_selection_lead_uri(self: &FolderModel) -> QString;
        #[qinvokable]
        #[cxx_name = "treeIsSelected"]
        fn tree_is_selected(self: &FolderModel, path: &QString) -> bool;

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
        #[cxx_name = "sourceNamesJson"]
        fn source_names_json(self: &FolderModel, sources_json: &QString) -> QString;
        #[qinvokable]
        #[cxx_name = "selectedUrisJson"]
        fn selected_uris_json(self: &FolderModel) -> QString;
        /// Snapshot the given visible rows as `selectSources` expects them: a band hit is a
        /// set of rows, not the current selection, and `decode` rejects bare URIs.
        #[qinvokable]
        #[cxx_name = "sourcesSnapshotForRows"]
        fn sources_snapshot_for_rows(self: &FolderModel, rows_json: &QString) -> QString;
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
            self: Pin<&mut FolderModel>,
            path: &QString,
            names_json: &QString,
            failed: bool,
        );
        /// List one folder for the tree and deliver its children (REQ-VIEW-042).
        ///
        /// The tree never walks the filesystem itself; it asks for exactly the folder the
        /// user opened. A failure is reported to the row rather than swallowed, so an
        /// inaccessible child is a visible row and not a folder that silently shows nothing.
        #[qinvokable]
        #[cxx_name = "treeList"]
        fn tree_list(self: Pin<&mut FolderModel>, path: &QString);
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
        /// Whether the visible row is part of the selection (the rubber band moves the
        /// cursor to the first row it caught, REQ-SEL-021).
        #[qinvokable]
        #[cxx_name = "isRowSelected"]
        fn is_row_selected(self: &FolderModel, row: i32) -> bool;
        #[qinvokable]
        #[cxx_name = "rowName"]
        fn row_name(self: &FolderModel, row: i32) -> QString;
        /// Which layer an Escape press dismisses (REQ-KBD-013), given the caller's state.
        ///
        /// The interface owns the flags — it knows which panel is open — and this answers
        /// the ordering question in one place, so the rule is testable rather than spread
        /// across an `if` chain.
        #[qinvokable]
        #[cxx_name = "escapeLayer"]
        fn escape_layer(self: &FolderModel, flags: u32) -> i32;
        /// Names of the selected rows in display order, for confirmation dialogs.
        #[qinvokable]
        #[cxx_name = "selectedNamesJson"]
        fn selected_names_json(self: &FolderModel) -> QString;
        #[qinvokable]
        #[cxx_name = "goHome"]
        fn go_home(self: Pin<&mut FolderModel>);
        #[qinvokable]
        #[cxx_name = "homeLocation"]
        fn home_location(self: &FolderModel) -> QString;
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
        /// Replace the selection with the given URIs, if they are visible rows
        /// (REQ-SEL-036/040: the rubber band decides hits itself and only reports them).
        #[qinvokable]
        #[cxx_name = "selectSources"]
        fn select_sources(self: Pin<&mut FolderModel>, sources_json: &QString) -> i32;
        #[qinvokable]
        #[cxx_name = "anchorRange"]
        fn anchor_range(self: Pin<&mut FolderModel>, row: i32);
        /// Cursor-only user navigation in the current visible projection.
        #[qinvokable]
        #[cxx_name = "moveSelectionCursor"]
        fn move_selection_cursor(self: Pin<&mut FolderModel>, row: i32);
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
        #[cxx_name = "addSortKey"]
        fn add_sort_key(self: Pin<&mut FolderModel>, field: i32);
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
        #[cxx_name = "rowSourceSnapshot"]
        fn row_source_snapshot(self: &FolderModel, row: i32) -> QString;
        #[qinvokable]
        #[cxx_name = "rowForSourceSnapshot"]
        fn row_for_source_snapshot(self: &FolderModel, snapshot: &QString) -> i32;
        #[qinvokable]
        #[cxx_name = "rowIdentity"]
        fn row_identity(self: &FolderModel, row: i32) -> QString;
        #[qinvokable]
        #[cxx_name = "rowForIdentity"]
        fn row_for_identity(self: &FolderModel, identity: &QString) -> i32;
    }
    // SAFETY: inherited methods are called only on the Qt thread, with owned batch data.
    unsafe extern "RustQt" {
        /// Ask the current editor to commit its draft before another model copies it.
        #[qsignal]
        #[cxx_name = "filterFlushRequested"]
        fn filter_flush_requested(self: Pin<&mut FolderModel>);
        #[qsignal]
        #[cxx_name = "filterAboutToApply"]
        fn filter_about_to_apply(self: Pin<&mut FolderModel>);
        #[qsignal]
        #[cxx_name = "filterStateChanged"]
        fn filter_state_changed(self: Pin<&mut FolderModel>);
        #[qsignal]
        #[cxx_name = "treeRowsChanged"]
        fn tree_rows_changed(self: Pin<&mut FolderModel>);
        #[qsignal]
        #[cxx_name = "selectionContextChanged"]
        fn selection_context_changed(self: Pin<&mut FolderModel>);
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
        #[cxx_name = "renameCommitted"]
        fn rename_committed(
            self: Pin<&mut FolderModel>,
            source_uri: &QString,
            target_uri: &QString,
        );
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
    DirGeneration, EntryId, EntryName, EntrySort, NavigationHistory, Selection, Uri,
};
use hics_fm_vfs::{DirEntry, EntryKind, ListOptions, OpContext, StatSync, VfsBackend, VfsError};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::{os::unix::ffi::OsStrExt, path::Path, pin::Pin};
use tokio_util::sync::CancellationToken;

#[derive(Clone)]
struct RenameTarget {
    id: EntryId,
    tree_scope: Option<Uri>,
    selection_rename: Option<hics_fm_core::SelectionRename<hics_fm_vfs::LocalIdentity>>,
    selection_owner: Option<TreeSelectionOwner>,
    subtree: bool,
    identity: Option<hics_fm_vfs::LocalIdentity>,
    parent: Uri,
    source: Uri,
    name: EntryName,
}
// Publication authority is frozen before submit; a pathname is never a selection receipt.
struct PendingCreated {
    parent: Uri,
    target: Uri,
    // Raw-name locator only: URI and frozen identity still authorize publication.
    name: EntryName,
    identity: hics_fm_vfs::LocalIdentity,
    owner: TreeSelectionOwner,
    revision: u64,
    after_generation: u64,
    create: bool,
}
fn publication_identity_matches(
    expected: hics_fm_vfs::LocalIdentity,
    actual: Option<hics_fm_vfs::LocalIdentity>,
) -> bool {
    // Preserve the provider's frozen observation, including optional fields. Known
    // fields may not disappear/change; absent birth/mount inherits the provider's
    // weaker identity guarantee and cannot prove absence of inode reuse/remount.
    actual == Some(expected)
}
fn publication_entry_matches(
    target: &Uri,
    observed_uri: Option<&Uri>,
    expected: hics_fm_vfs::LocalIdentity,
    actual: Option<hics_fm_vfs::LocalIdentity>,
) -> bool {
    observed_uri == Some(target) && publication_identity_matches(expected, actual)
}
fn publication_selection_admitted(
    context: &hics_fm_core::SelectionContext<hics_fm_vfs::LocalIdentity>,
    target: &Uri,
    identity: &hics_fm_vfs::LocalIdentity,
    create: bool,
    revision: u64,
) -> bool {
    if create {
        context.revision() == revision
    } else {
        context.contains(target.as_str(), identity) && context.lead() == Some(target.as_str())
    }
}
fn namespace_receipt_identity(
    receipt: &hics_fm_ops::Receipt,
    renamed: Option<hics_fm_vfs::LocalIdentity>,
) -> Option<hics_fm_vfs::LocalIdentity> {
    let identity = renamed.or(receipt.created_directory).or(receipt.created_file)?;
    (hics_fm_ops::ObjectIdentity::from(identity) == receipt.observed).then_some(identity)
}
struct TypeAheadRequest {
    prefix: String,
    current: Option<EntryId>,
    reverse: bool,
    include_current: bool,
    serial: u64,
}
type TreeReceipt = (String, hics_fm_vfs::LocalIdentity);
type TreeSelectionOwner =
    Arc<std::sync::Mutex<hics_fm_core::SelectionContext<hics_fm_vfs::LocalIdentity>>>;

struct TreeDeleteSelectionIntent {
    owner: TreeSelectionOwner,
    revision: u64,
    generation: u64,
    lead: Option<String>,
    order: Vec<TreeReceipt>,
}
impl TreeDeleteSelectionIntent {
    fn capture(model: &qobject::FolderModel, tree: bool) -> Self {
        let owner = Arc::clone(&model.rust().selection_context);
        let context = owner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let revision = context.revision();
        let lead = context.lead().map(str::to_owned);
        drop(context);
        Self {
            owner,
            revision,
            lead,
            generation: model.rust().generation,
            order: if tree { model.tree_context_order() } else { Vec::new() },
        }
    }
    fn candidates(&self, targets: &BTreeSet<String>) -> Vec<TreeReceipt> {
        self.lead
            .as_ref()
            .and_then(|lead| self.order.iter().position(|(uri, _)| uri == lead))
            .map(|index| {
                self.order[index + 1..]
                    .iter()
                    .chain(self.order[..index].iter().rev())
                    .filter(|(uri, _)| !targets.contains(uri))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }
    fn apply(
        &self,
        owner: &TreeSelectionOwner,
        generation: u64,
        removed: &[TreeReceipt],
        successor: Option<TreeReceipt>,
        cancelled: bool,
    ) {
        if self.order.is_empty()
            || generation != self.generation
            || !Arc::ptr_eq(&self.owner, owner)
        {
            return;
        }
        let mut context = owner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if context.revision() != self.revision || removed.is_empty() {
            return;
        }
        for receipt in removed {
            if context.contains(&receipt.0, &receipt.1) {
                context.select(receipt, 1, &[]);
            }
        }
        let lead_removed =
            self.lead.as_ref().is_some_and(|lead| removed.iter().any(|(uri, _)| uri == lead));
        if !lead_removed {
            if let Some(lead) = &self.lead {
                context.move_lead(lead.clone());
            }
        } else if context.is_empty() {
            context.clear();
            if !cancelled {
                if let Some(successor) = successor {
                    context.select(&successor, 0, &[]);
                }
            }
        } else if let Some((uri, _)) =
            self.order.iter().find(|(uri, identity)| context.contains(uri, identity))
        {
            context.move_lead(uri.clone());
        }
    }
}
fn validated_tree_successor(
    candidate: TreeReceipt,
    observed: Option<hics_fm_vfs::LocalIdentity>,
) -> Option<TreeReceipt> {
    (observed == Some(candidate.1)).then_some(candidate)
}

#[derive(Default)]
pub struct FolderModelRust {
    /// Expansion state for tree mode; built on first use so browsing never pays for it.
    tree: std::sync::OnceLock<std::sync::Mutex<hics_fm_core::TreeState>>,
    tree_epoch: std::sync::atomic::AtomicU64,
    tree_sources: std::sync::Mutex<BTreeMap<String, String>>,
    tree_cancellation: std::sync::Mutex<CancellationToken>,
    tree_parallel: std::sync::OnceLock<Arc<tokio::sync::Semaphore>>,
    location: QString,
    error: QString,
    listing_failure: QString,
    busy: bool,
    refreshing: bool,
    watching: bool,
    watch_mechanism: QString,
    watch_activity: hics_fm_vfs::PollState,
    watch_access: u64,
    watch_state_sender: Option<tokio::sync::watch::Sender<(hics_fm_vfs::PollState, u64)>>,
    watch_error: QString,
    watch_serial: u64,
    watch_gate: watch_model::WatchGate,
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
    pending_created: Option<PendingCreated>,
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
    secondary_sort: i32,
    mix_directories: bool,
    sort_cancellation: CancellationToken,
    show_hidden: bool,
    filter_error: QString,
    filter_error_start: i32,
    filter_error_length: i32,
    /// Directory filter (spec §09 level 1). It narrows the visible projection without
    /// touching `entries`, so clearing it needs no reload.
    filter: hics_fm_core::DirFilter,
    filter_case_sensitive: bool,
    projecting: bool,
    pending_navigation: Option<(Uri, bool)>,
    visible: Vec<usize>,
    selected_count: i32,
    total_count: i32,
    /// Derived local EntryId projection only; all commands mutate selection_context.
    selection: Selection,
    selection_context:
        Arc<std::sync::Mutex<hics_fm_core::SelectionContext<hics_fm_vfs::LocalIdentity>>>,
    selection_revision: QString,
    retained_selection_count: i32,
    selection_lead_uri: QString,
    selection_seen_revision: Option<u64>,
    loading_projection: bool,
    selection_observation: Option<hics_fm_core::SelectionObservation>,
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
    mime_rows: Arc<crate::row::MimeRows>,
    uri: Option<Uri>,
}
impl Drop for FolderModelRust {
    fn drop(&mut self) {
        self.tree_cancellation
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .cancel();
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
        if self.rust().creating_directory
            || self.rust().busy
            || self.visible_selected_ids().len() != 1
        {
            return false;
        }
        let row = self
            .visible_selected_ids()
            .first()
            .and_then(|id| self.rust().row_by_id.get(id).copied());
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
        let selection_owner = self.rust().selection_context.clone();
        let selection_rename = selection_owner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .begin_rename();
        self.as_mut().rust_mut().rename_target = Some(RenameTarget {
            id: entry.id,
            tree_scope: None,
            selection_rename: Some(selection_rename),
            selection_owner: Some(selection_owner),
            subtree: directory,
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
    pub fn prepare_tree_rename(mut self: Pin<&mut Self>, snapshot: &QString) -> bool {
        if self.rust().creating_directory || self.rust().busy {
            return false;
        }
        let Some(root) = self.rust().uri.clone() else { return false };
        let Some((source, identity, parent, name)) = tree_rename_source(&snapshot.to_string())
        else {
            return false;
        };
        // Admission uses the frozen selection receipt and current visible tree row. Never
        // acquire a replacement identity from a later observation of the same pathname.
        if self.tree_selected_receipts() != vec![(source.to_string(), identity)] {
            return false;
        }
        let directory = tree_state(self.rust())
            .rows(&root)
            .iter()
            .find(|row| row.uri == source)
            .map(|row| row.directory);
        let Some(directory) = directory else { return false };
        let display = QString::from(name.edit_text().as_ref());
        let escaped = name.needs_escaped_edit();
        let selection_owner = self.rust().selection_context.clone();
        let selection_rename = selection_owner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .begin_rename();
        self.as_mut().rust_mut().rename_target = Some(RenameTarget {
            id: EntryId(0),
            tree_scope: Some(root),
            selection_rename: Some(selection_rename),
            selection_owner: Some(selection_owner),
            subtree: directory,
            identity: Some(identity),
            parent,
            source,
            name,
        });
        self.as_mut().set_rename_escaped(escaped);
        self.as_mut().set_rename_name(display);
        self.as_mut().set_rename_directory(directory);
        true
    }
    pub fn rename_entry(mut self: Pin<&mut Self>, name: &QString) {
        if self.rust().creating_directory || self.rust().busy {
            return;
        }
        let Some(target) = self.rust().rename_target.clone() else {
            self.as_mut().set_creation_error(message(codes::FOLDER_MOVED_OUT, &[""]));
            return;
        };
        if !rename_scope_matches(&target, self.rust().uri.as_ref()) {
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
                    self.set_creation_error(message(codes::INVALID_ENTRY_NAME, &[]));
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
        self.start_namespace_change(desired, Some((target.source, identity)), false);
    }
    pub fn create_directory(self: Pin<&mut Self>, name: &QString) {
        self.create_entry(name, false);
    }
    pub fn create_file(self: Pin<&mut Self>, name: &QString) {
        self.create_entry(name, true);
    }
    fn create_entry(mut self: Pin<&mut Self>, name: &QString, file: bool) {
        if self.rust().creating_directory || self.rust().busy {
            return;
        }
        self.as_mut().rust_mut().rename_target = None;
        let name = match EntryName::new(name.to_string().into_bytes()) {
            Ok(name) => name,
            Err(_) => {
                self.set_creation_error(message(codes::INVALID_ENTRY_NAME, &[]));
                return;
            },
        };
        self.start_namespace_change(name, None, file);
    }
    fn start_namespace_change(
        mut self: Pin<&mut Self>,
        name: EntryName,
        source: Option<(Uri, hics_fm_vfs::LocalIdentity)>,
        file: bool,
    ) {
        if name.contains_bidi_controls() {
            self.set_creation_error(message(codes::BIDI_CONTROLS_IN_NAME, &[]));
            return;
        }
        let Some(scope) = self.rust().uri.clone() else { return };
        let rename_target = self.rust().rename_target.clone().filter(|_| source.is_some());
        let parent = rename_target
            .as_ref()
            .map(|target| target.parent.clone())
            .unwrap_or_else(|| scope.clone());
        if name.as_bytes().len() > 255 {
            self.set_creation_error(message(
                codes::ENTRY_NAME_TOO_LONG,
                &[&name.as_bytes().len().to_string(), &name.display().chars().count().to_string()],
            ));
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
        let publication_owner = self.rust().selection_context.clone();
        let publication_revision =
            publication_owner.lock().unwrap_or_else(std::sync::PoisonError::into_inner).revision();
        let mut context = OpContext::new(DirGeneration(self.rust().generation));
        context.deadline = Some(std::time::Instant::now() + std::time::Duration::from_secs(30));
        self.as_mut().rust_mut().creation_serial = serial;
        self.as_mut().rust_mut().creation_cancellation = context.cancellation.clone();
        self.as_mut().set_creating_directory(true);
        self.as_mut().set_creation_error(QString::default());
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let renaming = source.is_some();
            // Preserve exactly the namespace operands passed to the worker.
            let committed_rename =
                source.as_ref().map(|(source, _)| (source.clone(), target.clone()));
            let result = if file {
                crate::operations::create_file(target, context).await
            } else {
                crate::operations::execute(source, target, context).await
            };
            let _ = qt.queue(move |mut model| {
                if model.rust().creation_serial != serial {
                    return;
                }
                let error =
                    match &result {
                        Ok(_) => QString::default(),
                        Err(hics_fm_ops::OperationError::Backend(VfsError::Io {
                            source, ..
                        })) if source.kind() == std::io::ErrorKind::AlreadyExists => {
                            message(codes::DESTINATION_EXISTS, &[name.display_one_line().as_ref()])
                        },
                        Err(hics_fm_ops::OperationError::Backend(VfsError::PermissionDenied {
                            ..
                        })) => message(
                            if renaming {
                                codes::RENAME_PERMISSION
                            } else if file {
                                codes::CREATE_FILE_PERMISSION
                            } else {
                                codes::CREATE_DIRECTORY_PERMISSION
                            },
                            &[],
                        ),
                        Err(hics_fm_ops::OperationError::Backend(VfsError::SourceChanged {
                            ..
                        })) if renaming => message(codes::RENAME_SOURCE_CHANGED, &[]),
                        Err(hics_fm_ops::OperationError::Backend(VfsError::NotFound {
                            ..
                        })) if renaming => message(codes::RENAME_SOURCE_MISSING, &[]),
                        Err(hics_fm_ops::OperationError::Uncertain { op, detail }) => {
                            message(codes::NAMESPACE_UNCERTAIN, &[&op.to_string(), detail])
                        },
                        Err(hics_fm_ops::OperationError::Worker(error)) => {
                            message(codes::NAMESPACE_WORKER_FAILED, &[error])
                        },
                        Err(hics_fm_ops::OperationError::RecoveryRequired) => {
                            message(codes::NAMESPACE_RECOVERY_REQUIRED, &[])
                        },
                        Err(hics_fm_ops::OperationError::Journal(error)) => {
                            message(codes::NAMESPACE_JOURNAL_FAILED, &[&error.to_string()])
                        },
                        Err(error) => message(
                            if renaming {
                                codes::RENAME_FAILED
                            } else if file {
                                codes::CREATE_FILE_FAILED
                            } else {
                                codes::CREATE_DIRECTORY_FAILED
                            },
                            &[&error.to_string()],
                        ),
                    };
                model.as_mut().set_creation_error(error);
                model.as_mut().set_creating_directory(false);
                if model.rust().creation_serial != serial {
                    return;
                }
                if let Ok(receipt) = result.as_ref() {
                    if model.rust().uri.as_ref() != Some(&scope) {
                        return;
                    }
                    if name.is_hidden() {
                        model.as_mut().set_show_hidden(true);
                    }
                    if model.rust().creation_serial != serial
                        || model.rust().uri.as_ref() != Some(&scope)
                    {
                        return;
                    }
                    // Refresh can synchronously publish QML signals. Do not touch its
                    // QObject afterwards; queue a lifetime-checked terminal notification.
                    let refresh_then_notify = move |model: Pin<&mut qobject::FolderModel>| {
                        let qt = model.qt_thread();
                        model.refresh();
                        if let Some((source, target)) = committed_rename {
                            let _ = qt.queue(move |mut model| {
                                if model.rust().creation_serial != serial
                                    || model.rust().uri.as_ref() != Some(&scope)
                                {
                                    return;
                                }
                                let source = QString::from(source.as_str());
                                let target = QString::from(target.as_str());
                                model.as_mut().rename_committed(&source, &target);
                            });
                        }
                    };
                    let identity = namespace_receipt_identity(
                        receipt,
                        rename_target.as_ref().and_then(|frozen| frozen.identity),
                    );
                    if let Some(frozen) = rename_target.as_ref().filter(|_| identity.is_some()) {
                        {
                            let destination = receipt.target.clone();
                            if let Some(admission) = frozen.selection_rename.as_ref().filter(|_| {
                                frozen.selection_owner.as_ref().is_some_and(|owner| {
                                    Arc::ptr_eq(owner, &model.rust().selection_context)
                                })
                            }) {
                                model
                                    .rust()
                                    .selection_context
                                    .lock()
                                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                                    .finish_rename(
                                        admission,
                                        &frozen.source,
                                        &destination,
                                        frozen.subtree,
                                    );
                            }
                            // Rename the current expansion paths, not an old captured
                            // projection. A branch collapsed meanwhile stays collapsed.
                            if frozen.tree_scope.is_some() {
                                let mut tree = tree_state(model.rust());
                                let expanded = tree
                                    .expanded_uris()
                                    .into_iter()
                                    .filter_map(|uri| {
                                        remap_tree_uri(&uri, &frozen.source, &destination)
                                    })
                                    .collect::<Vec<_>>();
                                tree.restore_expanded(&expanded);
                            }
                        }
                        model.as_mut().rust_mut().rename_target = None;
                        model.as_mut().sync_selection_context();
                        if let Some(identity) = identity {
                            let after_generation = model.rust().generation;
                            model.as_mut().rust_mut().pending_created = Some(PendingCreated {
                                parent: parent.clone(),
                                target: receipt.target.clone(),
                                name: name.clone(),
                                identity,
                                owner: publication_owner,
                                revision: publication_revision,
                                after_generation,
                                create: false,
                            });
                        }
                        refresh_then_notify(model);
                        return;
                    }
                    // The committed rename is ours, so its old row disappearing is expected.
                    // Uncommitted drafts still retain the stale-target protection in refresh.
                    model.as_mut().rust_mut().rename_target = None;
                    // An already-running read predates this commit and cannot consume the hint.
                    let after_generation = model.rust().generation;
                    // Conservative mkdir admission: even external reconciliation changes
                    // cancel auto-selection rather than overwriting newer user intent.
                    model.as_mut().rust_mut().pending_created =
                        identity.filter(|_| !renaming).map(|identity| PendingCreated {
                            parent: parent.clone(),
                            target: receipt.target.clone(),
                            name: name.clone(),
                            identity,
                            owner: publication_owner,
                            revision: publication_revision,
                            after_generation,
                            create: true,
                        });
                    refresh_then_notify(model);
                }
            });
        });
    }

    fn publish_pending_created(mut self: Pin<&mut Self>, generation: u64) {
        let Some(pending) = self
            .as_mut()
            .rust_mut()
            .pending_created
            .take_if(|pending| generation > pending.after_generation)
        else {
            return;
        };
        if self.rust().uri.as_ref() != Some(&pending.parent)
            || !Arc::ptr_eq(&pending.owner, &self.rust().selection_context)
        {
            return;
        }
        {
            let context = pending.owner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if !publication_selection_admitted(
                &context,
                &pending.target,
                &pending.identity,
                pending.create,
                pending.revision,
            ) {
                return;
            }
        }
        let row = self
            .rust()
            .visible
            .iter()
            .position(|&index| {
                let entry = &self.rust().entries[index];
                entry.name.as_bytes() == pending.name.as_bytes()
                    && publication_entry_matches(
                        &pending.target,
                        child_uri(&pending.parent, &entry.name).ok().as_ref(),
                        pending.identity,
                        entry.local_identity,
                    )
            })
            .and_then(|row| i32::try_from(row).ok());
        if let Some(row) = row {
            if pending.create {
                self.as_mut().select_row(row, 0);
            }
            if self.rust().generation == generation {
                self.as_mut().directory_created(row);
            }
        }
    }

    pub fn split_folder(&self) -> QString {
        QString::from(crate::view_store::split_folder())
    }
    pub fn remember_split(&self, path: &QString) {
        if path.is_empty() {
            crate::view_store::set_split_folder(String::new());
        } else if let Ok(uri) = canonical_location_uri(&path.to_string()) {
            crate::view_store::set_split_folder(crate::view_store::folder_key(&uri));
        }
    }
    pub fn preferred_mode(&self) -> QString {
        self.rust()
            .uri
            .as_ref()
            .map(|uri| QString::from(crate::view_store::mode_preference(uri, None)))
            .unwrap_or_default()
    }
    pub fn remember_mode(&self, mode: &QString, global: bool) {
        use hics_fm_core::ViewMode;
        let Some(uri) = self.rust().uri.as_ref() else { return };
        let mode = match mode.to_string().as_str() {
            "list" => ViewMode::Details,
            "icons" => ViewMode::Icons,
            "tree" => ViewMode::Tree,
            "gallery" => ViewMode::Gallery,
            "columns" => ViewMode::Columns,
            _ => return,
        };
        crate::view_store::mode_preference(uri, Some((mode, global)));
    }
    pub fn canonical_location(&self, path: &QString) -> QString {
        canonical_location_uri(&path.to_string())
            .map(|uri| QString::from(uri.as_str()))
            .unwrap_or_default()
    }
    pub fn restore_selection_sources(mut self: Pin<&mut Self>, sources_json: &QString) -> i32 {
        if self.rust().busy
            || self.rust().refreshing
            || self.rust().sorting
            || self.rust().projecting
        {
            return -1;
        }
        // Invalid/empty snapshots restore nothing and clear an unrelated old selection.
        // In particular, a missing identity never degrades into URI-only restoration.
        let sources = crate::copy_sources::decode(&sources_json.to_string()).unwrap_or_default();
        let ids = self
            .rust()
            .uri
            .as_ref()
            .map(|parent| {
                matching_visible_source_ids(
                    parent,
                    &self.rust().entries,
                    &self.rust().visible,
                    &sources,
                )
            })
            .unwrap_or_default();
        let before = self.rust().selection.ids().collect();
        self.as_mut().replace_context_ids(&ids);
        let restored = i32::try_from(ids.len()).unwrap_or(i32::MAX);
        self.publish_selection(before);
        restored
    }
    pub fn begin_selection_preview(self: Pin<&mut Self>, additive: bool) -> bool {
        self.rust()
            .selection_context
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .begin_preview(additive)
    }
    pub fn finish_selection_preview(mut self: Pin<&mut Self>, commit: bool) {
        self.rust()
            .selection_context
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .finish_preview(commit);
        self.as_mut().sync_selection_context();
    }
    pub fn load_projection(mut self: Pin<&mut Self>, path: &QString) -> bool {
        self.as_mut().rust_mut().loading_projection = true;
        let result = self.as_mut().open_directory(path);
        self.as_mut().rust_mut().loading_projection = false;
        result
    }
    pub fn begin_selection_navigation(mut self: Pin<&mut Self>, path: &QString) -> bool {
        let text = path.to_string();
        let uri = if text.starts_with("file://") {
            Uri::parse(&text)
        } else {
            Uri::from_absolute_bytes(text.as_bytes())
        };
        let Ok(uri) = uri else { return false };
        self.rust()
            .selection_context
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .navigate(uri.to_string());
        self.as_mut().sync_selection_context();
        true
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
    pub fn home_location(&self) -> QString {
        QString::from(
            &std::env::var_os("HOME")
                .and_then(|home| Uri::from_absolute_bytes(home.as_bytes()).ok())
                .map(|uri| uri.to_string())
                .unwrap_or_default(),
        )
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
    pub fn is_row_selected(&self, row: i32) -> bool {
        self.entry_at_row(row).is_some_and(|entry| self.rust().selection.contains(entry.id))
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
    /// Display labels from the exact captured sources, including mixed-parent Tree selections.
    /// No filesystem access or live selection lookup is needed.
    pub fn source_names_json(&self, sources_json: &QString) -> QString {
        QString::from(&source_names_snapshot(&sources_json.to_string()).unwrap_or_default())
    }
    /// The same snapshot shape as `selected_sources_json`, for an explicit list of rows.
    ///
    /// The rubber band decides its hits itself and then needs them in the form
    /// `selectSources` accepts; passing plain URIs made `decode` reject the snapshot and the
    /// model answered `-1` without selecting anything.
    pub fn sources_snapshot_for_rows(&self, rows_json: &QString) -> QString {
        let Some(parent) = self.rust().uri.as_ref() else {
            return QString::from("[]");
        };
        let Ok(rows) = serde_json::from_str::<Vec<i32>>(&rows_json.to_string()) else {
            return QString::default();
        };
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
        let mut sources = Vec::new();
        // Admit the whole selection before starting work; never skip an invalid source.
        let selected = self.visible_selected_ids();
        for id in selected {
            let source = self
                .rust()
                .row_by_id
                .get(&id)
                .copied()
                .and_then(|row| self.entry_at_row(row))
                .ok_or_else(|| message(codes::SOURCE_CHANGED, &[]))
                .and_then(|entry| {
                    let uri = child_uri(&parent, &entry.name)
                        .map_err(|_| message(codes::SOURCE_CHANGED, &[]))?;
                    checked_trash_source(uri, entry.local_identity)
                });
            match source {
                Ok(source) => sources.push(source),
                Err(error) => {
                    self.as_mut().set_trash_error(error);
                    return;
                },
            }
        }
        if sources.is_empty() {
            self.as_mut().set_trash_error(message(codes::NOTHING_TO_TRASH, &[]));
            return;
        }
        self.start_checked_trash(sources, false);
    }
    /// Consume only the frozen Tree snapshot, never the current flat selection.
    pub fn trash_tree_sources(mut self: Pin<&mut Self>, sources_json: &QString) {
        if self.rust().trashing || self.rust().busy {
            self.as_mut().set_trash_error(message(codes::DIRECTORY_BUSY, &[]));
            return;
        }
        let sources = strict_tree_sources(&sources_json.to_string()).and_then(|sources| {
            sources
                .into_iter()
                .map(|source| {
                    checked_trash_source(source.uri, source.expected)
                        .map_err(|error| error.to_string())
                })
                .collect::<Result<Vec<_>, _>>()
        });
        match sources {
            Ok(sources) => self.start_checked_trash(sources, true),
            Err(error) => self.as_mut().set_trash_error(QString::from(&error)),
        }
    }
    fn start_checked_trash(mut self: Pin<&mut Self>, sources: Vec<CheckedTrashSource>, tree: bool) {
        if sources.is_empty() {
            self.as_mut().set_trash_error(message(codes::NOTHING_TO_TRASH, &[]));
            return;
        }
        let intent = TreeDeleteSelectionIntent::capture(self.as_ref().get_ref(), tree);
        let target_uris = sources.iter().map(|(uri, _, _)| uri.to_string()).collect();
        let candidates = intent.candidates(&target_uris);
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
        self.as_mut().set_trash_total(i32::try_from(sources.len()).unwrap_or(i32::MAX));
        self.as_mut().set_trash_done(0);
        self.as_mut().set_trash_error(QString::default());
        let generation = self.rust().generation;
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let mut done = 0i32;
            let mut failures: Vec<String> = Vec::new();
            let mut removed = Vec::new();
            let groups = if tree {
                tree_trash_groups(sources)
            } else {
                sources.into_iter().map(|source| vec![source]).collect()
            };
            for group in groups {
                if cancellation.is_cancelled() {
                    failures.push(String::from("Операция отменена"));
                    break;
                }
                let Some((_, path, expected)) = group.first() else { continue };
                if tree {
                    if let Err(error) =
                        preflight_tree_trash(&group, generation, &cancellation).await
                    {
                        failures.push(format!("{}: {error}", path.display()));
                        continue;
                    }
                }
                let expected = *expected;
                let path = path.clone();
                let attempt = path.clone();
                let outcome = tokio::task::spawn_blocking(move || {
                    hics_fm_backend_local::trash::trash_checked(&attempt, expected)
                })
                .await;
                match outcome {
                    Ok(Ok(_)) => {
                        done = done.saturating_add(i32::try_from(group.len()).unwrap_or(i32::MAX));
                        removed.extend(
                            group.into_iter().map(|(uri, _, identity)| (uri.to_string(), identity)),
                        );
                    },
                    Ok(Err(error)) => failures.push(format!(
                        "{}: {}",
                        path.display(),
                        describe_checked_trash_error(&error)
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
            let backend = LocalBackend;
            let mut successor = None;
            if !cancellation.is_cancelled()
                && intent
                    .lead
                    .as_ref()
                    .is_some_and(|lead| removed.iter().any(|(uri, _)| uri == lead))
            {
                for (uri, expected) in candidates {
                    if cancellation.is_cancelled() {
                        break;
                    }
                    let Ok(parsed) = Uri::parse(&uri) else { continue };
                    let context = OpContext::new(DirGeneration(generation));
                    if let Ok(metadata) = backend
                        .stat(&parsed, hics_fm_vfs::Follow::NoFollow, StatSync::Refresh, context)
                        .await
                    {
                        if let Some(receipt) =
                            validated_tree_successor((uri, expected), metadata.local_identity)
                        {
                            successor = Some(receipt);
                            break;
                        }
                    }
                }
            }
            let summary = failures.join("\n");
            let _ = qt.queue(move |mut model: Pin<&mut qobject::FolderModel>| {
                if model.rust().trash_serial != serial {
                    return;
                }
                intent.apply(
                    &model.rust().selection_context,
                    model.rust().generation,
                    &removed,
                    successor,
                    cancellation.is_cancelled(),
                );
                if tree {
                    model.as_mut().sync_selection_context();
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
    pub fn delete_selection_permanently(self: Pin<&mut Self>) {
        let sources = self.selected_sources_json();
        self.delete_sources_permanently(&sources);
    }
    /// Consume captured sources, never the selection at confirmation time.
    pub fn delete_sources_permanently(self: Pin<&mut Self>, sources_json: &QString) {
        self.delete_sources_impl(sources_json, false);
    }
    pub fn delete_tree_sources_permanently(self: Pin<&mut Self>, sources_json: &QString) {
        self.delete_sources_impl(sources_json, true);
    }
    fn delete_sources_impl(mut self: Pin<&mut Self>, sources_json: &QString, tree: bool) {
        if self.rust().trashing || self.rust().busy {
            self.as_mut().set_trash_error(message(codes::DIRECTORY_BUSY, &[]));
            return;
        }
        let targets = match destructive_sources(&sources_json.to_string()) {
            Ok(sources) => sources,
            Err(error) => {
                self.as_mut().set_trash_error(QString::from(&error));
                return;
            },
        };
        let Some(runtime) = crate::RUNTIME.get() else {
            self.as_mut().set_trash_error(message(codes::RUNTIME_UNAVAILABLE, &[]));
            return;
        };
        let Some(serial) = self.rust().trash_serial.checked_add(1) else {
            self.as_mut().set_trash_error(internal_state("trash_serial_exhausted"));
            return;
        };
        // Capture the published Tree order, never reconstruct a deleted cursor from a URI.
        // The operation owns this intent only until its single completion callback.
        let intent = TreeDeleteSelectionIntent::capture(self.as_ref().get_ref(), tree);
        let target_uris: BTreeSet<_> =
            targets.iter().map(|source| source.uri.to_string()).collect();
        let candidates = intent.candidates(&target_uris);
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
            let mut removed = Vec::new();
            let mut failures: Vec<String> = Vec::new();
            // Refuse the entire batch if it contains a real directory, as the legacy
            // selection API did. Observe only on the worker; links are not followed.
            let backend = hics_fm_backend_local::LocalBackend;
            let mut has_directory = false;
            for source in &targets {
                let context = OpContext::new(DirGeneration(generation));
                if let Ok(metadata) = backend.stat(&source.uri, hics_fm_vfs::Follow::NoFollow,
                    hics_fm_vfs::StatSync::Refresh, context).await
                {
                    if metadata.kind == EntryKind::Directory {
                        has_directory = true;
                        failures.push(String::from("Папки удаляются только через корзину: безвозвратное удаление папок пока не поддерживается."));
                        break;
                    }
                }
            }
            for source in targets.into_iter().filter(|_| !has_directory) {
                let uri = source.uri;
                if cancellation.is_cancelled() {
                    failures.push(String::from("Операция отменена"));
                    break;
                }
                let attempt = uri.clone();
                let Some(expected) = source.expected else {
                    failures.push(message(codes::MISSING_SOURCE_IDENTITY, &[]).to_string());
                    break;
                };
                let outcome =
                    tokio::task::spawn_blocking(move || remove_entry_by_path(&attempt, expected)).await;
                match outcome {
                    Ok(Ok(())) => {
                        done += 1;
                        removed.push((uri.to_string(), expected));
                    },
                    Ok(Err(error)) => failures.push(format!("{uri}: {}", describe_move_error(&error))),
                    Err(error) => failures.push(format!("{uri}: {error}")),
                }
            }
            let mut successor = None;
            if !cancellation.is_cancelled()
                && intent.lead.as_ref().is_some_and(|lead| removed.iter().any(|(uri, _)| uri == lead))
            {
                for (uri, expected) in candidates {
                    if cancellation.is_cancelled() { break; }
                    let Ok(parsed) = Uri::parse(&uri) else { continue };
                    let context = OpContext::new(DirGeneration(generation));
                    if let Ok(metadata) = backend.stat(&parsed, hics_fm_vfs::Follow::NoFollow,
                        hics_fm_vfs::StatSync::Refresh, context).await
                    {
                        if let Some(receipt) = validated_tree_successor((uri, expected), metadata.local_identity) {
                            successor = Some(receipt);
                            break;
                        }
                    }
                }
            }
            let summary = failures.join("\n");
            let _ = qt.queue(move |mut model: Pin<&mut qobject::FolderModel>| {
                if model.rust().trash_serial != serial {
                    return;
                }
                intent.apply(&model.rust().selection_context, model.rust().generation,
                    &removed, successor, cancellation.is_cancelled());
                model.as_mut().sync_selection_context();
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
    pub fn move_selection_to(self: Pin<&mut Self>, destination: &QString) {
        let sources = self.selected_sources_json();
        self.move_sources_to(&sources, destination);
    }
    pub fn move_sources_to(
        mut self: Pin<&mut Self>,
        sources_json: &QString,
        destination: &QString,
    ) {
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
        let sources = match destructive_sources(&sources_json.to_string()) {
            Ok(sources) => sources,
            Err(error) => {
                self.as_mut().set_trash_error(QString::from(&error));
                return;
            },
        };
        let mut targets = Vec::with_capacity(sources.len());
        for source in sources {
            let bytes = source.uri.local_bytes();
            let name = bytes.rsplit(|byte| *byte == b'/').next().unwrap_or_default();
            let Ok(name) = EntryName::new(name.to_vec()) else {
                self.as_mut().set_trash_error(internal_state("move_source_name"));
                return;
            };
            let Ok(target) = child_uri(&destination_uri, &name) else {
                self.as_mut().set_trash_error(internal_state("move_source_uri"));
                return;
            };
            let Some(expected) = source.expected else {
                self.as_mut().set_trash_error(message(codes::MISSING_SOURCE_IDENTITY, &[]));
                return;
            };
            targets.push((source.uri, target, expected));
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
            let mut source_may_have_changed = false;
            for (source, target, expected) in targets {
                if cancellation.is_cancelled() {
                    failures.push(message(codes::OPERATION_CANCELLED, &[]).to_string());
                    break;
                }
                let mut context = OpContext::new(DirGeneration(generation));
                context.cancellation = cancellation.child_token();
                // Freeze the selected identity, never accept a freshly substituted object.
                match backend.stat(&source, hics_fm_vfs::Follow::NoFollow, hics_fm_vfs::StatSync::Refresh, context.child()).await {
                    Ok(metadata) if metadata.local_identity.is_some_and(|actual| expected.matches_observation(actual)) => {},
                    Ok(_) => { failures.push(describe_move_error(&VfsError::SourceChanged { uri: source.clone() }).to_string()); continue; },
                    Err(error) => { failures.push(describe_move_error(&error).to_string()); continue; },
                }
                match crate::operations::move_entry(source.clone(), target.clone(), expected, context.child()).await {
                    // Cross-filesystem tree retirement is explicit partial/review-required;
                    // verified copied bytes never authorize recursive source deletion.
                    Err(hics_fm_ops::OperationError::Backend(VfsError::Unsupported {
                        op: "move directory across filesystems", ..
                    })) => {
                        match crate::move_tree::move_directory_across_filesystems(
                            &source, &target, expected, context.child(),
                        ).await {
                            Ok(outcome) => {
                                source_may_have_changed = true;
                                let retained = outcome.recovery.payload.as_ref().map(ToString::to_string)
                                    .unwrap_or_else(|| message("move_retained_unknown", &[]).to_string());
                                failures.push(message("move_retained_review", &[
                                    &outcome.source.to_string(), &outcome.target.to_string(), &retained,
                                    &format!("op={}; state={:?}; intended={}; quarantine={}; observation={:?}; {}", outcome.recovery.op, outcome.disposition, outcome.recovery.intended_payload, outcome.recovery.quarantine, outcome.recovery.disposition, outcome.detail),
                                ]).to_string());
                            },
                            Err(error) => {
                                source_may_have_changed |= error.destination_may_exist;
                                failures.push(message("move_tree_incomplete", &[&error.to_string()]).to_string());
                            },
                        }
                        // No later selection is moved while the retained result needs review.
                        break;
                    },
                    Ok(crate::operations::MoveResult::Renamed) => done += 1,
                    Ok(crate::operations::MoveResult::SourceRetained(receipt)) => {
                        source_may_have_changed = true;
                        failures.push(message("move_source_kept", &[
                            &source.to_string(), &target.to_string(),
                            &format!("copy_op={}; warnings={:?}", receipt.op, receipt.copied.as_ref().map(|copy| copy.warnings)),
                        ]).to_string());
                        break;
                    },
                    Err(hics_fm_ops::OperationError::Backend(error)) => {
                        source_may_have_changed = true;
                        failures.push(format!("{source}: {}", describe_move_error(&error)))
                    },
                    Err(error) => {
                        source_may_have_changed = true;
                        failures.push(message("move_tree_incomplete", &[&error.to_string()]).to_string());
                        break;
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
                if model.rust().generation == generation && (done > 0 || source_may_have_changed) {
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

    pub fn tree_list(self: Pin<&mut Self>, path: &QString) {
        let text = path.to_string();
        let parsed = if text.starts_with("file://") {
            Uri::parse(&text)
        } else {
            Uri::from_absolute_bytes(text.as_bytes())
        };
        let Ok(uri) = parsed else {
            self.tree_set_children(path, &QString::from("[]"), true);
            return;
        };
        let requested = path.clone();
        let Some(runtime) = crate::RUNTIME.get() else {
            self.tree_set_children(&requested, &QString::from("[]"), true);
            return;
        };
        let semaphore = self
            .rust()
            .tree_parallel
            .get_or_init(|| Arc::new(tokio::sync::Semaphore::new(8)))
            .clone();
        let Ok(permit) = semaphore.try_acquire_owned() else {
            self.tree_set_children(&requested, &QString::from("[]"), true);
            return;
        };
        let cancellation = self
            .rust()
            .tree_cancellation
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .child_token();
        let generation = self.rust().generation;
        let show_hidden = self.rust().show_hidden;
        let tree_epoch = self.rust().tree_epoch.load(std::sync::atomic::Ordering::Relaxed);
        let selection_owner = Arc::clone(&self.rust().selection_context);
        let observation = selection_owner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .begin_observation(uri.as_str());
        let qt = self.qt_thread();
        runtime.spawn(async move {
            let _permit = permit;
            let mut context = OpContext::new(DirGeneration(generation));
            context.cancellation = cancellation;
            let listed = crate::model::list_tree_children(&uri, context, true).await;
            // The Qt thread delivers the result; the model is not touched from here.
            let _ = qt.queue(move |mut model| {
                if model.rust().generation != generation
                    || model.rust().tree_epoch.load(std::sync::atomic::Ordering::Relaxed)
                        != tree_epoch
                {
                    return;
                }
                match listed {
                    Ok(names) => {
                        let Ok(mut values) = serde_json::from_str::<Vec<serde_json::Value>>(&names)
                        else {
                            return;
                        };
                        let receipts: Vec<_> = values
                            .iter()
                            .filter_map(|value| {
                                let source =
                                    crate::copy_sources::decode(value["sourceSnapshot"].as_str()?)
                                        .ok()?
                                        .into_iter()
                                        .next()?;
                                Some((source.uri.to_string(), source.expected?))
                            })
                            .collect();
                        if Arc::ptr_eq(&selection_owner, &model.rust().selection_context) {
                            selection_owner
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner)
                                .finish_observation(
                                    &observation,
                                    &receipts,
                                    receipts.len() == values.len(),
                                );
                        }
                        if !show_hidden {
                            values.retain(|value| {
                                value["uri"]
                                    .as_str()
                                    .and_then(|text| Uri::parse(text).ok())
                                    .is_some_and(|uri| {
                                        !uri.local_bytes()
                                            .rsplit(|byte| *byte == b'/')
                                            .next()
                                            .is_some_and(|name| name.starts_with(b"."))
                                    })
                            });
                        }
                        let visible = serde_json::to_string(&values).unwrap_or_default();
                        model.as_mut().tree_set_children(
                            &requested,
                            &QString::from(&visible),
                            false,
                        );
                        model.as_mut().sync_selection_context();
                    },
                    Err(_) => {
                        model.as_mut().tree_set_children(&requested, &QString::from("[]"), true)
                    },
                }
            });
        });
    }

    pub fn escape_layer(&self, flags: u32) -> i32 {
        // A bitmask rather than seven booleans: the layer order is the interesting part and
        // seven positional flags make a call site unreadable and easy to mis-order.
        let state = hics_fm_core::EscapeState {
            filter: flags & escape_flags::FILTER != 0,
            quick_view: flags & escape_flags::QUICK_VIEW != 0,
            dialog: flags & escape_flags::DIALOG != 0,
            menu: flags & escape_flags::MENU != 0,
            rename: flags & escape_flags::RENAME != 0,
            new_folder: flags & escape_flags::NEW_FOLDER != 0,
            type_ahead: flags & escape_flags::TYPE_AHEAD != 0,
            selection: !self.rust().selection.is_empty(),
        };
        match state.next_layer() {
            hics_fm_core::EscapeLayer::Filter => 1,
            hics_fm_core::EscapeLayer::QuickView => 2,
            hics_fm_core::EscapeLayer::Dialog => 3,
            hics_fm_core::EscapeLayer::Menu => 4,
            hics_fm_core::EscapeLayer::Rename => 5,
            hics_fm_core::EscapeLayer::NewFolder => 6,
            hics_fm_core::EscapeLayer::TypeAhead => 7,
            hics_fm_core::EscapeLayer::Selection => 8,
            hics_fm_core::EscapeLayer::Nothing => 0,
        }
    }

    pub fn row_name(&self, row: i32) -> QString {
        QString::from(
            &self
                .entry_at_row(row)
                .map(|entry| String::from_utf8_lossy(entry.name.as_bytes()).into_owned())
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
    pub fn select_row(self: Pin<&mut Self>, row: i32, modifiers: i32) {
        if self.rust().busy || self.rust().projecting {
            return;
        }
        let Some(id) = self.entry_at_row(row).map(|entry| entry.id) else {
            return;
        };
        let order = self.context_order();
        let Some(target) = self.entry_receipt(id) else { return };
        self.rust()
            .selection_context
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .select(&target, modifiers, &order);
        self.sync_selection_context();
    }
    pub fn move_selection_cursor(mut self: Pin<&mut Self>, row: i32) {
        if self.rust().busy || self.rust().projecting || self.entry_at_row(row).is_none() {
            return;
        }
        let uri = self.row_uri(row).to_string();
        if uri.is_empty() {
            return;
        }
        self.rust()
            .selection_context
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .move_lead(uri);
        self.as_mut().sync_selection_context();
    }
    pub fn anchor_range(mut self: Pin<&mut Self>, row: i32) {
        if let Some(target) = self.entry_at_row(row).and_then(|entry| self.entry_receipt(entry.id))
        {
            self.rust()
                .selection_context
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .anchor_if_absent(target.0);
            self.as_mut().sync_selection_context();
        }
    }
    /// Replace the selection with the visible rows named by `sources_json`.
    ///
    /// The rubber band already knows which rows it intersects; this only maps those
    /// URIs onto the current projection, so the hit test stays where the rectangles are
    /// and the model never guesses geometry. Unmatched URIs are dropped rather than
    /// selected by name, and the empty set is a legitimate result of a band over empty
    /// space (REQ-SEL-037 restores through `restore_selection_sources`).
    pub fn select_sources(mut self: Pin<&mut Self>, sources_json: &QString) -> i32 {
        if self.rust().busy || self.rust().projecting {
            return -1;
        }
        let Some(parent) = self.rust().uri.clone() else {
            return -1;
        };
        let text = sources_json.to_string();
        let wanted = if text == "[]" {
            Vec::new()
        } else {
            let Ok(wanted) = crate::copy_sources::decode(&text) else { return -1 };
            wanted
        };
        let wanted: BTreeMap<String, Option<hics_fm_vfs::LocalIdentity>> =
            wanted.into_iter().map(|source| (source.uri.to_string(), source.expected)).collect();
        let order = self.visible_order();
        let selected: Vec<EntryId> = order
            .iter()
            .filter(|id| {
                self.rust()
                    .row_by_id
                    .get(id)
                    .and_then(|row| self.entry_at_row(*row))
                    .and_then(|entry| child_uri(&parent, &entry.name).ok())
                    .is_some_and(|uri| {
                        wanted.get(uri.as_str()).is_some_and(|identity| {
                            self.entry_receipt(**id)
                                .is_some_and(|(_, actual)| *identity == Some(actual))
                        })
                    })
            })
            .copied()
            .collect();
        let before = self.rust().selection.ids().collect();
        self.as_mut().replace_context_ids(&selected);
        self.publish_selection(before);
        i32::try_from(selected.len()).unwrap_or(i32::MAX)
    }
    /// Republish how many entries the folder holds.
    ///
    /// The count changes on a listing, on a hidden toggle and on a filter, so every path
    /// that rebuilds `visible` or `entries` ends here; QML compares it for the "of M"
    /// part of REQ-SEL-024 and nothing else reads it.
    pub(crate) fn refresh_total_count(mut self: Pin<&mut Self>) {
        self.as_mut().publish_total_count();
    }
    fn publish_total_count(mut self: Pin<&mut Self>) {
        let total = i32::try_from(self.rust().entries.len()).unwrap_or(i32::MAX);
        self.as_mut().set_total_count(total);
    }
    pub fn select_all(mut self: Pin<&mut Self>) {
        if self.rust().busy || self.rust().projecting {
            return;
        }
        let before = self.rust().selection.ids().collect();
        let order: Vec<_> = self.visible_order();
        self.as_mut().replace_context_ids(&order);
        self.publish_selection(before);
    }
    pub fn invert_selection(self: Pin<&mut Self>) {
        if self.rust().busy || self.rust().projecting {
            return;
        }
        let before = self.rust().selection.ids().collect();
        let receipts = self.context_order();
        self.rust()
            .selection_context
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .invert(&receipts);
        self.publish_selection(before);
    }
    pub fn clear_selection(self: Pin<&mut Self>) {
        if self.rust().projecting {
            return;
        }
        let before = self.rust().selection.ids().collect();
        self.rust()
            .selection_context
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clear();
        self.publish_selection(before);
    }
    /// Operation targets remain the visible selection, even while filtered identities
    /// are retained for restoration. Never expand a command to off-projection files.
    fn visible_selected_ids(&self) -> Vec<EntryId> {
        visible_selection_ids(&self.rust().selection, &self.rust().row_by_id)
    }

    pub(crate) fn publish_selected_count(mut self: Pin<&mut Self>) {
        let count = i32::try_from(self.visible_selected_ids().len()).unwrap_or(i32::MAX);
        self.as_mut().set_selected_count(count);
    }

    /// A rebuilt projection has fresh cached rows, even when the identity set did not
    /// change. Restore their selected role before notifying count consumers.
    pub(crate) fn publish_visible_selection(self: Pin<&mut Self>) {
        self.sync_selection_context();
    }

    fn publish_selection(mut self: Pin<&mut Self>, _before: BTreeSet<EntryId>) {
        self.as_mut().sync_selection_context();
        self.publish_total_count();
    }
    fn entry_receipt(&self, id: EntryId) -> Option<(String, hics_fm_vfs::LocalIdentity)> {
        let entry = self
            .rust()
            .row_by_id
            .get(&id)
            .and_then(|row| self.entry_at_row(*row))
            .or_else(|| self.rust().entries.iter().find(|entry| entry.id == id))?;
        Some((
            child_uri(self.rust().uri.as_ref()?, &entry.name).ok()?.to_string(),
            entry.local_identity?,
        ))
    }
    fn context_order(&self) -> Vec<(String, hics_fm_vfs::LocalIdentity)> {
        self.visible_order().into_iter().filter_map(|id| self.entry_receipt(id)).collect()
    }
    fn replace_context_ids(self: Pin<&mut Self>, ids: &[EntryId]) {
        let receipts: Vec<_> = ids.iter().filter_map(|id| self.entry_receipt(*id)).collect();
        self.rust()
            .selection_context
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .select_all(&receipts);
    }
    pub fn filter_state_json(&self) -> QString {
        let mode = match self.rust().filter.mode() {
            hics_fm_core::MatchMode::Plain => 0,
            hics_fm_core::MatchMode::Glob => 1,
            hics_fm_core::MatchMode::Regex => 2,
            hics_fm_core::MatchMode::Fuzzy => 3,
        };
        QString::from(
            &serde_json::json!({
                "text": self.rust().filter.needle(),
                "mode": mode,
                "caseSensitive": self.rust().filter_case_sensitive,
            })
            .to_string(),
        )
    }
    pub fn copy_filter(mut self: Pin<&mut Self>, owner: &Self) {
        let mode = match owner.rust().filter.mode() {
            hics_fm_core::MatchMode::Plain => 0,
            hics_fm_core::MatchMode::Glob => 1,
            hics_fm_core::MatchMode::Regex => 2,
            hics_fm_core::MatchMode::Fuzzy => 3,
        };
        let needle = QString::from(owner.rust().filter.needle());
        self.as_mut().set_filter(&needle, mode, owner.rust().filter_case_sensitive);
    }
    pub fn share_selection_context(mut self: Pin<&mut Self>, owner: &Self) {
        self.as_mut().copy_filter(owner);
        self.as_mut().rust_mut().selection_observation = None;
        self.as_mut().rust_mut().selection_context = Arc::clone(&owner.rust().selection_context);
        self.as_mut().rust_mut().selection_seen_revision = None;
        self.sync_selection_context();
    }
    pub fn sync_selection_context(mut self: Pin<&mut Self>) {
        loop {
            let owner = Arc::clone(&self.rust().selection_context);
            let (ids, revision, count, lead) = {
                let context = self
                    .rust()
                    .selection_context
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                let ids: Vec<_> = self
                    .rust()
                    .entries
                    .iter()
                    .filter_map(|entry| {
                        let uri = child_uri(self.rust().uri.as_ref()?, &entry.name).ok()?;
                        let identity = entry.local_identity?;
                        context.contains(uri.as_str(), &identity).then_some(entry.id)
                    })
                    .collect();
                (ids, context.revision(), context.len(), context.lead().unwrap_or("").to_string())
            };
            self.as_mut().rust_mut().selection.select_all(&ids);
            let changes: Vec<_> = self
                .rust()
                .row_by_id
                .iter()
                .map(|(id, row)| qobject::SelectionChange {
                    row: *row,
                    selected: self.rust().selection.contains(*id),
                })
                .collect();
            self.as_mut().update_selection(&changes);
            self.as_mut().publish_selected_count();
            // dataChanged and selectedCountChanged handlers may synchronously select,
            // navigate, or attach this projection to a different owner.
            let current_revision = self
                .rust()
                .selection_context
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .revision();
            if !Arc::ptr_eq(&owner, &self.rust().selection_context) || current_revision != revision
            {
                continue;
            }
            if self.rust().selection_seen_revision == Some(revision) {
                return;
            }
            self.as_mut().rust_mut().selection_seen_revision = Some(revision);
            self.as_mut().rust_mut().selection_revision = QString::from(&revision.to_string());
            self.as_mut().rust_mut().retained_selection_count =
                i32::try_from(count).unwrap_or(i32::MAX);
            self.as_mut().rust_mut().selection_lead_uri = QString::from(&lead);
            self.as_mut().selection_revision_changed();
            self.as_mut().retained_selection_count_changed();
            self.as_mut().selection_lead_uri_changed();
            self.as_mut().selection_context_changed();
            return;
        }
    }
    pub(crate) fn observe_selection_parent(mut self: Pin<&mut Self>) {
        let receipts: Vec<_> = self
            .rust()
            .entries
            .iter()
            .filter_map(|entry| {
                Some((
                    child_uri(self.rust().uri.as_ref()?, &entry.name).ok()?.to_string(),
                    entry.local_identity?,
                ))
            })
            .collect();
        let complete = receipts.len() == self.rust().entries.len();
        let observation = self.as_mut().rust_mut().selection_observation.take();
        if let Some(observation) = observation {
            self.rust()
                .selection_context
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .finish_observation(&observation, &receipts, complete);
        }
        self.as_mut().sync_selection_context();
    }
    /// One captured URI/identity observation; never resolve metadata on the UI thread.
    pub fn row_source_snapshot(&self, row: i32) -> QString {
        let state = self.rust();
        if state.busy {
            return QString::default();
        }
        let Some(parent) = state.uri.as_ref() else { return QString::default() };
        let Some(entry) = self.entry_at_row(row) else { return QString::default() };
        QString::from(&entry_source_snapshot(parent, entry).unwrap_or_default())
    }
    /// -1 means retry after pending work; -2 means invalid, missing or replaced.
    pub fn row_for_source_snapshot(&self, snapshot: &QString) -> i32 {
        let state = self.rust();
        if state.busy || state.refreshing || state.sorting || state.projecting {
            return -1;
        }
        let Some(parent) = state.uri.as_ref() else { return -2 };
        let Ok(sources) = crate::copy_sources::decode(&snapshot.to_string()) else { return -2 };
        if sources.len() != 1 || sources[0].expected.is_none() {
            return -2;
        }
        matching_visible_source_ids(parent, &state.entries, &state.visible, &sources)
            .first()
            .and_then(|id| state.row_by_id.get(id))
            .copied()
            .unwrap_or(-2)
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
        self.request_sort(field, descending, mixed, 0);
    }
    pub fn add_sort_key(self: Pin<&mut Self>, field: i32) {
        if decode_sort_field(field).is_none() {
            return;
        }
        let state = self.rust();
        let secondary = if field == state.sort_field {
            0
        } else if state.secondary_sort == field + 1 {
            -(field + 1)
        } else {
            field + 1
        };
        let args = (state.sort_field, state.sort_descending, state.mix_directories);
        self.request_sort(args.0, args.1, args.2, secondary);
    }
    pub fn set_folders_first(self: Pin<&mut Self>, enabled: bool) {
        let field = self.rust().sort_field;
        let descending = self.rust().sort_descending;
        let secondary = self.rust().secondary_sort;
        self.request_sort(field, descending, !enabled, secondary);
    }
    fn request_sort(
        mut self: Pin<&mut Self>,
        field: i32,
        descending: bool,
        mixed: bool,
        secondary: i32,
    ) {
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
            let extra = secondary_key(secondary);
            let enriched = async {
                let entries =
                    enrich_sort_metadata(entries, uri.clone(), sort_field, context.child()).await?;
                match extra {
                    Some((key, _)) => enrich_sort_metadata(entries, uri, key, context).await,
                    None => Ok(entries),
                }
            }
            .await;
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
                    EntrySort {
                        secondary: extra,
                        field: sort_field,
                        descending,
                        directories_first: !mixed,
                    },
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
                            model.as_mut().publish_total_count();
                            model.as_mut().set_mix_directories(mixed);
                            model.as_mut().set_error(QString::default());
                            model.as_mut().set_sort_field(field);
                            model.as_mut().set_secondary_sort(secondary);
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
                if let Some((uri, projection)) = pending {
                    model.resume_listing(uri, projection);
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
        let mode = match mode {
            1 => hics_fm_core::MatchMode::Glob,
            2 => hics_fm_core::MatchMode::Regex,
            3 => hics_fm_core::MatchMode::Fuzzy,
            _ => hics_fm_core::MatchMode::Plain,
        };
        // Re-applying an unchanged draft is not a new projection. A redundant
        // reset would discard the viewport's scroll even though no rows changed.
        if self.rust().filter.needle() == text
            && self.rust().filter.mode() == mode
            && self.rust().filter_case_sensitive == case_sensitive
        {
            return;
        }
        self.as_mut().rust_mut().filter.set_mode(mode);
        self.as_mut().rust_mut().filter_case_sensitive = case_sensitive;
        self.as_mut().rust_mut().filter.set_case_sensitive(case_sensitive);
        self.as_mut().rust_mut().filter.set_needle(&text);
        // User filter edits still have a coherent old entries/visible pair here.
        // Internal refresh/toggle-hidden rebuilds have their own cursor lifecycle.
        self.as_mut().filter_about_to_apply();
        self.as_mut().apply_filter();
        self.as_mut().filter_state_changed();
    }

    /// Publish the span of a filter error, converted from the parser's byte offsets into
    /// the units a QML string uses.
    ///
    /// The text the user typed is passed through the same preparation the filter applies
    /// to the needle, because the error's span indexes that prepared text. QML strings
    /// count UTF-16 code units, so a non-ASCII needle would shift the highlight if the
    /// byte offsets were taken as they are (REQ-SEARCH-002).
    fn set_filter_error_span(mut self: Pin<&mut Self>, span: Option<hics_fm_core::Span>) {
        let Some(span) = span else {
            // Not every failure points at text: the regex mode is unavailable for the whole
            // needle, and a normalization failure is not a range inside it.
            self.as_mut().set_filter_error_start(-1);
            self.as_mut().set_filter_error_length(0);
            return;
        };
        let needle = match hics_fm_unicode::prepare(self.rust().filter.needle()) {
            Ok(text) => text.original,
            Err(_) => self.rust().filter.needle().to_owned(),
        };
        // A range that does not land on character boundaries is a programming error, not
        // a user-facing one; it reports -1 rather than truncating a character.
        let (start, length) = match needle.get(span.clone()) {
            None => (-1_i64, 0_i64),
            Some(text) => {
                let before = needle.get(..span.start);
                (
                    before.map_or(0_i64, |text| text.encode_utf16().count() as i64),
                    text.encode_utf16().count() as i64,
                )
            },
        };
        let start = i32::try_from(start).unwrap_or(-1);
        let length = i32::try_from(length).unwrap_or(0);
        self.as_mut().set_filter_error_start(start);
        self.as_mut().set_filter_error_length(length);
    }

    /// Clear the filter and show every entry again.
    pub fn clear_filter(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().filter.clear();
        self.as_mut().filter_about_to_apply();
        self.as_mut().apply_filter();
        self.as_mut().filter_state_changed();
    }
    /// Rebuild the visible projection with the current filter applied.
    ///
    /// A pattern that cannot be applied leaves the previous projection in place and
    /// reports the reason, rather than emptying the list (REQ-SEARCH-011).
    pub(crate) fn apply_filter(mut self: Pin<&mut Self>) {
        // The name text is a temporary, so it is materialised before the borrow.
        //
        // It is the lossy text of the raw name bytes — what the row shows — rather than
        // `display_one_line`, which adds visible `\\`, `\\n` and `\\u{FFFD}` escapes for
        // controls and invalid bytes: a user typing the name they see must find the file.
        let filter_names: Vec<String> = self
            .rust()
            .entries
            .iter()
            .map(|entry| String::from_utf8_lossy(entry.name.as_bytes()).into_owned())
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
        for (index, (entry, name)) in
            self.rust().entries.iter().zip(filter_names.iter()).enumerate()
        {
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
                    match make_row(&uri, entry, &self.rust().mime_rows) {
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
                self.as_mut().set_filter_error_span(None);
                // Filtering changes visibility, not existence: retain hidden identities.
                self.as_mut().publish_visible_selection();
                self.as_mut().publish_total_count();
            },
            Err(error) => {
                // Keep the previous result: an unusable pattern must not blank the list.
                self.as_mut().rust_mut().visible = previous;
                let (code, span) = match (&error, error.span()) {
                    (hics_fm_core::FilterError::QueryParse { code, .. }, Some((_, span))) => {
                        (query_error_code(*code), Some(span))
                    },
                    (hics_fm_core::FilterError::RegexUnavailable, _) => {
                        ("filter_regex_unavailable", None)
                    },
                    (hics_fm_core::FilterError::InvalidGlob, _) => ("filter_invalid_glob", None),
                    _ => ("filter_normalization_failed", None),
                };
                // The range goes to QML so the bar can mark the offending text
                // (REQ-SEARCH-002); without it the message alone would say "not a number"
                // without saying which part of what the user typed is the number.
                self.as_mut().set_filter_error(message(code, &[]));
                self.as_mut().set_filter_error_span(span);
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
                secondary: secondary_key(self.rust().secondary_sort),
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
                    make_row(uri, entry, &self.rust().mime_rows)
                        .map(|entry| qobject::RowInsertion { row: *row, entry })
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
            if let Some((uri, projection)) = pending {
                self.resume_listing(uri, projection);
                return -1;
            }
            return current;
        }
        self.as_mut().set_show_hidden(next);
        if !self.rust().filter.needle().is_empty() {
            self.as_mut().apply_filter();
        } else {
            self.as_mut().publish_visible_selection();
        }
        // Remember the change for this folder (REQ-VIEW-001); the disk write is debounced.
        self.as_mut().remember_view();
        let pending = self.as_mut().rust_mut().pending_navigation.take();
        if let Some((uri, projection)) = pending {
            self.resume_listing(uri, projection);
            return -1;
        }
        // An active filter may have changed the row order/count again.
        identity.and_then(|id| self.rust().row_by_id.get(&id).copied()).unwrap_or_else(|| {
            let count = i32::try_from(self.rust().visible.len()).unwrap_or(i32::MAX);
            if count == 0 { -1 } else { cursor.max(0).min(count - 1) }
        })
    }
    /// Apply the remembered view state for `uri`, or its nearest ancestor's (REQ-VIEW-002).
    ///
    /// Called before the first batch arrives so the listing is drawn in the right mode and
    /// sort from the start, rather than being re-sorted after it appears.
    fn apply_remembered_view(mut self: Pin<&mut Self>, uri: &Uri) {
        let (path, important) = folder_state_key(uri);
        let key = hics_fm_core::FolderKey { path: &path, important };
        let state = crate::view_store::store(|store| store.resolve(&key));
        self.as_mut().set_sort_field(state.sort_field);
        self.as_mut().set_secondary_sort(state.secondary_sort);
        self.as_mut().set_show_hidden(state.show_hidden);
        self.as_mut().set_sort_descending(state.sort_descending);
    }

    fn tree_context_order(&self) -> Vec<(String, hics_fm_vfs::LocalIdentity)> {
        let Some(root) = self.rust().uri.as_ref() else { return Vec::new() };
        let rows = tree_state(self.rust()).rows(root);
        let sources =
            self.rust().tree_sources.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        rows.into_iter()
            .filter_map(|row| {
                let source = crate::copy_sources::decode(sources.get(row.uri.as_str())?)
                    .ok()?
                    .into_iter()
                    .next()?;
                Some((source.uri.to_string(), source.expected?))
            })
            .collect()
    }
    fn tree_selected_receipts(&self) -> Vec<(String, hics_fm_vfs::LocalIdentity)> {
        let order = self.tree_context_order();
        let context =
            self.rust().selection_context.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        order.into_iter().filter(|(uri, identity)| context.contains(uri, identity)).collect()
    }
    pub fn tree_select_uri(mut self: Pin<&mut Self>, path: &QString, modifiers: i32) {
        let order = self.tree_context_order();
        let Some(target) = order.iter().find(|(uri, _)| uri == &path.to_string()) else { return };
        self.rust()
            .selection_context
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .select(target, modifiers, &order);
        self.as_mut().sync_selection_context();
    }
    pub fn tree_move_selection_cursor(mut self: Pin<&mut Self>, path: &QString) {
        if self.rust().busy || self.rust().projecting {
            return;
        }
        let uri = path.to_string();
        let visible = self.rust().uri.as_ref().is_some_and(|root| {
            tree_state(self.rust()).rows(root).iter().any(|row| row.uri.as_str() == uri)
        });
        if !visible {
            return;
        }
        self.rust()
            .selection_context
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .move_lead(uri);
        self.as_mut().sync_selection_context();
    }
    pub fn tree_anchor_range(mut self: Pin<&mut Self>, path: &QString) {
        let uri = path.to_string();
        if self.tree_context_order().iter().any(|(visible, _)| visible == &uri) {
            self.rust()
                .selection_context
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .anchor_if_absent(uri);
            self.as_mut().sync_selection_context();
        }
    }
    pub fn tree_select_sources(mut self: Pin<&mut Self>, sources: &QString) -> i32 {
        let text = sources.to_string();
        let wanted = if text == "[]" {
            Vec::new()
        } else {
            let Ok(sources) = crate::copy_sources::decode(&text) else { return -1 };
            sources
        };
        let order: Vec<_> = self
            .tree_context_order()
            .into_iter()
            .filter(|(uri, identity)| {
                wanted
                    .iter()
                    .any(|source| source.uri.as_str() == uri && source.expected == Some(*identity))
            })
            .collect();
        self.rust()
            .selection_context
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .select_all(&order);
        self.as_mut().sync_selection_context();
        i32::try_from(order.len()).unwrap_or(i32::MAX)
    }
    pub fn tree_select_all(mut self: Pin<&mut Self>) {
        let order = self.tree_context_order();
        self.rust()
            .selection_context
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .select_all(&order);
        self.as_mut().sync_selection_context();
    }
    pub fn tree_invert_selection(mut self: Pin<&mut Self>) {
        let order = self.tree_context_order();
        self.rust()
            .selection_context
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .invert(&order);
        self.as_mut().sync_selection_context();
    }
    pub fn tree_clear_selection(self: Pin<&mut Self>) {
        self.clear_selection();
    }
    pub fn tree_selected_sources_json(&self) -> QString {
        let sources: Vec<_> = self
            .tree_selected_receipts()
            .into_iter()
            .filter_map(|(uri, identity)| {
                Some(crate::copy_sources::Source {
                    uri: Uri::parse(&uri).ok()?,
                    expected: Some(identity),
                })
            })
            .collect();
        if sources.is_empty() {
            return QString::from("[]");
        }
        QString::from(&crate::copy_sources::encode(&sources).unwrap_or_default())
    }
    pub fn tree_selected_uris_json(&self) -> QString {
        let uris: Vec<_> = self.tree_selected_receipts().into_iter().map(|(uri, _)| uri).collect();
        if uris.len() > 10_000 {
            return QString::default();
        }
        let encoded = serde_json::to_string(&uris).unwrap_or_default();
        if encoded.len() > crate::copy_sources::MAX_BYTES {
            return QString::default();
        }
        QString::from(&encoded)
    }
    pub fn tree_selected_count(&self) -> i32 {
        i32::try_from(self.tree_selected_receipts().len()).unwrap_or(i32::MAX)
    }
    pub fn tree_selection_lead_uri(&self) -> QString {
        self.selection_lead_uri().clone()
    }
    pub fn tree_is_selected(&self, path: &QString) -> bool {
        self.tree_selected_receipts().iter().any(|(uri, _)| uri == &path.to_string())
    }

    /// Record the current view state for the folder being shown (REQ-VIEW-001/006).
    ///
    /// The write is debounced by the caller; this only updates the in-memory store.
    /// Rebuild the tree root from the current listing, keeping the open set.
    pub fn tree_reset(&self) {
        let state = self.rust();
        state.tree_epoch.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        {
            let mut cancellation =
                state.tree_cancellation.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            cancellation.cancel();
            *cancellation = state.cancellation.child_token();
        }
        let Some(root) = state.uri.clone() else { return };
        // The tree follows the visible projection, so hidden entries and filtered-out rows
        // do not appear in it either.
        let children: Vec<(hics_fm_core::EntryId, hics_fm_core::EntryName, bool)> = state
            .visible
            .iter()
            .filter_map(|source| state.entries.get(*source))
            .map(|entry| (entry.id, entry.name.clone(), entry.kind == EntryKind::Directory))
            .collect();
        {
            let mut sources =
                state.tree_sources.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            sources.clear();
            let mut source_bytes = 0usize;
            for entry in state.visible.iter().filter_map(|source| state.entries.get(*source)) {
                if let (Ok(uri), Some(snapshot)) =
                    (child_uri(&root, &entry.name), entry_source_snapshot(&root, entry))
                {
                    source_bytes = source_bytes.saturating_add(uri.as_str().len() + snapshot.len());
                    if source_bytes > 16 * 1024 * 1024 || sources.len() >= 100_000 {
                        break;
                    }
                    sources.insert(uri.to_string(), snapshot);
                }
            }
        }
        let mut fresh = hics_fm_core::TreeState::new_raw(root.clone(), children);
        let expanded = crate::view_store::expanded(&root);
        fresh.restore_expanded(&expanded);
        // `state.tree` is a OnceLock, so writing a fresh state with `set` succeeds only the
        // first time; every later reset was silently dropped by `let _ =`, and the tree then
        // kept the snapshot from whichever folder happened to be current first. Replacing
        // the guarded value is what makes a reset actually reset.
        match state.tree.get() {
            Some(cell) => match cell.lock() {
                Ok(mut current) => *current = fresh,
                Err(poisoned) => *poisoned.into_inner() = fresh,
            },
            None => {
                // Reached only from the `None` branch above, so this set cannot fail.
                let _ = state.tree.set(std::sync::Mutex::new(fresh));
            },
        }
    }

    /// Open a directory row in the tree; `true` means its listing has to be fetched.
    pub fn tree_expand(&self, path: &QString) -> bool {
        let Ok(uri) = Uri::parse(&path.to_string()) else { return false };
        let mut tree = tree_state(self.rust());
        let fetch = tree.begin_expand(&uri);
        if let Some(root) = self.rust().uri.as_ref() {
            crate::view_store::remember_tree(root, &tree.expanded_uris());
        }
        fetch
    }

    /// Close a directory row in the tree.
    pub fn tree_collapse(&self, path: &QString) {
        if let Ok(uri) = Uri::parse(&path.to_string()) {
            let mut tree = tree_state(self.rust());
            tree.collapse(&uri);
            if let Some(root) = self.rust().uri.as_ref() {
                crate::view_store::remember_tree(root, &tree.expanded_uris());
            }
        }
    }

    /// Deliver a directory's children; `failed` stops the loading indicator.
    pub fn tree_set_children(
        mut self: Pin<&mut Self>,
        path: &QString,
        names_json: &QString,
        failed: bool,
    ) {
        self.update_tree_children(path, names_json, failed);
        self.as_mut().tree_rows_changed();
    }
    fn update_tree_children(&self, path: &QString, names_json: &QString, failed: bool) {
        let Ok(uri) = Uri::parse(&path.to_string()) else { return };
        let mut state = tree_state(self.rust());
        if failed {
            state.set_failed(&uri);
            return;
        }
        let Ok(values) = serde_json::from_str::<Vec<serde_json::Value>>(&names_json.to_string())
        else {
            state.set_failed(&uri);
            return;
        };
        let parsed = values
            .iter()
            .enumerate()
            .map(|(index, value)| {
                // Legacy string fixtures are only accepted for the existing low-level probes.
                if let Some(name) = value.as_str() {
                    return hics_fm_core::EntryName::new(name.as_bytes().to_vec()).ok().map(
                        |raw| {
                            let directory = uri_child_is_directory(&uri, name, self.rust());
                            (
                                hics_fm_core::EntryId(u64::try_from(index).unwrap_or(0)),
                                raw,
                                directory,
                            )
                        },
                    );
                }
                let child = Uri::parse(value["uri"].as_str()?).ok()?;
                let raw = child.local_bytes();
                let split = raw.iter().rposition(|b| *b == b'/')?;
                let parent = if split == 0 { b"/".as_slice() } else { &raw[..split] };
                if parent != uri.local_bytes() {
                    return None;
                }
                let name = hics_fm_core::EntryName::new(raw[split + 1..].to_vec()).ok()?;
                let id = value["id"].as_str()?.parse::<u64>().ok()?;
                Some((hics_fm_core::EntryId(id), name, value["directory"].as_bool()?))
            })
            .collect::<Option<Vec<_>>>();
        match parsed {
            Some(children)
                if state.loaded_entry_count().saturating_add(children.len()) <= 100_000 =>
            {
                let mut sources = self
                    .rust()
                    .tree_sources
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                // A new observation invalidates old snapshots under this parent. Selection
                // keeps its own frozen source and admission must compare it on execution.
                sources.retain(|key, _| {
                    key.rsplit_once('/').map(|(parent, _)| parent)
                        != Some(uri.as_str().trim_end_matches('/'))
                });
                let mut source_bytes: usize =
                    sources.iter().map(|(uri, snapshot)| uri.len() + snapshot.len()).sum();
                for value in &values {
                    let Some(snapshot) = value["sourceSnapshot"].as_str() else { continue };
                    let Ok(decoded) = crate::copy_sources::decode(snapshot) else { continue };
                    if decoded.len() == 1
                        && decoded[0].expected.is_some()
                        && value["uri"].as_str() == Some(decoded[0].uri.as_str())
                    {
                        source_bytes = source_bytes
                            .saturating_add(decoded[0].uri.as_str().len() + snapshot.len());
                        if source_bytes > 16 * 1024 * 1024 || sources.len() >= 100_000 {
                            break;
                        }
                        sources.insert(decoded[0].uri.to_string(), snapshot.to_string());
                    }
                }
                state.set_children_raw(&uri, children);
            },
            _ => state.set_failed(&uri),
        }
    }

    /// The flattened tree as a JSON array of rows.
    pub fn tree_rows_json(&self) -> QString {
        let Some(root) = self.rust().uri.clone() else { return QString::from("[]") };
        let state = tree_state(self.rust());
        let sources =
            self.rust().tree_sources.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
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
                    "failed": row.failed,
                    "uri": row.uri.as_str(),
                    "sourceSnapshot": sources.get(row.uri.as_str()).map(String::as_str).unwrap_or(""),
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
        let (path, important) = folder_state_key(uri);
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
        let (path, important) = folder_state_key(&uri);
        let key = hics_fm_core::FolderKey { path: &path, important };
        let changed = crate::view_store::store(|store| {
            let state = hics_fm_core::ViewState { column_widths: widths, ..store.resolve(&key) };
            store.remember_if_changed(&key, &state)
        });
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
                let name = String::from_utf8_lossy(entry.name.as_bytes()).into_owned();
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
        let (path, important) = folder_state_key(&uri);
        let key = hics_fm_core::FolderKey { path: &path, important };
        let changed = crate::view_store::store(|store| {
            let state = hics_fm_core::ViewState {
                sort_field: self.rust().sort_field,
                secondary_sort: self.rust().secondary_sort,
                sort_descending: self.rust().sort_descending,
                show_hidden: self.rust().show_hidden,
                ..store.resolve(&key)
            };
            store.remember_if_changed(&key, &state)
        });
        if changed {
            crate::view_store::request_save();
        }
    }

    fn resume_listing(mut self: Pin<&mut Self>, uri: Uri, projection: bool) {
        self.as_mut().rust_mut().loading_projection = projection;
        self.as_mut().start_listing(uri);
        self.as_mut().rust_mut().loading_projection = false;
    }
    fn start_listing(mut self: Pin<&mut Self>, uri: Uri) {
        if !self.rust().loading_projection {
            let path = QString::from(uri.as_str());
            self.as_mut().begin_selection_navigation(&path);
        }
        self.as_mut().apply_remembered_view(&uri);
        if self.rust().pending_created.as_ref().is_some_and(|pending| pending.parent != uri) {
            self.as_mut().rust_mut().pending_created = None;
        }
        self.as_mut().clear_type_ahead();
        if self.rust().projecting {
            let projection = self.rust().loading_projection;
            self.as_mut().rust_mut().pending_navigation = Some((uri, projection));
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
        self.as_mut().rust_mut().watch_gate = Default::default();
        self.as_mut().set_refreshing(false);
        self.as_mut().rust_mut().entry_serial = 0;
        let observation = self
            .rust()
            .selection_context
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .begin_observation(uri.as_str());
        self.as_mut().rust_mut().selection_observation = Some(observation);
        self.as_mut().rust_mut().uri = Some(uri.clone());
        self.as_mut().rust_mut().entries = Arc::new(Vec::new());
        self.as_mut().rust_mut().visible.clear();
        self.as_mut().rust_mut().row_by_id.clear();
        self.as_mut().set_selected_count(0);
        self.as_mut().set_total_count(0);
        self.as_mut().clear_rows();
        self.as_mut().set_busy(true);
        self.as_mut().set_location(QString::from(location_text(&uri)));
        self.as_mut().set_error(QString::default());
        self.as_mut().set_listing_failure(QString::default());
        self.as_mut().start_watching(uri.clone());
        let qt_thread = self.qt_thread();
        let descending = self.rust().sort_descending;
        let field = decode_sort_field(self.rust().sort_field).unwrap_or_default();
        let sort = EntrySort {
            secondary: secondary_key(self.rust().secondary_sort),
            field,
            descending,
            directories_first: !self.rust().mix_directories,
        };
        let mime_rows = Arc::clone(&self.rust().mime_rows);
        runtime.spawn(async move {
            let result = collect(&uri, context, sort, false, Arc::clone(&mime_rows)).await;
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
                            .map(|entry| make_row(&uri, entry, &mime_rows))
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
                            model.as_mut().observe_selection_parent();
                            model.as_mut().set_busy(false);
                            if model.rust().generation != generation {
                                return;
                            }
                            model.as_mut().publish_pending_created(generation);
                        }
                    });
                },
                Err(error) => {
                    let failure = listing_failure_kind(&error);
                    let message = error.to_string();
                    let _ = qt_thread.queue(move |mut model| {
                        if model.rust().generation == generation {
                            model.as_mut().set_listing_failure(QString::from(failure));
                            model.as_mut().set_error(QString::from(&message));
                            model.as_mut().set_busy(false);
                        }
                    });
                },
            }
        });
    }
}

fn listing_failure_kind(error: &VfsError) -> &'static str {
    match error {
        VfsError::Timeout => "timeout",
        VfsError::Io { source, .. } if source.raw_os_error() == Some(libc::ESTALE) => "stale",
        VfsError::Io { source, .. } if source.raw_os_error() == Some(libc::ENOTCONN) => {
            "disconnected"
        },
        VfsError::NotFound { .. } => "missing",
        VfsError::PermissionDenied { .. } => "denied",
        _ => "other",
    }
}

/// Bit positions of the open layers for [`FolderModel::escape_layer`], mirroring the
/// interface's own flags so a call site reads as a set rather than seven booleans.
pub(crate) mod escape_flags {
    /// The filter field has text.
    pub(crate) const FILTER: u32 = 1;
    /// The quick view is open.
    pub(crate) const QUICK_VIEW: u32 = 2;
    /// A modal dialog is open.
    pub(crate) const DIALOG: u32 = 4;
    /// A context menu is open.
    pub(crate) const MENU: u32 = 8;
    /// A rename field is active.
    pub(crate) const RENAME: u32 = 16;
    /// A new-folder field is active.
    pub(crate) const NEW_FOLDER: u32 = 32;
    /// The type-ahead buffer has text.
    pub(crate) const TYPE_AHEAD: u32 = 64;
}

pub(crate) use crate::row::{
    compare_entries, decode_sort_field, enrich_sort_metadata, make_row, sort_indices,
};

/// Bounded one-level listing with exact URIs and getdents type information.
async fn list_tree_children(
    uri: &Uri,
    context: OpContext,
    show_hidden: bool,
) -> Result<String, VfsError> {
    let mut options = ListOptions::default();
    options.include_hidden = show_hidden;
    options.stat_all = true;
    options.stat_sync = StatSync::Refresh;
    let mut stream = LocalBackend.list(uri, options, context.child())?;
    let result = async {
        let mut rows = Vec::new();
        let mut bytes_used = 0_usize;
        let mut complete = false;
        while let Some(batch) = stream.next().await {
            context.copy_step().await?;
            let batch = batch?;
            for entry in batch.entries {
                let child = child_uri(uri, &entry.name).map_err(|e| VfsError::InvalidInput(e.to_string()))?;
                bytes_used += child.as_str().len();
                if rows.len() >= 100_000 || bytes_used > 16*1024*1024 {
                    return Err(VfsError::InvalidInput("tree listing budget exceeded".into()));
                }
                let kind = if entry.kind == EntryKind::Unknown {
                    LocalBackend.stat(&child, hics_fm_vfs::Follow::NoFollow, StatSync::Refresh, context.child()).await?.kind
                } else { entry.kind };
                let snapshot = entry_source_snapshot(uri, &entry).unwrap_or_default();
                bytes_used += snapshot.len();
                if bytes_used > 16*1024*1024 { return Err(VfsError::InvalidInput("tree snapshot budget exceeded".into())); }
                rows.push(serde_json::json!({"id":entry.id.0.to_string(),"uri":child.as_str(),"directory":kind == EntryKind::Directory,"sourceSnapshot":snapshot}));
            }
            if batch.complete { complete = true; break; }
        }
        if !complete { return Err(VfsError::InvalidInput("tree listing ended before EOF".into())); }
        serde_json::to_string(&rows).map_err(|e| VfsError::InvalidInput(e.to_string()))
    }.await;
    let closed = stream.close().await.map_err(|e| VfsError::Worker(e.to_string()));
    match result {
        Ok(rows) => {
            closed?;
            Ok(rows)
        },
        Err(error) => Err(error),
    }
}

pub(crate) async fn collect(
    uri: &Uri,
    context: OpContext,
    sort: EntrySort,
    refresh: bool,
    mime_rows: Arc<crate::row::MimeRows>,
) -> Result<Vec<DirEntry>, VfsError> {
    use hics_fm_vfs::mounts::{self, MountIssue, MountedKind};
    context.check()?;
    let Some((kind, id)) = mounts::listing_mount(uri).await else {
        return collect_once(uri, context, sort, refresh, false, mime_rows).await;
    };
    let _visible = mounts::Foreground::start(id);
    let mut child = context.child();
    let now = std::time::Instant::now();
    let limit = now + std::time::Duration::from_secs(30);
    let end = child.deadline.map_or(limit, |deadline| deadline.min(limit));
    child.deadline = Some(end);
    let token = child.cancellation.clone();
    let work = async {
        let result =
            collect_once(uri, child.child(), sort, false, true, Arc::clone(&mime_rows)).await;
        if kind == MountedKind::Nfs
            && matches!(&result,Err(VfsError::Io{source,..}) if source.raw_os_error()==Some(libc::ESTALE))
        {
            mounts::mark(id, Some(MountIssue::Stale));
            mime_rows.write().unwrap_or_else(std::sync::PoisonError::into_inner).clear();
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            let retry = collect_once(uri, child.child(), sort, false, true, mime_rows).await;
            if retry.is_ok() {
                mounts::mark(id, None);
            }
            return retry;
        }
        if kind == MountedKind::Fuse
            && matches!(&result, Err(VfsError::Io{source,..}) if matches!(source.raw_os_error(),Some(libc::ENOTCONN|libc::EIO)))
        {
            mounts::mark(id, Some(MountIssue::Disconnected));
            mime_rows.write().unwrap_or_else(std::sync::PoisonError::into_inner).clear();
        } else if result.is_ok() {
            mounts::mark(id, None);
        }
        result
    };
    tokio::select! {
        _=token.cancelled()=>Err(VfsError::Cancelled),
        _=tokio::time::sleep_until(end.into())=>{token.cancel();Err(VfsError::Timeout)},
        result=work=>result,
    }
}

async fn collect_once(
    uri: &Uri,
    context: OpContext,
    sort: EntrySort,
    refresh: bool,
    mounted: bool,
    mime_rows: Arc<crate::row::MimeRows>,
) -> Result<Vec<DirEntry>, VfsError> {
    let mut options = ListOptions::default();
    options.include_hidden = true;
    // Size and modification-time columns need the metadata for every entry, not only when
    // sorting by one of those fields.
    options.stat_all = true;
    options.stat_sync = if refresh { StatSync::Refresh } else { StatSync::Cached };
    let mut stream = LocalBackend.list(uri, options, context.child())?;
    let mut entries = Vec::new();
    let mut complete = false;
    let mut first = mounted;
    loop {
        let next = if first {
            first = false;
            tokio::time::timeout(hics_fm_vfs::mounts::FIRST_BATCH, stream.next())
                .await
                .map_err(|_| VfsError::Timeout)?
        } else {
            stream.next().await
        };
        let Some(batch) = next else { break };
        let batch = batch?;
        complete |= batch.complete;
        entries.extend(batch.entries);
    }
    stream.close().await.map_err(|error| VfsError::InvalidInput(error.to_string()))?;
    if !complete {
        return Err(VfsError::Cancelled);
    }
    // Bound concurrent MIME/sniff workers across all cached columns and windows.
    static MIME_WORKERS: std::sync::LazyLock<tokio::sync::Semaphore> =
        std::sync::LazyLock::new(|| tokio::sync::Semaphore::new(8));
    let wait_deadline = async {
        match context.deadline {
            Some(deadline) => tokio::time::sleep_until(deadline.into()).await,
            None => std::future::pending::<()>().await,
        }
    };
    let permit = tokio::select! {
        biased;
        _ = context.cancellation.cancelled() => return Err(VfsError::Cancelled),
        _ = wait_deadline => return Err(VfsError::Timeout),
        permit = MIME_WORKERS.acquire() => permit.map_err(|_| VfsError::Cancelled)?,
    };
    let uri = uri.clone();
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        context.check()?;
        let values = crate::row::collect_mimes(&uri, &entries, &context)?;
        entries.sort_by(|a, b| compare_entries(sort, a, b));
        context.check()?;
        let mut cache = mime_rows.write().unwrap_or_else(std::sync::PoisonError::into_inner);
        context.check()?;
        *cache = values;
        Ok(entries)
    })
    .await
    .map_err(|error| VfsError::InvalidInput(error.to_string()))?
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

/// Location keys, child URIs and source identity checks shared with the model.
///
/// These sit beside the controller rather than inside it because they are pure functions of
/// a URI and an entry: keeping them out of the CXX-Qt bridge module keeps `model.rs` to the
/// bridge plus its lifecycle, and lets `model_support_tests` exercise them directly.
#[path = "model_support.rs"]
mod support;
pub(crate) use support::{canonical_location_uri, matching_visible_source_ids};

/// The address-bar text for a folder: exact bytes when they are printable, else the URI.
pub(crate) fn location_text(uri: &Uri) -> &str {
    std::str::from_utf8(uri.local_bytes())
        .ok()
        .filter(|path| !hics_fm_core::needs_text_escaping(path))
        .unwrap_or(uri.as_str())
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

type CheckedTrashSource = (Uri, std::path::PathBuf, hics_fm_vfs::LocalIdentity);

/// Group only component ancestors, preserving raw path bytes. The shallowest selected
/// source owns the complete subtree; preflight below must prove it is a directory.
fn tree_trash_groups(mut sources: Vec<CheckedTrashSource>) -> Vec<Vec<CheckedTrashSource>> {
    sources.sort_by_key(|(_, path, _)| path.components().count());
    let mut roots: BTreeMap<std::path::PathBuf, usize> = BTreeMap::new();
    let mut groups: Vec<Vec<CheckedTrashSource>> = Vec::new();
    for source in sources {
        let root = source.1.ancestors().skip(1).find_map(|parent| roots.get(parent).copied());
        if let Some(index) = root {
            groups[index].push(source);
        } else {
            roots.insert(source.1.clone(), groups.len());
            groups.push(vec![source]);
        }
    }
    groups
}

/// Observe on the worker only. Never replace a captured identity with fresh metadata.
/// Each intermediate path is checked once per disjoint root, without following links.
async fn preflight_tree_trash(
    group: &[CheckedTrashSource],
    generation: u64,
    cancellation: &CancellationToken,
) -> Result<(), String> {
    let Some((_, root, _)) = group.first() else { return Ok(()) };
    let mut observed = BTreeMap::new();
    for (uri, path, expected) in group {
        if path.components().any(|part| {
            matches!(part, std::path::Component::ParentDir | std::path::Component::CurDir)
        }) {
            return Err(message(codes::SOURCE_CHANGED, &[]).to_string());
        }
        if cancellation.is_cancelled() {
            return Err("Операция отменена".into());
        }
        let metadata = LocalBackend
            .stat(
                uri,
                hics_fm_vfs::Follow::NoFollow,
                StatSync::Refresh,
                OpContext::new(DirGeneration(generation)),
            )
            .await
            .map_err(|error| error.to_string())?;
        if !metadata.local_identity.is_some_and(|actual| expected.matches_observation(actual)) {
            return Err(message(codes::SOURCE_CHANGED, &[]).to_string());
        }
        observed.insert(path.clone(), metadata.kind);
    }
    for (_, path, _) in group.iter().skip(1) {
        for parent in path.ancestors().skip(1) {
            if !parent.starts_with(root) {
                return Err(message(codes::SOURCE_CHANGED, &[]).to_string());
            }
            let kind = if let Some(kind) = observed.get(parent) {
                *kind
            } else {
                if cancellation.is_cancelled() {
                    return Err("Операция отменена".into());
                }
                let uri = Uri::from_absolute_bytes(parent.as_os_str().as_bytes())
                    .map_err(|error| error.to_string())?;
                let metadata = LocalBackend
                    .stat(
                        &uri,
                        hics_fm_vfs::Follow::NoFollow,
                        StatSync::Refresh,
                        OpContext::new(DirGeneration(generation)),
                    )
                    .await
                    .map_err(|error| error.to_string())?;
                observed.insert(parent.to_path_buf(), metadata.kind);
                metadata.kind
            };
            if kind != EntryKind::Directory {
                return Err(message(codes::SOURCE_CHANGED, &[]).to_string());
            }
            if parent == root {
                break;
            }
        }
    }
    if cancellation.is_cancelled() {
        return Err("Операция отменена".into());
    }
    Ok(())
}

/// Freeze the listed identity together with its exact URI/path, without filesystem access.
fn checked_trash_source(
    uri: Uri,
    expected: Option<hics_fm_vfs::LocalIdentity>,
) -> Result<CheckedTrashSource, QString> {
    let expected = expected.ok_or_else(|| message(codes::MISSING_SOURCE_IDENTITY, &[]))?;
    let path = local_path_of(&uri).ok_or_else(|| message(codes::SOURCE_CHANGED, &[]))?;
    Ok((uri, path, expected))
}

/// Decode without looking at the current view or silently accepting URI-only sources.
fn destructive_sources(text: &str) -> Result<Vec<crate::copy_sources::Source>, String> {
    let sources = crate::copy_sources::decode(text)?;
    if sources.iter().any(|source| source.expected.is_none()) {
        return Err(message(codes::MISSING_SOURCE_IDENTITY, &[]).to_string());
    }
    Ok(sources)
}

/// Tree destructive snapshots refuse repeated records rather than inheriting the
/// clipboard decoder's deduplication policy. Other APIs retain their existing policy.
fn strict_tree_sources(text: &str) -> Result<Vec<crate::copy_sources::Source>, String> {
    let sources = destructive_sources(text)?;
    let records: Vec<serde_json::Value> =
        serde_json::from_str(text).map_err(|error| error.to_string())?;
    if records.len() != sources.len() {
        return Err("Повторяющийся источник в снимке выделения.".into());
    }
    Ok(sources)
}

fn source_names_snapshot(text: &str) -> Result<String, String> {
    let names = destructive_sources(text)?
        .into_iter()
        .map(|source| {
            let bytes = source.uri.local_bytes();
            let name = bytes.rsplit(|byte| *byte == b'/').next().unwrap_or_default();
            EntryName::new(name.to_vec())
                .map(|name| name.display_one_line().into_owned())
                .map_err(|error| error.to_string())
        })
        .collect::<Result<Vec<_>, _>>()?;
    let encoded = serde_json::to_string(&names).map_err(|error| error.to_string())?;
    if encoded.len() > crate::copy_sources::MAX_BYTES {
        return Err("source_names_snapshot_limit".into());
    }
    Ok(encoded)
}

#[cfg(test)]
mod destructive_sources_tests {
    use super::*;

    #[test]
    fn tree_trash_admission_refuses_duplicate_and_conflicting_source_records() -> Result<(), String>
    {
        let source = crate::copy_sources::Source {
            uri: Uri::parse("file:///parent/item").map_err(|error| error.to_string())?,
            expected: Some(hics_fm_vfs::LocalIdentity {
                device_major: 0,
                device_minor: 1,
                inode: 42,
                mount_id: None,
                birth: None,
            }),
        };
        let duplicate = crate::copy_sources::encode(&[source.clone(), source.clone()])?;
        assert!(strict_tree_sources(&duplicate).is_err());
        // The shared decoder's established clipboard/flat behavior is unchanged.
        assert_eq!(destructive_sources(&duplicate)?, vec![source.clone()]);
        let mut conflict = source.clone();
        conflict.expected = conflict.expected.map(|mut identity| {
            identity.inode += 1;
            identity
        });
        assert!(
            strict_tree_sources(&crate::copy_sources::encode(&[source.clone(), conflict])?)
                .is_err()
        );
        assert_eq!(
            strict_tree_sources(&crate::copy_sources::encode(&[source.clone()])?)?,
            vec![source]
        );
        Ok(())
    }

    #[test]
    fn tree_trash_groups_component_ancestors_without_lossy_prefixes() -> Result<(), String> {
        let identity = hics_fm_vfs::LocalIdentity {
            device_major: 0,
            device_minor: 1,
            inode: 42,
            mount_id: None,
            birth: None,
        };
        let sources = [
            b"/a/raw-\xff/child".as_slice(),
            b"/a/raw-\xff",
            b"/a/raw-\xff-other/item",
            b"/b/file",
        ]
        .into_iter()
        .map(|path| {
            let uri = Uri::from_absolute_bytes(path).map_err(|error| error.to_string())?;
            checked_trash_source(uri, Some(identity)).map_err(|error| error.to_string())
        })
        .collect::<Result<Vec<_>, _>>()?;
        let groups = tree_trash_groups(sources);
        assert_eq!(groups.len(), 3);
        let nested = groups.iter().find(|group| group.len() == 2).ok_or("nested group")?;
        assert_eq!(nested[0].1.as_os_str().as_bytes(), b"/a/raw-\xff");
        assert_eq!(nested[1].1.as_os_str().as_bytes(), b"/a/raw-\xff/child");
        Ok(())
    }

    #[tokio::test]
    async fn tree_trash_preflight_refuses_changed_child_symlink_ancestor_and_cancellation()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let directory = root.path().join("parent");
        std::fs::create_dir(&directory)?;
        std::fs::write(directory.join("child"), b"original")?;
        async fn captured(path: &Path) -> Result<CheckedTrashSource, Box<dyn std::error::Error>> {
            let uri = Uri::from_absolute_bytes(path.as_os_str().as_bytes())?;
            let metadata = LocalBackend
                .stat(
                    &uri,
                    hics_fm_vfs::Follow::NoFollow,
                    StatSync::Refresh,
                    OpContext::new(DirGeneration(1)),
                )
                .await?;
            checked_trash_source(uri, metadata.local_identity)
                .map_err(|error| error.to_string().into())
        }
        let group = vec![captured(&directory).await?, captured(&directory.join("child")).await?];
        let cancellation = CancellationToken::new();
        assert!(preflight_tree_trash(&group, 1, &cancellation).await.is_ok());
        let mut weaker = group.clone();
        for (_, _, identity) in &mut weaker {
            identity.mount_id = None;
            identity.birth = None;
        }
        assert!(preflight_tree_trash(&weaker, 1, &cancellation).await.is_ok());
        // Frozen optional fields may be strengthened by a later observation;
        // these checks do not turn check-then-rename into an atomic inode condition.

        std::fs::write(root.path().join("replacement"), b"replacement")?;
        std::fs::rename(root.path().join("replacement"), directory.join("child"))?;
        assert!(preflight_tree_trash(&group, 1, &cancellation).await.is_err());
        assert_eq!(std::fs::read(directory.join("child"))?, b"replacement");
        std::os::unix::fs::symlink(&directory, root.path().join("link"))?;
        let link = root.path().join("link");
        let linked = vec![captured(&link).await?, captured(&link.join("child")).await?];
        assert!(preflight_tree_trash(&linked, 1, &cancellation).await.is_err());
        // A selected directory must not cover an entry reached through an
        // unselected intermediate symlink, even when its referent identity matches.
        let outside = root.path().join("outside");
        std::fs::create_dir(&outside)?;
        std::fs::write(outside.join("leaf"), b"outside")?;
        std::os::unix::fs::symlink(&outside, directory.join("via-link"))?;
        let intermediate_link =
            vec![captured(&directory).await?, captured(&directory.join("via-link/leaf")).await?];
        assert!(preflight_tree_trash(&intermediate_link, 1, &cancellation).await.is_err());
        std::fs::create_dir(directory.join("nested"))?;
        std::fs::write(directory.join("nested/leaf"), b"inside")?;
        let intermediate_directory =
            vec![captured(&directory).await?, captured(&directory.join("nested/leaf")).await?];
        assert!(preflight_tree_trash(&intermediate_directory, 1, &cancellation).await.is_ok());
        cancellation.cancel();
        assert!(
            preflight_tree_trash(&[captured(&directory).await?], 1, &cancellation).await.is_err()
        );
        Ok(())
    }

    #[test]
    fn trash_admission_requires_listed_identity_and_preserves_raw_path() -> Result<(), String> {
        use std::os::unix::ffi::OsStrExt;
        let uri =
            Uri::from_absolute_bytes(b"/listed/raw-\xff").map_err(|error| error.to_string())?;
        assert!(checked_trash_source(uri.clone(), None).is_err());
        let expected = hics_fm_vfs::LocalIdentity {
            device_major: 8,
            device_minor: 2,
            inode: 42,
            mount_id: Some(7),
            birth: None,
        };
        let (captured_uri, path, captured_identity) =
            checked_trash_source(uri.clone(), Some(expected)).map_err(|error| error.to_string())?;
        assert_eq!(captured_uri, uri);
        assert_eq!(path.as_os_str().as_bytes(), b"/listed/raw-\xff");
        assert_eq!(captured_identity, expected);
        Ok(())
    }

    #[test]
    fn frozen_sources_require_identity_and_preserve_raw_mixed_parents() -> Result<(), String> {
        for invalid in ["", "[]", "[\"file:///a\"]", r#"[{"uri":"file:///a","identity":null}]"#] {
            assert!(destructive_sources(invalid).is_err());
        }
        let identity = hics_fm_vfs::LocalIdentity {
            device_major: 0,
            device_minor: 1,
            inode: u64::MAX,
            mount_id: None,
            birth: None,
        };
        let sources = vec![
            crate::copy_sources::Source {
                uri: Uri::from_absolute_bytes(b"/one/raw-\xff").map_err(|e| e.to_string())?,
                expected: Some(identity),
            },
            crate::copy_sources::Source {
                uri: Uri::parse("file:///two/link").map_err(|e| e.to_string())?,
                expected: Some(identity),
            },
        ];
        let captured = crate::copy_sources::encode(&sources)?;
        assert_eq!(destructive_sources(&captured)?, sources);
        let names: Vec<String> = serde_json::from_str(&source_names_snapshot(&captured)?)
            .map_err(|error| error.to_string())?;
        assert_eq!(
            names,
            vec![
                EntryName::new(b"raw-\xff".to_vec())
                    .map_err(|e| e.to_string())?
                    .display_one_line()
                    .into_owned(),
                "link".into()
            ]
        );
        // Full confirmation count is preserved beyond Tree's short display summary.
        let many = (0..75)
            .map(|index| {
                Ok(crate::copy_sources::Source {
                    uri: Uri::parse(&format!("file:///parent-{index}/item-{index}"))
                        .map_err(|error| error.to_string())?,
                    expected: Some(identity),
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let labels: Vec<String> =
            serde_json::from_str(&source_names_snapshot(&crate::copy_sources::encode(&many)?)?)
                .map_err(|error| error.to_string())?;
        assert_eq!(labels.len(), 75);
        let duplicated = crate::copy_sources::encode(&[sources[0].clone(), sources[0].clone()])?;
        assert_eq!(destructive_sources(&duplicated)?.len(), 1);
        let mut conflicting = sources[0].clone();
        conflicting.expected.as_mut().ok_or("identity")?.inode = 1;
        assert!(
            destructive_sources(&crate::copy_sources::encode(&[sources[0].clone(), conflicting])?)
                .is_err()
        );
        Ok(())
    }
}

/// Guarded permanent deletion of one entry from an already listed directory.
///
/// The parent directory is pinned first and the leaf is unlinked through that descriptor,
/// never through the pathname from the old listing: a parent renamed, replaced or swapped
/// for a symlink after the listing cannot redirect the deletion. The leaf itself is pinned
/// with `O_PATH|O_NOFOLLOW` so a symlink is removed as a link and its referent is untouched,
/// and the entry type is re-observed so a file name reused by a directory is refused
/// instead of being unlinked.
fn remove_entry_by_path(uri: &Uri, expected: hics_fm_vfs::LocalIdentity) -> Result<(), VfsError> {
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
    match delete_entry_in(parent, &name, expected).map_err(|error| VfsError::from_io(error, uri))? {
        true => Ok(()),
        false => Err(VfsError::SourceChanged { uri: uri.clone() }),
    }
}

/// Whether a statx mode describes a directory.
fn is_directory(mode: u16) -> bool {
    u32::from(mode) & libc::S_IFMT == libc::S_IFDIR
}

/// Open `parent` and delete its `name` child through descriptors.
fn delete_entry_in(
    parent: &Path,
    name: &std::ffi::CStr,
    expected: hics_fm_vfs::LocalIdentity,
) -> std::io::Result<bool> {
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
            libc::STATX_TYPE | libc::STATX_INO | libc::STATX_BTIME | libc::STATX_MNT_ID,
            observed.as_mut_ptr(),
        )
    };
    if status != 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: successful statx initialized the structure.
    let observed = unsafe { observed.assume_init() };
    let actual = hics_fm_vfs::LocalIdentity {
        device_major: observed.stx_dev_major,
        device_minor: observed.stx_dev_minor,
        inode: observed.stx_ino,
        mount_id: (observed.stx_mask & libc::STATX_MNT_ID != 0).then_some(observed.stx_mnt_id),
        birth: (observed.stx_mask & libc::STATX_BTIME != 0)
            .then_some((observed.stx_btime.tv_sec, observed.stx_btime.tv_nsec)),
    };
    if observed.stx_mask & libc::STATX_INO == 0 || !expected.matches_observation(actual) {
        return Ok(false);
    }
    if is_directory(observed.stx_mode) {
        // Files and links only here: a directory must never be removed by this path.
        return Err(std::io::Error::from_raw_os_error(libc::EISDIR));
    }
    // This identity check is a precondition, not an atomic conditional unlink:
    // a concurrent namespace replacement between this check and unlinkat remains possible.
    // SAFETY: live owned directory descriptor and a NUL-terminated component; without
    // AT_REMOVEDIR the call removes the entry itself and never follows it.
    let status = unsafe { libc::unlinkat(directory.as_raw_fd(), name.as_ptr(), 0) };
    if status == 0 { Ok(true) } else { Err(std::io::Error::last_os_error()) }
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

/// Checked rename may already have published the object without proving its identity.
/// Keep that outcome distinct from the legacy cross-filesystem retained-copy contract.
fn describe_checked_trash_error(error: &VfsError) -> QString {
    match error {
        VfsError::Published { uri, source } => {
            message(codes::TRASH_PUBLISHED_UNCERTAIN, &[uri.as_str(), &source.to_string()])
        },
        VfsError::Unsupported { op: "identity-checked cross-filesystem trash", .. } => {
            message(codes::TRASH_OTHER_FILESYSTEM, &[])
        },
        other => describe_trash_error(other),
    }
}

/// Localized reason for a failed trash attempt (REQ-OPS-063, REQ-I18N-002).
///
/// The backend returns a structured error; the sentence is chosen by code and translated
/// in the Qt catalog, so no display text lives in Rust.
fn describe_trash_error(error: &VfsError) -> QString {
    match error {
        VfsError::SourceChanged { .. } => message(codes::SOURCE_CHANGED, &[]),
        VfsError::Published { uri, source } => {
            message(codes::TRASH_COPY_RETAINED, &[uri.as_str(), &source.to_string()])
        },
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

/// Intersect retained identities with the published projection. Display consumers and
/// operation snapshots deliberately keep their existing visible-only contract.
fn visible_selection_ids(selection: &Selection, rows: &BTreeMap<EntryId, i32>) -> Vec<EntryId> {
    selection.ids().filter(|id| rows.contains_key(id)).collect()
}

#[cfg(test)]
mod visible_selection_tests {
    use super::*;

    #[test]
    fn filtering_retains_identity_but_limits_count_and_command_targets() {
        let mut selection = Selection::default();
        selection.select_all(&[EntryId(1), EntryId(2)]);
        let filtered = BTreeMap::from([(EntryId(2), 0)]);
        assert_eq!(visible_selection_ids(&selection, &filtered), vec![EntryId(2)]);
        assert_eq!(selection.ids().collect::<Vec<_>>(), vec![EntryId(1), EntryId(2)]);
        let all = BTreeMap::from([(EntryId(1), 0), (EntryId(2), 1)]);
        assert_eq!(visible_selection_ids(&selection, &all).len(), 2);
        // Only a confirmed removal prunes the retained hidden identity.
        selection.reconcile(&BTreeSet::from([EntryId(2)]));
        assert_eq!(selection.ids().collect::<Vec<_>>(), vec![EntryId(2)]);
    }
}

#[cfg(test)]
mod trash_partial_message_tests {
    use super::*;

    #[test]
    fn checked_trash_reports_uncertain_publication_without_claiming_source_kept()
    -> Result<(), Box<dyn std::error::Error>> {
        let uri = Uri::from_absolute_bytes(b"/var/tmp/dpfm/published-trash-object")?;
        let error = VfsError::Published {
            uri: uri.clone(),
            source: std::io::Error::other("published identity could not be verified"),
        };
        let text = describe_checked_trash_error(&error).to_string();
        assert_eq!(
            text,
            message(
                codes::TRASH_PUBLISHED_UNCERTAIN,
                &[uri.as_str(), "published identity could not be verified"],
            )
            .to_string()
        );
        assert!(text.contains(uri.as_str()));
        assert!(text.contains("published identity could not be verified"));
        assert!(!text.contains("The source was kept"));
        assert_ne!(text, describe_trash_error(&error).to_string());
        let unsupported =
            VfsError::Unsupported { op: "identity-checked cross-filesystem trash", scheme: "file" };
        assert_eq!(
            describe_checked_trash_error(&unsupported).to_string(),
            message(codes::TRASH_OTHER_FILESYSTEM, &[]).to_string()
        );
        let changed = VfsError::SourceChanged { uri };
        assert_eq!(
            describe_checked_trash_error(&changed).to_string(),
            describe_trash_error(&changed).to_string()
        );
        Ok(())
    }

    #[test]
    fn retained_copy_is_explained_as_partial_with_its_location_and_reason()
    -> Result<(), Box<dyn std::error::Error>> {
        let uri = Uri::from_absolute_bytes(b"/var/tmp/dpfm/retained-copy")?;
        let error = VfsError::Published {
            uri: uri.clone(),
            source: std::io::Error::other("copy interrupted"),
        };
        let text = describe_trash_error(&error).to_string();
        assert!(
            text.contains("The source was kept"),
            "a partial copy must not look like a no-op refusal"
        );
        assert!(text.contains(uri.as_str()), "the retained copy must remain locatable");
        assert!(text.contains("copy interrupted"), "keep the underlying diagnostic");
        Ok(())
    }
}

/// Persistent identity is an exact URI, never a lossy display path. In particular,
/// raw 0xFF and the UTF-8 replacement character must not share folder preferences.
fn folder_state_key(uri: &Uri) -> (String, bool) {
    (crate::view_store::folder_key(uri), crate::view_store::is_important_uri(uri))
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

fn entry_source_snapshot(parent: &Uri, entry: &DirEntry) -> Option<String> {
    let expected = entry.local_identity?;
    let uri = child_uri(parent, &entry.name).ok()?;
    crate::copy_sources::encode(&[crate::copy_sources::Source { uri, expected: Some(expected) }])
        .ok()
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
                    .map(|entry| (entry.id, entry.name.clone(), entry.kind == EntryKind::Directory))
                    .collect()
            })
            .unwrap_or_default();
        std::sync::Mutex::new(match root {
            Some(uri) => hics_fm_core::TreeState::new_raw(uri, children),
            None => hics_fm_core::TreeState::default(),
        })
    });
    cell.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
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

#[cfg(test)]
mod tree_listing_tests {
    use super::*;
    #[tokio::test]
    async fn tree_sources_distinguish_replacement_and_cancelled_listing()
    -> Result<(), Box<dyn std::error::Error>> {
        use std::os::unix::ffi::OsStrExt;
        let root = tempfile::tempdir()?;
        std::fs::write(root.path().join("source"), b"before")?;
        let uri = Uri::from_absolute_bytes(root.path().as_os_str().as_bytes())?;
        let before: Vec<serde_json::Value> = serde_json::from_str(
            &list_tree_children(&uri, OpContext::new(DirGeneration(1)), true).await?,
        )?;
        let expected =
            crate::copy_sources::decode(before[0]["sourceSnapshot"].as_str().ok_or("snapshot")?)?;
        std::fs::write(root.path().join("replacement"), b"after")?;
        std::fs::rename(root.path().join("replacement"), root.path().join("source"))?;
        let after: Vec<serde_json::Value> = serde_json::from_str(
            &list_tree_children(&uri, OpContext::new(DirGeneration(2)), true).await?,
        )?;
        let observed =
            crate::copy_sources::decode(after[0]["sourceSnapshot"].as_str().ok_or("snapshot")?)?;
        assert_eq!(expected[0].uri, observed[0].uri);
        assert!(
            !expected[0]
                .expected
                .ok_or("expected identity")?
                .matches_observation(observed[0].expected.ok_or("observed identity")?)
        );
        let context = OpContext::new(DirGeneration(3));
        context.cancellation.cancel();
        assert!(list_tree_children(&uri, context, true).await.is_err());
        Ok(())
    }
    #[tokio::test]
    async fn listing_transports_types_and_raw_names_without_following_symlinks()
    -> Result<(), Box<dyn std::error::Error>> {
        use std::os::unix::{ffi::OsStrExt, fs::symlink};
        let root = tempfile::tempdir()?;
        let raw = root.path().join(std::ffi::OsStr::from_bytes(b"nested-\xff\n"));
        std::fs::create_dir(&raw)?;
        std::fs::write(root.path().join(".hidden"), b"private")?;
        symlink(&raw, root.path().join("link"))?;
        let uri = Uri::from_absolute_bytes(root.path().as_os_str().as_bytes())?;
        let rows: Vec<serde_json::Value> = serde_json::from_str(
            &list_tree_children(&uri, OpContext::new(DirGeneration(42)), false).await?,
        )?;
        assert_eq!(rows.len(), 2);
        for row in &rows {
            let captured = crate::copy_sources::decode(
                row["sourceSnapshot"].as_str().ok_or("snapshot missing")?,
            )?;
            assert_eq!(captured.len(), 1);
            assert!(captured[0].expected.is_some());
            assert_eq!(Some(captured[0].uri.as_str()), row["uri"].as_str());
        }
        let nested = rows.iter().find(|r| r["directory"] == true).ok_or("directory type lost")?;
        let child = Uri::parse(nested["uri"].as_str().ok_or("URI")?)?;
        assert_eq!(child.local_bytes(), raw.as_os_str().as_bytes());
        assert!(
            rows.iter().any(|r| r["directory"] == false
                && r["uri"].as_str().is_some_and(|u| u.ends_with("/link")))
        );
        let shown: Vec<serde_json::Value> = serde_json::from_str(
            &list_tree_children(&uri, OpContext::new(DirGeneration(43)), true).await?,
        )?;
        assert_eq!(shown.len(), 3);
        Ok(())
    }
}

/// Stable message codes reported to the Qt layer.
///
/// The Rust side never carries display text (REQ-I18N-002): a code plus positional
/// parameters goes to `hics_message`, which produces the localized sentence from the
/// catalog context `Hics::Files::Errors`.
pub(crate) mod codes {
    pub(crate) const BATCH_RENAME_PREVIEW_FAILED: &str = "batch_rename_preview_failed";
    pub(crate) const BATCH_RENAME_FAILED: &str = "batch_rename_failed";
    pub(crate) const BATCH_UNDO_CHANGED: &str = "batch_undo_changed";
    pub(crate) const BATCH_RENAME_UNDO_FAILED: &str = "batch_rename_undo_failed";
    pub(crate) const INVALID_ENTRY_NAME: &str = "invalid_entry_name";
    pub(crate) const ENTRY_NAME_TOO_LONG: &str = "entry_name_too_long";
    pub(crate) const RENAME_PERMISSION: &str = "rename_permission";
    pub(crate) const CREATE_FILE_PERMISSION: &str = "create_file_permission";
    pub(crate) const CREATE_FILE_FAILED: &str = "create_file_failed";
    pub(crate) const CREATE_DIRECTORY_PERMISSION: &str = "create_directory_permission";
    pub(crate) const RENAME_SOURCE_CHANGED: &str = "rename_source_changed";
    pub(crate) const RENAME_SOURCE_MISSING: &str = "rename_source_missing";
    pub(crate) const NAMESPACE_UNCERTAIN: &str = "namespace_uncertain";
    pub(crate) const NAMESPACE_WORKER_FAILED: &str = "namespace_worker_failed";
    pub(crate) const NAMESPACE_RECOVERY_REQUIRED: &str = "namespace_recovery_required";
    pub(crate) const NAMESPACE_JOURNAL_FAILED: &str = "namespace_journal_failed";
    pub(crate) const RENAME_FAILED: &str = "rename_failed";
    pub(crate) const CREATE_DIRECTORY_FAILED: &str = "create_directory_failed";
    pub(crate) const RENAME_DRAFT_STALE: &str = "rename_draft_stale";
    pub(crate) const DESTINATION_EXISTS: &str = "destination_exists";
    pub(crate) const SOURCE_CHANGED: &str = "source_changed";
    pub(crate) const INVALID_BYTE_NAME: &str = "invalid_byte_name";
    pub(crate) const MISSING_SOURCE_IDENTITY: &str = "missing_source_identity";
    pub(crate) const BIDI_CONTROLS_IN_NAME: &str = "bidi_controls_in_name";
    pub(crate) const RUNTIME_UNAVAILABLE: &str = "runtime_unavailable";
    pub(crate) const HOME_NOT_ABSOLUTE: &str = "home_not_absolute";
    pub(crate) const NOTHING_TO_TRASH: &str = "nothing_to_trash";
    pub(crate) const INVALID_DESTINATION: &str = "invalid_destination";
    pub(crate) const SEARCH_TEXT_TOO_LONG: &str = "search_text_too_long";
    pub(crate) const DIRECTORY_BUSY: &str = "directory_busy";
    pub(crate) const FOLDER_MOVED_OUT: &str = "folder_moved_out";
    pub(crate) const TRASH_REFUSED: &str = "trash_refused";
    pub(crate) const TRASH_PUBLISHED_UNCERTAIN: &str = "trash_published_uncertain";
    pub(crate) const TRASH_COPY_RETAINED: &str = "trash_copy_retained";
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
    // REQ-META-005/048: a permission change that did not happen, named by cause.
    pub(crate) const PERMISSIONS_NOT_OWNER: &str = "permissions_not_owner";
    pub(crate) const PERMISSIONS_INVALID_MODE: &str = "permissions_invalid_mode";
    pub(crate) const PERMISSIONS_REFUSED: &str = "permissions_refused";
    pub(crate) const PERMISSIONS_READ_ONLY: &str = "permissions_read_only";
    pub(crate) const PERMISSIONS_CHANGED: &str = "permissions_changed";
    // REQ-META-005: the kernel itself dropped a special bit the change asked to keep.
    pub(crate) const PERMISSIONS_SPECIAL_CLEARED: &str = "permissions_special_cleared";
}

/// Message code for a query parse failure (the text names which rule was broken).
pub(crate) fn query_error_code(code: hics_fm_core::ParseErrorCode) -> &'static str {
    use hics_fm_core::ParseErrorCode;
    match code {
        ParseErrorCode::UnclosedQuote => "filter_query_unclosed_quote",
        ParseErrorCode::UnbalancedParen => "filter_query_unbalanced_paren",
        ParseErrorCode::EmptyValue => "filter_query_empty_value",
        ParseErrorCode::BadNumber => "filter_query_bad_number",
        ParseErrorCode::BadDate => "filter_query_bad_date",
        ParseErrorCode::BadRange => "filter_query_bad_range",
        ParseErrorCode::TooDeep => "filter_query_too_deep",
    }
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

#[cfg(test)]
mod location_tests {
    use super::*;
    #[test]
    fn reusable_locations_preserve_raw_bytes_and_escape_controls()
    -> Result<(), Box<dyn std::error::Error>> {
        for path in [b"/folder-\xff\n".as_slice(), b"/line\nbreak", b"/tab\tname"] {
            let uri = Uri::from_absolute_bytes(path)?;
            assert_eq!(
                location_text(&uri),
                uri.as_str(),
                "a path with control bytes must fall back to the URI form"
            );
            assert_eq!(
                Uri::parse(location_text(&uri))?.local_bytes(),
                path,
                "the shown location must parse back to the exact path bytes"
            );
            assert!(
                !location_text(&uri).chars().any(char::is_control),
                "the address bar must never contain a raw control character: {:?}",
                location_text(&uri)
            );
        }
        let normal = Uri::from_absolute_bytes("/Новая папка/100%".as_bytes())?;
        assert_eq!(
            location_text(&normal),
            "/Новая папка/100%",
            "a printable path is shown as itself, not percent-encoded"
        );
        Ok(())
    }
}

#[cfg(test)]
mod folder_key_bytes_tests {
    use super::*;
    #[test]
    fn raw_names_and_display_replacement_have_distinct_preference_keys()
    -> Result<(), Box<dyn std::error::Error>> {
        let raw = Uri::from_absolute_bytes(b"/tmp/name-\xff")?;
        let unicode = Uri::from_absolute_bytes("/tmp/name-�".as_bytes())?;
        let literal_escape = Uri::from_absolute_bytes(b"/tmp/name-%FF")?;
        let raw_key = folder_state_key(&raw).0;
        assert_ne!(raw_key, folder_state_key(&unicode).0);
        assert_ne!(raw_key, folder_state_key(&literal_escape).0);
        assert_eq!(Uri::parse(&raw_key)?.local_bytes(), b"/tmp/name-\xff");
        Ok(())
    }
}

#[cfg(test)]
mod tree_delete_selection_tests {
    use super::*;

    fn selection(
        owner: &TreeSelectionOwner,
    ) -> std::sync::MutexGuard<'_, hics_fm_core::SelectionContext<hics_fm_vfs::LocalIdentity>> {
        owner.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn receipt(name: &str, inode: u64) -> TreeReceipt {
        (
            format!("file:///tree/{name}"),
            hics_fm_vfs::LocalIdentity {
                device_major: 1,
                device_minor: 2,
                inode,
                mount_id: Some(3),
                birth: Some((4, 5)),
            },
        )
    }
    fn fixture() -> (TreeDeleteSelectionIntent, Vec<TreeReceipt>) {
        let order = vec![receipt("previous", 1), receipt("deleted", 2), receipt("next", 3)];
        let owner = TreeSelectionOwner::default();
        let mut context = selection(&owner);
        context.select(&order[1], 0, &order);
        let revision = context.revision();
        drop(context);
        (
            TreeDeleteSelectionIntent {
                owner,
                revision,
                generation: 7,
                lead: Some(order[1].0.clone()),
                order: order.clone(),
            },
            order,
        )
    }
    #[test]
    fn next_then_previous_requires_original_identity_and_excludes_targets() {
        let (intent, order) = fixture();
        let targets = BTreeSet::from([order[1].0.clone()]);
        let candidates = intent.candidates(&targets);
        assert_eq!(candidates, vec![order[2].clone(), order[0].clone()]);
        assert_eq!(
            intent.candidates(&BTreeSet::from([order[1].0.clone(), order[2].0.clone()])),
            vec![order[0].clone()]
        );
        let replacement = receipt("next", 99);
        let successor = candidates.into_iter().find_map(|candidate| {
            let observed = if candidate.0 == replacement.0 { replacement.1 } else { order[0].1 };
            validated_tree_successor(candidate, Some(observed))
        });
        assert_eq!(successor, Some(order[0].clone()));
        assert!(validated_tree_successor(order[2].clone(), None).is_none());
        intent.apply(&intent.owner, 7, &order[1..2], successor, false);
        let context = selection(&intent.owner);
        assert_eq!(context.len(), 1);
        assert!(context.contains(&order[0].0, &order[0].1));
        assert_eq!(context.lead(), Some(order[0].0.as_str()));
    }
    #[test]
    fn successful_delete_selects_next_and_never_retains_removed_receipt() {
        let (intent, order) = fixture();
        intent.apply(&intent.owner, 7, &order[1..2], Some(order[2].clone()), false);
        let context = selection(&intent.owner);
        assert_eq!(context.len(), 1);
        assert!(context.contains(&order[2].0, &order[2].1));
        assert!(!context.contains(&order[1].0, &order[1].1));
        assert_eq!(context.lead(), Some(order[2].0.as_str()));
    }
    #[test]
    fn changed_generation_owner_selection_or_explicit_clear_rejects_intent() {
        let (intent, order) = fixture();
        intent.apply(&intent.owner, 8, &order[1..2], Some(order[2].clone()), false);
        assert!(selection(&intent.owner).contains(&order[1].0, &order[1].1));
        let other = TreeSelectionOwner::default();
        selection(&other).select(&order[0], 0, &order);
        intent.apply(&other, 7, &order[1..2], Some(order[2].clone()), false);
        assert!(selection(&other).contains(&order[0].0, &order[0].1));
        selection(&intent.owner).select(&order[0], 0, &order);
        intent.apply(&intent.owner, 7, &order[1..2], Some(order[2].clone()), false);
        assert!(selection(&intent.owner).contains(&order[0].0, &order[0].1));
        selection(&intent.owner).clear();
        intent.apply(&intent.owner, 7, &order[1..2], Some(order[2].clone()), false);
        assert!(selection(&intent.owner).is_empty());
    }
    #[test]
    fn non_tree_intent_has_no_successor_authority_even_with_a_retained_nested_lead() {
        let (mut intent, order) = fixture();
        // The flat entry point captures no Tree order, regardless of an older Tree cache.
        intent.order.clear();
        assert!(intent.candidates(&BTreeSet::from([order[1].0.clone()])).is_empty());
        intent.apply(&intent.owner, 7, &order[1..2], Some(order[2].clone()), false);
        let context = selection(&intent.owner);
        assert_eq!(context.revision(), intent.revision);
        assert_eq!(context.len(), 1);
        assert!(context.contains(&order[1].0, &order[1].1));
        assert!(!context.contains(&order[2].0, &order[2].1));
    }
    #[test]
    fn no_success_is_noop_and_cancel_never_selects_successor() {
        let (intent, order) = fixture();
        intent.apply(&intent.owner, 7, &[], Some(order[2].clone()), false);
        assert_eq!(selection(&intent.owner).revision(), intent.revision);
        intent.apply(&intent.owner, 7, &order[1..2], Some(order[2].clone()), true);
        let context = selection(&intent.owner);
        assert!(context.is_empty());
        assert_eq!(context.lead(), None);
    }
    #[test]
    fn partial_failure_keeps_failed_receipt_and_preserves_surviving_lead() {
        let (mut intent, order) = fixture();
        {
            let mut context = selection(&intent.owner);
            context.select_all(&order[..2]);
            intent.revision = context.revision();
        }
        intent.apply(&intent.owner, 7, &order[1..2], Some(order[2].clone()), false);
        let context = selection(&intent.owner);
        assert_eq!(context.len(), 1);
        assert!(context.contains(&order[0].0, &order[0].1));
        assert_eq!(context.lead(), Some(order[0].0.as_str()));
        drop(context);
        let (mut intent, order) = fixture();
        {
            let mut context = selection(&intent.owner);
            context.select_all(&order[..2]);
            context.move_lead(order[0].0.clone());
            intent.lead = Some(order[0].0.clone());
            intent.revision = context.revision();
        }
        intent.apply(&intent.owner, 7, &order[1..2], None, false);
        let context = selection(&intent.owner);
        assert_eq!(context.lead(), Some(order[0].0.as_str()));
    }
}

// A Tree rename carries one frozen identity and splits raw bytes, never display text.
fn tree_rename_source(snapshot: &str) -> Option<(Uri, hics_fm_vfs::LocalIdentity, Uri, EntryName)> {
    let mut sources = strict_tree_sources(snapshot).ok()?;
    if sources.len() != 1 {
        return None;
    }
    let source = sources.pop()?;
    let identity = source.expected?;
    let bytes = source.uri.local_bytes();
    let at = bytes.iter().rposition(|byte| *byte == b'/')?;
    let parent = Uri::from_absolute_bytes(if at == 0 { b"/" } else { &bytes[..at] }).ok()?;
    let name = EntryName::new(bytes[at + 1..].to_vec()).ok()?;
    Some((source.uri, identity, parent, name))
}
// Listing generations do not grant mutation authority: the engine checks the frozen
// identity. They only gate migration of projection state after completion.
fn rename_scope_matches(target: &RenameTarget, uri: Option<&Uri>) -> bool {
    match &target.tree_scope {
        Some(root) => uri == Some(root),
        None => uri == Some(&target.parent),
    }
}
fn remap_tree_uri(uri: &Uri, from: &Uri, to: &Uri) -> Option<Uri> {
    let raw = uri.local_bytes();
    let prefix = from.local_bytes();
    if raw == prefix || (raw.starts_with(prefix) && raw.get(prefix.len()) == Some(&b'/')) {
        let mut mapped = to.local_bytes().to_vec();
        mapped.extend_from_slice(&raw[prefix.len()..]);
        Uri::from_absolute_bytes(&mapped).ok()
    } else {
        Some(uri.clone())
    }
}

#[cfg(test)]
mod tree_rename_tests {
    use super::*;
    fn identity() -> hics_fm_vfs::LocalIdentity {
        hics_fm_vfs::LocalIdentity {
            device_major: 1,
            device_minor: 2,
            inode: 3,
            mount_id: None,
            birth: None,
        }
    }
    #[test]
    fn frozen_single_source_uses_raw_leaf_and_actual_parent()
    -> Result<(), Box<dyn std::error::Error>> {
        let uri = Uri::from_absolute_bytes(b"/root/nested/raw-\xff\n")?;
        let source = crate::copy_sources::Source { uri: uri.clone(), expected: Some(identity()) };
        let encoded = crate::copy_sources::encode(&[source.clone()])?;
        let (decoded, expected, parent, name) = tree_rename_source(&encoded).ok_or("source")?;
        assert_eq!(decoded, uri);
        assert_eq!(expected, identity());
        assert_eq!(parent.local_bytes(), b"/root/nested");
        assert_eq!(name.as_bytes(), b"raw-\xff\n");
        assert!(name.needs_escaped_edit());
        assert_eq!(EntryName::from_escaped_text(name.edit_text().as_ref())?, name);
        assert!(
            tree_rename_source(&crate::copy_sources::encode(&[source.clone(), source.clone()])?)
                .is_none()
        );
        assert!(
            tree_rename_source(&crate::copy_sources::encode(&[crate::copy_sources::Source {
                expected: None,
                ..source
            }])?)
            .is_none()
        );
        Ok(())
    }
    #[test]
    fn tree_scope_is_separate_from_destination_parent() -> Result<(), Box<dyn std::error::Error>> {
        let root = Uri::parse("file:///root")?;
        let parent = Uri::parse("file:///root/nested")?;
        let source = Uri::parse("file:///root/nested/old")?;
        let mut target = RenameTarget {
            id: EntryId(1),
            identity: Some(identity()),
            tree_scope: Some(root.clone()),
            selection_rename: None,
            selection_owner: None,
            subtree: false,
            parent: parent.clone(),
            source,
            name: EntryName::new(b"old".to_vec())?,
        };
        assert!(rename_scope_matches(&target, Some(&root)));
        assert!(!rename_scope_matches(&target, Some(&parent)));
        let other_root = Uri::parse("file:///other-root")?;
        assert!(!rename_scope_matches(&target, Some(&other_root)));
        target.tree_scope = None;
        assert!(rename_scope_matches(&target, Some(&parent)));
        Ok(())
    }
    #[test]
    fn expansion_remap_has_component_boundaries_and_raw_bytes()
    -> Result<(), Box<dyn std::error::Error>> {
        let from = Uri::from_absolute_bytes(b"/root/old-\xff")?;
        let to = Uri::from_absolute_bytes(b"/root/new-\n")?;
        let child = Uri::from_absolute_bytes(b"/root/old-\xff/child")?;
        assert_eq!(
            remap_tree_uri(&child, &from, &to).ok_or("mapped")?.local_bytes(),
            b"/root/new-\n/child"
        );
        let sibling = Uri::from_absolute_bytes(b"/root/old-\xff-other")?;
        assert_eq!(remap_tree_uri(&sibling, &from, &to), Some(sibling));
        Ok(())
    }
}

#[cfg(test)]
mod publication_receipt_tests {
    use super::*;
    fn identity(inode: u64) -> hics_fm_vfs::LocalIdentity {
        hics_fm_vfs::LocalIdentity {
            device_major: 1,
            device_minor: 2,
            inode,
            mount_id: Some(3),
            birth: Some((4, 5)),
        }
    }
    #[test]
    fn publication_requires_exact_uri_and_full_frozen_identity()
    -> Result<(), Box<dyn std::error::Error>> {
        let uri = Uri::parse("file:///a/new%FF")?;
        let other = Uri::parse("file:///a/other%FF")?;
        let expected = identity(7);
        assert!(publication_entry_matches(&uri, Some(&uri), expected, Some(expected)));
        assert!(!publication_entry_matches(&uri, Some(&other), expected, Some(expected)));
        assert!(!publication_entry_matches(&uri, None, expected, Some(expected)));
        assert!(!publication_entry_matches(&uri, Some(&uri), expected, None));
        assert!(!publication_entry_matches(&uri, Some(&uri), expected, Some(identity(8))));
        for actual in [
            hics_fm_vfs::LocalIdentity { birth: None, ..expected },
            hics_fm_vfs::LocalIdentity { birth: Some((9, 0)), ..expected },
            hics_fm_vfs::LocalIdentity { mount_id: None, ..expected },
            hics_fm_vfs::LocalIdentity { mount_id: Some(9), ..expected },
        ] {
            assert!(!publication_entry_matches(&uri, Some(&uri), expected, Some(actual)));
            assert!(publication_entry_matches(&uri, Some(&uri), actual, Some(actual)));
        }
        let optional = hics_fm_vfs::LocalIdentity { birth: None, mount_id: None, ..expected };
        assert!(publication_entry_matches(&uri, Some(&uri), optional, Some(optional)));
        assert!(!publication_entry_matches(&uri, Some(&uri), optional, Some(expected)));
        Ok(())
    }
    #[test]
    fn rename_migration_is_not_create_authority_and_newer_intent_wins()
    -> Result<(), Box<dyn std::error::Error>> {
        let old = Uri::parse("file:///a/old%FF")?;
        let new = Uri::parse("file:///a/new%FE")?;
        let other = Uri::parse("file:///a/other")?;
        let id = identity(7);
        let mut context = hics_fm_core::SelectionContext::default();
        context.navigate("file:///a".into());
        context.select_all(&[(old.to_string(), id)]);
        let revision = context.revision();
        let token = context.begin_rename();
        context.finish_rename(&token, &old, &new, false);
        assert!(publication_selection_admitted(&context, &new, &id, false, revision));
        assert!(!publication_selection_admitted(&context, &new, &id, true, revision));
        context.move_lead(other.to_string());
        assert!(!publication_selection_admitted(&context, &new, &id, false, revision));
        context.select_all(&[(new.to_string(), identity(8))]);
        assert!(!publication_selection_admitted(&context, &new, &id, false, revision));
        context.navigate("file:///b".into());
        context.finish_rename(&token, &old, &new, false);
        assert!(!publication_selection_admitted(&context, &new, &id, false, revision));
        assert!(!publication_selection_admitted(&context, &new, &id, true, revision));
        Ok(())
    }
    #[test]
    fn mkdir_admission_is_cancelled_even_by_external_selection_reconciliation()
    -> Result<(), Box<dyn std::error::Error>> {
        let uri = Uri::parse("file:///a/new")?;
        let id = identity(7);
        let mut context = hics_fm_core::SelectionContext::default();
        context.navigate("file:///a".into());
        context.select_all(&[("file:///a/existing".into(), identity(8))]);
        let revision = context.revision();
        assert!(publication_selection_admitted(&context, &uri, &id, true, revision));
        let observation = context.begin_observation("file:///a");
        context.finish_observation(&observation, &[], true);
        assert!(!publication_selection_admitted(&context, &uri, &id, true, revision));
        Ok(())
    }
}

pub(crate) fn secondary_key(code: i32) -> Option<(hics_fm_core::SortField, bool)> {
    decode_sort_field(code.checked_abs()? - 1).map(|field| (field, code < 0))
}
