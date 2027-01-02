# Локальное копирование после FICLONE

REQ-OPS-132, REQ-PERF-171 и REQ-PERF-201 остаются partial. База 3f7640ae.

В [предыдущих замерах](../BATCH_COPY_MEASUREMENTS.md) для 223b8d58
трасса Btrfs показала 5000 FICLONE. Для b23b79e3 медианы VFS и cp
составили 245,21 и 136,24 мс. Это разные серии. Доля времени на проверку
EOF отдельно не измерялась.

После успешного клонирования целого файла в анонимный private stage
на том же проверенном монтировании пропускается чтение одного байта
за ожидаемым EOF. Если все 5000 файлов удовлетворяют этим условиям,
по коду исключаются 5000 вызовов read_at без учёта повторов EINTR.
Длина клона до проверки не изменяется. verify_private_stage сверяет её
с исходной. Сразу после DataComplete сохраняются проверка отмены и паузы,
сверка размера и времён источника, перед публикацией остаётся принудительная
проверка. Для других монтирований, именованных файлов, обычного пути и
передачи без клонирования чтение за EOF сохранено.

Тест private_window_stops_without_publishing_changed_or_cancelled_sources
проверяет рост источника и отмену при открытии и после передачи,
включая отсутствие опубликованных файлов. Выбор FICLONE зависит от ФС.
Независимый аудит предложил переиспользовать буфер имени назначения.
Это отдельная гипотеза без замера стоимости аллокаций, здесь не применялась.

Локально выполнен git diff --check. Сборка, исполнение Rust-тестов,
замеры и единая приёмка переданы интегратору. Команды из hics-files
на дисковой Btrfs под общей блокировкой QA после интеграции

```bash
export TMPDIR=/var/tmp/dpfm/tmp CARGO_TARGET_DIR=/var/tmp/dpfm/target-base CARGO_INCREMENTAL=0
cargo test --locked -p hics-fm-backend-local --lib copy::
cargo test --locked -p hics-fm-backend-local --test copy_window
cargo build --locked --release -p hics-fm-testkit
for run in 1 2 3; do
    HICS_F01_SEED=87 "$CARGO_TARGET_DIR/release/hics-fm-testkit" verify many-small || exit 1
done
```

Сравнить с базой в тех же условиях, проверить содержимое, 79 окон,
отсутствие отката и отдельно трассу FICLONE и pread64 на смещении 4096.
Пороги составляют 120 мс и 1,5× cp. Нужны также референсный CI и
пофайловый прогресс медленного бэкенда. Журнал и mounted_read не менялись.

## Вторая волна поверх f1b31532

Для 1000 малых файлов при полном допуске получается 15 окон по 64 и
одно окно на 40. В sample тестового набора предел окна по размеру файла
равен 1 МиБ. Штатный many-large содержит 1000 файлов по 5 МиБ и вызывает
copy_file по одному. На него расчёт ниже не распространяется.

При зарегистрированном mounted_read на успешном пути admission вызывает
isolate один раз на окно и local_path для каждого источника. Получается
16 обращений к cached_plan для путей и 1000 через remote → mounted
для идентификаторов открытых дескрипторов. Это не число чтений mountinfo.
Каждый snapshot проверяет события монитора. Одна копия плана на всю группу
могла бы скрыть изменение поколения. Этот путь оставлен без изменений.
При выключенной регистрации обе проверки в admission пропускаются.

В 50cefd7d пропустили сверку после DataComplete для локального анонимного
файла. Это привело к регрессии. Несмотря на отсутствие операций переноса
владельца, ACL и xattrs, источник между двумя наблюдениями может измениться.
Экономия 1000 вызовов metadata отменена. Для 1000 успешных файлов снова
выполняются обе сверки на каждый файл и отдельная принудительная проверка
перед публикацией. Проверки каталога, места и синхронизация не менялись.

Тест дополнен ростом источника и отменой в MetadataApplied. Для всех
шести случаев требуется остановка до ModeApplied, чтобы тест не мог
пройти только за счёт финальной сверки. Команды интегратора выше остаются
в силе. Для сравнения первых 1000 файлов many-small использовать первые
1000 успешных публикаций из трассы, не экстраполировать время с 5000.
Локально выполнен git diff --check, ресурсные замеры не проводились.

## Исправление поверх 50cefd7d

После успешного приватного FICLONE раннее чтение за EOF пропускается.
Если источник вырос на DataComplete, к OwnerResolved можно вернуть длину,
изменить содержимое, восстановить mtime и переименовать файл. Обе поздние
сверки допускают изменение ctime при уходе inode с исходного пути.
Независимый аудит подтвердил последовательность по коду. Теперь check_source
безусловно проверяет источник до OwnerResolved. Проверки после MetadataApplied
и перед публикацией сохранены. Защита относится к изменениям, видимым
в точках сверки, и не гарантирует обнаружение всех конкурентных записей.

Тест private_window_rejects_growth_before_rename_can_hide_it увеличивает
файл на DataComplete. На случай продолжения он планирует на OwnerResolved
замену байтов с восстановлением длины и mtime и переименование. Ожидаются
SourceChanged, сохранённый увеличенный файл, отсутствие OwnerResolved
и пустой каталог назначения. Без клонирования рост может обнаружить read_at.
Для интегратора на дисковой Btrfs с переменными из начала документа

```bash
strace -f -e trace=ioctl,openat,openat2,pread64 cargo test --locked -p hics-fm-backend-local --lib private_window_rejects_growth_before_rename_can_hide_it -- --test-threads=1
```

Сверить один выполненный тест, O_TMPFILE и успешный FICLONE для его fd.
Локально проверен diff, исполнение теста и трассировка переданы интегратору.

## Подготовка к интеграции поверх 8db23407

REQ-OPS-132, REQ-PERF-171, REQ-PERF-201 остаются partial. Полная
приёмка и запись результатов с SHA интеграции принадлежат интегратору.

### Реализация и границы

До запуска работника Destination хранит URI и смещение проверенного имени.
Проверка уникальности и публикация читают один и тот же байтовый суффикс.
Имя с завершающим нулём живёт в буфере окна до конца execute. При 5000
именах до 255 байт в 79 окнах создаются 79 буферов имён вместо 5000
отдельных CString. Это расчёт по коду, без оценки выигрыша времени.
Длинное имя не обрезается. Проверки источника, допуска монтирования,
конфликтов, свободного места и публикации сохранены.

* private_window_reuses_name_storage_without_suffix_or_truncation
  проверяет переход от 255 байт к одному, сырые байты, NameTooLong при
  256 байтах и неизменный опубликованный префикс. Нужна дисковая ФС
  с пределом компонента 255 байт и поддержкой произвольных байтов.
* declined_window_preserves_per_file_progress_and_cancellation проверяет
  пустой отказ при включённом прогрессе, две явные пофайловые операции
  разной длины и отмену третьей без новой попытки. Автоматический выбор
  режима при медленном монтировании проверяется отдельно в slow-copy.
* Независимый аудит указал на слишком широкую проверку Err третьего файла.
  Теперь тест требует NameTooLong. Остальные результаты Rust пока неизвестны.
* copy_window_trace.py сопоставляет отчёт verify и публикации потоков VFS.
  Корень определяется по execve, потоки по успешным clone/clone3 с
  CLONE_THREAD. Вызовы дочерних cp и rsync исключены. Используются
  существующие batch_result и transfers, включая проверку соответствия
  fd при AT_EMPTY_PATH. При резервном AT_SYMLINK_FOLLOW парсер проверяет
  порядок, но не доказывает тождество fd по тексту ссылки. Счётчик окон
  берётся из testkit. Время под strace для оценки бюджета не используется.

### Выполненные лёгкие проверки

Из hics-files прошли оба выбранных теста граничных значений и комплектности
отчётов, контроль парсера публикаций, синтетическая проверка принадлежности
потоков и git diff --check. Эти проверки не измеряют файловую систему.

```bash
python3 -B scripts/test-copy-perf.py Gate.test_trace_and_batch Gate.test_dedicated_batch_requires_every_window_and_exact_medians
python3 -B -c 'from runpy import run_path; run_path("qa/folder-state/batch-trace.py")["check_parser"]()'
python3 -B crates/hics-fm-backend-local/tests/copy_window_trace.py --self-test
git diff --check
```

### Единая заявка интегратору

На чистой интеграционной ревизии под общей блокировкой QA с окружением
из первого раздела выполнить указанные там тесты Rust, сборку release
и проверку роста источника из предыдущего раздела. Для прямого VFS
на дисковой Btrfs выполнить следующие команды из hics-files. Каталог
вывода отдельный для каждого запуска. Не использовать трассу как образец
латентности. Подставить путь собранного GUI в HICS_GUI для slow-copy.

```bash
set -eu
out=$(mktemp -d "$TMPDIR/fast29-batch.XXXXXXXX")
printf '%s\n' "$out"
git rev-parse HEAD >"$out/revision"
kit="$CARGO_TARGET_DIR/release/hics-fm-testkit"
HICS_F01_SEED=87 strace -ff -qq -s 512 -e trace=execve,clone,clone3,ioctl,copy_file_range,linkat -o "$out/calls" "$kit" verify many-small >"$out/verify.json"
python3 -B crates/hics-fm-backend-local/tests/copy_window_trace.py "$out"
bash qa/folder-state/layout.sh "${HICS_GUI:?}" "$out/slow-copy" slow
```

Только на выделенном референсном исполнителе CI с тем же SHA и release
выполнить серию без strace. Сохранить отчёт даже при превышении бюджета.

```bash
out=$(mktemp -d "$TMPDIR/fast29-series.XXXXXXXX")
printf '%s\n' "$out"
HICS_F01_RUNNER=dedicated HICS_F01_SEED=3841 "$CARGO_TARGET_DIR/release/hics-fm-testkit" bench many-small >"$out/bench.json" &&
python3 -B scripts/check_copy_series.py "$out/bench.json" bench
```

Для каждой из 30 попыток требуются 79 окон, 5000 файлов без отката и
проверенные данные. Медиана VFS должна одновременно укладываться в 120 мс
и 1,5× cp. Нужна проверка среды и чистоты SHA. Локально по границам задачи
не запускались Cargo build/test, нагрузка, GUI, удалённые задания или полная
приёмка. Свежих измерений и доказательства выполнения бюджетов здесь нет.

## Повторное открытие источника поверх 2549a5cc

REQ-SEC-020, REQ-SEC-021, REQ-VFS-032 и REQ-VFS-033. Сопоставлены
namespace.rs и resolution.rs через git show feat/fast29-proc на a0fed216.
Общие модули не изменялись. Для проверки объединить оба среза.

После SourcePinned обычный файл открывается через namespace::confined
с самим fd и пустым именем. O_EMPTYPATH соответствует 1 << 26 в Linux
UAPI, как в resolution.rs соседнего среза. Сохраняются O_RDONLY, O_NOCTTY,
O_NONBLOCK, O_CLOEXEC, BENEATH, NO_MAGICLINKS, NO_SYMLINKS и NO_XDEV.
Общий retry_resolution допускает три повтора EAGAIN после первой попытки.
Независимый аудит указал, что у общего read_pin отсутствует NOCTTY и что
прямая замена потеряла бы сверку STATX_MNT_ID_UNIQUE.

После прямого открытия проверяются тип, устройство и inode. Когда доступно
исходное наблюдение с уникальным mount ID, требуется полное совпадение
LocalIdentity. Иначе сверяются два обычных mount ID живых fd. Принудительный
statx нового fd остаётся обязательным для исходного состояния. Наблюдение
при повторном открытии используется для этого только на том же проверенном
локальном монтировании. Проверки после передачи и перед публикацией сохранены.

Только EINVAL при попытке O_EMPTYPATH разрешает прежний путь Linux 6.18.
Ошибка не служит доказательством версии ядра. Перед числовым переходом
через ProcDirectory выполняется path_hint по живому fd. Полученное имя
сразу отбрасывается, включая случай портала. На базе 2549a5cc это readlinkat
в проверенной таблице. Проверка самого числового компонента через O_PATH,
NOFOLLOW, NO_XDEV, NO_SYMLINKS и тип procfs **зависит от интеграции a0fed216**.
Проба и переход выполняются раздельно, поэтому сверка идентичности после
открытия остаётся необходимой. На старом ядре финальный переход по magic
link всё ещё использует resolve=0. Это ограничение для полного соответствия
REQ-SEC-021 и REQ-VFS-033. Исходный пользовательский путь не открывается
повторно. При прямом открытии таблица procfs может ещё понадобиться для
резервной публикации. Этот блок не меняет правила linkat или copy_stream.

### Проверки интегратору

Из hics-files с дисковым TMPDIR и CARGO_TARGET_DIR из первого раздела,
после интеграции с feat/fast29-proc. Повторить на Linux 6.18 и на ядре
с O_EMPTYPATH. LOCAL_LIBTEST означает бинарник hics-fm-backend-local из
fast29-proc.md той же ревизии.

```bash
set -eu
cargo test --locked --offline -p hics-fm-backend-local --lib copy::
cargo test --locked --offline -p hics-fm-backend-local --test copy --test copy_window
trace=$(mktemp "$TMPDIR/fast29-reopen.XXXXXXXX")
case_name=copy::reopen::tests::detached_pin_keeps_read_only_cursor_and_rejects_replacement_link
strace -f -qq -s 512 -e trace=open,openat,openat2,readlinkat,statx -o "$trace" "${LOCAL_LIBTEST:?}" --exact "$case_name" --test-threads=1
python3 -B - "$trace" <<'PY'
from pathlib import Path
import re, runpy, sys
probe = runpy.run_path("scripts/test-path-boundaries.py")
log = Path(sys.argv[1]).read_text()
starts = [m.start() for m in re.finditer(probe["REOPEN"], log)]
if len(starts) != 2:
    raise SystemExit("expected detached O_PATH and writable grant attempts")
for start, stop in zip(starts, starts[1:] + [len(log)]):
    part = log[start:stop]
    probe["check"](part, [probe["REOPEN"]])
    for line in part.splitlines():
        if re.search(r'openat2\(\d+, "(?:\d+)?", ', line) and "O_PATH" not in line:
            if not all(flag in line for flag in ("O_RDONLY", "O_NOCTTY", "O_NONBLOCK", "O_CLOEXEC")):
                raise SystemExit("missing source access guard")
print("PASS copy reopen trace")
PY
```

Проверить один реально выполненный libtest, ветвь EINVAL на 6.18,
прямой успех без таблицы на новом ядре, отсутствие доступа к замене
и независимую позицию чтения. Тесты ошибок допуска, исчерпания EAGAIN
и несовпадения метаданных используют синтетические значения. Локально
выполнена статическая сверка и git diff --check. Сборку, libtest и
трассировки не запускал. Новых met нет.
