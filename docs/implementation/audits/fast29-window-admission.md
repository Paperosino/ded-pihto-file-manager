# REQ-PERF-177. Проект первичной приёмки

Рабочий статус **partial**. База 3f7640ae. Кандидат с кодом и пробами 6357729b058effd33bb48a20f61c8eb3f2e2fb8a. Это проект для интегратора, без выдачи протокола. Код тестируемой интеграции и хеш release-файла должны появиться из настоящего прогона. Локальный SHA не заменяет их.

## Норма и граница доказательства

- docs/spec/01-competitive-analysis.md, строки 1141–1150, F-09. Проверить окно и вкладку раздельно на пустой папке и 10 000 файлах. Точный текст строки 1149 сохранён в поле spec ниже.
- docs/spec/19-performance.md, §3, §4.1 и §6. Тёплый кэш, работающий резидент, жёсткий предел 120 мс без множителя для минимального стенда. Для каждой группы 30 запусков, медиана и p95. Отдельно приводить максимум и число выходов за предел. Среднее по группам не используется. Холодный запуск дочернего процесса со свежим XDG-кэшем отдельно, кэш ядра не сбрасывается.
- Окно измеряется с вызова openInNewWindow в резиденте до frameSwapped дочернего окна с подтверждённым при синхронизации содержимым. Вкладка измеряется с ввода Ctrl+T до frameSwapped активной новой вкладки того же каталога. В обоих случаях проверяются адрес, отсутствие busy, refreshing и ошибки, полное число строк и видимый делегат либо заполнитель этой модели. Первый swap и переход в другой каталог имеют другие границы.
- В 6357729b при 10 000 записях и пустом кэше модели дочернего процесса остаётся техническое препятствие. В crates/hics-fm-qt/src/model/listing.rs функция listing_batches выдаёт до 1024 строк. После подтверждения каждого пакета next_delivery сдвигается на 16 мс. По REQ-UI-010 и REQ-UI-014 главы 11 и §3.7 главы 05 нельзя снять эти ограничения. Для последовательной вставки нужно 10 пакетов и не менее 9 × 16 = 144 мс до последнего. Это нижняя граница данной реализации, не результат запуска. Прогрев файлового кэша не переносит готовую модель через spawn_window в cpp/application.cpp. Для устранения границы требуется доступ к созданию окна и подключению готового представления с раздельными владельцами сессий. Изменения bootstrap, startup и HicsFileManager.qml запрещены в этом срезе. Подмена готового кадра первым непустым недопустима.
- Внешняя граница отдельно от технической. Локально запрещены сборка, GUI, нагрузка и единая приёмка. Отчёты интегратора по этому коду не получены. Исторические 716,62 и 1077,67 мс для окна относятся к прежней сборке. В реестре они не доказывают результат новой.

## Единая заявка

Работа из hics-files на чистой интеграционной ревизии. Зависимости берутся из rust-toolchain.toml (1.85.0), Cargo.lock и packaging/arch/PKGBUILD. Нужны дисковый кеш Cargo с зависимостями lock-файла, Python ≥3.11, C++20, Qt6Quick и Qt6Test через pkg-config, Qt Wayland и OpenGL, qmake6, findmnt, lsblk, sha256sum. Штатный лимит ресурсов и qa.lock остаются у ведущего. OUT — отдельный каталог на диске вне Git. SOCKET — абсолютный приватный сокет стенда. CASE задаётся по фактической ФС каталога TMPDIR и режиму экрана. BASE — база интеграции до перехода статуса.

```bash
export TMPDIR=/var/tmp/dpfm/tmp CARGO_TARGET_DIR=/var/tmp/dpfm/target-base CARGO_INCREMENTAL=0
python3 -B scripts/acceptance.py --plan --base "$BASE" --requirements REQ-PERF-177
python3 -B scripts/test-live-window-budget.py
cargo test --locked --offline -p hics-fm-qt --lib -- --list
cargo build --locked --offline --release -p hics-fm-app
APP="$CARGO_TARGET_DIR/release/hics-fm-app"
REV=$(git rev-parse HEAD)
BIN_HASH=$(sha256sum "$APP" | cut -d' ' -f1)
python3 -B scripts/test-window-session.py "$APP"
python3 -B scripts/test-tab-reuse.py "$APP"
bash qa/listing/window.sh "$APP" "$OUT/metadata-window"
python3 -B scripts/test-live-window.py "$APP" --cold --wayland "$SOCKET" --strict > "$OUT/cold.jsonl"
```

Перечень Rust-тестов сверить с полными путями ниже. Для каждой дополнительной пробы rust:hics-fm-qt:TEST из проекта матрицы точная команда дана далее. Нулевое число совпадений не принимается. Не дублировать уже выполненные на этом SHA этапы.

```bash
cargo test --locked --offline -p hics-fm-qt --lib "$TEST" -- --exact
```

Для каждого режима выполнить следующую команду один раз. Имена CASE — ext4-1920x1080, ext4-2560x1440, btrfs-1920x1080, btrfs-2560x1440. Реальные каталоги TMPDIR на соответствующих NVMe задаёт стенд. Код выхода сохранять отдельно для каждого запуска, продолжать остальные случаи и при превышении. Сверить Ryzen 5 5600, RTX 3080, двухканальную DDR4-2666 32 ГиБ, ядро 6.18, Qt 6.9, Hyprland 0.56.2 и физический режим 60 Гц по §3. Приложить описание стенда и подтверждение композитора, не выводить соответствие только из имени видеокарты.

```bash
python3 -B scripts/perf177.py "$APP" --wayland "$SOCKET" > "$OUT/perf177-$CASE.json"
```

Затем без загрузки приложения проверить численные результаты всех четырёх файлов вместе.

```bash
python3 -B scripts/verify_perf177.py --revision "$REV" --binary-sha256 "$BIN_HASH" \
  "$OUT/perf177-ext4-1920x1080.json" "$OUT/perf177-ext4-2560x1440.json" \
  "$OUT/perf177-btrfs-1920x1080.json" "$OUT/perf177-btrfs-2560x1440.json" > "$OUT/checked.json"
```

На вход проверки передаётся каждый исходный JSON полностью. perf177.py возвращает 1 при превышении медианы. verify_perf177.py независимо восстанавливает ранги в наносекундах и возвращает 1 также при единичном превышении 120 мс. Разбирать результат только при полноценном JSON. Ошибка запуска или неполный отчёт не дают численного заключения. Проверяются одинаковые SHA, Qt, GPU, процессор, ядро, четыре разные комбинации ФС и экрана. Qt сообщает логический размер, масштаб и частоту. Для контроля используется округление размера с учётом масштаба и частоты до целых герц. Если данные композитора расходятся с ними, стенд требует отдельной проверки. Ни один скрипт не выдаёт reference=true.

## Проект criteria

Это самостоятельный JSON-кандидат для чтения из данного документа. Предыдущие записи criteria 1–19 содержат историю, 20 и 21 оставались NOT RUN. История сохраняется в исходной матрице Git на 3f7640ae и в отчётах. Запись criteria_change объясняет замену исторических этапов условиями текущей проверки. Не переносить старые PASS и не заменять ими наблюдения новых маршрутов. При интеграции подставить в build SHA реально проверенной версии, в review заключение независимого ревью, в observed измерения каждой группы и пути к сырому и проверенному JSON. Названия script: относятся только к поддержанным этапам scripts/acceptance.py. Отдельная команда perf177.py обязательна для численного вывода. Она не зарегистрирована как этап общей приёмки.

```json
{
  "version": 1,
  "id": "REQ-PERF-177",
  "spec": "| REQ-PERF-177 | Открытие нового окна или вкладки: ≤120 мс | MUST | F-09 | замер на пустом каталоге и на 10 000 записей |",
  "build": "",
  "review": "",
  "criteria_change": "На базе 3f7640ae исторические этапы 1–19 отделены от проверки текущего кода. Условия 20–21 разложены на четыре измерения и проверки механизмов, включая перенос MIME. Старые измерения не переиспользуются.",
  "criteria": [
    {
      "condition": "Окно, 0 записей, тёплый кэш",
      "route": "Резидент → openInNewWindow → ShellBridge → дочернее окно → frameSwapped",
      "check": "scripts/perf177.py и scripts/verify_perf177.py, results.window_0, ready_ms",
      "expected": "≤120 мс на каждом эталонном режиме. 30 наблюдений, медиана, p95, максимум и число превышений.",
      "observed": "",
      "verdict": "BLOCKED",
      "reason": "Нет отчётов интеграционной сборки на эталоне.",
      "probes": [
        "script:live-window"
      ]
    },
    {
      "condition": "Окно, 10000 записей, тёплый кэш",
      "route": "Резидент → openInNewWindow → ShellBridge → дочернее окно → frameSwapped",
      "check": "scripts/perf177.py и scripts/verify_perf177.py, results.window_10000, ready_ms",
      "expected": "≤120 мс на каждом эталонном режиме. 30 наблюдений, медиана, p95, максимум и число превышений.",
      "observed": "",
      "verdict": "BLOCKED",
      "reason": "Нет отчётов интеграционной сборки на эталоне. Последовательная вставка десяти пакетов требует минимум 144 мс.",
      "probes": [
        "script:live-window"
      ]
    },
    {
      "condition": "Вкладка, 0 записей, тёплый кэш",
      "route": "Ctrl+T → новая вкладка текущего каталога → frameSwapped",
      "check": "scripts/perf177.py и scripts/verify_perf177.py, results.tab_0, tab_ms",
      "expected": "≤120 мс на каждом эталонном режиме. 30 наблюдений, медиана, p95, максимум и число превышений.",
      "observed": "",
      "verdict": "BLOCKED",
      "reason": "Нет отчётов интеграционной сборки на эталоне.",
      "probes": [
        "script:tab-reuse",
        "script:view-perf"
      ]
    },
    {
      "condition": "Вкладка, 10000 записей, тёплый кэш",
      "route": "Ctrl+T → новая вкладка текущего каталога → frameSwapped",
      "check": "scripts/perf177.py и scripts/verify_perf177.py, results.tab_10000, tab_ms",
      "expected": "≤120 мс на каждом эталонном режиме. 30 наблюдений, медиана, p95, максимум и число превышений.",
      "observed": "",
      "verdict": "BLOCKED",
      "reason": "Нет отчётов интеграционной сборки на эталоне.",
      "probes": [
        "script:tab-reuse",
        "script:view-perf"
      ]
    },
    {
      "condition": "Раздельные профили и восстановление активной HOME",
      "route": "Два одновременных запуска и повторный вход в существующий профиль",
      "check": "scripts/test-live-window.py, scripts/test-window-session.py, Rust --exact",
      "expected": "Разные PID и профили, промежуточного HOME нет у нового адреса. Существующий профиль сохраняет вкладки и активную HOME.",
      "observed": "",
      "verdict": "NOT RUN",
      "reason": "Интеграционный запуск не выполнен в этой ветке.",
      "probes": [
        "script:live-window",
        "rust:hics-fm-qt:file_manager::tests::separate_window_folder",
        "rust:hics-fm-qt:view_store::tests::new_window_target_preserves_saved_home_tabs"
      ]
    },
    {
      "condition": "Повторное использование незавершённого чтения",
      "route": "Новая вкладка при активном обновлении и смене владельца выделения",
      "check": "scripts/test-tab-reuse.py, Rust --exact",
      "expected": "Одна пара переходов refreshing и один refreshApplied при допустимом переносе. Нет утечки выделения, ошибки и курсор требуют нового наблюдения.",
      "observed": "",
      "verdict": "NOT RUN",
      "reason": "Интеграционный запуск не выполнен в этой ветке.",
      "probes": [
        "script:tab-reuse",
        "rust:hics-fm-qt:model::refresh::tests::tab_refresh_only_shares_successful_rows_with_idle_owner",
        "rust:hics-fm-core:selection_context::tests::idle_listing_can_skip_receipts_but_cursors_and_previews_cannot"
      ]
    },
    {
      "condition": "Регистрация наблюдателя и полный проход",
      "route": "10 000 файлов, отдельный дочерний кэш, неизменная папка",
      "check": "scripts/test-live-window.py --cold, Rust --exact",
      "expected": "Две смены listingActive и две refreshing на одном синхронизированном кадре. Реальное событие не теряется.",
      "observed": "",
      "verdict": "NOT RUN",
      "reason": "Интеграционный запуск не выполнен в этой ветке.",
      "probes": [
        "script:live-window",
        "rust:hics-fm-qt:model::watch_model::tests::registration_covered_only_by_a_later_successful_read",
        "rust:hics-fm-qt:model::watch_model::tests::bursts_during_slow_listing_admit_one_follow_up_per_window"
      ]
    },
    {
      "condition": "Пакеты, фильтрация строк и метаданные видимого диапазона",
      "route": "От 0 до 10 000 записей, в том числе запрос у границы 5120",
      "check": "qa/listing/window.sh, Rust --exact",
      "expected": "Состав и порядок сохранены, нет ранних пакетов, новый диапазон 5100..5300 после неполного 5100..5120 не пропущен.",
      "observed": "",
      "verdict": "NOT RUN",
      "reason": "Интеграционный запуск не выполнен в этой ветке.",
      "probes": [
        "rust:hics-fm-qt:model::listing::tests::listing_transfers_single_batch_and_preserves_delivery_boundaries",
        "rust:hics-fm-qt:model::listing::projection_preserves_offsets_across_hidden_and_folded_rows",
        "rust:hics-fm-qt:model::listing_pace::repeated_deadlines_do_not_burst_after_stalls",
        "rust:hics-fm-qt:model::window::tests::metadata_request_tracks_the_published_prefix"
      ]
    },
    {
      "condition": "Перенос готового MIME-индекса без повторной вставки первой порции",
      "route": "Подготовка описаний каталога и открытие новой вкладки и окна",
      "check": "Rust --exact, scripts/perf177.py",
      "expected": "Ключи и замены сохраняются. Временные пределы проверяются отдельно в первых четырёх строках.",
      "observed": "",
      "verdict": "NOT RUN",
      "reason": "Интеграционный запуск не выполнен в этой ветке.",
      "probes": [
        "rust:hics-fm-qt:row::tests::mime_worker::compact_index_preserves_encoded_paths_and_distinct_observations",
        "script:live-window",
        "script:view-perf"
      ]
    },
    {
      "condition": "Сохранение фоновой очистки при открытии",
      "route": "Конкурирующие операции с активными и оставленными маркерами",
      "check": "Rust --exact",
      "expected": "Активные монтирования не удаляются, оставленный маркер обрабатывается при следующем обходе.",
      "observed": "",
      "verdict": "NOT RUN",
      "reason": "Интеграционный запуск не выполнен в этой ветке.",
      "probes": [
        "rust:hics-fm-backend-archive:mount_runtime::tests::concurrent_sweep_defers_and_next_scan_reaps_only_abandoned_marker"
      ]
    }
  ]
}
```

## Проект записи реестра

Сохранены прежние ссылки. Запись соответствует текущей степени доказанности. Единственный ID остаётся partial. Никаких изменений общего реестра этот документ не производит.

```json
{
  "id": "REQ-PERF-177",
  "source": "docs/spec/01-competitive-analysis.md",
  "line": 1149,
  "level": "MUST",
  "status": "partial",
  "implementation_evidence": [
    "crates/hics-fm-qt/cpp/folder_model_shim.cpp",
    "crates/hics-fm-qt/src/row.rs",
    "qa/view-perf/probe.cpp",
    "scripts/view-perf.py",
    "docs/implementation/VIEW_BUDGETS.md",
    "scripts/view_perf_oracle.py",
    "scripts/test-oracles.py",
    "crates/hics-fm-qt/cpp/folder_model_shim.h",
    "crates/hics-fm-app/src/main.rs",
    "crates/hics-fm-qt/src/host_runtime.rs",
    "crates/hics-fm-qt/src/model/listing.rs",
    "qml/Hics/Files/HicsFileManager.qml",
    "docs/implementation/FIRST_FRAME_OBSERVERS.md",
    "docs/implementation/CHAPTER_FOUR_DIAGNOSTICS.md",
    "crates/hics-fm-qt/src/file_manager.rs",
    "crates/hics-fm-qt/src/model/navigation.rs",
    "crates/hics-fm-qt/src/model/collection.rs",
    "crates/hics-fm-qt/src/model/window.rs",
    "crates/hics-fm-qt/src/model/tabs.rs",
    "crates/hics-fm-qt/src/refresh.rs",
    "crates/hics-fm-qt/src/view_store.rs",
    "crates/hics-fm-qt/src/watch_admission.rs",
    "crates/hics-fm-qt/src/watch_model.rs",
    "crates/hics-fm-qt/cpp/application.cpp"
  ],
  "verification_evidence": [
    "docs/implementation/audits/criteria/REQ-PERF-177.json",
    "docs/implementation/sessions/20261221T203108Z-view.json",
    "script:view-perf",
    "qa/listing/projection.cpp",
    "script:tab-reuse",
    "script:live-window",
    "rust:hics-fm-backend-archive:mount_runtime::tests::concurrent_sweep_defers_and_next_scan_reaps_only_abandoned_marker",
    "rust:hics-fm-qt:model::listing_pace::repeated_deadlines_do_not_burst_after_stalls",
    "rust:hics-fm-qt:model::listing::projection_preserves_offsets_across_hidden_and_folded_rows",
    "rust:hics-fm-qt:row::tests::mime_worker::compact_index_preserves_encoded_paths_and_distinct_observations",
    "docs/implementation/audits/fast29-window.md",
    "docs/implementation/audits/fast29-window-admission.md",
    "qa/view-perf/frame_content.h",
    "qa/view-perf/windows.cpp",
    "qa/view-perf/tabs.cpp",
    "scripts/test-window-session.py",
    "scripts/test-tab-reuse.py",
    "scripts/test-live-window.py",
    "scripts/test-live-window-budget.py",
    "scripts/perf177.py",
    "scripts/verify_perf177.py",
    "qa/listing/window.sh",
    "rust:hics-fm-core:selection_context::tests::idle_listing_can_skip_receipts_but_cursors_and_previews_cannot",
    "rust:hics-fm-qt:file_manager::tests::separate_window_folder",
    "rust:hics-fm-qt:model::listing::tests::listing_transfers_single_batch_and_preserves_delivery_boundaries",
    "rust:hics-fm-qt:model::refresh::tests::tab_refresh_only_shares_successful_rows_with_idle_owner",
    "rust:hics-fm-qt:model::watch_model::tests::bursts_during_slow_listing_admit_one_follow_up_per_window",
    "rust:hics-fm-qt:model::watch_model::tests::registration_covered_only_by_a_later_successful_read",
    "rust:hics-fm-qt:model::window::tests::metadata_request_tracks_the_published_prefix",
    "rust:hics-fm-qt:view_store::tests::new_window_target_preserves_saved_home_tabs"
  ],
  "remaining": "Нет интеграционной приёмки четырёх тёплых групп на эталоне. При последовательной вставке 10 000 строк в новом окне одни интервалы занимают минимум 144 мс при бюджете 120 мс. Это расчёт. Предыдущие замеры окна 716,62 / 1077,67 мс и вкладки 18,74 / 30,41 мс относятся к другой ревизии."
}
```

## Порядок решения

1. Сверить исходник и все пути тестов с фактическим списком на интеграционной ревизии. Проба project_visible в 3f7640ae оказалась вложена в tests, хотя scripts/acceptance_contract.py требует путь без tests. Коммит 553b0aa5 вернул исходное расположение теста без удаления утверждений. Проверить совпадение при --exact и ненулевое число исполненных тестов.
2. Если превышение подтверждено измерением, записать FAIL с числами и оставить partial. Отсутствие стенда остаётся BLOCKED. Не подставлять расчёт, результаты offscreen или синтетические данные в observed как готовый продукт. Диагностические script:live-window и script:view-perf используют одну offscreen-пробу и --quick соответственно.
3. Только при подтверждении каждого обязательного условия интегратор прикладывает реальные JSON и результаты проверки стенда к verification_evidence, заполняет build, review, observed и итоговые verdict. После устранения всех пробелов он формирует переход met, удаляет remaining и добавляет docs/implementation/acceptance/REQ-PERF-177.json. Из чистой кодовой базы с подготовленным переходом выполняется python3 -B scripts/acceptance.py --base "$BASE" --requirements REQ-PERF-177 --fresh. При ошибке переход не публикуется. Существующий протокол не переименовывается и не переносится на другой SHA.

## Согласование с контрактом bedc97ea

Для интеграции поверх ee36d11e нужны scripts/view_perf_oracle.py, scripts/view-perf.py и поля наблюдателя qa/view-perf/probe.cpp из bedc97ea0d882d200b16351156f133619724aad5. Они относятся к срезу запуска. При объединении в отчёте вкладки сохранить также output из оконной пробы. Изменений самого оракула в этой ветке нет. Проверки ниже рассчитаны на новый контракт. Старый производитель из ee36d11e не выдаёт обязательные данные и не подходит для интеграционного прогона.

CombinedBudget создаёт три последовательных прогрева по 3 000 000 000 нс и по 30 наблюдений с разрывом 1 нс между процессами. Фикстура содержит window_dpr, qt_version, exec_ns, first_swap_ns, quit_requested_ns, exit_observed_ns, а для Ctrl+T также input_ns и response_ns. Исправление сценария превышения меняет одновременно миллисекунды и исходную отметку ответа. Отрицательные тесты проверяют нехватку одной наносекунды прогрева, совпадение его конца со стартом, нарушение порядка кадров и процессов, изменение Qt и масштаба, неверный и подменённый хеш. На 10 000 файлов отдельно сверяется интервал ввода, поскольку validate_warm проверяет эти две отметки только в пустой группе. Хеш вкладок при запуске и проверке сохранённого отчёта сверяется с хешем самого бинарника.

Проверено в отдельной временной структуре scripts на Btrfs внутри своего дерева. Копировались test-live-window-budget.py, test-live-window.py, perf177.py, verify_perf177.py, perf_gate.py, view_profile.py. Оракул получен командой git show bedc97ea:hics-files/scripts/view_perf_oracle.py и проверен на побайтовое совпадение. Из корня копии python3 -B -E -s scripts/test-live-window-budget.py -v — 7 тестов PASS, включая обе ранее падавшие проверки. Копия удалена после запуска. Это проверка синтетических входов, сборка и измерения не выполнены. Статус partial сохраняется.
