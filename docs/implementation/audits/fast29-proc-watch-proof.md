# Inotify после 5bb09a4e

База `5bb09a4e9e569ab8cd657ce74ec5a9d35840bbd8`. Продуктовый код оставлен
без изменений. Проверены уже вошедшие f7f7e5c4 (каталог), e3f041a8
(mountinfo) и 56472511 (идентичность cwd вызывающего потока по dev и ino).
В рабочем Rust-коде `sys/inotify.rs` единственные имена для установки
меток — точка и mountinfo. Вызов add_mask из copy.rs находится в cfg(test).
В application.cpp абсолютное имя использует DirectoryReadProbe для smoke.
Это границы вывода о рабочих наблюдателях.

Пробел был в подтверждении. В test-path-boundaries.py достаточно было встретить
три успешных вызова по порядку, даже из разных потоков и с другим fd.
Для обычного файла было достаточно unshare. Новая проверка связывает системные
вызовы в трёх уже существующих пробах, сохраняя все 11 имён. Проверяет также
закрытие и замену через close, close_range, dup2 и dup3 до использования fd.
Старые журналы без этих вызовов и inotify_init1 для этой проверки неполны.

## Матрица остатка

| Норма | Наблюдение для приёмки | Остаток |
| --- | --- | --- |
| REQ-SEC-020, §20 стр. 130 | В WATCH до unshare исходный initial переименован в moved. Отдельный TID успешно делает CLONE_FS, fchdir на полученный fd и ставит IN_ONLYDIR на точку тем же экземпляром inotify. Rust проверяет неизменность cwd, пустую очередь при записи в подмену и событие от оригинала после закрытия pin. | Нужен свежий прогон WATCH на интеграционном libtest. |
| REQ-SEC-021, §20 стр. 131 | WATCH и ALIAS получают корень с NO_MAGICLINKS и NO_SYMLINKS. От него O_PATH и O_DIRECTORY с BENEATH и NO_MAGICLINKS. Обычная пользовательская ссылка допустима. ALIAS требует две привязки и отказ для magic link. REGULAR требует ENOTDIR в изолированном потоке без метки. | Нужны обе регистрации ALIAS, отрицательный REGULAR и точные ok. |
| REQ-VFS-032, §6 стр. 1284 | Для каталога исключена регистрация по исходному имени. Для таблицы монтирования test-volume-table.sh связывает задачу, mounts, приватный cwd и относительную метку. | Нужны прогоны таблицы и кэша при отсутствии результатов этой ревизии. Для mountinfo закреплён родитель. API inotify не получает fd самого файла. Проверка замены родителя не доказывает неизменность конечного имени при отдельной подмене монтирования. |
| REQ-VFS-033, §6 стр. 1285 | Для WATCH три инъекции EAGAIN на открытии initial требуют успеха четвёртой попытки с теми же аргументами и полной цепочки регистрации. Четыре требуют отказа теста, ровно четырёх попыток, без inotify и fchdir. | Нужны обе инъекции на бинарнике. Детерминированная перестановка после pin не заменяет гонку во время разрешения пути. Для конкурентной части сохраняется отдельная проба catalog_parent_exchange_never_enters_a_redirected_tree. |

WATCH, ALIAS и REGULAR — константы scripts/test-path-boundaries.py с точными
именами libtest. Для рекурсии сохраняются четыре сценария recursive_watch.rs.
У XDG отдельные тесты замены и отказа в view_store::important_places_watch.
Эта дельта не трассирует каждый рекурсивный узел и не добавляет опрос XDG.
При запрете unshare каталог не регистрируется через общий cwd. Опрос
WatchSubscription и POLLPRI монитора не означают, что XDG имеет такой же резерв.

## Проверки интегратору

Из hics-files с четырьмя libtest одной ревизии, указанными переменными
окружения. Префикс TMPDIR должен быть на диске без символьных ссылок.

```bash
set -euo pipefail
export TMPDIR=/var/tmp/dpfm/tmp CARGO_TARGET_DIR=/var/tmp/dpfm/target-base CARGO_INCREMENTAL=0
out=$(mktemp -d "$TMPDIR/watch-proof.XXXXXXXX")
python3 -B scripts/test-path-boundaries.py --trace-dir "$out/raw" --vfs "${VFS_LIBTEST:?}" --meta "${META_LIBTEST:?}" --storage "${STORAGE_LIBTEST:?}" --local "${LOCAL_LIBTEST:?}" | tee "$out/log"
python3 -B - "$out/log" <<'PY'
from pathlib import Path
import runpy, sys
rules = runpy.run_path("scripts/test-path-boundaries.py")
expected = ["PASS " + case for cases in rules["CASES"].values() for case in cases]
actual = [s for s in Path(sys.argv[1]).read_text().splitlines() if s.startswith("PASS ")]
if len(expected) != 11 or actual != expected:
    raise SystemExit("missing, reordered or duplicate paths")
PY
```

Если смежные пробы ещё не проходили на этой ревизии, нужны также

```bash
cargo test --locked --offline -p hics-fm-backend-local --lib sys::inotify::tests::mountinfo_events_stay_with_the_pinned_task -- --exact --color never
cargo test --locked --offline -p hics-fm-backend-local --test recursive_watch -- --color never
cargo test --locked --offline -p hics-fm-qt --lib view_store::important_places_watch::tests:: -- --color never
cargo test --locked --offline -p hics-fm-search --lib durable::slot::tests::catalog_parent_exchange_never_enters_a_redirected_tree -- --exact --color never
bash scripts/test-mount-cache.sh
bash scripts/test-volume-table.sh
```

Требуются точные ok, ноль ignored, без пропусков. Условия M, T и X
из fast29-proc-admission.md сохраняются. Полная приёмка всех операций
за пределами наблюдателей остаётся отдельной задачей интегратора.

## Локальная граница

На Linux 7.3.8-1-cachyos x86_64 через python3 -B, ctypes и strace в TMPDIR
прошли проверки анализатора на реальных вызовах для обычного файла, ссылки
и её каталога, подмены имени с записью в оба каталога, трёх и четырёх
инъекций EAGAIN. Изменённые копии трассы отвергнуты в 11 случаях, включая
другой поток, неверные fd, закрытие pin, слабые флаги, потерю rename
и смену пути. Проверены импорт сценария, состав 11 имён и git diff --check.
Это самостоятельная фикстура, без запуска Rust, GUI или стенда монтирования.
Центральные статусы и протоколы не менялись.
