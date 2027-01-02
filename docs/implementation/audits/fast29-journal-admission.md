# REQ-PERF-172 · Матрица и проект записи для интегратора

Открыт один назначенный ID. Ветка feat/fast29-journal основана на 3f7640ae.
[Матрица](criteria/REQ-PERF-172.json) сохраняет 18 ранее полученных PASS, один FAIL
и два NOT RUN. Это не протокол интеграционной ревизии. Внешний блокер —
отсутствие замера нового release на выделенном эталоне. Исторический результат
b23b79e3 составляет 1489 мс и 87 вызовов fsync по пути undo.jsonl. Он превышал
бюджет. Новые 34 вызова рассчитаны по алгоритму, их ещё предстоит измерить.

## Граница приёмки

- Исходная строка [ТЗ](../../spec/01-competitive-analysis.md#L1144) требует
  5000 × 4096 байт через UI с прогрессом за ≤250 мс. По §5.4 и §5.7
  [файловых операций](../../spec/07-file-operations.md) проверяется F5 normal
  со staging и общей отменой. Время одного VFS и время до появления окна
  прогресса не заменяют время завершения.
- По [§3, §4 и §6](../../spec/19-performance.md) нужны выделенный стенд,
  тёплый кэш, Ryzen 5 5600, RTX 3080 10 ГиБ, 32 ГиБ DDR4-2666 в двух каналах,
  NVMe с ext4 и btrfs, ядро 6.18, Qt 6.9, Hyprland 0.56.2, Wayland с explicit
  sync, OpenGL, режимы 1920×1080 и 2560×1440 при 60 Гц и масштабы 1.25 и 1.5.
  Приложить данные стенда, подтверждение активного GPU, режима вывода,
  explicit sync и настроек драйвера. Выбор OpenGL сам по себе не исключает
  программный драйвер. Наличие сокета Wayland не доказывает соответствие.
- В разрешённом дереве uname -r показал 7.3.8-1-cachyos, pkg-config
  --modversion Qt6Quick показал 6.12.1, findmnt -n -o FSTYPE -T . показал
  btrfs. Версии расходятся с эталонными. Этот результат не устанавливает,
  доступен ли интегратору другой стенд. В параллельной ветке запрещены
  сборки, GUI и нагрузка. Метрик текущей сборки здесь нет.

## Единая заявка

Работать из hics-files на чистой интеграционной ревизии. Зависимости Rust
берутся по Cargo.lock из подготовленного кэша Cargo, системные пакеты —
по packaging/arch/PKGBUILD и README.md. Нужны заголовки private той же
версии Qt, Qt Linguist, g++, pkg-config, Qt6Quick, Qt6Test, Qt6DBus, Qt Wayland,
Python ≥3.11, qmake6, findmnt, lsblk, dbus-run-session, strace и hyprctl.
Профили используют настоящий бинарник, а CLI должен лежать рядом с ним.

```bash
set -euo pipefail
export TMPDIR=/var/tmp/dpfm/tmp CARGO_TARGET_DIR=/var/tmp/dpfm/target-base CARGO_INCREMENTAL=0
cargo build --offline --locked --release -p hics-fm-app -p hics-fm-cli -p hics-fm-testkit
app="$CARGO_TARGET_DIR/release/hics-fm-app"
sha256sum "$app"
git rev-parse HEAD
python3 -B scripts/acceptance.py --plan --requirements REQ-PERF-172
```

[Блок команд проверки журнала](fast29-journal.md#единая-заявка-интегратору)
охватывает Rust, восстановление, трассировку и диагностику offscreen.
Не повторять уже выполненные проверки того же SHA. Для открытого условия
20 дополнительно выполнить следующую команду, если эти тесты не вошли
в общую проверку. Убедиться, что фильтр действительно выбрал перечисленные
в матрице тесты.

```bash
cargo test --offline --locked -p hics-fm-ops --lib journal::retention::tests::
```

Для условия 19 использовать следующий блок вместо трёх диагностических
запусков offscreen. В сессии с базовым масштабом 1 выставить физический
режим по ТЗ. EXT4_PARENT и BTRFS_PARENT — существующие каталоги на
соответствующих дисках вне дерева, доступные для записи и исполнения
проверочного модуля Qt. MODE — текущий режим вывода. Повторить блок
на втором режиме. Код сохраняет результаты всех сочетаний даже при
превышении бюджета одного из них.

```bash
set -euo pipefail
case "${MODE:?}" in 1920x1080|2560x1440) ;; *) exit 2 ;; esac
app="$CARGO_TARGET_DIR/release/hics-fm-app"
revision=$(git rev-parse HEAD)
failed=0
for fs in ext4 btrfs; do
    if [[ $fs == ext4 ]]; then parent=${EXT4_PARENT:?}; else parent=${BTRFS_PARENT:?}; fi
    [[ $(findmnt -n -o FSTYPE -T "$parent") == "$fs" ]]
    for scale in 1.25 1.5; do
        dir="$parent/f5-$revision-$MODE-$scale"
        python3 -B scripts/f5_journal_series.py "$app" "$dir" --scale "$scale" --mode "$MODE" || failed=1
    done
done
test "$failed" = 0
```

Каждая серия включает один прогрев и три измерения. В series.json остаются
параметры окружения, SHA кода и SHA-256 бинарника, наблюдаемые Qt, DPR,
частота и логический размер, времена, снимки прогресса, счётчики fsync,
хеш журнала, медиана и p95. При трёх измерениях p95 по ближайшему рангу
равен максимуму. Исходные логи и результаты отдельных запусков сохраняются
рядом. Время считается от подтверждения F5 до наблюдения завершения с
проверкой 5000 копий и доступности Undo. Прогрев исключён из медианы.
Отдельно сохранять исходные отчёты CI и подтверждение соответствия SHA
сборке. Скрипт проверяет стабильность хеша, но не выводит происхождение
бинарника из хеша. Успех series.json не присваивает статус.

## Точные привязки

Номера ниже соответствуют порядку criteria. PASS прежних проверок не
переносится на новую сборку. script:copy-perf проверяет анализатор на
контрольных входах. script:batch-trace проверяет системные вызовы под
strace и не даёт времени для бюджета. Скрипт f5_journal_series.py пока
не зарегистрирован как стадия в scripts/acceptance.py. Его результаты
нужны отдельно. Интегратору следует связать их с интеграционной ревизией
в официальной приёмке, не выдавая тест анализатора за запуск приложения.

**1. Разделить реальный пакетный журнал и прямой VFS** — PASS

- `script:copy-perf`

**2. Сопоставить вызовы fsync в трёх режимах при одинаковом объёме данных** — PASS

- `script:copy-perf`

**3. Проверить упорядоченность и полноту временных отметок F5** — PASS

- `script:copy-perf`

**4. Работа интерфейса при передаче** — PASS

- `script:long-pause`
- `gui:COPY`

**5. Сверить 79 окон и 5000 файлов после F5 с прогрессом** — PASS

- `script:copy-perf`

**6. Выполнить F5 на 79 окнах со сверкой байтов** — PASS

- `script:copy-perf`
- `script:grouped-copy`

**7. Проверить системные вызовы F5 для 5000 файлов** — PASS

- `script:batch-trace`

**8. Проверка mount ID на каждом файле пакета** — PASS

- `rust:hics-fm-backend-local:copy::execute::tests::private_window_never_inherits_local_status_for_procfs`
- `rust:hics-fm-backend-local:copy::execute::tests::private_window_rechecks_parent_between_files_and_before_link`

**9. Пакетное открытие без смены источника** — PASS

- `rust:hics-fm-backend-local:copy::execute::tests::private_window_reopens_each_live_inode_after_source_swaps`

**10. Проверить размер и права анонимного результата при пропуске лишнего truncate** — PASS

- `rust:hics-fm-backend-local:copy::execute::tests::private_stage_checks_length_and_mode_with_partial_statx`
- `rust:hics-fm-backend-local:private_window_preserves_empty_dense_and_trailing_hole_lengths`

**11. Проверка чередующихся записей журнала пакетного копирования и подготовка F5** — PASS

- `rust:hics-fm-ops:journal::tests::interleaved_copy_validation_keeps_its_begin_without_rescanning_older_jobs`
- `rust:hics-fm-qt:copy_job::batch::tests::pending_preflight_publishes_once_per_virtual_period`
- `rust:hics-fm-qt:copy_sources::tests::large_selection_preserves_wire_identity_and_order`

**12. Проверка прав анонимного файла и журнала Undo до публикации группы** — PASS

- `rust:hics-fm-backend-local:copy::execute::tests::private_stage_skips_redundant_chmod_and_rechecks_corrections`
- `rust:hics-fm-ops:interleaved_reserved_writes_cannot_borrow_a_neighbours_bytes`
- `rust:hics-fm-ops:journal::copy_records::tests::multipart_undo_preflights_every_line_and_replays_exact_bytes`

**13. Групповой запрос метаданных исходных файлов в обычном режиме F5** — PASS

- `rust:hics-fm-ops:source_group_rechecks_pinned_file_after_probe_and_declines_short_rows`
- `rust:hics-fm-ops:strict_copy_still_fences_each_publication`
- `script:batch-trace`

**14. Ротация с намерениями и отказ от одной группы копирования** — PASS

- `rust:hics-fm-ops:journal::retention::tests::rotation_includes_exact_window_intents_and_refuses_foreign_history`
- `rust:hics-fm-qt:copy_job::batch::window::tests::decline_is_bounded_and_never_enables_excluded_jobs`
- `script:batch-trace`

**15. Замена родителя источника и отказ от первого окна при наличии жёсткой ссылки** — PASS

- `rust:hics-fm-backend-local:copy::execute::tests::window_source_rewalks_swapped_parents_and_pins_leaf_links`
- `script:batch-trace`

**16. Анонимная публикация и уплотнение чередующихся записей** — PASS

- `rust:hics-fm-backend-local:copy::execute::tests::anonymous_link_retries_only_missing_flag_support`
- `rust:hics-fm-backend-local:copy::execute::tests::anonymous_publish_refuses_dangling_links_and_pins_stage`
- `rust:hics-fm-ops:journal::retention::tests::interleaved_rotation_retains_exact_bytes_for_every_subset`
- `script:batch-trace`

**17. Повторное открытие источника по наблюдению с уникальным номером монтирования** — PASS

- `rust:hics-fm-backend-local:namespace::tests::copy_observation_rejects_foreign_mount_and_recovers_partial_masks`
- `script:batch-trace`

**18. Повторное использование полного statx с ctime** — PASS

- `rust:hics-fm-backend-local:copy::source_check::tests::forced_baseline_reuses_only_complete_matching_observations`
- `script:batch-trace`

**19. 5000 × 4 КиБ через UI-пайплайн с прогрессом: ≤250 мс** — FAIL

- `script:copy-perf`
- `script:grouped-copy`
- `gui:COPY`
- `script:batch-trace`
- `script:long-pause`

**20. Ротация журнала групп F5 с проверкой завершённости каждой строки** — NOT RUN

- `rust:hics-fm-ops:journal::retention::tests::record_length_requires_a_terminator_at_every_alignment`
- `rust:hics-fm-ops:journal::retention::tests::interleaved_rotation_retains_exact_bytes_for_every_subset`
- `rust:hics-fm-ops:journal::retention::tests::rotation_keeps_directory_and_rejects_replaced_leaf`
- `script:barriers-normal`
- `script:copy-perf`

**21. Ротация заполненного журнала normal при совмещении до четырёх групп доступа** — NOT RUN

- `rust:hics-fm-ops:journal::retention::tests::window_validation_preserves_per_file_policy_across_compaction`
- `rust:hics-fm-ops:journal::retention::tests::rotated_copy_group_replays_intents_before_receipts`
- `rust:hics-fm-ops:journal::retention::tests::stopped_copy_window_fences_only_unclaimed_files`
- `rust:hics-fm-ops:journal::tests::window_barrier_failure_poisoning_blocks_further_copies`
- `script:copy-perf`
- `script:batch-trace`
- `rust:hics-fm-ops:journal::tests::copy_validation_keeps_interleaved_evidence_and_bounds_adjacent_reads`
- `rust:hics-fm-ops:journal::tests::archive_commit_requires_matching_verified_evidence`
- `rust:hics-fm-ops:explicit_review_preserves_uncertain_objects_and_resumes_only_after_all_are_reviewed`
- `rust:hics-fm-ops:recovery_query_rejects_torn_tail_instead_of_claiming_empty`
- `script:barriers-normal`
- `script:copy-barriers`
- `script:grouped-normal`

## Проект записи requirements.json

Ниже приведён проект для текущего набора доказательств. Прежние ссылки
сохранены. Неисполненные тесты из условий 19–21 не добавлены как успешные.
При интеграции сопоставить с актуальным реестром, сохранить параллельные
изменения. Переход к met возможен только после фактического подтверждения
всех условий, заполнения build и observed для той же ревизии, добавления
результатов новых проб в verification_evidence и выпуска штатного протокола.
Только тогда убрать remaining и изменить статус у интегратора.

```json
{
  "id": "REQ-PERF-172",
  "source": "docs/spec/01-competitive-analysis.md",
  "line": 1144,
  "level": "MUST",
  "status": "partial",
  "implementation_evidence": [
    "crates/hics-fm-qt/src/copy_batch.rs",
    "crates/hics-fm-qt/src/copy_window.rs",
    "crates/hics-fm-backend-local/src/copy.rs",
    "docs/implementation/COPY.md",
    "qa/folder-state/layout.cpp",
    "qa/folder-state/layout.sh",
    "docs/implementation/JOURNAL.md",
    "docs/implementation/BATCH_COPY_MEASUREMENTS.md",
    "scripts/copy_perf.py",
    "crates/hics-fm-backend-local/src/copy/admission.rs",
    "docs/implementation/WINDOW_ADMISSION.md",
    "crates/hics-fm-ops/src/engine/copy_window.rs",
    "crates/hics-fm-ops/tests/window_capacity.rs",
    "docs/implementation/CHAPTER_FOUR_DIAGNOSTICS.md",
    "scripts/check_copy_durability.py",
    "crates/hics-fm-qt/src/preferences.rs",
    "docs/implementation/COPY_DURABILITY.md",
    "crates/hics-fm-qt/src/copy_dispatch.rs",
    "crates/hics-fm-ops/src/journal.rs",
    "crates/hics-fm-ops/src/journal/capacity.rs",
    "crates/hics-fm-ops/src/journal/event_validation.rs",
    "crates/hics-fm-ops/src/journal/retention.rs",
    "scripts/f5_journal_series.py"
  ],
  "verification_evidence": [
    "docs/implementation/audits/criteria/REQ-PERF-172.json",
    "script:long-pause",
    "gui:COPY",
    "script:copy-perf",
    "script:grouped-copy",
    "rust:hics-fm-backend-local:copy::execute::tests::private_stage_checks_length_and_mode_with_partial_statx",
    "rust:hics-fm-backend-local:private_window_preserves_empty_dense_and_trailing_hole_lengths",
    "rust:hics-fm-ops:journal::tests::interleaved_copy_validation_keeps_its_begin_without_rescanning_older_jobs",
    "rust:hics-fm-qt:copy_job::batch::tests::pending_preflight_publishes_once_per_virtual_period",
    "rust:hics-fm-qt:copy_sources::tests::large_selection_preserves_wire_identity_and_order",
    "rust:hics-fm-backend-local:copy::execute::tests::private_stage_skips_redundant_chmod_and_rechecks_corrections",
    "rust:hics-fm-ops:interleaved_reserved_writes_cannot_borrow_a_neighbours_bytes",
    "rust:hics-fm-ops:journal::copy_records::tests::multipart_undo_preflights_every_line_and_replays_exact_bytes",
    "rust:hics-fm-ops:source_group_rechecks_pinned_file_after_probe_and_declines_short_rows",
    "rust:hics-fm-ops:strict_copy_still_fences_each_publication",
    "script:batch-trace",
    "rust:hics-fm-ops:journal::retention::tests::rotation_includes_exact_window_intents_and_refuses_foreign_history",
    "rust:hics-fm-qt:copy_job::batch::window::tests::decline_is_bounded_and_never_enables_excluded_jobs",
    "rust:hics-fm-backend-local:copy::execute::tests::window_source_rewalks_swapped_parents_and_pins_leaf_links",
    "rust:hics-fm-backend-local:copy::execute::tests::anonymous_link_retries_only_missing_flag_support",
    "rust:hics-fm-backend-local:copy::execute::tests::anonymous_publish_refuses_dangling_links_and_pins_stage",
    "rust:hics-fm-ops:journal::retention::tests::interleaved_rotation_retains_exact_bytes_for_every_subset",
    "rust:hics-fm-backend-local:namespace::tests::copy_observation_rejects_foreign_mount_and_recovers_partial_masks",
    "rust:hics-fm-backend-local:copy::source_check::tests::forced_baseline_reuses_only_complete_matching_observations",
    "docs/implementation/audits/fast29-journal.md",
    "docs/implementation/audits/fast29-journal-admission.md",
    "scripts/test-copy-perf.py"
  ],
  "remaining": "Историческая медиана F5 normal 1489 мс превышает 250 мс. Для новой ревизии нет результатов проверки восстановления расширенной группы и серии F5 с прогрессом на эталоне §3 docs/spec/19-performance.md."
}
```
