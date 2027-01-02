# REQ-OPS-132 — журнал пофайлового копирования при медленном ответе тома

База 5bb09a4e. Строка 1066 docs/spec/01-competitive-analysis.md требует пакетный локальный путь, сохранение семантики при отказе от него, пофайловый прогресс и 5000 × 4096 байт за ≤120 мс. По реестру на этой базе VFS 245,21 мс против cp 136,24 мс. Превышены и 120 мс, и 1,5× cp. Реальные FAT/NTFS и зависший том не подтверждены. Это прежние значения, свежих измерений здесь нет.

В crates/hics-fm-testkit/src/main.rs серия many-small вызывает LocalBackend.copy_private_window и резервный copy_file напрямую. Журнал ops в измерение не входит. Оснований менять его синхронизации по этим цифрам нет.

## Что добавлено к script:slow-copy

Раньше после Undo проверялись оставшиеся файлы, политика долговечности и сумма записей copy.part. Подмена одной записи дубликатом другой сохраняет сумму. Теперь перед подтверждением Undo проба сохраняет before-undo.jsonl и published.tsv в каталоге slow-copy/undo. Снимок делается после замера прогресса. Для каждого обычного файла назначения фиксируются имя, major, minor и inode через lstat.

Внешняя проверка slow-history.py требует 401 отдельную тройку op.begin, step.done, op.commit с уникальной операцией, правильными URI A → B, строгой политикой, размером и идентичностью публикации. Все copy.part должны образовать одну группу с полным набором тех же объектов без повторов и без исходного B/second. Прежние проверки монотонного прогресса, отсутствия пакетных элементов и состояния диска после Undo сохранены. Изменений приложения и формата журнала нет.

## Локально из hics-files

Прошли шесть проверок синтетических событий в памяти, включая смену устройства, неверный op, дубликат при сохранении количества, подмену inode в Undo и потерю части. Проверен синтаксис без запуска GUI.

```bash
python3 -B qa/folder-state/slow-history.test.py
bash -n qa/folder-state/layout.sh
g++ -fPIC -fsyntax-only qa/folder-state/layout.cpp $(pkg-config --cflags Qt6Quick Qt6Test Qt6DBus)
git diff --cached --check
```

## Заявка интегратору

Из hics-files на одной чистой интеграционной ревизии под блокировкой QA с отладочным приложением, Qt6Quick, Qt6Test, Qt6DBus, g++, pkg-config, dbus-run-session и зависимостями действующего script:slow-copy выполнить

```bash
set -euo pipefail
export TMPDIR=/var/tmp/dpfm/tmp CARGO_TARGET_DIR=/var/tmp/dpfm/target-base CARGO_INCREMENTAL=0
out=$(mktemp -d "$TMPDIR/ops132.XXXXXXXX")
git rev-parse HEAD > "$out/revision"
bash qa/folder-state/layout.sh "$CARGO_TARGET_DIR/debug/hics-fm-app" "$out/slow-copy" slow 2>&1 | tee "$out/slow.log"
for line in 'INJECT destination fstatfs 12ms' 'PASS monotonic progress on slow destination' 'PASS 401 slow copy receipts match published objects and multipart Undo' 'PASS confirmed Undo removed 401 targets and preserved all originals'; do
    grep -Fxq "$line" "$out/slow.log"
done
```

Для независимой проверки времени исключительно на выделенном дисковом стенде с release testkit той же ревизии, cp и rsync, без трассировки и параллельной нагрузки выполнить

```bash
HICS_F01_RUNNER=dedicated HICS_F01_SEED=3841 "$CARGO_TARGET_DIR/release/hics-fm-testkit" bench many-small > "$out/many-small.json"
python3 -B scripts/check_copy_series.py "$out/many-small.json" bench
```

Требуются 30 замеров каждого средства, по 79 окон и 5000 элементов VFS без fallback, обе проверки медианы. Сохранить JSON, ревизию, slow.log и каталог slow-copy. Подмена fstatfs с задержкой 12 мс проверяет управляемый отказ от пакетного пути. Она не доказывает работу на реально зависшем монтировании, FAT/NTFS или сети. GUI, нагрузка и Cargo-тесты здесь не запускались. Статус partial сохранён.
