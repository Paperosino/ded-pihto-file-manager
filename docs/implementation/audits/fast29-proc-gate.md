# Дополнительные проверки закреплённых объектов

База `0887c00657f9ccac475fc9da5953d83cd4f340ff`. REQ-SEC-020 и REQ-SEC-021
в docs/spec/20-security.md, строки 130–131. REQ-VFS-032 и REQ-VFS-033
в docs/spec/06-vfs.md, строки 1284–1285. Рабочий код, матрицы, реестр
и основной механизм приёмки не менялись.

## Разница между планом и оставшимися условиями

Локально прочитаны четыре JSON из docs/implementation/audits/criteria
и вычислен `acceptance_contract.plan(key, matrix, [], False)`. Формируются
общие этапы, обязательный минимум и probes строк с PASS. При частичных
статусах запуск остаётся диагностическим.

| ID | Этапов | Строк PASS в файле | NOT RUN | BLOCKED |
| --- | ---: | ---: | ---: | ---: |
| REQ-SEC-020 | 107 | 40 | 11 | 3 |
| REQ-SEC-021 | 105 | 40 | 13 | 1 |
| REQ-VFS-032 | 106 | 40 | 10 | 3 |
| REQ-VFS-033 | 100 | 39 | 11 | 1 |

В объединении 120 уникальных этапов. Среди 50 уникальных probes незакрытых
строк 19 уже входят в объединение. Для остальных 31 привязки распределены
так, чтобы не повторять штатные прогоны без причины.

| Где выполняется | Дополнительные привязки | Условие |
| --- | ---: | --- |
| scripts/test-path-boundaries.py | 5 | Метаданные, изоляция storage, ложная числовая ссылка, XDG alias и отказ для файла. Нужны все 11 имён, включая усиленную проверку регистрации. |
| scripts/test-proc-gate.py | 23 | Точные libtest по источникам, правам, XDG, рекурсии, VFS, каталогу, xattr и rename. Всего 30 разных имён с учётом дополнительных контролей и повторного запуска под strace. |
| scripts/test-mount-cache.sh | 1 | mount_cache_stable_lookup_loop, инъекции ENOSPC и EPERM, POLLPRI. Проверяется также в workspace-acceptance.sh. |
| scripts/ownership_acceptance.py | 2 | file и policy на одном приложении и одном выбранном ядре. |

### Границы доказательства

- В базе ещё нет **ff84bb0a** и **c9f1438b**. Перед сборкой интегратору
  нужны обе дельты или эквивалентные проверки. Сверить в первом случае
  slot::cursor, два обхода и check_catalog_scans в test-descriptor-trace.py,
  во втором check_watch и инъекции WATCH в test-path-boundaries.py.
  Прежние 17 и 11 маркеров без этих проверок недостаточны. Встроенные
  script:archive-boundary и script:descriptor-trace входят во все четыре
  плана, script:privacy входит в оба SEC. После актуального прогона
  штатного этапа повторять descriptor-trace отдельно не требуется.
- Для F сверяются номер источника в таблице thread-self/fd, три открытия
  числовой ссылки, чтение имени после переноса, EEXIST и публикация copy.
  Для P используется xattr_trace.py с шестью точными тестами, проверкой
  self/fd и *xattrat. Это заменяет старое ожидание абсолютного имени в
  fast29-proc-admission.md. Предпосылка P о разделяемой таблице fd остаётся.
- Для A прежняя проверка принимала один успешный обмен. Теперь требуется
  отдельный поток с 2048 одинаковыми успешными RENAME_EXCHANGE и чтение
  относительно того же исходного dirfd, включая начальный и итоговый успех.
  Обе серии инъекций проверяют 2050 групп чтения. Для N один успешный
  RENAME_NOREPLACE подтверждает порядок отмены. Промежуток между проверкой
  исходного имени и renameat2 им не устраняется.
- Для R проверяются два строгих чтения от одного fd. Для copy после трёх
  EAGAIN нужны два direct и проверки идентичности. После четырёх нужен
  ровно один FAILED с кодом 101, без пятого открытия и без резервного пути.
  Для W остаётся проверка регистрации на том же fd, в одном приватном
  потоке. У M метка mountinfo закреплена через родителя. Отдельная подмена
  точки монтирования конечного имени в эту проверку не входит.
- Успех на одном ядре не переносится на другое. Чтение через resolve=0
  не закрывает строгий режим. Изолированная гостевая проба ниже проверяет
  VFS на связанном файле. Она не доказывает случай unlink у backend-local.
  Нужны отдельная проверка минимального ядра, анализ остальных операций
  внутри тома и решение по границе N. Профиль не выдаёт итоговый met.

## Команды для интегратора

Из hics-files под общей блокировкой QA. Нужны дисковый TMPDIR, офлайн
зависимости workspace, strace с *xattrat и инъекциями, findmnt, chgrp,
дополнительная группа для теста владельца, разрешённые user/mount namespaces
и отдельный стенд KVM для гостевых проб. Без дополнительной группы
сообщение SKIPPED блокирует зачёт даже при нулевом коде libtest.

```bash
set -euo pipefail
umask 077
export TMPDIR=/var/tmp/dpfm/tmp CARGO_TARGET_DIR=/var/tmp/dpfm/target-base CARGO_INCREMENTAL=0 CARGO_NET_OFFLINE=true
unset PYTHONOPTIMIZE HICS_FM_WATCH_MODE
out=$(mktemp -d "$TMPDIR/proc-gate.XXXXXXXX")
echo "$out"
git rev-parse HEAD | tee "$out/revision"
python3 -B scripts/acceptance.py --plan --requirements REQ-SEC-020 REQ-SEC-021 REQ-VFS-032 REQ-VFS-033 >"$out/plan"
libtest_path() {
    local package=$1
    shift
    cargo test --offline --locked --no-run --message-format=json -p "$package" "$@" |
    python3 -Bc 'import sys,json
paths=[row["executable"] for row in map(json.loads,sys.stdin)
       if row.get("executable") and row["profile"]["test"]]
if len(paths)!=1: raise SystemExit("expected exactly one libtest")
print(paths[0])'
}
local_bin=$(libtest_path hics-fm-backend-local --lib)
vfs=$(libtest_path hics-fm-vfs --lib)
meta=$(libtest_path hics-fm-meta --lib)
storage=$(libtest_path hics-fm-storage --lib)
search=$(libtest_path hics-fm-search --lib)
qt=$(libtest_path hics-fm-qt --lib)
tree=$(libtest_path hics-fm-backend-local --test recursive_watch)
copy=$(libtest_path hics-fm-backend-local --test copy)
python3 -B scripts/test-proc-gate.py --local "$local_bin" --vfs "$vfs" --search "$search" --qt "$qt" --recursive "$tree" --copy "$copy" --out "$out/proc" | tee "$out/proc.log"
grep -Fx "PASS supplemental proc checks $(cat "$out/revision")" "$out/proc.log"
python3 -B scripts/test-path-boundaries.py --trace-dir "$out/path" --local "$local_bin" --vfs "$vfs" --meta "$meta" --storage "$storage" | tee "$out/path.log"
python3 -B - "$out/path.log" <<'PY'
import runpy, sys
from pathlib import Path
rules = runpy.run_path("scripts/test-path-boundaries.py")
expected = ["PASS "+name for group in rules["CASES"].values() for name in group]
actual = [s for s in Path(sys.argv[1]).read_text().splitlines() if s.startswith("PASS ")]
if not callable(rules.get("check_watch")) or len(expected)!=11 or expected!=actual:
    raise SystemExit("missing watch checks or incomplete paths")
PY
```

Команды смежных этапов, если отсутствуют результаты на этой сборке.
Для нескольких ядер использовать разные каталоги вывода. Переменная APP
указывает на собранный hics-fm-app. Для гостевой пробы передать установленный
release с доступным vmlinuz и modules.dep.

```bash
set -euo pipefail
python3 -B scripts/test-descriptor-trace.py | tee "$out/descriptor.log"
python3 -B - "$out/descriptor.log" <<'PY'
from pathlib import Path
import sys
sys.path.insert(0,"scripts")
import acceptance_contract as c
lines = Path(sys.argv[1]).read_text().splitlines()
if sorted(s for s in lines if s.startswith("PASS descriptor ")) != sorted(c.DESCRIPTOR_MARKERS):
    raise SystemExit("incomplete descriptor trace")
PY
bash scripts/test-mount-cache.sh "$vfs"
bash scripts/test-volume-table.sh
export HICS_FM_TEST_GUEST_RELEASE="${GUEST_RELEASE:?}"
python3 -B scripts/ownership_acceptance.py policy "${APP:?}" "$out/policy"
python3 -B scripts/ownership_acceptance.py file "$APP" "$out/file"
bash scripts/test-proc-empty-path-guest.sh "$vfs"
```

Не засчитывать пропущенные сценарии. Сохранять команды, журналы и хеши
бинарников вместе с ревизией. Проверка неизменности бинарников во время
запуска не удостоверяет происхождение ранее собранного файла.

## Локальные проверки

Сверены планы и разность probes, все 30 имён найдены в исходниках.
Проверены синтаксис Python, bash -n для блоков команд и git diff --check.
На Linux 7.3.8-1-cachyos x86_64 в отдельной Python-фикстуре на диске
проверены реальные openat2, readlinkat и linkat для F и два независимых
открытия пустого имени для R. Анализаторы отвергли девять изменённых трасс.
Синтетические проверки отбросили семь недостоверных итогов libtest
и по семь ошибочных трасс обмена для трёх и четырёх инъекций. Rust, GUI,
нагрузка и KVM локально не запускались. Результатов интеграции здесь нет.
