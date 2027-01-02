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
        execute_bits: bool,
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
        include!("cxx-qt-lib/qbytearray.h");
        type QByteArray = cxx_qt_lib::QByteArray;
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
        #[qproperty(bool, listing_active, cxx_name = "listingActive")]
        #[qproperty(bool, busy)]
        #[qproperty(bool, refreshing)]
        #[qproperty(bool, manual_refresh_active, cxx_name = "manualRefreshActive")]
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
        #[qproperty(i32, hidden_count, cxx_name = "hiddenCount")]
        #[qproperty(bool, personal_hidden, cxx_name = "personalHidden")]
        #[qproperty(bool, show_hidden, cxx_name = "showHidden")]
        #[qproperty(i32, sized_selection_count, cxx_name = "sizedSelectionCount")]
        #[qproperty(i32, tree_sized_selection_count, cxx_name = "treeSizedSelectionCount")]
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
        #[qproperty(u32, export_width, cxx_name = "exportWidth")]
        #[qproperty(u32, export_height, cxx_name = "exportHeight")]
        #[qproperty(i32, privacy_mask, cxx_name = "privacyMask")]
        #[qproperty(QString, aes_summary, cxx_name = "aesSummary")]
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
        #[qproperty(QString, template_choices, cxx_name = "templateChoices")]
        type FolderModel = super::FolderModelRust;
        #[qinvokable]
        #[cxx_name = "afterFirstFrame"]
        fn after_first_frame(self: &FolderModel);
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
        #[cxx_name = "cancelNamespaceEdit"]
        fn cancel_namespace_edit(self: Pin<&mut FolderModel>);
        #[qinvokable]
        #[cxx_name = "createDirectory"]
        fn create_directory(self: Pin<&mut FolderModel>, name: &QString);
        #[qinvokable]
        #[cxx_name = "createFile"]
        fn create_file(self: Pin<&mut FolderModel>, name: &QString);
        #[qinvokable]
        #[cxx_name = "createImageDocument"]
        fn create_image_document(
            self: Pin<&mut FolderModel>,
            name: &QString,
            sources: &QString,
            format: &QString,
            degrees: i32,
            edge: i32,
        );
        #[qinvokable]
        #[cxx_name = "createClipboardDocument"]
        fn create_clipboard_document(
            self: Pin<&mut FolderModel>,
            name: &QString,
            data: &QByteArray,
        );
        #[qinvokable]
        #[cxx_name = "loadTemplates"]
        fn load_templates(self: Pin<&mut FolderModel>) -> QString;
        #[qinvokable]
        #[cxx_name = "cancelTemplates"]
        fn cancel_templates(self: Pin<&mut FolderModel>, request: &QString);
        #[qinvokable]
        #[cxx_name = "createFromTemplate"]
        fn create_from_template(self: Pin<&mut FolderModel>, key: &QString, name: &QString);
        #[qinvokable]
        #[cxx_name = "inspectPrivacy"]
        fn inspect_privacy(self: Pin<&mut FolderModel>, snapshot: &QString);
        #[qinvokable]
        #[cxx_name = "previewAes"]
        fn preview_aes(self: Pin<&mut FolderModel>, snapshot: &QString);
        #[qinvokable]
        #[cxx_name = "createAesZip"]
        fn create_aes_zip(
            self: Pin<&mut FolderModel>,
            snapshot: &QString,
            password: &QString,
            level: i32,
        ) -> bool;
        #[qinvokable]
        #[cxx_name = "createCollectionTar"]
        fn create_collection_tar(self: Pin<&mut FolderModel>, snapshot: &QString) -> bool;
        #[qinvokable]
        #[cxx_name = "createTar"]
        fn create_tar(self: Pin<&mut FolderModel>, snapshot: &QString) -> bool;
        #[qinvokable]
        #[cxx_name = "archiveAddTarget"]
        fn archive_add_target(self: &FolderModel, snapshot: &QString) -> i32;
        #[qinvokable]
        #[cxx_name = "addToArchive"]
        fn add_to_archive(self: Pin<&mut FolderModel>, snapshot: &QString) -> bool;
        #[qinvokable]
        #[cxx_name = "stopArchive"]
        fn stop_archive(self: Pin<&mut FolderModel>);
        #[qinvokable]
        #[cxx_name = "checkFuse"]
        fn check_fuse(self: Pin<&mut FolderModel>);
        #[qinvokable]
        #[cxx_name = "reviewPortalTargets"]
        fn review_portal_targets(self: Pin<&mut FolderModel>, serial: i32, names: &QString)
        -> bool;
        #[qsignal]
        #[cxx_name = "portalTargetsReviewed"]
        fn portal_targets_reviewed(self: Pin<&mut FolderModel>, serial: i32, report: &QString);
        #[qinvokable]
        #[cxx_name = "planBatchExtraction"]
        fn plan_batch_extraction(self: Pin<&mut FolderModel>, snapshot: &QString) -> bool;
        #[qinvokable]
        #[cxx_name = "confirmBatchExtraction"]
        fn confirm_batch_extraction(self: Pin<&mut FolderModel>, flatten: bool);
        #[qsignal]
        #[cxx_name = "batchExtractionUpdate"]
        fn batch_extraction_update(self: Pin<&mut FolderModel>, report: &QString);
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
        /// One checked operation, never fall back to individual moves.
        #[qinvokable]
        #[cxx_name = "groupIntoFolder"]
        fn group_into_folder(
            self: Pin<&mut FolderModel>,
            snapshot: &QString,
            name: &QString,
        ) -> bool;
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
        #[cxx_name = "cancelListing"]
        fn cancel_listing(self: Pin<&mut FolderModel>);
        #[qinvokable]
        #[cxx_name = "retryListing"]
        fn retry_listing(self: Pin<&mut FolderModel>);
        #[qinvokable]
        fn refresh(self: Pin<&mut FolderModel>);
        #[qinvokable]
        #[cxx_name = "requestManualRefresh"]
        fn request_manual_refresh(self: Pin<&mut FolderModel>);
        /// Force a fresh listing and volume observation for this model only.
        #[qinvokable]
        #[cxx_name = "requestHardRefresh"]
        fn request_hard_refresh(self: Pin<&mut FolderModel>);
        #[qinvokable]
        #[cxx_name = "cancelRefresh"]
        fn cancel_refresh(self: Pin<&mut FolderModel>);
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
        #[qinvokable]
        #[cxx_name = "viewPurpose"]
        fn view_purpose(self: &FolderModel) -> i32;
        #[qinvokable]
        #[cxx_name = "choosePurpose"]
        fn choose_purpose(self: Pin<&mut FolderModel>, purpose: i32) -> bool;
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
        #[cxx_name = "initialWorkspace"]
        fn initial_workspace(self: &FolderModel) -> QString;
        #[qinvokable]
        #[cxx_name = "manageWorkspaces"]
        fn manage_workspaces(self: Pin<&mut FolderModel>, name: &QString, layout: &QString);
        #[qinvokable]
        #[cxx_name = "setTabRootLocked"]
        fn set_tab_root_locked(self: Pin<&mut FolderModel>, locked: bool);
        #[qsignal]
        #[cxx_name = "tabRedirectRequested"]
        fn tab_redirect_requested(self: Pin<&mut FolderModel>, target: &QString);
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
        #[cxx_name = "actionBuilder"]
        fn action_builder(self: Pin<&mut FolderModel>, mode: i32, payload: &QString) -> bool;
        #[qsignal]
        #[cxx_name = "actionBuilderResult"]
        fn action_builder_result(self: Pin<&mut FolderModel>, payload: &QString);
        #[qinvokable]
        #[cxx_name = "folderArt"]
        fn folder_art(self: &FolderModel) -> QString;
        #[qinvokable]
        #[cxx_name = "saveFolderArt"]
        fn save_folder_art(self: &FolderModel, payload: &QString) -> bool;
        #[qinvokable]
        #[cxx_name = "actionPresets"]
        fn action_presets(self: &FolderModel) -> QString;
        #[qinvokable]
        #[cxx_name = "saveActionPresets"]
        fn save_action_presets(self: &FolderModel, payload: &QString) -> bool;
        #[qinvokable]
        #[cxx_name = "toolbarProfile"]
        fn toolbar_profile(self: &FolderModel) -> QString;
        #[qinvokable]
        #[cxx_name = "saveToolbarProfile"]
        fn save_toolbar_profile(self: &FolderModel, profile: &QString) -> bool;
        #[qinvokable]
        #[cxx_name = "contextMenuProfile"]
        fn context_menu_profile(self: &FolderModel) -> QString;
        #[qinvokable]
        #[cxx_name = "saveContextMenuProfile"]
        fn save_context_menu_profile(self: &FolderModel, profile: &QString) -> bool;
        #[qinvokable]
        #[cxx_name = "primaryPercent"]
        fn primary_percent(self: &FolderModel) -> i32;
        #[qinvokable]
        #[cxx_name = "rememberPrimaryPercent"]
        fn remember_primary_percent(self: &FolderModel, value: i32);
        #[qinvokable]
        #[cxx_name = "placesWidth"]
        fn places_width(self: &FolderModel) -> i32;
        #[qinvokable]
        #[cxx_name = "rememberPlacesWidth"]
        fn remember_places_width(self: &FolderModel, value: i32);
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
        #[cxx_name = "checkPairedFolder"]
        fn check_paired_folder(
            self: Pin<&mut FolderModel>,
            root: &QString,
            location: &QString,
            peer: &QString,
        );
        #[qinvokable]
        #[cxx_name = "createPairedFolder"]
        fn create_paired_folder(self: Pin<&mut FolderModel>);
        #[qsignal]
        #[cxx_name = "pairedResult"]
        fn paired_result(self: Pin<&mut FolderModel>, state: &QString, uri: &QString);
        #[qinvokable]
        #[cxx_name = "openDirectory"]
        fn open_directory(self: Pin<&mut FolderModel>, path: &QString) -> bool;
        #[qinvokable]
        #[cxx_name = "openResolvedDirectory"]
        fn open_resolved_directory(
            self: Pin<&mut FolderModel>,
            path: &QString,
            elapsed_ms: i32,
        ) -> bool;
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
        #[cxx_name = "projectFilesJson"]
        fn project_files_json(self: &FolderModel) -> QString;
        #[qinvokable]
        #[cxx_name = "sourceNamesJson"]
        fn source_names_json(self: &FolderModel, sources_json: &QString) -> QString;
        #[qinvokable]
        #[cxx_name = "selectedPreviewRowsJson"]
        fn selected_preview_rows_json(self: &FolderModel) -> QString;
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
        /// The folder's selected property identifier, empty when hidden.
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
        #[cxx_name = "viewProviderJson"]
        fn view_provider_json(self: &FolderModel) -> QString;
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
        #[cxx_name = "imageCandidate"]
        fn image_candidate(self: &FolderModel, start: i32) -> i32;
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
        #[cxx_name = "prioritizeMetadata"]
        fn prioritize_metadata(self: Pin<&mut FolderModel>, first: i32);
        #[qinvokable]
        #[cxx_name = "archiveNameSample"]
        fn archive_name_sample(self: &FolderModel) -> QString;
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
        /// The model history used by goBack/goForward, with the current cursor index.
        #[qinvokable]
        #[cxx_name = "historyJson"]
        fn history_json(self: &FolderModel) -> QString;
        #[qinvokable]
        #[cxx_name = "forgetHistory"]
        fn forget_history(self: Pin<&mut FolderModel>, index: i32, snapshot: &QString) -> bool;
        /// Seek to a retained visit and list it through the normal navigation path.
        #[qinvokable]
        #[cxx_name = "goHistory"]
        fn go_history(self: Pin<&mut FolderModel>, index: i32) -> bool;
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
        #[cxx_name = "namedSelectionPlan"]
        fn named_selection_plan(self: &FolderModel, saved: &QString, operation: i32) -> QString;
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
        #[cxx_name = "hideInView"]
        fn hide_in_view(self: Pin<&mut FolderModel>, row: i32, scope: i32);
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
        #[cxx_name = "sortTypeDateName"]
        fn sort_type_date_name(self: Pin<&mut FolderModel>);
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
        #[cxx_name = "workspacesReady"]
        fn workspaces_ready(self: Pin<&mut FolderModel>, names: &QString);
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
        fn clear_rows(self: Pin<&mut FolderModel>, directory_changed: bool);
        #[inherit]
        fn arm_listing_feedback(self: Pin<&mut FolderModel>, elapsed_ms: i32);
        #[inherit]
        fn stop_listing_feedback(self: Pin<&mut FolderModel>);
        #[inherit]
        fn update_rows(self: Pin<&mut FolderModel>, updates: &[RowInsertion]) -> bool;
        #[inherit]
        fn patch_rows(
            self: Pin<&mut FolderModel>,
            removed: &[i32],
            inserted: &[RowInsertion],
        ) -> bool;
        #[inherit]
        fn pattern_checkpoint(self: Pin<&mut FolderModel>, generation: u64);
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
use publication::{publication_entry_matches, publication_selection_admitted};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::{os::unix::ffi::OsStrExt, path::Path, pin::Pin};
use tokio_util::sync::CancellationToken;
use tree_delete::TreeDeleteSelectionIntent;
mod publication;

use collection::listing_failure_kind;

pub(crate) use crate::row::{
    EntrySort, compare_entries, decode_sort_field, enrich_sort_metadata, make_row, sort_indices,
};
pub(crate) use collection::collect;
use collection::list_tree_children;
pub(crate) use support::{canonical_location_uri, local_uri_bytes, matching_visible_source_ids};

mod tree_delete;

pub(crate) use support::location_text;

use destructive_sources::{
    CheckedTrashSource, checked_trash_source, destructive_sources, preflight_tree_trash,
    source_names_snapshot, strict_tree_sources, tree_trash_groups,
};
use support::local_path_of;

pub(crate) mod action_builder;
#[path = "model/clipboard_document.rs"]
mod clipboard_document;
#[path = "model/image_action.rs"]
mod image_action;
mod image_privacy;
#[path = "model/listing.rs"]
mod listing;
mod listing_pace;
#[path = "model/mutations.rs"]
mod mutations;
mod named_selection;
#[path = "model/namespace_edits.rs"]
mod namespace_edits;
#[path = "model/navigation.rs"]
mod navigation;
#[path = "model/ordering.rs"]
mod ordering;
mod paired;
#[path = "model/project_files.rs"]
mod project_files;
#[path = "model/selection.rs"]
mod selection;
#[path = "model/tabs.rs"]
mod tabs;
#[path = "model/templates.rs"]
mod templates;
#[path = "model/thumbnail_batch.rs"]
mod thumbnail_batch;
#[path = "model/tree.rs"]
mod tree;
#[path = "model/type_ahead.rs"]
mod type_ahead;
#[path = "model/view_provider.rs"]
pub(crate) mod view_provider;
#[path = "model/views.rs"]
mod views;
#[path = "model/window.rs"]
mod window;
pub(crate) use trash_errors::vfs_guidance;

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
use trash_errors::{describe_checked_trash_error, describe_trash_error};

#[path = "model/collection.rs"]
mod collection;
#[path = "model/hidden.rs"]
mod hidden;

use views::folder_state_key;

use crate::row::child_uri;
use tree_rename_helpers::{remap_tree_uri, rename_scope_matches, tree_rename_source};
use tree_snapshot::{tree_state, uri_child_is_directory};

pub(crate) use ordering::secondary_key;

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

/// Location keys, child URIs and source identity checks shared with the model.
///
/// These sit beside the controller rather than inside it because they are pure functions of
/// a URI and an entry: keeping them out of the CXX-Qt bridge module keeps `model.rs` to the
/// bridge plus its lifecycle, and lets `model_support_tests` exercise them directly.
#[path = "model_support.rs"]
mod support;
struct TypeAheadRequest {
    prefix: String,
    current: Option<EntryId>,
    reverse: bool,
    include_current: bool,
    serial: u64,
}
type TreeReceipt = (String, hics_fm_vfs::LocalIdentity);
// LOCK: Tabs and views must commit changes to anchor and selection in the same epoch.
type TreeSelectionOwner =
    Arc<std::sync::Mutex<hics_fm_core::SelectionContext<hics_fm_vfs::LocalIdentity>>>;

mod destructive_sources;

#[derive(Default)]
pub struct FolderModelRust {
    action_builder: action_builder::State,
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
    listing_active: bool,
    refreshing: bool,
    manual_refresh_active: bool,
    watching: bool,
    watch_mechanism: QString,
    watch_activity: hics_fm_vfs::PollState,
    watch_access: u64,
    watch_state_sender: Option<tokio::sync::watch::Sender<(hics_fm_vfs::PollState, u64)>>,
    watch_error: QString,
    watch_serial: u64,
    watch_gate: watch_model::WatchGate,
    watch_cancellation: CancellationToken,
    refresh_pending: refresh::Pending,
    pub(crate) metadata_window: Option<window::Request>,
    refresh_serial: u64,
    entry_serial: u64,
    refresh_cancellation: CancellationToken,
    template_choices: QString,
    templates: templates::Catalog,
    creating_directory: bool,
    creation_error: QString,
    rename_name: QString,
    rename_escaped: bool,
    rename_directory: bool,
    rename_target: Option<RenameTarget>,
    creation_serial: u64,
    creation_cancellation: CancellationToken,
    archive_job: Option<CancellationToken>,
    batch_confirm: Option<tokio::sync::oneshot::Sender<bool>>,
    published_extraction: Option<(hics_fm_ops::OpId, CheckedTrashSource)>,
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
    hidden_rules: hidden::Rules,
    hidden_count: i32,
    personal_hidden: bool,
    filter_error: QString,
    filter_error_start: i32,
    filter_error_length: i32,
    /// Directory filter (spec §09 level 1). It narrows the visible projection without
    /// touching `entries`, so clearing it needs no reload.
    highlights: Option<hics_fm_core::NameHighlights>,
    filter_cancel: CancellationToken,
    // Identity of the published projection, distinct from pending/invalid editor input.
    published_filter: Arc<Option<(String, hics_fm_core::MatchMode, bool)>>,
    filter: hics_fm_core::DirFilter,
    filter_case_sensitive: bool,
    projecting: bool,
    pending_navigation: Option<(Uri, bool)>,
    visible: Vec<usize>,
    sized_selection_count: i32,
    tree_sized_selection_count: i32,
    selected_count: i32,
    selection_facts: QString,
    selected_size_bytes: QString,
    tree_selected_size_bytes: QString,
    archive_encoding: i32,
    export_width: u32,
    export_height: u32,
    privacy_mask: i32,
    privacy_stop: Option<CancellationToken>,
    aes_summary: QString,
    aes_preview: Option<aes_preview::Preview>,
    fuse_unavailable: bool,
    archive_ambiguous: bool,
    archive_truncated: bool,
    volume_read_only: bool,
    paired_probe: Option<tokio_util::sync::DropGuard>,
    paired_missing: Option<paired::Proposal>,
    volume_probe: Option<tokio_util::sync::DropGuard>,
    volume_free_bytes: QString,
    total_count: i32,
    filter_candidate_count: i32,
    /// Derived local EntryId projection only; all commands mutate selection_context.
    selection: Selection,
    /// Sticky across tab switches because the same Qt rows can be reused.
    selection_roles_written: bool,
    selection_context: TreeSelectionOwner,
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
fn namespace_receipt_identity(
    receipt: &hics_fm_ops::Receipt,
    renamed: Option<hics_fm_vfs::LocalIdentity>,
) -> Option<hics_fm_vfs::LocalIdentity> {
    let identity = renamed
        .or(receipt.created_directory)
        .or(receipt.created_file)
        .or_else(|| receipt.copied.as_ref()?.published_identity)?;
    (hics_fm_ops::ObjectIdentity::from(identity) == receipt.observed).then_some(identity)
}

mod trash_errors;
fn validated_tree_successor(
    candidate: TreeReceipt,
    observed: Option<hics_fm_vfs::LocalIdentity>,
) -> Option<TreeReceipt> {
    (observed == Some(candidate.1)).then_some(candidate)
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

mod tree_snapshot;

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
mod aes_preview;
mod batch_extract;
mod extraction;
mod portal_targets;

/// Stable message codes reported to the Qt layer.
///
/// The Rust side never carries display text (REQ-I18N-002): a code plus positional
/// parameters goes to `hics_message`, which produces the localized sentence from the
/// catalog context `Hics::Files::Errors`.
#[path = "model/codes.rs"]
pub(crate) mod codes;

/// The backend's own detail for an error, used as a parameter, never as UI text.
fn error_message(error: &VfsError) -> &str {
    match error {
        VfsError::InvalidInput(message) => message,
        VfsError::Unsupported { op, .. } => op,
        // Other variants carry no message of their own; they are described by code.
        _ => "",
    }
}

fn entry_source_snapshot(parent: &Uri, entry: &DirEntry) -> Option<String> {
    let expected = entry.local_identity?;
    let uri = entry.resolve_uri(parent).ok()?;
    crate::copy_sources::encode(&[crate::copy_sources::Source { uri, expected: Some(expected) }])
        .ok()
}

mod tree_rename_helpers;

/// Localized text for a message code, with optional positional parameters.
pub(crate) fn message(code: &str, arguments: &[&str]) -> QString {
    let joined = arguments.join("\u{1f}");
    qobject::hics_message(&QString::from(code), &QString::from(&joined))
}

/// Localized text for an internal diagnostic, shown after a generic sentence.
pub(crate) fn internal_state(key: &str) -> QString {
    message(codes::INTERNAL_STATE, &[key])
}

fn filter_mode_id(mode: hics_fm_core::MatchMode) -> i32 {
    use hics_fm_core::MatchMode;
    match mode {
        MatchMode::Glob => 1,
        MatchMode::Regex => 2,
        MatchMode::Fuzzy => 3,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    //! folder key bytes tests module (tests).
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
