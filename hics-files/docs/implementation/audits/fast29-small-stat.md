# REQ-PERF-171 и REQ-PERF-201 · повторное открытие 5000 малых файлов

База 862b2a6c. В sample из hics-fm-testkit/src/main.rs набор many-small
содержит 5000 файлов по 4096 байт. При полном допуске это 78 окон по 64
и одно окно из 8 файлов. Профиль относится к прямому вызову VFS.
Изменение не затрагивает журнал, Qt, архивы и код namespace.

## Дублирование на базе

В private_window монтирование назначения проверено по открытому каталогу.
В execute при наличии его уникального mount ID вызывается
CopyObservation::read на O_PATH источника. На совпавшем локальном
монтировании после открытия читается принудительный statx нового fd с
полной LocalIdentity. Если таблица procfs ещё не создана, между этими
наблюдениями reopen_pin дополнительно вызывает PinIdentity::read на
обоих fd с маской STATX_TYPE|STATX_INO|STATX_MNT_ID. При наличии таблицы
CopyObservation::reopen уже обходился без этой пары.

В старом trace363 есть успешное открытие с пустым именем в private_window
на этом хосте. Фильтр не содержит statx. В copy357.trace строки 26–28
показывают пару обычных ID вокруг такого открытия на другом пути без
CopyObservation. Это подтверждает механизм, но не число вызовов many-small.
Новой трассы на 5000 файлов и сравнения времени на базе здесь нет.

## Изменение

Для проверенного локального монтирования с уникальным ID остаются
проверка типа по metadata живого fd до открытия, штатный
try_open_empty_path с ограничениями разрешения и повторов, сверка
устройства, inode, типа и полной LocalIdentity включая mount ID и birth
по AT_STATX_FORCE_SYNC нового дескриптора. До чтения данных выполняется
reopened_baseline. После передачи и перед публикацией проверки не менялись.
Без уникального ID либо на другом монтировании прежняя проверка сохранена.

При первом EINVAL общий helper возвращает None. Только тогда для открытия
источника создаётся ProcDirectory в слоте текущего окна. На первом файле
CopyObservation::reopen самостоятельно повторяет пробу флага. На следующих
файлах вызывается сразу этот штатный метод с той же таблицей. Это до
79 дополнительных EINVAL на старом ядре в обмен на повторное использование
таблицы. EAGAIN после исчерпания повторов и ошибки доступа передаются
вызывающему коду. Успех прямого открытия не требует procfs. Для резервной
публикации таблица по-прежнему может потребоваться отдельно.

Если на базе все 5000 файлов открывались без готовой таблицы и с полными
уникальными ID, расчёт даёт 10 000 исключённых statx. При уже открытой
таблице экономии на этом файле нет. Отдельно оценить пользу на ядрах
6.18 и 7.4. Порог 120 мс и отношение к cp из числа вызовов не следуют.

## Проверки

Локально выполнены план приёмки, rustfmt, контроль диагностик REQ-TEST-006,
git diff --check и синтетические контроли copy_small_stat.py --self-test.
Регрессия Rust последовательно удаляет три открытых файла, ставит на их
место симлинки и проверяет независимые байты, чтение без права записи
и свежий снимок при полном ID. Python проверяет дублирование обычных ID,
наличие уникального ID в ответе, новый fd, принудительную синхронизацию,
повторное использование таблицы и число публикаций. Это профиль расходов,
полный аудит разрешения путей ведётся отдельно. Rust и стенд не запускались.

Из hics-files под qa.lock на дисковой Btrfs или ext4 с уникальными mount ID,
актуальным strace, cp, rsync и штатным кэшем Cargo выполнить на кандидате

```bash
set -euo pipefail
export TMPDIR=/var/tmp/dpfm/tmp CARGO_TARGET_DIR=/var/tmp/dpfm/target-base CARGO_INCREMENTAL=0
cargo test --locked --offline -p hics-fm-backend-local --lib copy::reopen::tests::
cargo test --locked --offline -p hics-fm-backend-local --lib copy::execute::tests::private_window_
cargo test --locked --offline -p hics-fm-backend-local --test copy --test copy_window
cargo build --locked --offline --release -p hics-fm-testkit
kit="$CARGO_TARGET_DIR/release/hics-fm-testkit"
out=$(mktemp -d "$TMPDIR/fast29-small-stat.XXXXXXXX")
printf '%s\n' "$out"
git rev-parse HEAD >"$out/revision"
uname -r >"$out/kernel"
HICS_F01_SEED=87 strace -ff -qq -s 512 -e trace=execve,clone,clone3,openat2,statx,ioctl,copy_file_range,linkat -o "$out/calls" "$kit" verify many-small >"$out/verify.json"
python3 -B crates/hics-fm-backend-local/tests/copy_small_stat.py "$out"
```

Сохранить вывод с direct + legacy = 5000, tables ≤ 79 и полным отчётом
79 окон без fallback. Для отрицательного контроля снять такую же трассу
на базе и применить анализатор кандидата, ожидается отказ на duplicate
legacy mount observation при первом выполнении старой ветви. Для сравнения
задержек отдельно на выделенном стенде выполнить на обеих ревизиях
30 повторов штатного bench без strace

```bash
HICS_F01_RUNNER=dedicated HICS_F01_SEED=3841 "$kit" bench many-small >"$out/bench.json"
```

Нужна также общая приёмка по обеим матрицам. Статусы требований не менялись.
