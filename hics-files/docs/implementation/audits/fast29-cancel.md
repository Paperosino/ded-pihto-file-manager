# Отмена загрузки «Недавних» · fast29

База 3f7640ae. REQ-ENG-065 и REQ-UX-003 остаются partial.
Срез ограничен чтением XDG recently-used.xbel и жизненным циклом диалога.

## REQ-ENG-065

В SearchModel::recent (crates/hics-fm-qt/src/index_search.rs) запрос отменяется
при ожидании разрешения WORK. Рабочий поток получает проверку CancellationToken
через замыкание. Перед передачей снимка и внутри очереди Qt токен проверяется снова.
Независимый обзор выявил разрыв между открытием файла и разбором XML.
В crates/hics-fm-search/src/recent.rs проверка теперь разделяет открытие каталога,
открытие файла, metadata и каждое чтение до 8192 байт. Сохраняется предел
16 МиБ входа для разбора. Избыточный байт раньше отбрасывался без анализа.
При Interrupted повтор проходит через ту же проверку отмены.

Тест recent_cancellation_stops_before_next_read подсчитывает обращения к Read
до начала работы, после Interrupted и после короткого чтения полного XML.
При отмене ожидается именно SearchError::Cancelled. Контроль без отмены доходит до EOF.
Это кооперативная отмена. Уже выполняющийся syscall может удерживать разрешение.
Сортировка собранных записей и сериализация JSON остаются отдельными
непрерываемыми участками. Запись истории и переход по цели не менялись.

## REQ-UX-003

В SearchDialog.qml таймер searchDelay связан с busy, закрытие вызывает cancel.
В crates/hics-fm-qt/cpp/smoke_batch_rename.inc сценарий recent после выдачи
реальных строк искусственно удерживает busy. Он проверяет интервал 200 мс,
отсутствие мгновенного индикатора и последующее появление searchActivity.
Затем запускает реальный recent и закрывает диалог до обработки очереди Qt.
Проверяются сброс индикатора при замене запроса, остановка таймера, пустой
снимок и повторное открытие с выбором файла. Две секунды ограничивают ожидание
в тесте. Точное время показа кадра при медленном I/O не измерено.

## Проверка

Локально выполнены python3 -B scripts/acceptance.py --plan (нет новых заявок met)
и git diff --check. Rust и GUI здесь не запускались. Интегратору в hics-files
под общей блокировкой сборки, с готовым свежим бинарником в графической сессии
и новым каталогом результата для каждого запуска:

```bash
export TMPDIR=/var/tmp/dpfm/tmp CARGO_TARGET_DIR=/var/tmp/dpfm/target-base CARGO_INCREMENTAL=0
cargo test --locked -p hics-fm-search --lib recent::tests::
python3 -B scripts/batch-rename-smoke.py --binary "$CARGO_TARGET_DIR/debug/hics-fm-app" --flow recent --locale ru --output "/var/tmp/dpfm/fast29-recent-$(date +%s%N)"
```

Общая приёмка остаётся у интегратора. Для обоих ID требуется отдельное
подтверждение остальных операций, включая восстановление, смену прав,
проверки монтирования, polkit и обновления панелей. Реестр не менялся.

## Инвентаризация второй волны

Срез охватывает признаки работы и команды отмены Rust-моста Qt, явные
маршруты QML и фоновые операции из матрицы отмены. Первичные ID задают
семантику функции, а не новый статус. Если отдельного узкого ID в ТЗ нет,
указано общее правило. Последняя колонка — адресная проверка отмены или
связанный эксперимент, не доказательство обоих требований. Дефис означает,
что в данном срезе нет отдельной привязки. Одинаковое состояние busy может
обслуживать несколько независимых действий.

[Сверка с планом и границы доказательств](fast29-eng065-93502b91.md)
охватывает также повтор чтения, добавление в архив и жёсткое обновление.

| Маршрут | Первичные ID | Мост Qt | Вызов QML | Проба |
|---|---|---|---|---|
| Чтение папки | REQ-VFS-006 REQ-VFS-002 | model.busy model.listing_active model.cancel_listing | FileView:owner.retryListing FileView:target.cancelListing | qa/listing-cancel/run.sh backend-local:cancellation_releases_a_backpressured_producer backend-local:cancelled_listing_never_sends_another_batch_or_false_completion vfs:cancelled_listing_never_publishes_buffered_rows vfs:c06_c09_partial_list_cancel_and_replay |
| Ручное обновление | REQ-SEL-029 REQ-KBD-001 | model.manual_refresh_active model.cancel_refresh | HicsFileManager:folder.requestManualRefresh FileView:target.cancelRefresh HicsFileManager:folder.requestHardRefresh | qa/listing-cancel/run.sh qt:navigation_revokes_the_previous_refresh_timer_even_with_the_same_serial qt:hard_refresh_stop_retires_volume_worker_and_allows_retry qt:late_volume_reply_cannot_reenable_mutations |
| Отложенное обновление и наблюдение | REQ-VFS-055 REQ-SEL-029 | model.refreshing model.watching model.stop_watching | FilePicker:picker.stopWatching | qt:deferred_refresh_preserves_manual_cancel_until_required_work_arrives qt:hard_refresh_keeps_space_probe_without_making_required_work_cancellable |
| Сортировка | REQ-VIEW-032 REQ-VIEW-085 | model.sorting model.cancel_sort | HicsFileManager:folder.cancelSort | qt:cancelled_sort_discards_partial_merge |
| Фильтр | REQ-SEARCH-008 | - | - | core:cancelled_filter_preserves_last_complete_projection qt:cancelled_projection_stops_sparse_scan_and_discards_tail |
| Быстрый ввод | REQ-SEARCH-014 | model.type_ahead_searching | - | qt:cancellation_and_expired_deadline_prevent_search |
| Каталог шаблонов | REQ-OPS-146 | model.cancel_templates | FileView:owner.loadTemplates FileView:owner.cancelTemplates | qt:cancelled_template_picker_stops_stream_and_rejects_late_rows |
| Выделение по шаблону | REQ-SEL-026 | model.cancel_pattern | HicsFileManager:source.cancelPattern | qt:cancelled_pattern_never_returns_a_partial_selection scripts/model_contracts.py |
| Создание папки | REQ-SEL-035 | model.creating_directory model.cancel_namespace_edit | FileView:entryEditOwner.cancelNamespaceEdit | qt:mkdir_admission_is_cancelled_even_by_external_selection_reconciliation backend-local:rejects_reserved_leaf_modes_and_cancelled_requests_without_mutation |
| Папка с выделением | REQ-OPS-145 | - | - | ops:folder_with_selection_rollback_and_cancellation |
| В корзину | REQ-OPS-060 | model.trashing model.cancel_trash | HicsFileManager:selectionStatusModel.cancelTrash | qa/portal/trash.sh qt:tree_trash_preflight_refuses_changed_child_symlink_ancestor_and_cancellation |
| Окончательное удаление | REQ-OPS-062 | - | - | ops:replacement_directory_cancellation_and_journal_capacity_prevent_unlink qt:no_success_is_noop_and_cancel_never_selects_successor backend-local:guarded_unlink_and_rmdir_honour_cancellation_without_touching_referents vfs:c43_unlink_checked_refuses_unsupported_and_cancelled_requests vfs:c50_rmdir_checked_refuses_unsupported_and_cancelled_requests |
| Чтение корзины | REQ-OPS-061 | trash_model.busy trash_model.cancel_listing | TrashPanel:trashModel.cancelListing | qt:cancelled_trash_listing_skips_io_and_allows_new_snapshot |
| Восстановление | REQ-OPS-065 | trash_model.restore_active trash_model.restore_stopping trash_model.cancel_restore | TrashPanel:trashModel.cancelRestore | qt:restore_cancelled_before_lookup_skips_both_destinations qa/restore-progress/run.sh qt:cancelled_alternative_never_returns_a_free_name backend-local:cancelled_lookup_and_restore_preserve_both_names |
| Очистка | REQ-OPS-064 | trash_model.purge_active trash_model.cancel_purge | TrashPanel:trashModel.cancelPurge | qa/trash-cancel/run.sh qt:purge_stop_reaches_waiting_worker_without_cancelling_siblings_on_cleanup |
| Планирование дерева | REQ-ASY-042 | - | - | ops:iterative_depth_budgets_pause_and_cancellation_return_no_partial_plan qt:tree_sources_distinguish_replacement_and_cancelled_listing ops:local_listing_producer_acknowledges_pause_before_emitting_and_wakes_on_cancel backend-local:rejects_replaced_parent_invalid_budget_and_cancel |
| Копирование и пауза | REQ-OPS-002 REQ-OPS-120 REQ-OPS-134 | copy_job.busy copy_job.cancel | CopyDialog:job.cancel | ops:paused_copy_allows_unrelated_work_and_cancels_within_one_second scripts/test-long-copy.py qt:paused_batch_waits_before_begin_and_can_resume_or_cancel qt:copy_panic_stops_presentation_and_cancels_children qt:normal_copy_stops_presentation_without_cancelling |
| Перенос в одном томе | REQ-OPS-040 | - | - | backend-local:guarded_directory_move_cancels_before_rename_and_reports_committed_name_afterwards |
| Перенос между томами | REQ-OPS-041 | - | - | backend-local:cancelled_cross_device_copy_preserves_source_and_publishes_nothing |
| Конфликты | REQ-OPS-104 | - | - | qt:duplicate_raw_names_and_dangling_link_are_conflicts qt:comparison_previews_without_mutations_and_preserves_links |
| Страница отчёта | REQ-OPS-005 | copy_job.report_loading copy_job.cancel_report_page | CopyReportDialog:copyJob.cancelReportPage | qt:cancelled_report_page_never_returns_plain_or_cached_rows |
| Сохранение отчёта | REQ-OPS-005 | copy_job.saving_report copy_job.cancel_report_save | CopyReportDialog:copyJob.cancelReportSave | qt:report_export_cancellation_preserves_previous_snapshot |
| Возврат отчёта | REQ-OPS-005 | copy_job.restoring_report copy_job.cancel_report_load | HicsFileManager:reportJob.cancelReportLoad | qt:report_load_cancellation_stops_read_validation_and_allows_retry qt:report_reader_retry_after_cancellation_cannot_advance_file qt:cancelled_report_index_discards_processed_and_unprocessed_rows qa/report-cancel/run.sh qt:error_export_cancelled_between_rows_discards_prefix_and_allows_retry qt:error_export_cancellation_at_completion_discards_last_row_and_summary qt:cancelled_error_export_already_queued_cannot_replace_retry |
| Вставка | REQ-SEL-900 | paste_job.busy paste_job.cancel | HicsFileManager:pasteJob.cancel | qt:paste_cancelled_before_mutation_preserves_sources_and_destination qt:paste_lookup_checks_cancellation_when_delivered |
| Перетаскивание | REQ-SEL-065 | paste_job.cancel_drops | HicsFileManager:pasteJob.cancelDrops | qt:cancelled_drop_rejects_pinned_sources_before_delivery |
| Извлечение | REQ-ARCV-039 REQ-SEC-045 | model.stop_archive | ExtractionPanel:owner.stopArchive | backend-archive:cancellation_at_first_last_compressible_and_finish_never_publishes backend-archive:streaming_cancelled_finish_publishes_no_evidence_and_poisons backend-archive:streaming_open_honors_cancellation qa/archive-undo/interrupt.py backend-archive:cancellation_after_first_deflate_link_discards_verified_tail |
| Пакетное переименование | REQ-OPS-140 REQ-SEL-953 | batch_rename.busy batch_rename.cancel | BatchRenameDialog:renameModel.cancel | ops:phase_two_failure_and_cancellation_restore_entire_group |
| Откат | REQ-OPS-085 | batch_rename.cancel | BatchUndoBar:renameModel.cancel | qt:cancelled_batch_undo_keeps_receipt_until_worker_finishes |
| Откат копирования | REQ-OPS-082 REQ-OPS-085 | - | - | ops:copy_batch_undo_deletes_only_observed_targets |
| Разбор последствий сбоя | REQ-OPS-942 | recovery.busy recovery.cancel_review | RecoveryDialog:recovery.cancelReview | qa/report-cancel/run.sh qa/report-cancel/probe.cpp ops:review_is_append_only_preserves_objects_and_survives_reopen |
| Свойства и дополнительные поля | REQ-META-131 | properties.busy properties.extension_busy properties.cancel | PropertiesDialog:metadata.cancel | backend-local:metadata_rejects_cancelled_and_expired_contexts backend-local:admission_wait_is_cancellable_without_starting_a_worker backend-local:cancellation_and_drop_while_worker_is_queued |
| MIME | REQ-META-101 | properties.type_detecting properties.cancel_type_detection | PropertiesDialog:metadata.cancelTypeDetection | qt:mime_cancellation_keeps_sibling_reads_and_rejects_replaced_work |
| Размер каталога | REQ-META-029 REQ-META-095 | properties.measuring | - | backend-local:size_walk_cancels_and_never_counts_a_link_target |
| Контрольная сумма | REQ-ENG-065 | properties.checking | - | backend-local:known_vectors_and_cancelled_read |
| Права | REQ-META-046 REQ-META-048 | properties.saving properties.cancel_save | PropertiesDialog:metadata.cancelSave | ops:reject_replaced_name_link_changed_bits_cancel_and_full_journal qa/permissions-progress/run.sh vfs:c47_set_mode_checked_refuses_unsupported_and_cancelled_requests qt:save_panic_after_stop_is_delivered_as_worker_failure |
| ACL | REQ-META-055 | properties.acl_saving properties.cancel_save | AclEditorDialog:metadata.cancelSave | backend-local:cancellation_respects_acl_commit_boundary qa/permissions-progress/run.sh vfs:c49_set_acl_checked_refuses_unsupported_and_cancelled_requests |
| Владелец и polkit | REQ-META-050 REQ-SEC-061 | - | OwnershipDialog:client.cancel | scripts/test-ownership-guest.sh |
| Том и авторизация udisks2 | REQ-SRC-022 REQ-INT-040 | storage.busy storage.waiting storage.cancel | StorageDialog:service.cancel | qa/cancel-routes/run.py crates/hics-fm-storage/examples/cancel_routes.rs scripts/storage_fixture.py |
| Проба монтирования | REQ-VFS-107 | - | - | scripts/test-mount-probe-app.sh vfs:priority_is_local_nested_and_cancellable storage:completion_loses_to_cancellation_or_expiry storage:cancellation_stops_running_reader_and_returns_budget storage:stall_is_killed_and_reaped_before_budget_is_returned |
| Сетевое перечисление | REQ-VFS-105 REQ-NET-003 | - | - | scripts/test-gvfs-deadline.sh backend-gvfs:oversized_callback_is_split_and_cancellation_stops_delivery backend-gvfs:cancellation_in_last_delivery_stops_reply backend-gvfs:cancellation_during_ready_poll_discards_result backend-gvfs:stalled_registration_obeys_deadline_and_cancellation |
| Обход поиска | REQ-SEARCH-020 | index_search.busy index_search.cancel | SearchDialog:search.cancel | scripts/test-search-cancel.py search:cancelled_disabled_index_cleanup_stops_search_and_maintenance search:cancelled_provider_decode_discards_prefix_and_preserves_original_ranks search:cancellation_precedes_root_io search:marker_cycles_and_cancelled_traversal search:branch_depth_bytes_exclusions_and_cancellation search:cancel_disk_walk search:cancelled_merge_and_output_discard_partial_rows_and_retry |
| Живой запрос | REQ-SEARCH-061 REQ-SEARCH-062 REQ-SEARCH-076 | index_search.cancel | SearchDialog:search.cancel | qt:cancellation_discards_partial_pages |
| Индексатор | REQ-SEARCH-077 | - | - | qt:cancellation_interrupts_exit_grace |
| Сохранение поиска | REQ-SEARCH-063 | index_search.saving index_search.cancel_save | SearchDialog:search.cancelSave | search:cancelled_saved_search_preserves_definition_until_publish qt:cancelled_definition_is_not_published_and_a_fresh_save_works |
| Недавние | REQ-SRC-080 REQ-VFS-084 | index_search.cancel | SearchDialog:search.cancel | scripts/batch-rename-smoke.py search:recent_cancellation_stops_before_next_read |
| Переход к недавней цели | REQ-SRC-081 | index_search.cancel | SearchDialog:search.cancel | search:cancelled_recent_target_rejects_late_metadata_and_allows_retry |
| Просмотр | REQ-THM-060 | preview.busy preview.cancel | QuickView:preview.cancel | qt:stale_or_cancelled_reply_cannot_publish qt:cancelled_media_wait_does_not_need_decoder_release qt:helper_failure_missing_executable_and_initial_cancel_are_explicit |
| Инспектор | REQ-THM-082 | - | - | qt:cancellation_prevents_a_second_read |
| Миниатюры | REQ-THM-030 | - | FileDelegate:cached.cancel FileDelegate:cached.refreshThumbnail GalleryView:thumb.refreshThumbnail | qt:running_work_survives_cancellation_and_serves_late_subscribers qt:refresh_cancel_queued_releases_flight_and_retries qt:refresh_cancel_running_reaps_helper_and_discards_late_image |
| Закладки и импорт | REQ-SRC-042 REQ-SRC-044 | places.busy places.edit_stopping places.cancel_bookmark_edit | PlacesSidebar:places.cancelBookmarkEdit | qt:cancelled_synced_bookmark_stage_preserves_old_or_absent_target qt:cancelled_bookmark_change_preserves_file_and_releases_lock qt:cancelled_xbel_import_stops_between_records qt:cancelled_gtk_import_stops_between_records qt:cancelled_bookmark_import_stops_duplicate_only_merge |
| Переименование тега | REQ-SRC-067 | - | - | meta:late_conflict_preserves_first_commit_and_cancellation_does_not_write |
| Настройки | REQ-CFG-003 | preferences.busy preferences.cancel_preference_save | HicsFileManager:hicsPreferences.cancelPreferenceSave | qt:cancelled_preferences_and_presets_keep_committed_policy |
| Активация и портал | REQ-INT-006 | activation.preparing activation.cancel | HicsFileManager:activation.cancel | backend-local:activation_cancel_and_deadline_prevent_work |
| Подготовка копирования | REQ-OPS-027 REQ-OPS-953 | - | - | qt:preflight_pause_before_target_can_cancel_without_issuing_any_request qt:cancellation_during_last_preflight_is_not_relabelled_as_invalid_selection ops:cancellation_during_capacity_query_prevents_begin ops:cancelled_sibling_probe_never_requests_capacity ops:copy_preconditions_capacity_and_cancel_do_not_publish backend-local:directory_space_handles_raw_names_and_refuses_leaf_links_and_cancel backend-local:cancel_deadline_invalid_acl_policy_and_special_sources_leave_no_target |
| Жёсткие ссылки | REQ-OPS-025 | - | - | qt:hardlink_groups_and_cancellation_do_not_publish_unintended_copies backend-local:changed_source_parent_and_cancelled_request_never_publish backend-local:pause_requires_resume_and_cancellation_wakes_before_publication ops:hardlink_postpublication_errors_are_pending_late_cancel_commits_and_unsupported_never_copies |
| MIME при перечислении | REQ-META-101 | - | - | qt:replaced_regular_identity_and_cancelled_context_are_rejected |
| Наблюдение за XDG | REQ-SRC-004 | - | - | qt:cancellation_awaits_started_read_and_rejects_its_late_result |
| Объём и удаление индекса | REQ-SEARCH-081 | index_search.cancel | SearchDialog:search.inspect_usage SearchDialog:search.clear_catalog SearchDialog:search.cancel | search:usage_and_purge_owned_staging search:cancelled_index_clear_keeps_unvisited_slots_and_releases_lock |
| Резервный поиск | REQ-SEARCH-090 | - | - | search:unavailable_index_falls_back_only_for_names_and_respects_cancellation |
| Извлечение текста | REQ-SEARCH-052 | - | - | search:stalled_child_is_reaped_on_timeout_and_cancellation search:large_pdf_has_a_page_budget_and_honours_cancellation |
| Внешний провайдер | REQ-SEARCH-073 | - | - | search:cancellation_interrupts_provider_and_rejects_late_ids |
| Создание архива | REQ-ARCV-043 REQ-ARCV-049 REQ-ARCV-050 | model.stop_archive | HicsFileManager:owner.createTar HicsFileManager:owner.createAesZip HicsFileManager:owner.addToArchive HicsFileManager:tarDialog.owner.stopArchive | backend-archive:archive_creation_cancellation_stops_before_open_and_between_blocks backend-archive:changed_second_input_and_cancelled_writer_stop_the_pair backend-archive:zip_add_cancel_preserves_original_and_retries backend-archive:tar_add_cancel_preserves_original_and_retries |
| Состав отчёта после отмены | REQ-OPS-005 | - | - | qt:empty_and_warning_cancelled_uncertain_results_have_explicit_membership |
| Классификация ошибки поиска | REQ-ENG-035 | - | - | search:preserves_io_source_and_distinguishes_cancellation |
| Первый пакет | REQ-VFS-002 | - | - | vfs:first_budget_disarms_after_batch_and_cancel_has_priority vfs:stalled_first_batch_cancels_worker_and_closes_channel |
| Пакетный statx | REQ-VFS-029 | - | - | backend-local:cancel_after_submission_drains_original_and_cancel_completions |
| Подписка на изменения | REQ-VFS-060 REQ-VFS-062 | - | - | backend-local:deletion_cancellation_and_deadline_are_explicit backend-local:zero_budget_suspension_resume_and_cancellation backend-local:directory_stamp_observes_raw_namespace_missing_return_and_paused_cancel |
| Одиночное переименование | REQ-SEL-939 | - | - | backend-local:invalid_cancelled_expired_and_missing_sources_do_not_mutate |
| Создание файла и каталога после публикации | REQ-OPS-080 | - | - | ops:postpublication_replacement_and_failure_need_recovery_cancellation_still_commits |
| Копирование ссылок | REQ-OPS-008 | - | - | backend-local:paused_link_creation_resumes_or_cancels_without_following_any_target ops:copied_symlink_postpublication_faults_stay_pending_late_cancel_and_allowed_warning_commit |
| Перенос атрибутов | REQ-OPS-024 | - | - | backend-local:value_budget_and_cancellation_are_checked_before_allocation backend-local:cancellation_after_mode_change_is_published_not_a_false_rollback backend-local:paused_metadata_resume_cancel_and_changed_source_are_distinct ops:partial_or_changed_metadata_is_pending_and_late_cancel_or_allowed_warning_commits |
| Публикация копии | REQ-OPS-002 REQ-TEST-062 | - | - | backend-local:staged_cancellation_stops_at_each_boundary_without_leaks backend-local:cancellation_before_publication_reclaims_unnamed_inode backend-local:cancellation_after_publication_returns_actual_success ops:explicit_cancel_after_publication_keeps_one_durable_commit |
| Прямая запись | REQ-OPS-947 REQ-OPS-951 | - | - | backend-local:direct_cancellation_reports_visible_prefix_at_each_boundary |
| Передача блоков | REQ-OPS-125 REQ-ASY-042 | - | - | backend-local:cancel_at_10_50_90 backend-local:cancellation_inside_range_sendfile_and_buffered_transfer_stops_before_next_chunk backend-local:cancellation_is_acknowledged_within_one_second_at_every_copy_checkpoint backend-local:blocking_pause_cancellation_acknowledges_within_one_second backend-local:native_pause_before_publication_resumes_cancels_and_revalidates |
| Пакетное копирование | REQ-OPS-021 | - | - | backend-local:private_window_declines_then_honours_cancel backend-local:private_window_stops_without_publishing_changed_or_cancelled_sources backend-local:declined_window_preserves_per_file_progress_and_cancellation |
| Завершение потока | REQ-ASY-042 | - | - | backend-local:cancelled_finish_never_starts_the_verifier backend-local:cancellation_inside_finish_rejects_late_verified_identity |
| Удержание и возврат объекта | REQ-OPS-942 | - | - | backend-local:cancellation_before_claim_leaves_source_and_namespace_intact backend-local:explicit_restore_cancellation_after_claim_retains_data_for_review ops:dropped_restore_awaiter_cancels_but_supervisor_persists_unknown |
| Изолированное чтение | REQ-VFS-107 | - | - | backend-local:cancellation_and_expiry_precede_dispatch backend-local:cancellation_reaps_stalled_reader_before_reuse |
| Поток чтения | REQ-VFS-002 | - | - | backend-local:earlier_deadline_and_cancellation_survive_read_limit vfs:abandoned_read_cancels_child_and_close_revokes_clones |
| Запросы GIO | REQ-NET-003 | - | - | storage:finished_gio_request_wins_late_cancellation |
| Сетевые очереди и счётчики | REQ-NET-024 | - | - | storage:adaptive_windows_are_bounded_and_cancellation_releases_slots storage:scoped_metrics_balance_errors_and_cancellation |
| Допуск запроса | REQ-VFS-002 | - | - | backend-local:cancellation_and_expiry_precede_every_local_request vfs:parent_cancel_and_deadline_bound_an_uncooperative_backend ops:capacity_and_precancel_prevent_mutation_before_begin |
| Очередь мутаций | REQ-ASY-011 REQ-ASY-014 | - | - | backend-local:cancellation_while_waiting_for_mutation_slot_never_runs_operation backend-local:cancellation_after_commit_does_not_hide_success vfs:queued_edits_observe_dispatch_time_and_skip_cancelled_children vfs:queued_blocking_request_cannot_mutate_after_parent_cancellation |
| Возобновление | REQ-OPS-125 | - | - | vfs:acknowledgement_resume_and_cancellation_are_distinct vfs:cancellation_wins_over_simultaneous_resume_and_timeout |
| Повторная отмена и ресурсы | REQ-ASY-012 REQ-ASY-014 | - | - | backend-local:double_cancel_drops_late_value_after_worker_finishes_once vfs:repeated_ten_thousand_task_cancellation_has_stable_resident_memory |
| Результат VFS | REQ-VFS-103 | - | - | vfs:cancel_maps_to_cancelled |
| Чтение CLI | REQ-ASY-014 | - | - | cli:cancelled_read_returns_before_blocking_worker_finishes |
| Владение запросом API | REQ-API-015 | - | - | api:dropping_live_handles_cancels_only_their_own_scope |
| Подключение и повтор | REQ-NET-003 REQ-NET-016 | storage.cancel | StorageDialog:service.cancel | scripts/storage_fixture.py scripts/test-gvfs-deadline.sh storage:leave_ftp_while_waiting_for_greeting storage:leave_stalled_connections |
| Сетевые чтение и запись | REQ-NET-003 REQ-NET-024 | - | - | crates/hics-fm-storage/examples/sftp_acceptance.rs storage:leave_ftp_during_list_closes_both_channels |
| Зависший hard mount | REQ-NET-039 | - | - | scripts/test-mounted-network.sh crates/hics-fm-storage/examples/mount_acceptance.rs crates/hics-fm-backend-local/examples/nfs_copy.rs |
| MTP | REQ-NET-164 REQ-NET-059 | - | - | scripts/test-mounted-network.sh crates/hics-fm-storage/examples/mount_acceptance.rs |
| Многокомпонентная загрузка | REQ-NET-068 REQ-NET-003 | - | - | qa/cancel-routes/run.py crates/hics-fm-storage/examples/cancel_routes.rs scripts/s3_fixture.py |
| Просмотр архива | REQ-ARCV-004 | - | - | backend-archive:cancelled_archive_browse_stops_before_open_list_and_decode |
| FUSE | REQ-ARCV-059 | - | - | qa/archive-mount/run.py qa/listing-cancel/run.sh |
| Завершение runtime | REQ-INT-102 REQ-ARC-006 | - | - | app:paused_runtime_limits_blocked_worker_shutdown_to_remaining_budget |

## Сверка и границы инвентаризации на момент второй волны

На базе 6ba26942 таблица содержит 92 строки. Это операции, этапы, условия
завершения и проверки результата, а не 92 пользовательские команды.
Субагент отдельно сверил восстановление, права, ACL, пакетное переименование,
«Недавние» и авторизацию. Ведущий сопоставил остальные пути и проверил ссылки.
Привязки к старым met используются только для поиска первичного контракта.

Из hics-files без сборки и стенда:

```bash
python3 -B scripts/check-cancellation-routes.py
python3 -B scripts/check-cancellation-routes.py --gaps --details
python3 -B scripts/test-cancellation-routes.py
python3 -B scripts/test-cancellation-contract.py
python3 -B scripts/acceptance.py --plan
git diff --check
```

Первая команда вернула 0. Статически сверены 55 признаков занятости и команд
моста, вызовы в указанных QML, существование ID в реестре и исходных таблицах,
файлы проб и имена тестов. При добавлении распознаваемого теста с cancel в имени
в src или tests пакетов hics-fm-* нужна строка инвентаризации. Для четырёх
индикаторов проверяется интервал именно в Timer с соответствующим флагом.
Изменение сигнатуры, потерянная привязка или неизвестный ID дают код 1.
Оба набора Python-тестов прошли по четыре теста. План не содержит новых met.

Вторая команда вернула ожидаемый код 2. Для 24 строк нет отдельной привязки
к пробе. Это открытые вопросы, отсутствие теста во всём проекте этим не доказано.
Отдельно сравнивается обязательный минимум plan с пустым списком критериев.
В нём нет прямого совпадения для 119 из 150 ссылок ENG и 10 из 12 скриптов UX.
Это не число недостающих обязательных тестов. Для ENG сопоставляются пакет и
короткое имя теста либо известная стадия скрипта. Для UX рассматриваются
только скрипты, включая вспомогательные неграфические. GUI-наборы и косвенный
запуск внутри других сценариев не раскрываются. Планировать все эти пробы
по обоим ID не требуется. Отдельная строгая проверка текущей матрицы UX-003
останавливается на критерии 1: для кнопки и Escape указан script:trash-cancel,
но отсутствует gui-сценарий в самом критерии. Привязка gui:TRASH в общем
минимуме этого не исправляет. Коррекция матрицы остаётся у интегратора.

Сканирование по объявлениям не раскрывает макросы, условную компиляцию,
произвольно названные фоновые задачи и реальную достижимость кнопок.
Совпадающие имена в одном пакете учитываются один раз, включая тесты
create_file и mkdir_checked. Проверки классификации ошибок и состава отчёта
не останавливают работу. Для миниатюр действуют разные условия отмены очереди
и уже работающего генератора. Для сети перечисление не доказывает отмену
записи, авторизации или аппаратного MTP. Для REQ-ASY-010 отдельно нужны
замеры интервала проверок токена. По коду таймера нельзя подтвердить время кадра.

## Адресные прогоны интегратору

При наличии свежего приложения и штатного окружения дополнительно к первой волне:

```bash
export TMPDIR=/var/tmp/dpfm/tmp CARGO_TARGET_DIR=/var/tmp/dpfm/target-base CARGO_INCREMENTAL=0
app="$CARGO_TARGET_DIR/debug/hics-fm-app"
out="/var/tmp/dpfm/fast29-$(date +%s%N)"
bash qa/restore-progress/run.sh "$app" "$out-restore"
bash qa/permissions-progress/run.sh "$app" "$out-permissions"
cargo test --locked --offline -p hics-fm-qt --lib trash_model::tests::restore_cancelled_before_lookup_skips_both_destinations -- --exact
cargo test --locked --offline -p hics-fm-ops --test permissions reject_replaced_name_link_changed_bits_cancel_and_full_journal -- --exact
cargo test --locked --offline -p hics-fm-backend-local --test metadata size_walk_cancels_and_never_counts_a_link_target -- --exact
```

Восстановление требует bwrap. Проба сверяет исходные данные и .trashinfo после
кнопки и Escape. Проба прав отдельно проверяет mode, acl и acl-escape после
состоявшейся записи. Оба сценария проверяют видимые состояния, не точную
границу первого кадра. Для polkit нужен подготовленный штатный стенд
scripts/test-ownership-guest.sh с KVM, Btrfs и отдельным HICS_OWNERSHIP_BUILD.
На нём scripts/ownership-guest/verify.py сопоставляет CancelCheckAuthorization
с идентификатором запроса. Для монтирования udisks2 нужна самостоятельная
проверка. В этой волне Rust, GUI, KVM и сетевые сценарии не запускались.

## Сверка для общей ревизии 29.12.2026

Срез от 3f7640ae до 8399901b. Первая и вторая волны выше сохраняют свои
исходные результаты. Новые критерии и команды интегратору вынесены в
[проект допуска](fast29-cancel-admission.md). Оба ID остаются partial.
Реестр и результаты общей приёмки не менялись.

| Ревизия | Что проверяет изменение | Граница |
|---|---|---|
| 93bb0d26 | Отмена поставщика Nautilus через GIO, ожидание порциями до 20 мс в пределах общего срока, проверка перед добавлением результатов. Выделение по шаблону до компиляции и между URI. | Тест посредника использует каналы, без реального D-Bus. |
| 93bb0d26 | Ручной отложенный F5 сохраняет возможность отмены. Отдельная загрузка корзины отменяется вместе с панелью. | Обязательная сверка после операции завершается. Отмена не означает отката. |
| 93bb0d26 | Обычная и кешированная страницы, фильтрация строк, вывод отчёта через ограниченный буфер и проверка до persist. | Совершённая публикация доставляется независимо от поздней остановки. |
| 5070e632 | Дочерний токен определения MIME, независимость остальных чтений. Проверка закреплённых источников DnD, остановка перед открытием и между блоками TAR и ZIP. | Одиночный системный вызов не прерывается принудительно. |
| a7e872cc | Возврат отчёта проверяет токен до открытия и между чтениями по 64 КиБ, при проверке источников, результатов и шагов, при индексации строк и сборке ошибок. | В диалоге изменён только элемент возврата отчёта. Закрытие, повтор и начало копирования защищены от старой доставки. Код журнала не менялся. |
| 0de3fa81 | Общая проверка томов перед сравнением конфликтов и созданием ссылок. Проверки при импорте строк GTK, событий XBEL, правке закладок и перед публикацией. | После публикации перечитывается фактический снимок. Фоновый наблюдатель имеет отдельный срок жизни. |
| 981c5697 | Настройки и пресеты проверяются до и после захвата блокировки, чтения и перед записью. Прежний таймаут мог сообщить об ошибке до позднего rename. | При записи ждём итога. Для начального чтения остаётся прежний таймаут. Клавиатурный маршрут не изменялся. |
| e7c00ad7 | Контекст просмотра архива передаётся во вложенные индексы, выбор кодировки, сбор строк и декодирование участника. | Прямой доступ, без проверки монтирования FUSE. |
| e48885ff | Проверка отмены отката до получения движка и после ожидания. Добавлены отменяемые функции библиотеки поиска. | Тест отката проверяет состояние модели до мутации. Отдельный тест движка проверяет отмену отката копии. Три функции поиска ещё требуют подключения в Qt. |
| 5bfbedeb | Шесть сообщений REQ-TEST-006, контроль оставшихся каталогов через read_dir с распространением ошибки. | В этой ветке замечаний ambiguous_absence не было. |
| 8399901b | Проверка ссылок в проекте критериев, отдельное обнаружение пропущенных вызовов Qt и GUI-проба удержанного чтения отчёта. | Исполняемые проверки требуют сборки на интеграционной ревизии. |

### Лёгкие проверки

Из hics-files с TMPDIR=/var/tmp/dpfm/tmp, CARGO_TARGET_DIR=/var/tmp/dpfm/target-base,
CARGO_INCREMENTAL=0 выполнены следующие команды.

```bash
python3 -B scripts/check-cancellation-routes.py
python3 -B scripts/check-cancellation-routes.py --gaps --details
python3 -B scripts/test-cancellation-routes.py
python3 -B scripts/test-cancellation-contract.py
python3 -B scripts/acceptance.py --plan
python3 -B -c 'import sys,runpy;sys.path.insert(0,"scripts");g=runpy.run_path("scripts/check-test-suite.py");print(*g["check_assertion_messages"](),sep="\n")'
git diff --check 3f7640ae..HEAD
git diff --cached --check
```

- Инвентаризация прошла. В 95 строках учитываются также этапы и проверки
  результата. Восемь строк без отдельной пробы. Строгий запуск вернул 2.
  У 143 из 174 привязок ENG и 12 из 14 сценариев UX нет прямого совпадения
  с обязательным минимумом плана. Это сравнение имён, а не число упавших тестов.
- Проверки инвентаризации 6/6, контракта отмены 4/4. Проверены отрицательные
  случаи отсутствующей функции, подмены таймера, пропавшего вызова и неверной
  ссылки в будущем критерии. Существование Rust-теста проверяется по имени
  в пакете. Точный модуль и исполнение устанавливаются только Cargo.
- План общей приёмки не содержит новых заявок met. Строгий разбор
  REQ-UX-003 сейчас останавливается на историческом критерии 1 с сообщением
  «GUI evidence needs a product scenario». В критерии 3 аналогичный пробел.
  Исторические результаты не переоформлены как новые GUI-прогоны.
- После исправления замечаний check_assertion_messages вернул пустой список и
  0 bare assertions. Обе проверки diff прошли. Штатный hook всех коммитов
  прошёл без обхода. Замечания форматирования исправлены перед повторной
  попыткой. Сохранилось предупреждение о старой ссылке REQ-OPS-130.
- Проверен синтаксис встроенного Python подготовки отчёта через ast.parse.
  Компиляция, исполнение Rust, C++ и GUI, нагрузка, KVM, монтирование, сетевые
  испытания и полный check-test-suite не выполнялись по разделению работ.
  Наличие или отсутствие оборудования на стенде этим не устанавливается.

## Дельта после c2f00f9c. Проверки восьми маршрутов

В 0e899a41 привязаны все восемь строк. Реальные вызовы и контрольные
точки заданы в scripts/check-cancellation-routes.py, ROUTE_STEPS. Подключены
также внешние Rust-тесты из tests, явно объявленные через path в модулях
пакета. Ниже указаны ожидаемые наблюдения, а не результаты их запуска.
Полные команды и зависимости приведены в fast29-cancel-admission.md,
раздел «Дополнение к той же заявке для восьми маршрутов».

| Первичные ID | Проба и ожидаемая граница |
|---|---|
| REQ-OPS-942 | qa/report-cancel/run.sh в режиме review. Удержать ответ чтения, закрыть окно, отпустить ответ. Не опубликовать строки старого запроса. При повторном открытии увидеть ожидаемый OpId, содержимое файла не изменяется. |
| REQ-SRC-022, REQ-INT-040 | qa/cancel-routes/run.py udisks. Частная шина, один незавершённый Mount. GIO должен вернуть Cancelled и снова перечислить тот же том. Не проверяет настоящую авторизацию polkit или откат уже применённого монтирования. |
| REQ-NET-003, REQ-NET-016 | storage_fixture.py под давлением очереди, test-gvfs-deadline.sh с отменой, тайм-аутом и успешным повтором, три точных теста network-acceptance для остановки ожидания и закрытия FTP-каналов. Требуются три выполненных теста и подтверждение освобождения обоих отправителей GVfs. |
| REQ-NET-003, REQ-NET-024 | sftp_acceptance.rs, задержка READDIR, остановка загрузки и отправки, закрытие соединения и удаление промежуточного объекта. Не использовать вариант раннего выхода в GUI. |
| REQ-NET-039 | test-mounted-network.sh, NFS 4.2 hard, остановка rpc.nfsd. Проверить cancel менее 2 с, timeout не раньше 30 с и строго раньше 33 с, возврат слотов, сбор дочерних процессов и live без перемонтирования. |
| REQ-NET-164, REQ-NET-059 | mount_acceptance.rs в гостевой системе. После первого МиБ из 96 отменить перенос, проверить отсутствие промежуточного файла и повторное открытие. В boot.log требуется MTP cancel with unpublished stage and reopen. |
| REQ-NET-068 | qa/cancel-routes/run.py multipart. Частный TLS-узел подтверждает первую часть и удерживает ответ второй. При отмене future проверить ровно один DELETE исходного UploadId, отсутствие завершения загрузки и неизменный локальный источник. Это не испытание MinIO. |
| REQ-ARCV-059 | qa/archive-mount/run.py проверяет штатное снятие, отдельную сессию и очистку после сбоя. qa/listing-cancel/run.sh с fuse проверяет остановку зависшего readdir. Отмена во время Archive::open в archive_mount.rs этими пробами не подтверждается. |

По сообщению интегратора, на общей сборке 305 в запуске 309 режимы
button и Escape для отчёта прошли, измерение 9 мс. В запуске 311 режим
review остановился на stage=4 gate=0 с «closed review published late journal
rows». Локально эти запуски не повторялись. В eff5bac9 закрытие окна
через aboutToHide отменяет токен чтения и освобождает busy. После чтения
проверяется отмена перед разбором и запросом истории. Обе очереди доставки
проверяют исходный токен до изменения модели. Запущенные acknowledge,
restore и purge сохраняют результат. Уже начатый системный вызов не
прерывается. Журнал и код интеграционной пробы не менялись при исправлении.

Команда повторной проверки после пересборки интегратором с его подготовкой
размера окна и ожиданием exposed в свежем каталоге

```bash
bash qa/report-cancel/run.sh "$app" "$out/review-fixed" review
```

По сообщению интегратора три вызова поиска исправлены в main. В этой ветке
они не менялись. Диагностика локального снимка не описывает состояние main.

## REQ-UX-003. Кадры и отдельный проект критериев

В fast29-cancel-admission.md подготовлены замены 1 и 3 с продуктовыми
сценариями TRASH и VIEWS. Для чтения, F5 и очистки корзины пробы записывают
монотонное время готовности действия и обмена кадра Qt. Проверка
qa/cancel-routes/ux.py сопоставляет SHA-256 приложения, кадры двух локалей
и восемь ручных сценариев отмены. Граница 200000000 нс включительно.
Отдельно проверять фактическое нажатие, состояние после снятия задержки,
тайм-аут FUSE и повтор. Прежние PASS в реестре и матрице не переоформлялись.

Локальные проверки из hics-files

```bash
python3 -B scripts/test-cancellation-routes.py
python3 -B scripts/test-cancellation-contract.py
python3 -B scripts/check-cancellation-routes.py
python3 -B scripts/check-cancellation-routes.py --gaps
python3 -B -c 'import sys,runpy;sys.path.insert(0,"scripts");g=runpy.run_path("scripts/check-test-suite.py");print(*g["check_assertion_messages"](),sep="\n")'
git diff --check
git diff --check c2f00f9c..HEAD
```

Прошли 9 тестов маршрутов, включая чтение предложенных критериев и
отрицательные проверки времени, и 4 теста контракта. Ноль bare assertions.
Синтаксис встроенного Python подготовки review проверен через ast.parse.
Обычный режим нашёл 95 маршрутов, 0 без привязки. Строгий --gaps возвращает
2. В этом снимке остаются три вызова поиска, отсутствие прямого совпадения
обязательных этапов для 157 из 188 привязок ENG и 18 из 20 UX, а также
историческая строка UX 1 без product scenario. Подсчёт прямых совпадений
не измеряет число выполненных сценариев. Локально не запускались Cargo
build/test, приложение, серверы, монтирование, KVM, нагрузка и полная приёмка.
Статус met не присваивался.

## Первый кадр списка. Дельта после 54f44136

REQ-UX-003. Исходные логи общей сборки
`/var/tmp/dpfm/integrate-b4a0255c/ux323/*cancel/*/probe.log` содержат
первый кадр чтения 209716806 и 219917472 нс, F5 202030963 и 201199369 нс,
FUSE 260916109, 240650332 и 259175278 нс (режимы 1, 2, 5). Все семь
выходят за 200 мс несмотря на успешную последующую отмену или тайм-аут.
Для корзины зарегистрированы 166162204 и 164358982 нс. Нижняя граница
175 мс относится только к списку. Новый разбор журналов отклонил все семь
просроченных кадров. Это проверка прошлых логов, новых измерений нет.

Вместо задержки от listingActive одноразовый Qt::PreciseTimer отдельной модели
начинается при запросе. При разрешении каталога учитывается уже затраченное
монотонное время от activateUri. Повторный запуск отложенного чтения сохраняет
его срок. При F5 отсчёт начинается до допуска чтения. Отрисовке оставлены
25 мс. Показ зависит от того же владельца и активности операции. Завершение
и отмена прекращают таймер. Поисковый индикатор не менялся.

Локально прошли 11 тестов scripts/test-cancellation-routes.py, обычный режим
scripts/check-cancellation-routes.py и git diff --check. В том числе отклонены
174999999 нс, 200000001 нс и потеря времени разрешения. Для общей сборки
нужны свежие каталоги и те же сценарии без ослабления smoke.

```bash
bash qa/listing-cancel/run.sh "$app" "$out/listing-cancel"
bash qa/listing-cancel/run.sh "$app" "$out/mounted-cancel" fuse
python3 -B qa/cancel-routes/ux.py --listing-log "$out/mounted-cancel/5/probe.log"
```

Требуется во всех семи режимах 175000000 ≤ ready_ns ≤ frame_ns ≤ 200000000,
по одной паре меток и успешный исход каждого сценария с отложенным ответом.
Оба run.sh теперь сверяют это непосредственно в каждом режиме. Для отчёта
по сообщению ведущего пройдены интеграционные запуски 320 и 321 после
его правок и 322 для review. Это не итоговая приёмка двух требований.

### Владелец таймера F5 после c734a253

REQ-ENG-065 и REQ-UX-003. Сигнал manualRefreshActiveChanged может
синхронно открыть другой каталог, изменив generation при прежнем
refresh_serial. После каждого сигнала отмены проверяются оба значения
перед остановкой таймера, снятием refreshing и запуском следующего запроса.
Ранее при объединении отложенного F5 с watcher таймер запускался до решения
о допуске, а завершение обязательного чтения не очищало скрытый флаг.
Теперь Pending::Manual хранит только время первого F5. Таймер заводится
после допуска с учётом уже прошедшего времени только у отменяемого чтения.
Обязательный запрос получает прежнюю защиту от отмены и не создаёт таймер.

Проверены 11 тестов scripts/test-cancellation-routes.py, ноль bare assertions,
git diff --check. Для интегратора после сборки нужны две точные Rust-пробы
и свежие режимы обычного и смонтированного чтения, приведённые выше.

```bash
cargo test --locked --offline -p hics-fm-qt --lib -- --exact model::refresh::tests::deferred_refresh_preserves_manual_cancel_until_required_work_arrives model::refresh::tests::navigation_revokes_the_previous_refresh_timer_even_with_the_same_serial
```

Требуются два выполненных теста без пропусков. Тесты проверяют состояние
владельца и решение о допуске. Они не воспроизводят синхронное событие Qt
на реальном окне. Локально Rust и GUI не запускались.

## Проект обязательных проверок после 4e9d9fd1

REQ-ENG-065 и REQ-UX-003. Подготовлены fast29-cancel-acceptance.patch,
scripts/cancel_admission.py, scripts/test-cancel-admission.py и запуск двух
частных узлов через qa/cancel-routes/peers.py. В qa/cancel-routes/ux.py
добавлен обязательный девятый журнал mounted-cancel/5 и вариант проверки
дополнительной локали для общей приёмки. Порядок включения, исключения
и условия стенда указаны в fast29-cancel-admission.md. Центральные скрипты
и реестр в этой ветке не редактировались.

```bash
git apply --check --verbose docs/implementation/audits/fast29-cancel-acceptance.patch
python3 -B scripts/test-cancel-admission.py
python3 -B scripts/test-cancellation-routes.py
python3 -B scripts/test-cancellation-contract.py
git diff --check
```

Проверена применимость к обеим центральным точкам входа этой ветки.
Прошли 8 тестов проекта, 11 маршрутов и 4 контракта, а также
check_assertion_messages без замечаний. В памяти проверены планы с
предлагаемыми вставками, без записи в рабочие файлы. Все команды и сценарии
в этих двух планах разрешились. Статическая сверка инвентаризации охватывает
164 уникальные пары пакет/имя теста и 24 пути. Отсутствующий маркер,
двойная запись, SKIPPED при успешном libtest и просроченный кадр отклоняются
в проверках синтетических журналов. Они не являются данными о поведении
продукта. --integrated и фактические запуски не выполнялись, поскольку
патч не включён в центральную приёмку, клиент переехал только на интеграции,
а тяжёлые проверки закреплены за её владельцем.
