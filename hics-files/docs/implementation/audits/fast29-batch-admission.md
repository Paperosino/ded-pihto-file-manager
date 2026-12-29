# Приёмка пакетного копирования и открытия источника

База 3f7640ae. Код допуска 0f6d85f275e3b1e1e58ec4a284adb243bccedc25.
Для проверки числовой ссылки требуется также feat/fast29-proc с проверкой
descriptor_link, сверенной через git show на 18578ab2. Сборка и результаты
должны относиться к единой интеграционной ревизии. Все семь ID открыты.

## Сверка интеграции ee684155

В requirements.json на ee684155 все семь ID имеют partial. Код copy
совпадал с 467e7945 до этой поправки. В namespace.rs интеграции
open_admitted уже вызывает open_empty_path, а при EINVAL проверяет
descriptor_link в той же таблице. Прежний copy сначала сам вызывал
openat2 и path_hint. На ветви EINVAL это две попытки пустого пути и
две таблицы для одного чтения. Вывод получен чтением кода, без strace.

Поправка поверх 467e7945 предназначена только для интеграции с
open_admitted и descriptor_link из ee684155 или их эквивалентом.
Отдельно на старом namespace этой ветки выпуск запрещён, поскольку
там reopen_pin открывает через procfs без строгой первой попытки и
проверки числовой ссылки. Теперь выбор пути делает namespace один раз.
Уже закреплённая при публикации таблица остаётся доступна следующему
источнику. Без таблицы reopen_pin дополнительно читает PinIdentity обоих
fd. Стоимость этих statx и создания временной таблицы на 6.18 требуется
измерить на общей ревизии по указанной ниже заявке OPS/PERF.

Проверки этой поправки

```bash
git diff --stat 467e7945 ee684155 -- 'crates/hics-fm-backend-local/src/copy*'
git show ee684155:./crates/hics-fm-backend-local/src/namespace.rs
python3 -B crates/hics-fm-backend-local/tests/copy_reopen_trace.py --self-test
git diff --check
```

Синтетический контроль прошёл, включая отклонение повторного EINVAL,
повторного осмотра ссылки и двух таблиц с разными fd. На общей сборке
обязательны команды libtest и strace ниже. Проба only_unknown_flag_allows_legacy_reopen
сопоставляет результат строгого открытия на текущем ядре с copy и проверяет
предел повторов. Она не вводит ошибки в ядро. Реальные трассы, замеры
и проверки томов остаются NOT RUN в этом срезе.

## OPS-132 после 1e8c9448

В пофайловом пути без таблицы публикации и без уникального mount ID
вызов reopen_pin уже сравнивает PinIdentity обоих живых fd. В namespace.rs
на 1e8c9448 и ee684155 это statx с TYPE, INO и MNT_ID, проверкой маски,
устройства, типа, inode и mount ID. Последующие два pinned_mount_id в
copy::reopen::verify запрашивали тот же MNT_ID на тех же fd с теми же
EMPTY_PATH и STATX_DONT_SYNC. Удалена эта пара. Сравнение уникального ID,
проверки inode и принудительное обновление перед чтением сохранены.
Выигрыш в числе вызовов следует из кода только для указанной ветви.
Обычное приватное окно с уникальным ID, FICLONE, durability и путь с
готовой таблицей не изменились. Ускорение по времени не измерено.

В команде strace ниже обязателен statx. Для каждого чтения ожидается
ровно одна успешная проверка PinIdentity на исходном fd до открытия
и одна на полученном fd после него, без отдельных запросов MNT_ID.
Для обеих ветвей пройдены синтетические контроли copy_reopen_trace.py
--self-test. Проверка на ядрах остаётся задачей интегратора.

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

Обычный workspace всегда проверяет два разных локальных источника,
байты, тип и режим 0600 обеих приватных копий. В ops сохраняется тест
разных родителей. Вторая локальная проба использует невалидный UTF-8 в
имени, пробел, буквальную последовательность %23 и двоичные данные с NUL.
Эти результаты не подтверждают гостевой сценарий.

Только HICS_FM_COPY_MOUNTS_GUEST=1 включает нативную ветвь обоих тестов.
Она требует HICS_FM_FAT_SAMPLE и HICS_FM_NTFS_SAMPLE с абсолютными путями
к доступным файлам на vfat и ntfs3 по 4096 байт 0x5a. Любая переменная
образца без флага, неизвестное значение флага, пропуск или недоступность
образца должны давать ошибку. Для строки 21 нужен отдельный журнал
гостевого запуска с SHA, двумя результатами libtest и тремя маркерами.
Тест сравнивает
mount ID закреплённого файла с таблицей, проверяет том родителя, отказ от
общего каталога назначения и смешанной пачки, положительный локальный
контроль, прогресс и байты двух пофайловых передач. После копирования
повторно проверяются устройство, inode и тип тома. Здесь не проверяются
сетевые отказы, зависание и автоматический выбор режима в приложении.
На этой ветке тест не выполнялся. Реальные файлы и соответствующие
результаты интеграции не предоставлены.

## REQ-PERF-172. F5 с прогрессом, 5000 × 4096 байт

Исходный критерий docs/spec/01-competitive-analysis.md:1144 требует ≤250 мс
сквозного времени. Серия b23b79e3 в BATCH_COPY_MEASUREMENTS.md даёт 1489 мс
normal при 87 синхронизациях журнала. Это исторический результат. Вычитать
из него медиану прямого VFS для оценки стоимости UI нельзя.

При каждом вызове run для двух локальных путей движок кодировал два URI
родителей, сортировал ключи и под общей блокировкой очищал реестр слабых
ссылок. Для 5000 успешных файлов из одной пары каталогов при окнах по 64
получалось 5000 обращений к реестру. Теперь при этих условиях их 79.
Это расчёт числа входов в код, без оценки времени и числа системных вызовов.
При другой ширине считать по фактическим окнам и сменам пар родителей.
В ee684155 предусмотрено расширение normal до 256 при ротации.
Нельзя требовать ровно 79 транзакций журнала от такого профиля.

WindowLog держит сильные ссылки только на последнюю пару мьютексов.
Они сохраняют записи Weak доступными для параллельных операций. Каждый
компонент проверяется EntryName::validate до сравнения сырых родительских
путей. При несовпадении ключи строятся заново. Захват остаётся по порядку
ключей с удалением дублей, отменой при ожидании и освобождением после
каждой мутации. Границы окна и срок владения блокировкой не увеличены.

Остались ожидание работника copy_file, Refresh опубликованного имени
с проверкой типа, идентичности и длины, ожидание писателя StepDone/Commit
и барьер окна. Перенос Refresh за следующую публикацию меняет момент
обнаружения подмены и границу выполненного префикса. Объединение ответов
писателя требует отдельной проверки отказа каждой записи и восстановления
неопределённых результатов. Сохранены барьеры strict, sync_all прямой
записи и правила normal. Журнал и Qt не изменялись.

Локально проверено совпадение исходного текста каждого изменяемого фрагмента
ops ровно один раз на ee684155 и 085c50a8 через python3 -B и git show.
Это не проверка сборки. На общей ревизии запустить из hics-files

```bash
cargo test --locked --offline -p hics-fm-ops --lib engine::copy_window::tests::window_reuses_gates_but_never_guards -- --exact
cargo test --locked --offline -p hics-fm-ops --test window_capacity --test copy
app="$CARGO_TARGET_DIR/release/hics-fm-app"
out=$(mktemp -d "$TMPDIR/perf172-batch-XXXXXXXX")
for i in 1 2 3; do
    bash qa/folder-state/layout.sh "$app" "$out/gui-$i" profile-normal || exit 1
done
bash qa/folder-state/layout.sh "$app" "$out/undo" grouped-normal
bash qa/folder-state/layout.sh "$app" "$out/strict" barriers
bash qa/folder-state/layout.sh "$app" "$out/normal" barriers-normal
strace -f -qq -T -e trace=fsync,fdatasync,syncfs -o "$out/sync.trace" bash qa/folder-state/layout.sh "$app" "$out/sync" profile-normal
```

Проверить ненулевое число тестов, 5000 пар содержимого, политику normal
в сохранённых намерениях, прогресс и время каждого прогона, Undo и strict.
Сопоставить на одном стенде до и после только дельты ops. Отдельно
сопоставить число и длительность синхронизаций с отчётом приложения.
Трасса охватывает также оболочку теста и дочерние процессы, все её вызовы
нельзя приписывать журналу. Время под strace не входит в бюджет.
Rust, F5 и трасса здесь NOT RUN. Нового основания для met нет.

## REQ-OPS-132. Гостевой стенд для строки 21

scripts/test-copy-mounts-guest.sh требует оба бинарника copy_mounts_native и
copy_mixed_window из Cargo JSON текущей интеграционной сборки. Нужен
принадлежащий запускающему пользователю динамический x86-64 ELF. Не искать
путь маской. Скрипт наследует qa.lock на fd 9 при совпадении inode,
иначе открывает сам. В обоих случаях обязателен flock -n 9. Требуются доступ к KVM, QEMU, kmod, zstd,
binutils, glibc, util-linux, e2fsprogs, dosfstools, mtools, ntfs-3g tools,
bash и coreutils. В ядре нужны встроенные virtio_blk, virtio_pci, ext4,
devtmpfs с автомонтированием и SysRq. Версии vmlinuz и модулей совпадают.

Из hics-files после сборки интегратором, COPY_MOUNTS_NATIVE содержит
путь executable для copy_mounts_native, COPY_MIXED_WINDOW для copy_mixed_window.

```bash
set -eu
export TMPDIR=/var/tmp/dpfm/tmp
out=$(mktemp -d "$TMPDIR/ops132-log.XXXXXXXX")
git rev-parse HEAD >"$out/revision"
sha256sum "${COPY_MOUNTS_NATIVE:?}" "${COPY_MIXED_WINDOW:?}" >"$out/binary.sha256"
for release in 6.18.68-1-cachyos-lts 7.4.0-3-cachyos; do
    HICS_FM_TEST_GUEST_RELEASE="$release" bash scripts/test-copy-mounts-guest.sh "$COPY_MOUNTS_NATIVE" "$COPY_MIXED_WINDOW" >"$out/$release.log" 2>&1
done
```

Образы создаются в закрытом каталоге TMPDIR и удаляются при выходе.
Хост заполняет только файлы образов через mcopy и ntfscp, затем сверяет
обратное чтение с 4096 байтами 0x5a. В госте исходные vfat и ntfs3 доступны
только для чтения, рабочая область на отдельном ext4. UID 1000 выполняет
по одному точному тесту из каждого бинарника. В каждом логе нужны версия
ядра, обе строки test с точным именем и ok, два результата по одному
passed без failed и ignored, а также ровно по одной строке

```text
verified vfat with two individual copies
verified ntfs3 with two individual copies
verified OPS mixed sources vfat ntfs3
PASS copy_mounts_native ext4 vfat ntfs3
```

Матрица OPS-132 должна разделять обычные rust-пробы и отдельный
script:copy-mounts на одной ревизии. Для гостевой строки требуются коды
выхода 0 и полные логи обоих ядер. Не переносить PASS локального профиля
в гостевую строку. Подключение stage и изменение матрицы у интегратора.

Здесь проверены bash -n внешнего и вложенного скриптов, отказ с кодом 2
без аргумента, с отсутствующим файлом и с /usr/bin/true, байтовый шаблон,
наличие vmlinuz и пути модулей для обеих версий. Ядро хоста 7.3.8 не имеет
установленного дерева модулей, поэтому версия задаётся явно. KVM и создание
образов здесь NOT RUN. Результат не доказывает поведение физического USB
при извлечении и не заменяет проверку скорости.

### Проверка перехода в OperationEngine для REQ-OPS-132

Первый бинарник copy_mounts_native остаётся самостоятельной проверкой
backend. Для local-a и local-b теперь обязательны обычные файлы без
симлинков, режим 0600 и точные байты first. Его ручное продолжение после
отказа private_window не доказывает автоматического выбора движка.

Отдельный тест copy_mixed_window передаёт ровно одно окно реальному
OperationEngine. Наблюдатель делегирует запросы LocalBackend и регистрирует
порядок вызовов. Проба назначений доступна, а stat_siblings для источников
из разных каталогов возвращает None. Далее без повторного вызова движка
нужны для каждого файла отдельный stat источника, завершённое копирование
с попытками 1 и 2 и прогрессом 5/5 и 4096/4096, затем stat назначения.
Проверяются фактические байты, два результата и Committed после повторного
открытия журнала. Этот переход касается группового чтения метаданных
внутри принятого окна. Отказ всего окна до входа в движок обрабатывает
Qt в copy_dispatch.rs. Проверка не доказывает сквозной выбор F5.

Обычная проверка в чистом окружении без флага и обеих переменных
образцов. Ожидаются один тест backend и два теста ops без пропусков.

```bash
cargo test --locked --offline -p hics-fm-backend-local --test copy_mounts_native
cargo test --locked --offline -p hics-fm-ops --test copy_mixed_window
```

Для каждого ядра требуются два отчёта с одним выполненным тестом каждый
и явный успех mixed_mounts_fall_back_to_individual_source_observations.
Синтаксис обоих сценариев bash и отказы с неверными аргументами проверены.
Rust и KVM в этой ветке не запускались.

## Сверка cb5005ac и дельта 97be7af2

Область REQ-OPS-132, REQ-PERF-171, REQ-PERF-201. На cb5005ac файлы
src/copy*, tests/copy_reopen_trace.py и тесты гостя совпадают с 1e25ba5a.
Сравнение git diff --stat cb5005ac 97be7af2 по файлам дельты даёт только
четыре изменённых файла. Включать только дельту поверх общей реализации
namespace::reopen_pin с PinIdentity и open_admitted. Ветка автора содержит
более старый namespace и самостоятельно не является кандидатом к выпуску.

### Наблюдение и границы

В интеграционных данных /var/tmp/dpfm/integrate-b4a0255c/copy357.trace
на строках 26–29 и 35–38 видны две прямые операции открытия. В каждой
после сравнения PinIdentity выполнялся ещё один statx на полученном fd
с AT_STATX_DONT_SYNC и STATX_ALL|STATX_MNT_ID_UNIQUE. Это два наблюдения
в тесте закреплённого источника, не замер серии на тысяче файлов.

В verify many-large (1000 × 5 МиБ) testkit пропускает private_window из-за
порога 1 МиБ и передаёт private_data без expected_source. Для этой ветви
нет предварительного CopyObservation. Оба PinIdentity уже сопоставлены
по типу, устройству, inode и mount ID. Промежуточный снимок не выдавался
вызывающему коду. Убрано одно чтение на файл при этом условии. Для 1000
успешных вызовов данного пути расчёт даёт 1000 исключённых statx.
Сразу после SourceOpened остаётся принудительный statx нового fd с
проверкой типа, inode, размера и времён до StageOpened. Проверки после
передачи и перед публикацией сохранены. Отдельная регрессия меняет размер
в SourceOpened и требует SourceChanged до создания временного файла.

Для первых 1000 малых файлов в verify many-small действует другой путь.
При доступном уникальном mount ID там есть CopyObservation и изменение
не сокращает работу. Свежего профиля этого участка в cf357 нет. Нельзя
пересчитывать эту дельту в ускорение или зачёт порога 5000 × 4 КиБ.

### Пробы OPS-132

В cf348.log строка 44 даёт 1949 passed, 4 skipped, 0 failed по workspace.
Именной разбивки для строк 21–24 там нет. В guest349-6.18.68-1-cachyos-lts
и guest349-7.4.0-3-cachyos есть обе проверки образцов, маркер OPS,
два успешных результата по одному тесту и завершающее размонтирование.
Это подтверждает предыдущие гостевые запуски. Они не относятся к 97be7af2.
Для новой ревизии в строке 21 сохранить обе существующие пробы и приложить
результаты script:copy-mounts на обоих ядрах. Для строки 22 остаются
slow-copy и GUI COPY. Строкам 23–24 нужны адресные проверки источника
и имён. Строка 25 требует отдельной серии на эталонной машине.

Локально git diff --check, штатный hook, REQ-TEST-006 и синтетический
copy_reopen_trace.py --self-test прошли. Новая проверка на старом
copy357.trace отклонила именно лишний кэшированный statx. Rust, KVM,
сквозные прогоны и временные измерения здесь не выполнялись.

### Минимальная заявка интегратору

Из hics-files после применения 97be7af2 на общей ревизии. Для сравнения
использовать на одной машине release testkit отдельно от cb5005ac и от
ревизии с дельтой. Достаточно одного verify каждой формы на каждой версии
для подсчёта системных вызовов. Это не временная приёмка. Требуются
дисковый TMPDIR, ≥11 ГиБ доступного места, cp, rsync и strace.
В LOCAL_LIBTEST передать точный бинарник libtest backend-local этой сборки.

```bash
set -euo pipefail
export TMPDIR=/var/tmp/dpfm/tmp CARGO_TARGET_DIR=/var/tmp/dpfm/target-base CARGO_INCREMENTAL=0 HICS_F01_SEED=87
cargo test --locked --offline -p hics-fm-backend-local --lib copy::
cargo test --locked --offline -p hics-fm-backend-local --test copy --test copy_mounts --test copy_window
out=$(mktemp -d "$TMPDIR/copy-profile.XXXXXXXX")
echo "$out"
git rev-parse HEAD >"$out/revision"
case_name=copy::reopen::tests::detached_pin_keeps_read_only_cursor_and_rejects_replacement_link
strace -f -qq -s 512 -e trace=open,openat,openat2,readlinkat,statx -o "$out/reopen" "${LOCAL_LIBTEST:?}" --exact "$case_name" --test-threads=1
python3 -B crates/hics-fm-backend-local/tests/copy_reopen_trace.py "$out/reopen"
cargo build --release --locked --offline -j1 -p hics-fm-testkit
kit="$CARGO_TARGET_DIR/release/hics-fm-testkit"
for name in many-large many-small; do
    mkdir "$out/$name"
    strace -ff -qq -s 512 -e trace=execve,clone,clone3,openat2,statx,ioctl,copy_file_range,linkat -o "$out/$name/calls" "$kit" verify "$name" >"$out/$name/verify.json"
done
python3 -B crates/hics-fm-backend-local/tests/copy_window_trace.py "$out/many-small"
```

В many-large проверить fallback=1000, items=0 и windows=0. В потоках
VFS выделить последовательности PinIdentity → открытие → PinIdentity.
Между второй проверкой и FORCE_SYNC того же fd не должно оставаться
DONT_SYNC с полным набором полей. Для many-small проверить 79 окон,
5000 публикаций, отсутствие fallback. Для сравнительного профиля первых
1000 файлов нужны только потоки testkit из copy_window_trace.py, без
дочерних процессов cp и rsync. Сопоставлять по номеру назначения 0–999,
не по порядку завершения потоков. Для времени использовать отдельную
серию bench без strace из основной заявки.
