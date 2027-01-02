# Локальные операции, большие каталоги и профили копирования

28.12.2026. От d72cf6df, движки 7302dce163d6de38408d4d300e44e7eb501253e0 и профили 4771448f8a50e07d11a9967f080df47d96242d51. Патч этих двух коммитов проверен командой git apply --check --cached во временном индексе от 180e4b21. Это проверка совместимости текста изменений. Сборку и измерения новой версии должен выполнить интеграционный стенд. Бюджеты, реестр, матрицы и правила допуска не менялись.

## REQ-PERF-171, REQ-PERF-172 и REQ-OPS-132

В [журнале измерений](../BATCH_COPY_MEASUREMENTS.md) последняя серия b23b79e3 в дереве 180e4b21 даёт для 5000 × 4096 байт медианы VFS 245,21 мс и cp 136,24 мс. Это примерно 1,80× при пределе 1,5×. Превышение абсолютной границы составляет 125,21 мс, относительной 40,85 мс. F5 normal с прогрессом 1489 мс при бюджете 250 мс, 87 синхронизаций журнала. Матрицы сохраняют и другую серию 248,30 / 130,20 / 1783 мс. Ни одна из этих серий не измеряет 7302dce1.

- В copy/admission.rs после побайтовой проверки общего родителя в множество уникальных назначений поступает только имя. В namespace.rs rustix::path::DecInt хранит числовой компонент fd без String. Сохранены повторное открытие, проверка mount ID и inode, контроль разрешения пути, ctime и синхронизация.
- В sys/native.rs синхронный statx использует локальный массив для путей до 255 байт включительно. Пустое имя по-прежнему использует AT_EMPTY_PATH. Длинные пути получают CString. Обе ветви отвергают внутренний NUL. Для io_uring имена по-прежнему принадлежат запросам до подтверждённого завершения.
- В listing.rs очередная порция наблюдается на месте в исходном векторе. Массивы ссылок и признаков видимости ограничены 63 записями. На удалённом томе обрабатывается одна запись за раз. Семантика исчезнувших записей, разрешений на удалённые запросы, отмены и предела выдачи сохранена.
- Резервный buffered-путь растёт до размера текущего диапазона с потолком 256 КиБ. Хвост разреженного файла ограничен остатком. Для 4 КиБ запрашивается 4 КиБ вместо 256 КиБ. Эта экономия не относится к успешному FICLONE. Скорость VFS и F5 по размеру буфера предсказать нельзя.

### Проверка движка

На выделенном исполнителе из hics-files под общей блокировкой с дисковым TMPDIR, MemoryMax=3G, MemorySwapMax=0, CPUQuota=125%, CARGO_INCREMENTAL=0 и CARGO_BUILD_JOBS=1 выполнить следующее. В каждой фильтрованной проверке убедиться в ненулевом количестве тестов. Использовать release-бинарники одной ревизии для сравнения с b23b79e3.

```bash
cargo test --locked --offline -j1 -p hics-fm-backend-local --lib -- mixed_listing_keeps_observations_aligned buffered_extents_grow_only_when_needed stat_paths_preserve_bytes_across_stack_cutoff regular_pin_requires_numeric_magic_link stalled_admission unknown_batch
HICS_FM_DISABLE_IO_URING=1 cargo test --locked --offline -j1 -p hics-fm-backend-local --lib -- mixed_listing_keeps_observations_aligned unknown_batch
cargo test --locked --offline -j1 -p hics-fm-backend-local --test copy_window --test batch_access --test copy --test listing
out=$(mktemp -d "$TMPDIR/perf-owner-XXXXXXXX")
for i in 1 2 3; do
    HICS_F01_SEED=87 "$CARGO_TARGET_DIR/release/hics-fm-testkit" verify many-small > "$out/vfs-$i.json"
    bash qa/folder-state/layout.sh "$CARGO_TARGET_DIR/release/hics-fm-app" "$out/gui-$i" profile-normal
done
python3 -B qa/folder-state/batch-trace.py "$CARGO_TARGET_DIR/release/hics-fm-app" --parent "$out"
```

Сверить по каждому VFS-отчёту view_budgets.batch_result, 79 окон, 5000 элементов, ноль пофайловых переходов и обе границы. В F5 сверить содержимое и прогресс, отдельно подтвердить Undo. Трассу не включать в замер. Для OPS-132 дополнительно нужен реальный переход на пофайловый путь со сверкой прогресса на FAT, NTFS, сетевом и зависшем ресурсе и при диалоге конфликта. Фикстура таблицы монтирований этого не доказывает.

## REQ-ARCV-076 · чтение локального заголовка ZIP

28.12.2026. База d72cf6df. Сверка с 180e4b21 в backend-archive выявила
изменения только в archive_worker.rs. Здесь изменён общий local_payload в
src/lib.rs. Обработчик рабочих процессов и лимиты не менялись.

В [предыдущем групповом замере](../../qa/archive-076-grouped-ext4-sata.json)
распаковка 10 000 × 4 КиБ заняла около 1,044 с при пределе 1,2 с.
Все 13 сравнений уложились в лимиты. SATA не соответствует эталону.
Это данные до правки. Свежего замера нет.

При распаковке Store write_unpublished через payload_offset и payload_cursor
проверяет локальный заголовок перед sendfile. Для каждой корректной записи
local_payload теперь вызывает read_at один раз на 30 байт и длину имени
из центрального индекса (до 4096 байт). На 10 000 файлов это устраняет
10 000 вызовов read_at с позиционированием и выделением буфера. При коротком
чтении read_exact может обращаться к источнику повторно. Проверки флагов,
метода, длины и байтов имени, границы данных, CRC и синхронизация сохранены.
При физическом обрыве источника чтение может вернуть ошибку ввода раньше
проверки полей. Код TAR без локального заголовка не затронут.

### Проверки и остаток

rustfmt --check для lib.rs с skip_children=true и git diff --check прошли.
Ведущему в общей очереди на диске с ограничением ресурсов выполнить

```bash
cargo test --locked --offline -j1 -p hics-fm-backend-archive --lib tests::stream::local_header_and_name_share_one_read -- --exact
cargo test --locked --offline -j1 -p hics-fm-backend-archive
```

Первая проба считает вызовы Read для полного ответа, проверяет отказ до первого чтения за границей, пропуск
extra, обе ошибки длины, подмену байта, усечение и выход за границу.
Вторая охватывает общие пути чтения, редактирования и распаковки.
Сборка и тесты Cargo здесь не выполнялись. Для приёмки повторить [маршрут](../ARCHIVE_BUDGETS.md)
с release CLI и hics-fm-bench archive на NVMe/ext4 с FUSE, сверить все 13
порогов независимым check-archive-budgets.py, статус задания, JSON и JUnit
доверенного CI. Выигрыш времени и публикация пока не подтверждены.

Повторная обработка старого archive-076-grouped-ext4-sata.json валидатором дала Archive gate FAIL при 13 из 13 пройденных числовых сравнений. Причина — reference=false, nvme_node=null. Порог не изменялся.

## REQ-PERF-006

В crates/hics-fm-backend-local/benches/copy_profiles.py добавлен сбор двух профилей ядра копирования для [существующего плана §4](perf006-0901.md). Он требует чистое дерево, совпадение окружения с отчётом и неизменный SHA-256 бинарника. Повторные запуски с perf предназначены только для диагностики. Для many-small используется release testkit с seed 87, для f5 тот же debug/offscreen сценарий, что в chapter_bench. В обоих случаях анализируется только часть CPU-стеков с разрешённым символом hics_fm_backend_local::copy::. Профиль не показывает суммарное время ожидания fsync, работу GUI или полный интервал операции. Без кадров движка сбор завершается ошибкой.

Пройдены 3 теста нового маршрута с подменёнными исполнителями и 3 теста существующей проверки SVG. Также прошли check-unsafe-rationale.py, test-owner-boundary.py, инвентарь check-security-tests.py, rustfmt и штатный хук. На хосте отсутствуют perf, stackcollapse-perf.pl и flamegraph.pl. Сбор настоящих профилей и их публикация не выполнены.

```bash
bench=crates/hics-fm-backend-local/benches
python3 -B "$bench/test_copy_profiles.py"
python3 -B scripts/test-chapter-flames.py
```

На подготовленном непривилегированном исполнителе с инструментами FlameGraph и разрешённой записью CPU своего дочернего процесса под теми же лимитами и qa.lock использовать свежий REPORT из chapter_ci.py. В TMPDIR требуется дисковая Btrfs с запасом 30 ГиБ. Проверить наличие символов и происхождение обоих бинарников. Сохранить квитанции отдельно от графиков.

```bash
set -eu
graphs=$(mktemp -d "$TMPDIR/copy-graphs-XXXXXXXX")
for route in many-small f5; do
    python3 -B "$bench/copy_profiles.py" "$REPORT" "$route" "$CARGO_TARGET_DIR" "$graphs" > "$graphs-$route.json"
done
```

После добавления остальных 57 профилей выполнить scripts/chapter_flames.py с REPORT и --verify для полного каталога. До проверки происхождения и приватности стеков ничего не публиковать. Происхождение бинарника нельзя установить только по совпадению окружения.
