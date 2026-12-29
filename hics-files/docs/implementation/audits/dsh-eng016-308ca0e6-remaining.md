# REQ-ENG-016: остаток вне восьми крейтов DSH

Измерено на локальном main `ebc09130` (рабочее дерево, включая незакоммиченные правки Codex в `hics-fm-backend-local`), анализатор `/var/tmp/dpfm/target-base/debug/rust-order`.

- всего по workspace: `files=572 classified=6930 skipped=489 affected=226 inversions=517`
- восемь крейтов DSH: `178` обратных переходов (исправлены кандидатом `eng016-order-01`)
- остаток для Codex: `339` обратных переходов в `149` файлах

Повторное измерение (из `hics-files`): штатный
`python3 -B scripts/check-rust-order.py` (собирает `qa/rust-contracts`) либо
готовый бинарник на чтение:

```sh
/var/tmp/dpfm/target-base/debug/rust-order report \
  $(cat /var/tmp/dpfm/dsh-eng016/main-now-files.txt)
```

Список файлов — это все `.rs` участников `[workspace.members]` из `Cargo.toml`
(без `target`), собранные в отсортированном порядке.

| Файл | Переходов |
|---|---|
| `crates/hics-fm-backend-local/src/ancestry.rs` | 1 |
| `crates/hics-fm-backend-local/src/batch_access.rs` | 1 |
| `crates/hics-fm-backend-local/src/capabilities.rs` | 1 |
| `crates/hics-fm-backend-local/src/copy.rs` | 3 |
| `crates/hics-fm-backend-local/src/copy/admission.rs` | 1 |
| `crates/hics-fm-backend-local/src/copy/execute.rs` | 1 |
| `crates/hics-fm-backend-local/src/copy/nfs_stage.rs` | 1 |
| `crates/hics-fm-backend-local/src/copy_metadata.rs` | 3 |
| `crates/hics-fm-backend-local/src/copy_stream.rs` | 1 |
| `crates/hics-fm-backend-local/src/handle.rs` | 2 |
| `crates/hics-fm-backend-local/src/lib.rs` | 3 |
| `crates/hics-fm-backend-local/src/listing.rs` | 1 |
| `crates/hics-fm-backend-local/src/listing_volume.rs` | 1 |
| `crates/hics-fm-backend-local/src/metadata.rs` | 1 |
| `crates/hics-fm-backend-local/src/metadata/flight.rs` | 1 |
| `crates/hics-fm-backend-local/src/mime.rs` | 3 |
| `crates/hics-fm-backend-local/src/mime/source.rs` | 1 |
| `crates/hics-fm-backend-local/src/mkdir.rs` | 1 |
| `crates/hics-fm-backend-local/src/mounted_read/access.rs` | 3 |
| `crates/hics-fm-backend-local/src/mounted_read/links.rs` | 2 |
| `crates/hics-fm-backend-local/src/mounted_read/stat_wire.rs` | 1 |
| `crates/hics-fm-backend-local/src/mounted_read/transfer.rs` | 1 |
| `crates/hics-fm-backend-local/src/mounted_read/transfer/wire.rs` | 1 |
| `crates/hics-fm-backend-local/src/move_entry.rs` | 1 |
| `crates/hics-fm-backend-local/src/namespace.rs` | 4 |
| `crates/hics-fm-backend-local/src/poll.rs` | 2 |
| `crates/hics-fm-backend-local/src/prepare.rs` | 1 |
| `crates/hics-fm-backend-local/src/rename.rs` | 1 |
| `crates/hics-fm-backend-local/src/retirement.rs` | 4 |
| `crates/hics-fm-backend-local/src/space.rs` | 1 |
| `crates/hics-fm-backend-local/src/sys/fiemap.rs` | 1 |
| `crates/hics-fm-backend-local/src/sys/launch.rs` | 1 |
| `crates/hics-fm-backend-local/src/sys/linux.rs` | 2 |
| `crates/hics-fm-backend-local/src/sys/native.rs` | 1 |
| `crates/hics-fm-backend-local/src/sys/removal.rs` | 2 |
| `crates/hics-fm-backend-local/src/sys/stat_batch.rs` | 3 |
| `crates/hics-fm-backend-local/src/thumbnail_io.rs` | 1 |
| `crates/hics-fm-backend-local/src/thumbnail_runtime.rs` | 2 |
| `crates/hics-fm-backend-local/src/thumbnails.rs` | 7 |
| `crates/hics-fm-backend-local/src/trash.rs` | 9 |
| `crates/hics-fm-backend-local/src/trash/location.rs` | 2 |
| `crates/hics-fm-backend-local/src/trash/tree.rs` | 1 |
| `crates/hics-fm-backend-local/src/volume.rs` | 2 |
| `crates/hics-fm-backend-local/src/watch.rs` | 5 |
| `crates/hics-fm-backend-local/src/watch/recursive.rs` | 6 |
| `crates/hics-fm-backend-local/tests/copy_window.rs` | 1 |
| `crates/hics-fm-backend-local/tests/inspection_capabilities.rs` | 2 |
| `crates/hics-fm-backend-local/tests/listing_metrics.rs` | 2 |
| `crates/hics-fm-backend-local/tests/recursive_watch.rs` | 1 |
| `crates/hics-fm-backend-local/tests/trash_safety.rs` | 2 |
| `crates/hics-fm-ops/src/batch_entry.rs` | 1 |
| `crates/hics-fm-ops/src/copy_policy.rs` | 1 |
| `crates/hics-fm-ops/src/engine.rs` | 1 |
| `crates/hics-fm-ops/src/engine/batch.rs` | 2 |
| `crates/hics-fm-ops/src/engine/copy_batch_undo.rs` | 1 |
| `crates/hics-fm-ops/src/engine/copy_metadata.rs` | 1 |
| `crates/hics-fm-ops/src/engine/extraction_undo.rs` | 5 |
| `crates/hics-fm-ops/src/engine/group_move.rs` | 2 |
| `crates/hics-fm-ops/src/engine/move_undo.rs` | 2 |
| `crates/hics-fm-ops/src/journal.rs` | 8 |
| `crates/hics-fm-ops/src/metadata_edit.rs` | 1 |
| `crates/hics-fm-ops/src/recovery.rs` | 3 |
| `crates/hics-fm-ops/src/retirement.rs` | 5 |
| `crates/hics-fm-ops/src/retirement/retained.rs` | 1 |
| `crates/hics-fm-ops/src/tree_plan.rs` | 2 |
| `crates/hics-fm-ops/tests/batch_rename.rs` | 2 |
| `crates/hics-fm-ops/tests/copy.rs` | 1 |
| `crates/hics-fm-ops/tests/create_file.rs` | 1 |
| `crates/hics-fm-ops/tests/directory_metadata.rs` | 1 |
| `crates/hics-fm-ops/tests/engine.rs` | 2 |
| `crates/hics-fm-ops/tests/hardlink.rs` | 1 |
| `crates/hics-fm-ops/tests/mkdir_checked.rs` | 1 |
| `crates/hics-fm-ops/tests/permissions.rs` | 1 |
| `crates/hics-fm-ops/tests/rename_guard.rs` | 1 |
| `crates/hics-fm-ops/tests/startup_orphans.rs` | 1 |
| `crates/hics-fm-ops/tests/symlink_copy.rs` | 1 |
| `crates/hics-fm-ops/tests/tree_plan.rs` | 1 |
| `crates/hics-fm-qt/src/activation.rs` | 1 |
| `crates/hics-fm-qt/src/activation/desktop.rs` | 4 |
| `crates/hics-fm-qt/src/bookmarks.rs` | 1 |
| `crates/hics-fm-qt/src/clipboard.rs` | 1 |
| `crates/hics-fm-qt/src/copy_batch.rs` | 1 |
| `crates/hics-fm-qt/src/copy_conflicts.rs` | 1 |
| `crates/hics-fm-qt/src/copy_controller.rs` | 1 |
| `crates/hics-fm-qt/src/copy_job.rs` | 4 |
| `crates/hics-fm-qt/src/copy_window.rs` | 1 |
| `crates/hics-fm-qt/src/detail_columns.rs` | 1 |
| `crates/hics-fm-qt/src/file_manager.rs` | 2 |
| `crates/hics-fm-qt/src/host_runtime.rs` | 2 |
| `crates/hics-fm-qt/src/important_places_watch.rs` | 2 |
| `crates/hics-fm-qt/src/index_search.rs` | 1 |
| `crates/hics-fm-qt/src/lib.rs` | 2 |
| `crates/hics-fm-qt/src/model.rs` | 10 |
| `crates/hics-fm-qt/src/model/extraction.rs` | 1 |
| `crates/hics-fm-qt/src/model/navigation.rs` | 2 |
| `crates/hics-fm-qt/src/model/ordering.rs` | 3 |
| `crates/hics-fm-qt/src/model/templates.rs` | 3 |
| `crates/hics-fm-qt/src/model/view_provider.rs` | 1 |
| `crates/hics-fm-qt/src/mount_signals.rs` | 2 |
| `crates/hics-fm-qt/src/operations.rs` | 3 |
| `crates/hics-fm-qt/src/paste_job.rs` | 1 |
| `crates/hics-fm-qt/src/places.rs` | 2 |
| `crates/hics-fm-qt/src/pools.rs` | 1 |
| `crates/hics-fm-qt/src/preferences.rs` | 13 |
| `crates/hics-fm-qt/src/preferences/keyboard.rs` | 1 |
| `crates/hics-fm-qt/src/preferences/persistence.rs` | 1 |
| `crates/hics-fm-qt/src/preview.rs` | 8 |
| `crates/hics-fm-qt/src/preview_inspector.rs` | 1 |
| `crates/hics-fm-qt/src/preview_transport.rs` | 1 |
| `crates/hics-fm-qt/src/properties.rs` | 2 |
| `crates/hics-fm-qt/src/properties_registry.rs` | 1 |
| `crates/hics-fm-qt/src/qt_profile.rs` | 1 |
| `crates/hics-fm-qt/src/refresh.rs` | 1 |
| `crates/hics-fm-qt/src/report_store.rs` | 1 |
| `crates/hics-fm-qt/src/row.rs` | 3 |
| `crates/hics-fm-qt/src/row/grouping.rs` | 2 |
| `crates/hics-fm-qt/src/storage.rs` | 1 |
| `crates/hics-fm-qt/src/thumbnail_jobs.rs` | 3 |
| `crates/hics-fm-qt/src/thumbnail_runtime.rs` | 3 |
| `crates/hics-fm-qt/src/thumbnail_schedule.rs` | 3 |
| `crates/hics-fm-qt/src/transfer_estimate.rs` | 1 |
| `crates/hics-fm-qt/src/trash_model.rs` | 3 |
| `crates/hics-fm-qt/src/view_store.rs` | 12 |
| `crates/hics-fm-qt/src/view_store/document.rs` | 2 |
| `crates/hics-fm-qt/src/view_store/pinned.rs` | 2 |
| `crates/hics-fm-qt/src/watch_admission.rs` | 1 |
| `crates/hics-fm-vfs/src/blocking.rs` | 1 |
| `crates/hics-fm-vfs/src/child_guard.rs` | 1 |
| `crates/hics-fm-vfs/src/copy.rs` | 6 |
| `crates/hics-fm-vfs/src/directory_metadata.rs` | 1 |
| `crates/hics-fm-vfs/src/lib.rs` | 12 |
| `crates/hics-fm-vfs/src/metadata.rs` | 1 |
| `crates/hics-fm-vfs/src/mounts.rs` | 15 |
| `crates/hics-fm-vfs/src/mounts/lease.rs` | 2 |
| `crates/hics-fm-vfs/src/mounts/priority.rs` | 3 |
| `crates/hics-fm-vfs/src/pause.rs` | 2 |
| `crates/hics-fm-vfs/src/registry.rs` | 1 |
| `crates/hics-fm-vfs/src/resolution.rs` | 1 |
| `crates/hics-fm-vfs/src/spawner.rs` | 1 |
| `crates/hics-fm-vfs/src/symlink_copy.rs` | 1 |
| `crates/hics-fm-vfs/src/telemetry.rs` | 5 |
| `crates/hics-fm-vfs/src/tests.rs` | 1 |
| `crates/hics-fm-vfs/src/view_cache.rs` | 4 |
| `crates/hics-fm-vfs/src/watch.rs` | 1 |
| `crates/hics-fm-vfs/tests/drop_ownership.rs` | 1 |
| `crates/hics-fm-vfs/tests/stream_deadlines.rs` | 1 |
| `crates/hics-fm-vfs/tests/support/fake_vfs.rs` | 3 |
| `crates/hics-fm-vfs/tests/support/scheduler.rs` | 1 |
| `crates/hics-fm-vfs/tests/task_lifetime.rs` | 1 |
