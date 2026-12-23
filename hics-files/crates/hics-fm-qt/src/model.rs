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
        fn compare_local_names(left: &str, right: &str) -> i32;
        fn mime_theme_key(mime: &QString) -> QString;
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
        fn watch_shutdown(engine: Pin<&mut QQmlApplicationEngine>, fd: i32);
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
        #[qproperty(QString, restored_from, cxx_name = "restoredFrom", READ, NOTIFY)]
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
        #[qproperty(i32, group_field, cxx_name = "groupField")]
        #[qproperty(i32, collapsed_count, cxx_name = "collapsedCount")]
        #[qproperty(i32, secondary_sort, cxx_name = "secondarySort")]
        #[qproperty(i32, sort_field, cxx_name = "sortField")]
        #[qproperty(bool, mix_directories, cxx_name = "mixDirectories")]
        #[qproperty(bool, show_hidden, cxx_name = "showHidden")]
        #[qproperty(i32, selected_count, cxx_name = "selectedCount")]
        /// Sum of the logical sizes of the visible selected rows as a decimal u128 string
        /// (REQ-VIEW-114); "0" when nothing selected.
        #[qproperty(QString, selection_facts, cxx_name = "selectionFacts")]
        #[qproperty(QString, selected_size_bytes, cxx_name = "selectedSizeBytes")]
        /// Sum of the logical sizes of the selected tree rows as a decimal u128 string
        /// (REQ-VIEW-114); "0" when nothing selected.
        #[qproperty(QString, tree_selected_size_bytes, cxx_name = "treeSelectedSizeBytes")]
        /// Available bytes on the current volume as a decimal u128 string; empty when the
        /// backend cannot report it (REQ-VIEW-114: shown only when available).
        #[qproperty(i32, archive_encoding, cxx_name = "archiveEncoding")]
        #[qproperty(bool, fuse_unavailable, cxx_name = "fuseUnavailable")]
        #[qproperty(bool, archive_ambiguous, cxx_name = "archiveAmbiguous")]
        #[qproperty(bool, archive_truncated, cxx_name = "archiveTruncated")]
        #[qproperty(bool, volume_read_only, cxx_name = "volumeReadOnly")]
        #[qproperty(QString, volume_free_bytes, cxx_name = "volumeFreeBytes")]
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
        /// Filter denominator after applying the hidden-entry policy.
        #[qproperty(i32, filter_candidate_count, cxx_name = "filterCandidateCount")]
        #[qproperty(bool, can_back, cxx_name = "canBack")]
        #[qproperty(bool, can_forward, cxx_name = "canForward")]
        #[qproperty(bool, trashing, cxx_name = "trashing")]
        #[qproperty(i32, trash_total, cxx_name = "trashTotal")]
        #[qproperty(i32, trash_processed, cxx_name = "trashProcessed")]
        #[qproperty(i32, trash_done, cxx_name = "trashDone")]
        #[qproperty(QString, trash_error, cxx_name = "trashError")]
        #[qproperty(QString, review_op, cxx_name = "reviewOp")]
        /// MIME resolved lazily for the most recent external drop receiver.
        #[qproperty(QString, drop_mime, cxx_name = "dropMime")]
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
        #[qinvokable]
        #[cxx_name = "createTar"]
        fn create_tar(self: Pin<&mut FolderModel>, snapshot: &QString) -> bool;
        #[qinvokable]
        #[cxx_name = "stopArchive"]
        fn stop_archive(self: Pin<&mut FolderModel>);
        #[qinvokable]
        #[cxx_name = "checkFuse"]
        fn check_fuse(self: Pin<&mut FolderModel>);
        #[qinvokable]
        #[cxx_name = "startExtraction"]
        fn start_extraction(
            self: Pin<&mut FolderModel>,
            snapshot: &QString,
            temporary: bool,
            password: &QString,
        ) -> bool;
        #[qinvokable]
        #[cxx_name = "undoExtraction"]
        fn undo_extraction(self: Pin<&mut FolderModel>, op: &QString) -> bool;
        #[qsignal]
        #[cxx_name = "extractionUpdate"]
        fn extraction_update(self: Pin<&mut FolderModel>, report: &QString);
        #[qsignal]
        #[cxx_name = "tarFinished"]
        fn tar_finished(self: Pin<&mut FolderModel>, status: i32, published_folder: &QString);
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
        /// Emitted for a completely committed move. Only a single rename has one undo receipt.
        #[qsignal]
        #[cxx_name = "moveCommitted"]
        fn move_committed(self: Pin<&mut FolderModel>, directory: &QString, receipt: &QString);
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
        /// REQ-VIEW-114: query the current volume's free space off the GUI thread.
        #[qinvokable]
        #[cxx_name = "checkpointJournal"]
        fn checkpoint_journal(self: Pin<&mut FolderModel>, cycle: i32);
        #[qsignal]
        #[cxx_name = "journalCheckpointed"]
        fn journal_checkpointed(self: Pin<&mut FolderModel>, ok: bool, cycle: i32, drained: bool);
        #[qinvokable]
        #[cxx_name = "refreshVolumeSpace"]
        fn refresh_volume_space(self: Pin<&mut FolderModel>);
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
        /// Escaped display-only caption. Original row name and URI remain plain.
        #[qinvokable]
        #[cxx_name = "highlightedName"]
        fn highlighted_name(self: &FolderModel, name: &QString) -> QString;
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
        #[cxx_name = "primaryFolderUri"]
        fn primary_folder_uri(self: &FolderModel) -> QString;
        #[qinvokable]
        #[cxx_name = "savedTabs"]
        fn saved_tabs(self: &FolderModel) -> QString;
        #[qinvokable]
        #[cxx_name = "rememberTabs"]
        fn remember_tabs(self: &FolderModel, tabs: &QString);
        #[qinvokable]
        #[cxx_name = "rememberPrimary"]
        fn remember_primary(self: &FolderModel);
        #[qinvokable]
        #[cxx_name = "restoreDirectory"]
        fn restore_directory(self: Pin<&mut FolderModel>, uri: &QString);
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
        /// Accept only local paths and file URIs for native downloads.
        #[qinvokable]
        #[cxx_name = "localDestination"]
        fn local_destination(self: &FolderModel, path: &QString) -> QString;
        /// Normalize a navigation target, including virtual archives.
        #[qinvokable]
        #[cxx_name = "canonicalLocation"]
        fn canonical_location(self: &FolderModel, path: &QString) -> QString;
        /// Restore only visible entries whose captured physical identity still matches.
        #[qinvokable]
        #[cxx_name = "selectPublished"]
        fn select_published(self: Pin<&mut FolderModel>, snapshot: &QString) -> i32;
        #[qinvokable]
        #[cxx_name = "restoreSelectionSources"]
        fn restore_selection_sources(self: Pin<&mut FolderModel>, sources_json: &QString) -> i32;
        #[qinvokable]
        #[cxx_name = "activateLocationTab"]
        fn activate_location_tab(
            self: Pin<&mut FolderModel>,
            location: &QString,
            transition: &QString,
        ) -> bool;
        #[qinvokable]
        #[cxx_name = "openDirectory"]
        fn open_directory(self: Pin<&mut FolderModel>, path: &QString) -> bool;
        #[qinvokable]
        #[cxx_name = "previewRows"]
        fn preview_rows(self: Pin<&mut FolderModel>, rows: &QString);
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
        #[cxx_name = "desktopRows"]
        fn desktop_rows(self: &FolderModel, uris: &QString) -> QString;
        #[qinvokable]
        #[cxx_name = "selectedSourcesJson"]
        fn selected_sources_json(self: &FolderModel) -> QString;
        #[qinvokable]
        #[cxx_name = "selectionHasOtherLinks"]
        fn selection_has_other_links(self: &FolderModel, tree: bool) -> bool;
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
        fn tree_reset(self: Pin<&mut FolderModel>);
        /// Expand a directory row in tree mode, returning whether its listing is needed
        /// (REQ-VIEW-040/042). The caller lists `path` and calls `treeSetChildren`.
        #[qinvokable]
        #[cxx_name = "treeExpand"]
        fn tree_expand(self: &FolderModel, path: &QString) -> bool;
        #[qinvokable]
        #[cxx_name = "treeHover"]
        fn tree_hover(self: &FolderModel, path: &QString, expand: bool) -> bool;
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
        #[cxx_name = "propertyColumn"]
        fn property_column(self: &FolderModel) -> QString;
        #[qinvokable]
        #[cxx_name = "rememberProperty"]
        fn remember_property(self: &FolderModel, id: &QString) -> bool;
        #[qinvokable]
        #[cxx_name = "propertyClass"]
        fn property_class(self: &FolderModel, id: &QString) -> i32;
        #[qinvokable]
        #[cxx_name = "detailColumns"]
        fn detail_columns(self: &FolderModel) -> i32;
        #[qinvokable]
        #[cxx_name = "rememberColumns"]
        fn remember_columns(self: &FolderModel, owner: bool, target: bool);
        #[qinvokable]
        #[cxx_name = "columnWidthsJson"]
        fn column_widths_json(self: &FolderModel) -> QString;
        #[qinvokable]
        #[cxx_name = "archiveCandidate"]
        fn archive_candidate(self: &FolderModel, name: &QString) -> bool;
        #[qinvokable]
        #[cxx_name = "openPickerArchive"]
        fn open_picker_archive(self: Pin<&mut FolderModel>, path: &QString, enter: bool) -> bool;
        #[qinvokable]
        #[cxx_name = "chooseArchiveEncoding"]
        fn choose_archive_encoding(self: Pin<&mut FolderModel>, mode: i32);
        #[qinvokable]
        #[cxx_name = "pickerFolder"]
        fn picker_folder(self: &FolderModel, category: &QString) -> QString;
        #[qinvokable]
        #[cxx_name = "rememberPickerFolder"]
        fn remember_picker_folder(self: &FolderModel, category: &QString);
        #[qinvokable]
        #[cxx_name = "isFileRow"]
        fn is_file_row(self: &FolderModel, row: i32) -> bool;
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
        #[qinvokable]
        #[cxx_name = "groupSummary"]
        fn group_summary(self: &FolderModel, row: i32) -> QString;
        #[qinvokable]
        #[cxx_name = "foldGroup"]
        fn fold_group(self: Pin<&mut FolderModel>, row: i32);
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
        #[cxx_name = "dropSources"]
        fn drop_sources(
            self: &FolderModel,
            payload: &QString,
            target: &QString,
            gnome: &QString,
            kde: &QString,
            cut: bool,
        ) -> QString;
        /// Resolve the dropped file's type off the GUI thread. Extension-bearing
        /// sources are answered by name; content magic is read only when needed.
        #[qinvokable]
        #[cxx_name = "probeDropMime"]
        fn probe_drop_mime(self: Pin<&mut FolderModel>, sources: &QString);
        #[qinvokable]
        #[cxx_name = "commandKey"]
        fn command_key(self: &FolderModel, value: &QString) -> QString;
        #[qinvokable]
        #[cxx_name = "homeLocation"]
        fn home_location(self: &FolderModel) -> QString;
        #[qinvokable]
        #[cxx_name = "rootLocation"]
        fn root_location(self: &FolderModel) -> QString;
        #[qinvokable]
        #[cxx_name = "crumbLabels"]
        fn crumb_labels(self: &FolderModel, uri: &QString) -> QString;
        #[qinvokable]
        #[cxx_name = "ancestorLocation"]
        fn ancestor_location(self: &FolderModel, uri: &QString, levels: i32) -> QString;
        #[qinvokable]
        #[cxx_name = "parentLocation"]
        fn parent_location(self: &FolderModel, uri: &QString) -> QString;
        #[qinvokable]
        #[cxx_name = "folderLabel"]
        fn folder_label(self: &FolderModel, uri: &QString) -> QString;
        #[qinvokable]
        #[cxx_name = "homeChild"]
        fn home_child(self: &FolderModel, text: &QString) -> QString;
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
        #[cxx_name = "selectPattern"]
        fn select_pattern(self: Pin<&mut FolderModel>, pattern: &QString, action: i32, tree: bool);
        #[qinvokable]
        #[cxx_name = "cancelPattern"]
        fn cancel_pattern(self: Pin<&mut FolderModel>);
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
        #[cxx_name = "groupBy"]
        fn group_by(self: Pin<&mut FolderModel>, group: i32);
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
        #[qsignal]
        #[cxx_name = "thumbnailsBatchChanged"]
        fn thumbnails_batch_changed(self: Pin<&mut FolderModel>);
        #[qinvokable]
        #[cxx_name = "flushThumbnailBatch"]
        fn flush_thumbnail_batch(self: Pin<&mut FolderModel>);
        #[qinvokable]
        #[cxx_name = "setThumbnailPaused"]
        fn set_thumbnail_paused(self: Pin<&mut FolderModel>, paused: bool);
        #[qsignal]
        #[cxx_name = "leavingDirectory"]
        fn leaving_directory(self: Pin<&mut FolderModel>);
        /// Ask the current editor to commit its draft before another model copies it.
        #[qsignal]
        #[cxx_name = "filterFlushRequested"]
        fn filter_flush_requested(self: Pin<&mut FolderModel>);
        #[qsignal]
        #[cxx_name = "filterAboutToApply"]
        fn filter_about_to_apply(self: Pin<&mut FolderModel>);
        #[qsignal]
        #[cxx_name = "patternFinished"]
        fn pattern_finished(self: Pin<&mut FolderModel>, status: i32);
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
use hics_fm_core::{DirGeneration, EntryId, EntryName, NavigationHistory, Selection, Uri};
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
            order: if tree { model.tree_context_order() } else { model.context_order() },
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
        } else {
            // REQ-A11Y-017: the removed lead hands focus to the next surviving selected
            // row after it (then previous), not to whichever selected row happens to be
            // first in original order. Keep the original-order scan only as a fallback.
            let targets: BTreeSet<String> = removed.iter().map(|(uri, _)| uri.clone()).collect();
            let next_lead = self
                .candidates(&targets)
                .into_iter()
                .find(|(uri, identity)| context.contains(uri, identity))
                .map(|(uri, _)| uri)
                .or_else(|| {
                    self.order
                        .iter()
                        .find(|(uri, identity)| context.contains(uri, identity))
                        .map(|(uri, _)| uri.clone())
                });
            if let Some(uri) = next_lead {
                context.move_lead(uri);
            }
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
    tree_sources: std::sync::Mutex<BTreeMap<String, tree::Observation>>,
    tree_cancellation: std::sync::Mutex<CancellationToken>,
    tree_parallel: std::sync::OnceLock<Arc<tokio::sync::Semaphore>>,
    location: QString,
    error: QString,
    restored_from: QString,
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
    archive_job: Option<CancellationToken>,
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
    group_field: i32,
    collapsed_count: i32,
    pub(crate) collapsed_groups: Vec<String>,
    mix_directories: bool,
    sort_cancellation: CancellationToken,
    show_hidden: bool,
    filter_error: QString,
    filter_error_start: i32,
    filter_error_length: i32,
    /// Directory filter (spec §09 level 1). It narrows the visible projection without
    /// touching `entries`, so clearing it needs no reload.
    highlights: Option<hics_fm_core::NameHighlights>,
    filter_cancel: CancellationToken,
    filter: hics_fm_core::DirFilter,
    filter_case_sensitive: bool,
    projecting: bool,
    pending_navigation: Option<(Uri, bool)>,
    visible: Vec<usize>,
    selected_count: i32,
    selection_facts: QString,
    selected_size_bytes: QString,
    tree_selected_size_bytes: QString,
    archive_encoding: i32,
    fuse_unavailable: bool,
    archive_ambiguous: bool,
    archive_truncated: bool,
    volume_read_only: bool,
    volume_free_bytes: QString,
    total_count: i32,
    filter_candidate_count: i32,
    /// Derived local EntryId projection only; all commands mutate selection_context.
    selection: Selection,
    selection_context:
        Arc<std::sync::Mutex<hics_fm_core::SelectionContext<hics_fm_vfs::LocalIdentity>>>,
    selection_revision: QString,
    pattern_cancel: CancellationToken,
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
    trash_processed: i32,
    trash_error: QString,
    review_op: QString,
    drop_mime: QString,
    drop_mime_serial: u64,
    trash_serial: u64,
    // Preserve the delete intent across watcher notifications for this folder only.
    deletion_generation: Option<u64>,
    trash_cancellation: CancellationToken,
    tabs: tabs::Deck,
    history: NavigationHistory,
    generation: u64,
    cancellation: CancellationToken,
    entries: Arc<Vec<DirEntry>>,
    mime_rows: Arc<crate::row::MimeRows>,
    uri: Option<Uri>,
}

#[path = "model/listing.rs"]
mod listing;
#[path = "model/mutations.rs"]
mod mutations;
#[path = "model/namespace_edits.rs"]
mod namespace_edits;
#[path = "model/navigation.rs"]
mod navigation;
#[path = "model/ordering.rs"]
mod ordering;
#[path = "model/selection.rs"]
mod selection;
#[path = "model/tabs.rs"]
mod tabs;
#[path = "model/thumbnail_batch.rs"]
mod thumbnail_batch;
pub(crate) use thumbnail_batch::note_thumbnail_ready;
#[path = "model/tree.rs"]
mod tree;
#[path = "model/type_ahead.rs"]
mod type_ahead;
#[path = "model/views.rs"]
mod views;

fn listing_failure_kind(error: &VfsError) -> &'static str {
    match error {
        VfsError::Unsupported { op: "read_rar" | "solid_over_limit", scheme: "archive" } => {
            "archiveLimit"
        },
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
    EntrySort, compare_entries, decode_sort_field, enrich_sort_metadata, make_row, sort_indices,
};

#[path = "model/collection.rs"]
mod collection;
pub(crate) use collection::collect;
use collection::list_tree_children;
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

pub(crate) fn watch_shutdown(engine: Pin<&mut cxx_qt_lib::QQmlApplicationEngine>, fd: i32) {
    qobject::watch_shutdown(engine, fd);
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
pub(crate) use support::{canonical_location_uri, local_uri_bytes, matching_visible_source_ids};

pub(crate) use support::location_text;

use support::local_path_of;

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
            return Err(crate::model::message("operation_cancelled", &[]).to_string());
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
                    return Err(crate::model::message("operation_cancelled", &[]).to_string());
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
        return Err(crate::model::message("operation_cancelled", &[]).to_string());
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
        return Err(crate::model::message("selection_duplicate", &[]).to_string());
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
#[path = "model/destructive_sources_tests.rs"]
mod destructive_sources_tests;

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

/// Keep the stable code visible without interpolating backend-controlled strings.
pub(crate) fn vfs_guidance(error: &VfsError) -> QString {
    let ui = error.ui_error();
    message("vfs_diagnostic", &[&message(ui.guidance, &[]).to_string(), ui.code])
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
        VfsError::AppendOnly { .. } => message("trash_append_only", &[]),
        VfsError::Immutable { .. } => message("trash_immutable", &[]),
        VfsError::PermissionDenied { .. } => message(codes::TRASH_PERMISSION, &[]),
        VfsError::NotFound { .. } => message(codes::TRASH_MISSING, &[]),
        VfsError::InvalidInput(_) => message(codes::TRASH_REFUSED, &[error_message(error)]),
        VfsError::Io { source, .. } => match source.raw_os_error() {
            Some(libc::EROFS) => message(codes::TRASH_READ_ONLY, &[]),
            Some(libc::EBUSY | libc::ETXTBSY) => message(codes::TRASH_BUSY, &[]),
            Some(libc::EACCES) => message(codes::TRASH_NO_ACCESS, &[]),
            Some(libc::EXDEV) => message(codes::TRASH_OTHER_FILESYSTEM, &[]),
            _ => vfs_guidance(error),
        },
        other => vfs_guidance(other),
    }
}

/// Intersect retained identities with the published projection. Display consumers and
/// operation snapshots deliberately keep their existing visible-only contract.
fn visible_selection_ids(selection: &Selection, rows: &BTreeMap<EntryId, i32>) -> Vec<EntryId> {
    selection.ids().filter(|id| rows.contains_key(id)).collect()
}

#[cfg(test)]
#[path = "model/visible_selection_tests.rs"]
mod visible_selection_tests;

#[cfg(test)]
#[path = "model/trash_partial_message_tests.rs"]
mod trash_partial_message_tests;

use views::folder_state_key;

/// The backend's own detail for an error, used as a parameter, never as UI text.
fn error_message(error: &VfsError) -> &str {
    match error {
        VfsError::InvalidInput(message) => message,
        VfsError::Unsupported { op, .. } => op,
        // Other variants carry no message of their own; they are described by code.
        _ => "",
    }
}

use crate::row::child_uri;

fn entry_source_snapshot(parent: &Uri, entry: &DirEntry) -> Option<String> {
    let expected = entry.local_identity?;
    let uri = entry.resolve_uri(parent).ok()?;
    crate::copy_sources::encode(&[crate::copy_sources::Source { uri, expected: Some(expected) }])
        .ok()
}

mod tree_snapshot;
use tree_snapshot::{tree_state, uri_child_is_directory};
mod extraction;
#[cfg(test)]
#[path = "model/tree_listing_tests.rs"]
mod tree_listing_tests;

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
    // ACL editor failures, named by their actual cause.
    pub(crate) const ACL_INVALID: &str = "acl_invalid";
    pub(crate) const ACL_UNSUPPORTED: &str = "acl_unsupported";
    pub(crate) const ACL_PERMISSION: &str = "acl_permission";
    pub(crate) const ACL_CHANGED: &str = "acl_changed";
    pub(crate) const ACL_READ_ONLY: &str = "acl_read_only";
    pub(crate) const ACL_REFUSED: &str = "acl_refused";
    pub(crate) const ACL_UNAVAILABLE: &str = "acl_unavailable";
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
#[path = "model/location_tests.rs"]
mod location_tests;

#[cfg(test)]
#[path = "model/folder_key_bytes_tests.rs"]
mod folder_key_bytes_tests;

#[cfg(test)]
#[path = "model/tree_delete_selection_tests.rs"]
mod tree_delete_selection_tests;

mod tree_rename_helpers;
use tree_rename_helpers::{remap_tree_uri, rename_scope_matches, tree_rename_source};

#[cfg(test)]
#[path = "model/tree_rename_tests.rs"]
mod tree_rename_tests;

#[cfg(test)]
#[path = "model/publication_receipt_tests.rs"]
mod publication_receipt_tests;

pub(crate) use ordering::secondary_key;
