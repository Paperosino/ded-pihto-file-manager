# REQ-OPS-132 · границы доказательства пофайлового прогресса

База 0887c00657f9ccac475fc9da5953d83cd4f340ff. Проверены объекты 8ebcbc21 и 689febef без их слияния. В docs/spec/01-competitive-analysis.md:1066 при подмене бэкенда требуется корректный пофайловый прогресс. Для проверки уже есть изолированные сценарии. Новая копия пробы не нужна.

## Какие наблюдения уже есть

В docs/implementation/audits/criteria/REQ-OPS-132.json на базе 23 PASS, один FAIL и один NOT RUN. Это записи разных ревизий.

* Строки 271–285, cf362 на коде 88c0210c. В copy_window.rs тест declined_window_preserves_per_file_progress_and_cancellation проверяет ноль попыток до перехода на обычную копию, затем номера 1 и 2, размеры 4096 и 1, Finalizing, квитанции и байты. После отмены третьей попытки снимок не меняется. Здесь окно отклонено из-за наблюдателя, дальнейшие копии запрошены явно.
* Автоматический выбор проверяет script:slow-copy. Подмена fstatfs для каталога назначения задерживает ответ на 12 мс. Проба layout.cpp проверяет промежуточный рост, монотонность, 401 копию и ноль windowItems. После Undo внешний процесс проверяет исходники и прежнее содержимое назначения. cf362 фиксирует успех этой части. cf367 отдельно проверяет решение конфликта. Интерфейс может объединять уведомления, 401 сигнал UI не требуется.
* 689febef усиливает тот же запуск сверкой 401 пофайловой транзакции с объектами назначения до Undo и составом общей отмены. Журнал подтверждает публикации. Он не измеряет частоту уведомлений. Старый PASS не подтверждает новый анализатор.
* Строки 257–269, cf349 фиксирует реальные vfat и ntfs3 в гостях на ядрах 6.18.68 и 7.4.0. Поэтому общую строку remaining нельзя читать как отсутствие таких опытов вообще. copy_mounts.rs изолирует подмену таблицы монтирования в отдельном процессе. Проверка зависшего допуска в batch_access.rs удерживает слот и сохраняет работоспособность родительского контекста. Реальное зависание монтирования этими опытами не установлено.

## Что требует общей ревизии

8ebcbc21 изменяет проверку типа и прав на закреплённом дескрипторе источника. Проверка допуска нужна заново на общей ревизии. Для её планирования достаточно имеющихся заявок fast29-small-access и fast29-ops132. Первую трассу следует использовать совместно с fast29-small-stat только при наличии соответствующей дельты. На 0887c006 файла copy_small_stat.py нет. Время под трассировкой не оценивается.

В реестре записаны 245,21 мс VFS и 136,24 мс cp. В сводном FAIL матрицы приведены отдельно 248,30 мс VFS. Ни один результат не подтверждает ≤120 мс после 8ebcbc21. Последнее условие выделенной серии имеет NOT RUN. Отношение к cp проверяется дополнительно по REQ-PERF-171. Статус partial сохраняется.

## Проверки и передача

Локально из hics-files проверено равенство исходных файлов в точках применения и неизменность существующей пробы. Код операций, QA, реестр и протоколы не менялись.

```bash
git diff --exit-code 0887c006 8ebcbc21^ -- crates/hics-fm-backend-local/src/batch_access.rs
git diff --exit-code 0887c006 8ebcbc21 -- crates/hics-fm-backend-local/tests/copy_window.rs
git diff --exit-code 0887c006 689febef^ -- qa/folder-state/layout.cpp qa/folder-state/layout.sh
python3 -B -c 'import json,collections; print(collections.Counter(r["verdict"] for r in json.load(open("docs/implementation/audits/criteria/REQ-OPS-132.json"))["criteria"]))'
git diff --cached --check
```

Команды интегратору из hics-files после объединения обеих дельт. Использовать уже полученные результаты на том же SHA, без повторного запуска. Под штатной блокировкой QA с локальным кэшем Cargo, Qt6Quick, Qt6Test, Qt6DBus, g++, pkg-config, dbus-run-session, дисковым TMPDIR и бинарниками той же ревизии выполнить недостающее

```bash
set -euo pipefail
export TMPDIR=/var/tmp/dpfm/tmp CARGO_TARGET_DIR=/var/tmp/dpfm/target-base CARGO_INCREMENTAL=0
out=$(mktemp -d "$TMPDIR/ops132-events.XXXXXXXX")
git rev-parse HEAD > "$out/revision"
cargo test --locked --offline -p hics-fm-backend-local --lib batch_access::tests::
cargo test --locked --offline -p hics-fm-backend-local --test copy_window --test copy_mounts
bash qa/folder-state/layout.sh "$CARGO_TARGET_DIR/debug/hics-fm-app" "$out/slow" slow 2>&1 | tee "$out/slow.log"
for marker in 'INJECT destination fstatfs 12ms' 'PASS monotonic progress on slow destination' 'PASS 401 slow copy receipts match published objects and multipart Undo' 'PASS confirmed Undo removed 401 targets and preserved all originals'; do
    grep -Fxq "$marker" "$out/slow.log"
done
```

Только на выделенном дисковом стенде с cp и rsync без параллельной нагрузки

```bash
HICS_F01_RUNNER=dedicated HICS_F01_SEED=3841 "$CARGO_TARGET_DIR/release/hics-fm-testkit" bench many-small > "$out/many-small.json"
python3 -B scripts/check_copy_series.py "$out/many-small.json" bench
```

Проверить 30 попыток, по 79 окон и 5000 файлов без fallback, обе границы медианы. Локально Cargo-тесты, GUI, нагрузка и реальное зависание тома не запускались. Новых измерений нет.
