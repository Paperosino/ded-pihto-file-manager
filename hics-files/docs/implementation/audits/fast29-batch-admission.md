# Приёмка пакетного копирования и открытия источника

База 3f7640ae. Код допуска 0f6d85f275e3b1e1e58ec4a284adb243bccedc25.
Для проверки числовой ссылки требуется также feat/fast29-proc с проверкой
descriptor_link, сверенной через git show на 18578ab2. Сборка и результаты
должны относиться к единой интеграционной ревизии. Все семь ID открыты.

## Проект изменений реестра

Для каждого ID сохранить source, line, level и прежние доказательства.
Добавить уникальные элементы обоих массивов. В remaining добавить указанные
ограничения, сохранив незакрытые пункты других срезов. Поле criteria ниже
задаёт включительный диапазон новых строк в одноимённой матрице рядом
с документом. Это указатель для ревью, в схему реестра он не входит.
Привязки новых проверок присутствуют в самих строках даже для ранее
зарегистрированных проб. NOT RUN не включает стадию в автоматический план.

```json
[
  {
    "id": "REQ-OPS-132",
    "status": "partial",
    "criteria": [
      21,
      25
    ],
    "implementation_evidence": [
      "docs/implementation/audits/fast29-batch-admission.md",
      "docs/implementation/audits/fast29-batch.md",
      "crates/hics-fm-backend-local/src/copy/execute.rs",
      "crates/hics-fm-backend-local/src/copy/targets.rs",
      "crates/hics-fm-backend-local/tests/copy_mounts.rs",
      "crates/hics-fm-backend-local/tests/copy_mounts_native.rs",
      "crates/hics-fm-backend-local/tests/copy_window.rs",
      "crates/hics-fm-backend-local/tests/copy_window_trace.py"
    ],
    "verification_evidence": [
      "rust:hics-fm-backend-local:private_window_declines_foreign_second_source_before_any_publication",
      "rust:hics-fm-backend-local:declined_window_preserves_per_file_progress_and_cancellation",
      "rust:hics-fm-backend-local:copy::execute::tests::private_window_rejects_growth_before_rename_can_hide_it",
      "rust:hics-fm-backend-local:copy::execute::tests::private_window_stops_without_publishing_changed_or_cancelled_sources",
      "rust:hics-fm-backend-local:private_window_reuses_name_storage_without_suffix_or_truncation",
      "rust:hics-fm-backend-local:private_window_compares_exact_leaf_bytes_under_one_parent"
    ],
    "remaining": "Не проверены переход с реальных FAT/NTFS, сети и зависшего тома, прогресс и бюджет на общей сборке."
  },
  {
    "id": "REQ-PERF-171",
    "status": "partial",
    "criteria": [
      18,
      20
    ],
    "implementation_evidence": [
      "docs/implementation/audits/fast29-batch-admission.md",
      "docs/implementation/audits/fast29-batch.md",
      "crates/hics-fm-backend-local/src/copy/execute.rs",
      "crates/hics-fm-backend-local/src/copy/targets.rs",
      "crates/hics-fm-backend-local/tests/copy_mounts.rs",
      "crates/hics-fm-backend-local/tests/copy_window.rs",
      "crates/hics-fm-backend-local/tests/copy_window_trace.py"
    ],
    "verification_evidence": [
      "rust:hics-fm-backend-local:private_window_reuses_name_storage_without_suffix_or_truncation",
      "rust:hics-fm-backend-local:private_window_compares_exact_leaf_bytes_under_one_parent",
      "rust:hics-fm-backend-local:copy::execute::tests::private_window_rejects_growth_before_rename_can_hide_it",
      "rust:hics-fm-backend-local:copy::execute::tests::private_window_stops_without_publishing_changed_or_cancelled_sources",
      "rust:hics-fm-backend-local:namespace::tests::only_local_copy_returns_fresh_reopened_snapshot"
    ],
    "remaining": "Нужна референсная серия 30 попыток на одном SHA. Предыдущие 245,21 мс против 136,24 мс превышали оба порога."
  },
  {
    "id": "REQ-PERF-201",
    "status": "partial",
    "criteria": [
      20,
      22
    ],
    "implementation_evidence": [
      "docs/implementation/audits/fast29-batch-admission.md",
      "docs/implementation/audits/fast29-batch.md",
      "crates/hics-fm-backend-local/src/copy/execute.rs",
      "crates/hics-fm-backend-local/src/copy/targets.rs",
      "crates/hics-fm-backend-local/tests/copy_mounts.rs",
      "crates/hics-fm-backend-local/tests/copy_window.rs",
      "crates/hics-fm-backend-local/tests/copy_window_trace.py"
    ],
    "verification_evidence": [
      "rust:hics-fm-backend-local:copy::execute::tests::private_window_reopens_each_live_inode_after_source_swaps",
      "rust:hics-fm-backend-local:copy::execute::tests::private_window_rejects_growth_before_rename_can_hide_it",
      "rust:hics-fm-backend-local:copy::execute::tests::private_window_stops_without_publishing_changed_or_cancelled_sources",
      "rust:hics-fm-backend-local:namespace::tests::only_local_copy_returns_fresh_reopened_snapshot"
    ],
    "remaining": "Нужны трасса прямого VFS с 5000 передачами и отдельная серия ≤120 мс."
  },
  {
    "id": "REQ-SEC-020",
    "status": "partial",
    "criteria": [
      44,
      44
    ],
    "implementation_evidence": [
      "docs/implementation/audits/fast29-batch-admission.md",
      "docs/implementation/audits/fast29-batch.md",
      "crates/hics-fm-backend-local/src/copy/reopen.rs",
      "crates/hics-fm-backend-local/src/copy/source_check.rs",
      "crates/hics-fm-backend-local/src/copy/execute.rs",
      "crates/hics-fm-backend-local/tests/copy_reopen_trace.py"
    ],
    "verification_evidence": [
      "rust:hics-fm-meta:file::tests::metadata_rejects_redirects_and_keeps_original_inode",
      "rust:hics-fm-storage:shares::isolated::tests::unexpected_open_descriptor_refuses_worker_entry",
      "rust:hics-fm-backend-local:copy::reopen::tests::detached_pin_keeps_read_only_cursor_and_rejects_replacement_link",
      "rust:hics-fm-backend-local:copy::reopen::tests::direct_reopen_requires_same_inode_kind_and_mount",
      "rust:hics-fm-backend-local:portal_copy_uses_only_the_granted_inode",
      "rust:hics-fm-backend-local:copy::tests::path_replacement_does_not_switch_pinned_source",
      "script:ownership-kvm-file",
      "rust:hics-fm-backend-local:copy::tests::owner_sgid_sticky_and_privilege_bits_follow_the_required_stage_order"
    ],
    "remaining": "Нужны трассы copy на 6.18 и новом ядре. Числовой переход resolve=0 при EINVAL и полнота покрытия остальных операций остаются открытыми."
  },
  {
    "id": "REQ-SEC-021",
    "status": "partial",
    "criteria": [
      44,
      45
    ],
    "implementation_evidence": [
      "docs/implementation/audits/fast29-batch-admission.md",
      "docs/implementation/audits/fast29-batch.md",
      "crates/hics-fm-backend-local/src/copy/reopen.rs",
      "crates/hics-fm-backend-local/src/copy/source_check.rs",
      "crates/hics-fm-backend-local/src/copy/execute.rs",
      "crates/hics-fm-backend-local/tests/copy_reopen_trace.py"
    ],
    "verification_evidence": [
      "rust:hics-fm-meta:file::tests::metadata_rejects_redirects_and_keeps_original_inode",
      "rust:hics-fm-backend-local:copy::reopen::tests::detached_pin_keeps_read_only_cursor_and_rejects_replacement_link",
      "rust:hics-fm-backend-local:copy::reopen::tests::direct_reopen_requires_same_inode_kind_and_mount",
      "rust:hics-fm-backend-local:portal_copy_uses_only_the_granted_inode",
      "rust:hics-fm-backend-local:copy::tests::path_replacement_does_not_switch_pinned_source",
      "rust:hics-fm-backend-local:copy::reopen::tests::only_unknown_flag_allows_legacy_reopen",
      "rust:hics-fm-backend-local:copy::tests::rename_of_pinned_source_continues_operation",
      "rust:hics-fm-backend-local:copy::execute::tests::window_source_rewalks_swapped_parents_and_pins_leaf_links",
      "rust:hics-fm-vfs:resolution::tests::three_retries_only_for_unstable_resolution",
      "script:ownership-kvm-file"
    ],
    "remaining": "Нужны трассы copy на 6.18 и новом ядре. Числовой переход resolve=0 при EINVAL и полнота покрытия остальных операций остаются открытыми."
  },
  {
    "id": "REQ-VFS-032",
    "status": "partial",
    "criteria": [
      43,
      43
    ],
    "implementation_evidence": [
      "docs/implementation/audits/fast29-batch-admission.md",
      "docs/implementation/audits/fast29-batch.md",
      "crates/hics-fm-backend-local/src/copy/reopen.rs",
      "crates/hics-fm-backend-local/src/copy/source_check.rs",
      "crates/hics-fm-backend-local/src/copy/execute.rs",
      "crates/hics-fm-backend-local/tests/copy_reopen_trace.py"
    ],
    "verification_evidence": [
      "rust:hics-fm-storage:shares::tests::probe_refuses_redirected_ancestor_and_foreign_mount_id",
      "rust:hics-fm-vfs:mounts::volume::tests::device_alias_uses_path_handle",
      "rust:hics-fm-backend-local:copy::reopen::tests::detached_pin_keeps_read_only_cursor_and_rejects_replacement_link",
      "rust:hics-fm-backend-local:copy::reopen::tests::direct_reopen_requires_same_inode_kind_and_mount",
      "rust:hics-fm-backend-local:portal_copy_uses_only_the_granted_inode",
      "rust:hics-fm-backend-local:copy::tests::path_replacement_does_not_switch_pinned_source",
      "rust:hics-fm-backend-local:copy::tests::rename_of_pinned_source_continues_operation",
      "rust:hics-fm-backend-local:permission_edit::tests::revoked_setgid_is_not_reapplied_to_the_same_inode",
      "script:ownership-kvm-file"
    ],
    "remaining": "Нужны трассы copy на 6.18 и новом ядре. Числовой переход resolve=0 при EINVAL и полнота покрытия остальных операций остаются открытыми."
  },
  {
    "id": "REQ-VFS-033",
    "status": "partial",
    "criteria": [
      42,
      42
    ],
    "implementation_evidence": [
      "docs/implementation/audits/fast29-batch-admission.md",
      "docs/implementation/audits/fast29-batch.md",
      "crates/hics-fm-backend-local/src/copy/reopen.rs",
      "crates/hics-fm-backend-local/src/copy/source_check.rs",
      "crates/hics-fm-backend-local/src/copy/execute.rs",
      "crates/hics-fm-backend-local/tests/copy_reopen_trace.py"
    ],
    "verification_evidence": [
      "rust:hics-fm-backend-local:copy::reopen::tests::only_unknown_flag_allows_legacy_reopen",
      "rust:hics-fm-backend-local:copy::reopen::tests::detached_pin_keeps_read_only_cursor_and_rejects_replacement_link",
      "rust:hics-fm-backend-local:copy::tests::rename_of_pinned_source_continues_operation",
      "rust:hics-fm-backend-local:copy::execute::tests::window_source_rewalks_swapped_parents_and_pins_leaf_links",
      "rust:hics-fm-vfs:resolution::tests::three_retries_only_for_unstable_resolution",
      "rust:hics-fm-vfs:mounts::volume::tests::device_alias_uses_path_handle",
      "rust:hics-fm-storage:shares::tests::probe_refuses_redirected_ancestor_and_foreign_mount_id"
    ],
    "remaining": "Нужны трассы copy на 6.18 и новом ядре. Числовой переход resolve=0 при EINVAL и полнота покрытия остальных операций остаются открытыми."
  }
]
```

## Состояние матриц

Ветка содержит семь матриц в [criteria](criteria/). Сохранены прежние
наблюдения, SHA и неуспешные замеры. Новые строки помечены NOT RUN.
Для OPS-132 и PERF-201 абсолютная граница равна 120 мс. Сравнение
с 1,5× cp относится к PERF-171. Историческая серия b23b79e3 дала 245,21 мс
и 136,24 мс соответственно. Для неё 1,5× cp равно 204,36 мс. Оба порога
превышены. Источник — [протокол замеров](../BATCH_COPY_MEASUREMENTS.md).
Этот результат не характеризует производительность 0f6d85f2.

| ID | Проверки в дополнение к прежним | Необходимое подтверждение |
|---|---|---|
| REQ-OPS-132 | Строки 21–25, copy_mounts, copy_window, slow-copy и COPY | Отказ до записи, корректный прогресс и отмена при замедлении, конфликт, реальные сетевой, FAT, NTFS и зависший тома, бюджет |
| REQ-PERF-171 | Строки 18–20, тесты порогов и серия bench | Чистый SHA, эталонный CI, 30 попыток, оба порога |
| REQ-PERF-201 | Строки 20–22, copy_window_trace и batch-trace | Передачи процесса VFS отдельно от cp, rsync и F5, сверенные байты и отдельная серия без трассировки |
| REQ-SEC-020 | Строка 44, copy::reopen, portal и замена имени | Сохранение закреплённого файла и проверка остальных операций по общей матрице |
| REQ-SEC-021 | Строки 44–45, проверка ограничений и отказов | Отсутствие открытия с ослабленными ограничениями на всех поддерживаемых ядрах |
| REQ-VFS-032 | Строка 43 и адресная сверка fd | Трассы всех операций внутри тома, включая публикацию |
| REQ-VFS-033 | Строка 42, контроль EAGAIN и подмена имени | Ограничения openat2, не более трёх повторов, отдельная реальная гонка rename |

### Допуск и безопасность

До 0f6d85f2 прямой copy_private_window полагался на проверку назначения и
при зарегистрированном обработчике исключал сетевые источники. Функция
listing_volume::network не исключает vfat, exfat и ntfs3. Без обработчика
эта проверка вообще не выполнялась. Вызов существующего batch_readable
теперь предшествует первой мутации. Он проверяет родительские каталоги,
допуск монтирования, типы и доступ к файлам. Проба ограничена двумя
слотами и 100 мс. Превышение времени даёт пустой ответ до записи.
Состояние исходного контекста проверяется отдельно, чтобы не потерять
отмену. Сохраняются проверки во время исполнения. На одно окно приходится
один вызов copy_private_window, отдельный предварительный запрос чтения
и одна задача записи. Дополнительная работа требует нового замера.

В copy_mounts синтетична только таблица монтирования. Восемь отказов
включают отключённый ext4. Для проверки ложного отказа предусмотрена
полностью локальная контрольная пара. Пофайловое продолжение в этом
тесте вызвано явно. Проверка автоматического перехода и физические
испытания остаются самостоятельными. Синтетический тест не доказывает,
что зависший системный вызов завершился после отмены ожидания.

При открытии после EINVAL на 6.18 сохраняется числовой переход по
ссылке procfs с resolve=0. Он находится в ProcDirectory::open_numeric,
проверено по git show 18578ab2:./crates/hics-fm-backend-local/src/namespace.rs.
Отдельная проверка числового компонента не атомарна с открытием.
Положительная проверка совместимости legacy подтверждает только выбранную
последовательность. Для строгих SEC-021 и VFS-033 это по-прежнему пробел.
Нельзя заменить открытие на dup с общей позицией или поиск по старому
имени после удаления. Передача включает только copy. Другие операции
и системные помощники требуют собственных свидетельств.

В [PATH-17b16dd7](PATH-17b16dd7.md) описаны исторические тесты cf219.
В SEC-020 и SEC-021 строка 42 переведена в NOT RUN с сохранением прежних
наблюдений. На 18578ab2 inotify регистрируется через частный cwd,
а тест namespace::tests::watch_path_rejects_regular_targets_and_substituted_entries
удалён. На интеграции отдельно проверить следующие замены из соседнего среза

```bash
cargo test --locked --offline -p hics-fm-vfs --lib resolution::tests::descriptor_leaf_must_be_a_procfs_link -- --exact
cargo test --locked --offline -p hics-fm-backend-local --lib watch::tests::registration_rejects_regular_file_without_changing_cwd -- --exact
cargo test --locked --offline -p hics-fm-backend-local --lib watch::tests::registration_observes_pinned_directory_after_name_replacement -- --exact
```

В каждом случае нужен один реально исполненный тест. Привязка VFS-032
строки 41 восстановлена по тестам probe и UUID из того же отчёта.
Владелец и capability требуют маршрутов CTest и KVM из
[OWNER-FD-6b064049](OWNER-FD-6b064049.md), включая ownership-walk-fd.
Тест retry в VFS проверяет модель ошибки. Он не подтверждает нативную
ветвь C++ без соответствующего CTest.

## Выполненные проверки

План выдал DIAGNOSTIC для всех семи partial. Число стадий в порядке
таблицы составило 49, 28, 31, 107, 105, 106 и 100. В OPS-132 включён
сценарий COPY. До фактической проверки часть новых строк не войдёт
в план автоматически. Нельзя считать отсутствие их в плане успехом.

```bash
python3 -B scripts/acceptance.py --plan --requirements REQ-OPS-132 REQ-PERF-171 REQ-PERF-201 REQ-SEC-020 REQ-SEC-021 REQ-VFS-032 REQ-VFS-033
python3 -B crates/hics-fm-backend-local/tests/copy_reopen_trace.py --self-test
git diff --check
```

Проверены семь якорей ТЗ, формат матриц и привязки 36 различных проб
для открытых строк и дополненной VFS-032 строки 41. Для 28 Rust-проб
проверено наличие имён функций в исходниках соответствующих пакетов.
Это статическая проверка без перечисления бинарников libtest.
Чистые функции из check-security-tests.py подтвердили совпадение 194
обычных проб и отдельный набор из трёх KVM-проб. Перед переводом новых
SEC-строк в PASS интегратору необходимо одновременно сверить
qa/security/privilege-map.json с новым составом проб. Карту и реестр
эта ветка не меняет.

### Заявка на интеграционную проверку

Выполнять из hics-files на дисковой Btrfs под общей блокировкой QA.
Зависимости перечислены в Cargo.lock и packaging/arch/PKGBUILD.
Понадобятся strace, coreutils, rsync, util-linux и штатная сборка Qt.
Версия ядра и эталонное оборудование заданы в README и ТЗ. Журналы
и JSON сохранить у интегратора с SHA, версиями ядра и инструментов.

```bash
set -eu
export TMPDIR=/var/tmp/dpfm/tmp CARGO_TARGET_DIR=/var/tmp/dpfm/target-base CARGO_INCREMENTAL=0
cargo test --locked --offline -p hics-fm-backend-local --lib copy::
cargo test --locked --offline -p hics-fm-backend-local --test copy --test copy_window --test copy_mounts --test batch_access
cargo build --locked --offline --release -p hics-fm-testkit
python3 -B scripts/check-security-tests.py
```

Команды запуска прямой трассы, slow-copy и отдельной серии bench на
выделенном CI находятся в [fast29-batch](fast29-batch.md) в разделе
«Единая заявка интегратору». Там же приведена проверка роста источника
после FICLONE. Для проверки открытия использовать бинарник LOCAL_LIBTEST
той же сборки из инструкции fast29-proc. Повторить на 6.18 и новом ядре.

```bash
trace=$(mktemp "$TMPDIR/fast29-copy-reopen.XXXXXXXX")
case_name=copy::reopen::tests::detached_pin_keeps_read_only_cursor_and_rejects_replacement_link
strace -f -qq -s 512 -e trace=open,openat,openat2,readlinkat,statx -o "$trace" "${LOCAL_LIBTEST:?}" --exact "$case_name" --test-threads=1
python3 -B crates/hics-fm-backend-local/tests/copy_reopen_trace.py "$trace"
```

На поддерживающем O_EMPTYPATH ядре ожидаются direct direct, на 6.18
legacy legacy. Зафиксировать реальный результат и причины расхождения.
Синтетические проверки отбрасывают четвёртый повтор, EPERM вместо EINVAL,
подмену таблицы или номера fd, отсутствие проверки ссылки, открытие на запись
и снятие обязательных флагов.

Тяжёлые проверки этой веткой не выполнялись. До выдачи общих результатов
отсутствуют свежие замеры, трассы обоих ядер и подтверждение поведения
на реальных неподходящих томах. Выпуск протоколов и изменение статусов
выполняет только интегратор.

### Дополнительная проверка REQ-OPS-132 на настоящих томах

Отдельный тест copy_mounts_native не подставляет mountinfo, не монтирует
устройства и не создаёт файлы на внешних томах. Требуются две заранее
подготовленные пробы по 4096 байт со значением 0x5a в каждом байте.
HICS_FM_FAT_SAMPLE и HICS_FM_NTFS_SAMPLE должны указывать на абсолютные
пути обычных файлов без символьных предков на vfat и ntfs либо ntfs3
соответственно. FUSE с неопределённым fuseblk не подтверждает тип NTFS.
В TMPDIR нужна отдельная подходящая локальная дисковая ФС.

```bash
set -eu
export HICS_FM_FAT_SAMPLE="${HICS_FM_FAT_SAMPLE:?}"
export HICS_FM_NTFS_SAMPLE="${HICS_FM_NTFS_SAMPLE:?}"
log=$(mktemp "$TMPDIR/fast29-native.XXXXXXXX")
cargo test --locked --offline -p hics-fm-backend-local --test copy_mounts_native -- --ignored --exact native_sources_decline_before_local_prefix_and_resume_per_file --nocapture >"$log" 2>&1
grep -F 'test result: ok. 1 passed' "$log"
grep -F 'verified vfat with two individual copies' "$log"
grep -E 'verified ntfs3? with two individual copies' "$log"
```

Общий запуск без --ignored пропускает эту адресную проверку и не даёт ей
зачёта. Поэтому тест не объявлен автоматической rust-пробой. Для строки 21
нужен также его отдельный журнал с обоими маркерами и SHA. Тест сравнивает
mount ID закреплённого файла с таблицей, проверяет том родителя, отказ от
общего каталога назначения и смешанной пачки, положительный локальный
контроль, прогресс и байты двух пофайловых передач. После копирования
повторно проверяются устройство, inode и тип тома. Здесь не проверяются
сетевые отказы, зависание и автоматический выбор режима в приложении.
На этой ветке тест не выполнялся. Реальные файлы и соответствующие
результаты интеграции не предоставлены.
