# Проверка путей и открытий на интеграционной сборке

Основа реализации `7a1f4b8c861f60671a19c77b4811acfb80be3fbb`. Все четыре MUST остаются partial.
Старые PASS относятся к указанным в матрицах сборкам. Новые строки NOT RUN требуют запуска.
BLOCKED означает известную незакрытую границу. Привязка имени теста не подтверждает его прохождение.
По §36.1 для met нужны совместные результаты на принятой ревизии и независимое ревью.

| Требование | ТЗ | Строки матрицы с единицы | Что осталось |
|---|---|---|---|
| [REQ-SEC-020](criteria/REQ-SEC-020.json) | docs/spec/20-security.md#130 | 44 [R], 45 [F], 46 [W], 47 [T], 48 [X], 49 [M], 50 [S], 51 [A], 52 [P], 53 [N] | sys/xattr_fd.rs:33–69 собирает абсолютное имя /proc/self/fd для list/get/setxattr. Нужны устранение этого исключения, сквозной аудит остальных маршрутов и ownership одной сборки. |
| [REQ-SEC-021](criteria/REQ-SEC-021.json) | docs/spec/20-security.md#131 | 44 [R], 45 [F], 46 [W], 47 [T], 48 [X], 49 [M], 50 [S], 51 [A], 52 [E] | После EINVAL на O_EMPTYPATH резервное открытие в resolution.rs и namespace.rs выполняется с resolve=0. Нет доказательства строгого открытия на минимальном ядре и единой проверки ownership. |
| [REQ-VFS-032](criteria/REQ-VFS-032.json) | docs/spec/06-vfs.md#1284 | 43 [R], 44 [F], 45 [W], 46 [T], 47 [X], 48 [M], 49 [S], 50 [A], 51 [P], 52 [N] | В sys/xattr_fd.rs:33–69 остаются абсолютные обращения после входа в том. Нужны аудит остальных операций по syscall, проверка границы rename и ownership на единой сборке. |
| [REQ-VFS-033](criteria/REQ-VFS-033.json) | docs/spec/06-vfs.md#1285 | 42 [R], 43 [F], 44 [W], 45 [T], 46 [X], 47 [M], 48 [S], 49 [A], 50 [E] | На ветви совместимости с ядром без O_EMPTYPATH числовое открытие использует resolve=0. После cf316 нужны повтор на итоговой сборке, гонка rename и проверка полного набора открытий. |

## Сверка cf361–363 и последняя попытка VFS-033

Все три журнала от 29 декабря закончены DONE. Для проверенного снимка
`cb5005ac` исходный namespace.rs совпадал с базой этой дельты. Журналы
предшествуют новому тесту. Общую приёмку и статусы они не заменяют.

| Журнал | Наблюдение | Нормативная граница |
|---|---|---|
| cf361 | 7.3.8-1-cachyos, пять SHA-256 libtest, ровно 17 маркеров DESCRIPTOR_MARKERS без дублей | Повторное свидетельство для script:descriptor-trace, включая W и S. Число покрытых имён в таблице не увеличивается. Нет трасс xattr или второго ядра. |
| cf362 | Три группы 3 + 1 + 12, 16 разных имён, 0 ignored. COPY 0, отмена удалила 401 назначение с сохранением оригиналов | Строка 5 SEC-020 и VFS-032 подтверждена admission_checks_each_parent_and_rejects_non_regular_sources. Строка 5 SEC-021 и VFS-033 подтверждена batch_directory_rejects_magic_parent_and_symlink_leaf. Задержка fstatfs 12 мс не инъекция EAGAIN. |
| cf363 | Btrfs, один private_window_rejects_growth_before_rename_can_hide_it, 0 ignored. openat2 относительно fd 3 для точки с O_TMPFILE и NO_MAGICLINKS + BENEATH вернул fd 7. FICLONE из fd 6 в 7 вернул 0 | Подтверждает реальный путь клонирования и флаги открытия назначения. Не показывает все открытия источника, общее покрытие тома или число повторов. Этот тест уже есть в cf362. |

Общий SHA-256 backend-local в cf361 и cf363 —
`7d27dfb5c8184dfb071defe4fbf9739dbbf6e7defae76ccd8a0a6a0baef018ec`.
У cf357 другой бинарник. Совпадение имени файла в cf362 без хеша не
доказывает его тождество. SHA-256 самих журналов в порядке 361, 362, 363

```text
201b3d38dbe0160d9575c074565e5b75ca22044e70d45dc22beddefa4708f02b
10cd58566549b1a6c7d3f13e32a251b22e096fc2cfbf2f5d94df27e6c30cfcca
8bb816096b2474e414cbcfa40820d54a1796a65f8cd7500e78510c5391bc0731
```

Дополнение E для REQ-VFS-033, строка 50, NOT RUN.
`rust:hics-fm-backend-local:namespace::tests::final_retry_cannot_restart_resolution_after_a_boundary`
проверяет resolve_observation при трёх EAGAIN подряд и EXDEV на последнем
разрешённом повторе. Для AnchoredListing ожидается отказ на четвёртом
вызове. Для Follow и Listing допускается один переход при EXDEV с той же
маской. Это смена способа разрешения, а не четвёртый повтор EAGAIN.
Результат перехода (успех, EACCES или EAGAIN) должен сразу вернуться.
Сценарий синтетический, гонку RENAME_EXCHANGE проверяет отдельная проба A.

```bash
set -eo pipefail
export TMPDIR=/var/tmp/dpfm/tmp CARGO_TARGET_DIR=/var/tmp/dpfm/target-base CARGO_INCREMENTAL=0
case_name=namespace::tests::final_retry_cannot_restart_resolution_after_a_boundary
log=$(mktemp "$TMPDIR/proc-final-retry.XXXXXXXX")
cargo test --locked --offline -p hics-fm-backend-local --lib "$case_name" -- --exact --show-output --color never 2>&1 | tee "$log"
test "$(grep -Fxc "test $case_name ... ok" "$log")" = 1
grep -Fq 'test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured;' "$log"
if grep -Eiq '^[[:space:]]*(skip(ped)?|blocked)\b' "$log"; then exit 1; fi
```

Локально сверены журналы и точные имена, проверены rustfmt, синтаксис Bash
и git diff --check. Запуск нового теста поручен интегратору.

## Итоговая сверка для cb5005ac

Снимок `cb5005ac64f4925482f8a304c84f5ad8fb5ca362` сравнен через git show
с `6a621f3c` без слияния. Четыре матрицы, скрипты трасс, resolution.rs,
namespace.rs, sys/inotify.rs, sys/xattr_fd.rs, rename.rs и durable/directory.rs
совпадают. Различия в mounts.rs относятся к permits_path и FUSE,
в durable.rs к purge_until. Проверки ниже выполнять на интеграционном дереве,
где присутствует copy/reopen.rs. Дельта этого отчёта только документальная.

Сверены cf277, cf279, cf284, cf298, cf302, cf316 и cf357.
В ячейках указан номер строки матрицы с единицы и в скобках число найденных
точных имён проб из числа привязанных. Использованы строки libtest с ok,
полные PASS для соответствующего имени и все 17 уникальных маркеров
descriptor-trace для этой пробы. План, фильтр, ignored и совпадение подстроки
не засчитываются. Один тест учитывается один раз на строку. Это инвентаризация
наблюдений разных сборок. Даже 5/5 не подтверждает приёмку на общем SHA.

| Маршрут | SEC-020 | SEC-021 | VFS-032 | VFS-033 |
|---|---|---|---|---|
| Прежние строки | 40 (2/2), 41 (2/2), 42 (3/5), 43 (0/3) | 40 (2/2), 41 (1/2), 42 (4/5), 43 (0/3) | 40 (1/2), 41 (2/2), 42 (0/3) | 40 (1/3), 41 (2/5) |
| R | 44 (3/6) | 44 (3/6) | 43 (3/6) | 42 (3/6) |
| F | 45 (2/5) | 45 (2/5) | 44 (2/5) | 43 (2/5) |
| W | 46 (5/5) | 46 (5/5) | 45 (5/5) | 44 (5/5) |
| T | 47 (3/3) | 47 (3/3) | 46 (3/3) | 45 (3/3) |
| X | 48 (0/2) | 48 (0/2) | 47 (0/2) | 46 (0/2) |
| M | 49 (1/3) | 49 (1/3) | 48 (1/3) | 47 (1/3) |
| S | 50 (3/3) | 50 (3/3) | 49 (3/3) | 48 (3/3) |
| A | 51 (2/3) | 51 (2/3) | 50 (2/3) | 49 (2/3) |
| E | — | 52 (2/4) | — | 50 (2/4) |
| P | 52 (0/3) | — | 51 (0/3) | — |
| N | 53 (0/3) | — | 52 (0/3) | — |
| Copy, портал | 54 (2/4) | 53 (2/4) | 53 (2/4) | — |
| Copy, повторы | — | 54 (1/5) | — | 51 (1/5) |

cf357.log, SHA-256 `0237c7e83e24a19052405b71e43baa7be6006bb6df7b0a113765f0441bc31cac`,
завершён DONE. Ядро 7.3.8-1-cachyos, записаны четыре хеша libtest.
Совпали все 11 имён test-path-boundaries, метаданные named, курсоры empty-path.
Отдельно одна успешная проба detached_pin_keeps_read_only_cursor_and_rejects_replacement_link,
ноль ignored и `PASS copy reopen direct direct`. Это чтение закреплённого
источника после unlink и второго выданного файла. Это не все сценарии copy.
Для 6.18, инъекции EAGAIN именно в copy и совпадения исходной ревизии со
всеми бинарниками доказательства из этого журнала нет. Пропущенный RSS
в cf298 не заменяет ни малый тест, ни полный замер после 6a621f3c.

### Только недостающие трассы

На той же новой сборке не дублировать 11 + 17 сценариев и обычный прямой
прогон copy ради этого среза. Для общей приёмки действуют штатные правила.
Нужны F (закрепление, чтение имени и linkat), R (два независимых чтения VFS),
A (реальный обмен каталогов), N (стороны rename), P (замена, удаление,
висячая ссылка и содержимое референта) и два исхода EAGAIN в copy.
M дополнить двумя точными libtest без strace. Для остальных неполных
строк использовать недостающие имена probes, обычный libtest и обе пробы
ownership на одном APP. Для X нужен профиль Qt. Старое ядро требует отдельного
запуска штатных трасс и copy_reopen_trace.py. Успех legacy не подтверждает
строгий режим.

Выполнить из hics-files на интеграционной сборке. Передать в окружении
`LOCAL_LIBTEST`, `VFS_LIBTEST` и существующий дисковый `OUT` с местом под новый
закрытый каталог. Получение путей описано в fast29-proc.md. В copy первым
идёт открытие input, вторым открытие пустого имени. Попадание инъекций проверяется
по аргументам. Отказ после четвёртой ошибки требует именно FAILED и кода 101.
В остальных случаях обязателен один ok. Код 3 после полного сбора обозначает
известные блокеры P и N. Любой иной сбой требует разбора до зачёта.
Ни один исход блока не присваивает met. Отдельно проверить в сохранённых
трассах связь fd со statx и устойчивость источника. Проверка аргументов
renameat2 не закрывает интервал перед системным вызовом.

```bash
python3 -B - <<'PY'
from pathlib import Path
import hashlib, os, re, runpy, subprocess

def require(condition, reason):
    if not condition:
        raise SystemExit(reason)

def verdict(text, name, status, faults):
    failed = faults == 4
    expected = "FAILED" if failed else "ok"
    require(status == (101 if failed else 0), name + " exit")
    require(len(re.findall(r"^test .* \.\.\. (?:ok|FAILED|ignored)", text, re.M)) == 1, name + " count")
    require(text.splitlines().count(f"test {name} ... {expected}") == 1, name + " verdict")
    summary = f"test result: {expected}. {int(not failed)} passed; {int(failed)} failed; 0 ignored; 0 measured;"
    require(text.count(summary) == 1 and "running 1 test\n" in text, name + " selection")
    require(not re.search(r"(?im)^\s*(?:SKIP(?:PED)?|BLOCKED)\b", text), name + " skip")

def run(tag, exe, name, calls="", faults=0):
    command = []
    trace = out / (tag + ".trace")
    if calls:
        command = ["strace", "-ff", "-qq", "-s", "512", "-o", str(trace), "-e", "trace="+calls]
        if faults:
            command.append(f"--inject=openat2:error=EAGAIN:when=2..{1+faults}")
    p = subprocess.run(command + [exe, "--exact", name, "--format", "pretty", "--show-output", "--color", "never"],
                       text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=90)
    (out / (tag + ".log")).write_text(p.stdout)
    verdict(p.stdout, name, p.returncode, faults)
    if not calls:
        return ""
    lines = [f"{file.suffix[1:]} {line}" for file in sorted(out.glob(trace.name+".*"))
             for line in file.read_text().splitlines()]
    require(lines, tag+" empty trace")
    return "\n".join(lines)

out = Path(os.environ["OUT"]) / "proc-gaps"
out.mkdir(mode=0o700)
local, vfs = [Path(os.environ[k]).resolve(strict=True) for k in ("LOCAL_LIBTEST", "VFS_LIBTEST")]
print("KERNEL", os.uname().release)
for exe in (local, vfs):
    with exe.open("rb") as stream:
        print(exe, hashlib.file_digest(stream, "sha256").hexdigest())
for name in ("mount_tables_use_one_proc_task_and_refuse_redirects", "native_refresh_preserves_procfs_throttle"):
    run(name, vfs, "mounts::tests::"+name)

ns = "namespace::tests::"
common = "openat2,statx"
f = run("pin", local, ns+"published_inode_and_raw_name_survive_replacement", common+",readlinkat,linkat")
require(re.search(r'readlinkat\(\d+, "", ".*moved-', f) and
        re.search(r'linkat\(\d+, "\d+", \d+, "copy", AT_SYMLINK_FOLLOW\)\s+= 0', f), "F")
rules = runpy.run_path("scripts/test-path-boundaries.py")
r = run("vfs-reader", vfs, "resolution::tests::read_pin_opens_path_only_file_with_independent_cursors", common)
require(rules["reopen_route"](r) == "empty-path" and
        len(re.findall(rules["REOPEN"]+r'.*\)\s+= \d+', r)) == 2 and
        not re.search(r'openat2\(\d+, "", .*O_(?:WRONLY|RDWR)', r), "R")
require(len(re.findall(rules["LINK"]+r'.*\)\s+= \d+', f)) >= 3, "missing pinned proc links")
a = run("exchange", local, ns+"exchanged_directory_cannot_redirect_parent_lookup", "openat2,renameat2")
require(len(re.findall(r'renameat2\(\d+, "slot", \d+, "slot", RENAME_EXCHANGE\)\s+= 0', a)) == 2048
        and re.search(r'openat2\(\d+, "slot/\.\./marker", .*RESOLVE_NO_MAGICLINKS.*RESOLVE_BENEATH.*\)\s+= \d+', a), "A")
n = run("move", local, "tests::guarded_directory_move_cancels_before_rename_and_reports_committed_name_afterwards",
        common+",renameat2")
require(len(re.findall(r'renameat2\(\d+, "src", \d+, "dst", RENAME_NOREPLACE\)\s+= 0', n)) == 1, "N")
for name in ("pinned_symlink_alias_survives_path_substitution", "removed_symlink_keeps_pinned_procfs_alias",
             "dangling_symlink_never_touches_target", "symlink_fd_xattrs_never_operate_on_referent"):
    p = run(name, local, "sys::xattr_fd::tests::"+name, "openat,openat2,listxattr,getxattr,setxattr")
    methods = ["list", "get"] if name.startswith("removed") else ["list", "get", "set"]
    require(all(re.search(method+r'xattr\("/proc/self/fd/\d+"', p) for method in methods), name+" inspect xattr route")
print("BLOCKED P: absolute xattr confirmed, N: source race unresolved")

copy = "copy::reopen::tests::detached_pin_keeps_read_only_cursor_and_rejects_replacement_link"
audit = runpy.run_path("crates/hics-fm-backend-local/tests/copy_reopen_trace.py")
for count in (3, 4):
    log = run(f"inject-{count}", local, copy, common+",open,openat,readlinkat", count)
    rules["verify_retries"](log, rules["REOPEN"], count)
    if count == 3:
        require(audit["check"](log.splitlines()) == ["direct", "direct"], "copy fallback")
        audit["check_identity"](log.splitlines())
    else:
        require("thread-self/fd" not in log and "resolve=0" not in log, "fallback after EAGAIN")
print("Evidence collected. P and N remain open. No acceptance receipt.")
raise SystemExit(3)
PY
```

Локально проверены привязки к журналам, байтовое совпадение четырёх JSON
с cb5005ac, синтаксис Bash и Python, распознавание результатов libtest и
отказ на контрольных пропусках. Этот блок на бинарниках здесь не запускался.

## Проект обновления после cf316 и 302

По сообщению интегратора от 29 декабря, в cf316 прошли 11 из 11 сценариев
`scripts/test-path-boundaries.py`, в 302 прошли 17 из 17 маршрутов
`scripts/test-descriptor-trace.py`. Оба прогона предшествуют доработке
ProcPin ниже. SHA проверенных бинарников и протоколы старого ядра здесь
не представлены. Эти результаты применимы только к проверенным маршрутам
той сборки. Статусы рабочих JSON и реестра по ним не повышены.

| Матрица | Что добавить в observed после сверки SHA и журналов | Недостающая реализация и проверки |
|---|---|---|
| SEC-020 | cf316 для 42, R/F/W, 302 для 41, W/S | Убрать абсолютные обращения list/get/setxattr в sys/xattr_fd.rs без перехода к объекту ссылки. Проверить N и ownership. |
| SEC-021 | cf316 для 42, R/F/W/E, 302 для 41, W/S | Устранить resolve=0 при повторном открытии в resolution::reopen_readonly и namespace::open_admitted. Проверить также copy::reopen на двух ядрах и ownership. |
| VFS-032 | cf316 для 41 и R/F/W, 302 для 40, W/S | Проверить все операции после входа в том, включая xattr, N и ownership. 17 маршрутов покрывают часть операций. |
| VFS-033 | cf316 для 41 и E, 302 для 40, W/S | Закрыть те же ветви resolve=0, проверить оставшиеся открытия и реальную гонку A. |

В cf316 для E проверены UUID и probe с инъекцией EAGAIN. Для R проверены
метаданные и независимые курсоры, для F поддельная таблица и лишний fd,
для W регистрация при замене, неверном типе и перенаправлении.
Две проверки handle относятся к срокам и отмене. В 302 покрыты позиционное
чтение сегмента и регистрация закреплённого каталога. Ни один из этих прогонов
не заменяет проверку M, полную группу T, X, RSS, KVM или запуск на 6.18.

### Дополнение F для всех четырёх матриц

В проект F входят также
`rust:hics-fm-backend-local:namespace::tests::published_inode_and_raw_name_survive_replacement`
и расширенная `fallback_rejects_numeric_symlink_outside_procfs`. Статус NOT RUN.
ProcPin::path теперь читает пустое имя по закреплённой числовой ссылке.
ProcDirectory::publish проверяет единственный компонент назначения через
EntryName и исходную ссылку через descriptor_link. Перед linkat удерживаются
каталог, файл и ссылка. Сам linkat с SYMLINK_FOLLOW по номеру не имеет
resolve-флагов openat2. Это не доказательство атомарности проверки и публикации.

После изменения повторить cf316 и 302, а также выполнить на той же сборке

```bash
cargo test --locked --offline -p hics-fm-backend-local --lib namespace::tests::
```

Обязательны отказ для пустого имени, точки, двух точек и обоих составных
имён, сохранение исходного inode и необработанных байтов имени, InvalidData
при подмене таблицы в чтении и публикации, отсутствие созданной ссылки.
Проверить также ESTALE при смене процесса. При переносе на старое ядро нельзя
подменять отдельный курсор через dup или снова доверять имени удалённого
файла. Для строгого маршрута нужны изменения владельцев вызывающих операций,
которые заранее удерживают доступ нужного типа, и проверка их семантики.

## Уточнение по vfs-review-04.md

Источник — независимая сверка `/var/tmp/dpfm/integrate-b4a0255c/vfs-review-04.md`
для 88743c2b с индексом. Привязки ниже относятся к журналам из сверки.
Нет общей привязки бинарников к новому SHA. Проект не меняет вердиктов.

| Матрицы | Пробы W, T и S с полным набором имён в журналах |
|---|---|
| SEC-020 и SEC-021 | 46, 47, 50 |
| VFS-032 | 45, 46, 49 |
| VFS-033 | 44, 45, 48 |

cf277 и cf279 покрывают регистрацию и обход. В cf279 есть также проверки портала
и архивного декодера. Для A имеются обмен слота в cf298 и retirement в cf302.
В cf284 для M получены 1/1/4 чтения с интервалами 1.001404, 1.001154 и
1.001363 с. Это синтетическая готовность и ENOSPC. Замер RSS в cf298 пропущен.
Три недостающие пробы на общей сборке, каждая должна выполнить ровно один тест

```bash
cargo test --locked --offline -p hics-fm-vfs --lib mounts::tests::mount_tables_use_one_proc_task_and_refuse_redirects -- --exact
cargo test --locked --offline -p hics-fm-vfs --lib mounts::tests::native_refresh_preserves_procfs_throttle -- --exact
cargo test --locked --offline -p hics-fm-backend-local --lib namespace::tests::exchanged_directory_cannot_redirect_parent_lookup -- --exact
```

cf316 не позволяет установить ветвь открытия. После корректировки скрипт печатает
KERNEL, LIBTEST с SHA-256 и REOPEN для метаданных и независимых курсоров.
Числовой переход с resolve=0 и EINVAL при пустом имени завершают проверку
ошибкой. Для пути по имени действуют отдельные проверки замены и строгих флагов.
Новый каталог трасс хранит 11 исходных и 4 инъекционных трассы при полном
прохождении. Для каждой сборки и ядра нужен отдельный OUT. В cf302 теперь
также выводятся ядро и хеши бинарников. Его буферы pread64 не архивируются.
Привязку к git SHA сохраняет интегратор при сборке.

На текущем ядре проверена реальная пара openat2 с O_EMPTYPATH через python3 -B,
ctypes и strace в дисковом TMPDIR. Анализатор принял обе формы записи флага,
отклонил 12 изменений, включая лишний нестрогий вызов и числовой переход.
Повторный анализ ранее полученной трассы cf310 прошёл вместе с 10 отрицательными
контролями. Это проверка анализатора. Для 6.18 результата нет.

### Границы изменений

- В `docs/spec/08-metadata.md` §6.3 и `04-architecture.md` §3.8.1 прямо оговорено
  исключение META-060 для O_PATH-симлинка. Оно не подтверждает автоматически
  SEC-020 и VFS-032. Для sys/xattr_fd.rs владельцу требуется отдельно проверить
  list/get/set через закреплённый каталог procfs и числовое имя, в том числе
  подменённую, удалённую и висячую ссылку. Не разыменовывать пользовательскую
  ссылку и не возвращаться к пути. Трасса 17 операций этих вызовов не содержит.
- Ветвь EINVAL требует координации с вызывающим кодом. Без O_EMPTYPATH
  для уже удалённого O_PATH нет имени внутри исходного каталога. Удаление
  резервного открытия сейчас лишит Linux 6.18 чтения в archive_worker,
  checksum, prepare и trash/tree. До перевода на заранее открытые независимые
  дескрипторы или согласованного отказа для этих операций код остаётся
  ограничением SEC-021 и VFS-033. Старое ядро обязательно по UX-024.
- Политика публикации назначения не закрывает интервал перед rename источника.
  Вне этой ветки остаются перенос xattr, протокол rename и изменения copy.

## Привязка к пробам

Каждое имя Rust проверять через `cargo test --locked --offline -p "$PACKAGE" --lib "$NAME" -- --exact`.
Для первых двух имён T заменить `--lib` на `--test recursive_watch`. Требуется один выполненный
тест с точным именем, без ignored. Нулевую выборку отклонить. Пробы script выполнять отдельно.
План приёмки выбирает PASS, поэтому одного плана недостаточно для новых строк.

### [R] Повторное открытие удалённого обычного файла

`crates/hics-fm-vfs/src/resolution.rs и crates/hics-fm-backend-local/src/namespace.rs`

Проверить O_PATH, отдельные позиции, чтение без записи у декодера, сохранность подмены имени и отказ для устройств и ссылок.

- `rust:hics-fm-meta:file::tests::metadata_rejects_redirects_and_keeps_original_inode`
- `rust:hics-fm-vfs:resolution::tests::read_pin_opens_path_only_file_with_independent_cursors`
- `rust:hics-fm-backend-local:namespace::tests::reopening_survives_unlink_and_keeps_offsets_independent`
- `rust:hics-fm-backend-local:namespace::tests::reopening_refuses_links_devices_and_writable_directories`
- `rust:hics-fm-backend-local:namespace::tests::reopen_rejects_same_inode_with_mismatched_mount`
- `rust:hics-fm-backend-archive:namespace::tests::decoder_pin_survives_replacement_without_sharing_access`

### [F] Проверка дескрипторов при резервном доступе к procfs

`resolution::descriptor_link и ProcDirectory::descriptors`

Проверить настоящий procfs, тип ссылки, неизменность процесса, отсутствие перехода на чужое монтирование и отказ при лишнем fd.

- `rust:hics-fm-backend-local:namespace::tests::fallback_rejects_numeric_symlink_outside_procfs`
- `rust:hics-fm-vfs:resolution::tests::descriptor_leaf_must_be_a_procfs_link`
- `rust:hics-fm-backend-local:namespace::tests::proc_directory_belongs_to_the_worker_and_rejects_stale_ownership`
- `rust:hics-fm-backend-local:namespace::tests::regular_pin_requires_numeric_magic_link`
- `rust:hics-fm-storage:shares::isolated::tests::unexpected_open_descriptor_refuses_worker_entry`

### [W] Установка метки каталога в приватном рабочем каталоге потока

`crates/hics-fm-backend-local/src/sys/inotify.rs и watch.rs`

Метка остаётся на исходном каталоге после замены. Обычная ссылка допустима, magic link и обычный файл отвергаются, cwd вызывающего потока не меняется.

- `rust:hics-fm-backend-local:sys::inotify::tests::application_watch_accepts_alias_but_rejects_descriptor_redirect`
- `rust:hics-fm-backend-local:watch::tests::registration_observes_pinned_directory_after_name_replacement`
- `rust:hics-fm-backend-local:watch::tests::registration_rejects_regular_file_without_changing_cwd`
- `rust:hics-fm-backend-local:watch::tests::root_watch_distinguishes_user_alias_from_kernel_magic_link`
- `script:descriptor-trace`

### [T] Обход дерева наблюдения и исчерпание бюджета

`crates/hics-fm-backend-local/src/watch/recursive.rs`

Удерживать родителя, не идти по ссылке потомка, сохранить ограниченный опрос при нехватке меток.

- `rust:hics-fm-backend-local:default_5000_directories_share_one_instance_and_poll_the_tail`
- `rust:hics-fm-backend-local:new_moved_deleted_and_recreated_subtrees_respect_depth_and_links`
- `rust:hics-fm-backend-local:watch::tests::exhausted_instance_budget_selects_real_polling_and_errno_policy_is_explicit`

### [X] Замена наблюдаемой конфигурации XDG и сохранение последней политики

`view_store::important_places_watch через inotify::add`

Смена и удаление конфигурации обновляют состояние. Ошибка чтения не сбрасывает принятую политику.

- `rust:hics-fm-qt:view_store::important_places_watch::tests::real_events_replace_delete_recreate_and_preserve_view_state`
- `rust:hics-fm-qt:view_store::important_places_watch::tests::event_read_errors_preserve_policy_and_corrupt_preferences`

### [M] Монитор и загрузчик используют один проверенный каталог процесса

`crates/hics-fm-vfs/src/mounts.rs, Monitor::new и read_procfs`

Оба открытия от одного dirfd, с NO_XDEV и запретом ссылок. Проверить отказ на cwd, ENOENT, стабильный кэш, лимит после ошибки и работу без watch.

- `rust:hics-fm-vfs:mounts::tests::mount_tables_use_one_proc_task_and_refuse_redirects`
- `rust:hics-fm-vfs:mounts::tests::native_refresh_preserves_procfs_throttle`
- `rust:hics-fm-vfs:mounts::tests::mount_cache_stable_lookup_loop`

### [S] Чтение сегмента Tantivy после замены слота и файла

`crates/hics-fm-search/src/durable/directory.rs, Catalog и Segment`

pread64 по исходному fd возвращает efo с позиции 1. Усечение и выход за границу отвергаются, заменённый файл не изменён.

- `rust:hics-fm-search:durable::directory::catalog_writes_and_mappings_survive_slot_replacement`
- `rust:hics-fm-search:durable::directory::tests::segment_rejects_overrun_and_truncated_reads`
- `script:descriptor-trace`

### [A] Обмен каталога индекса с перенаправлением во время разрешения пути

`crates/hics-fm-search/src/durable/slot.rs и resolution::state_directory`

После RENAME_EXCHANGE доступен только исходный dev/ino либо отказ. Чужой действительный каталог индекса недопустим.

- `rust:hics-fm-search:durable::slot::tests::catalog_parent_exchange_never_enters_a_redirected_tree`
- `rust:hics-fm-search:durable::slot::tests::catalog_retirement_refuses_alias_and_stays_with_locked_parent`
- `rust:hics-fm-backend-local:namespace::tests::exchanged_directory_cannot_redirect_parent_lookup`

### [E] Ограничение повторов EAGAIN на действительных вызовах probe и UUID

`shares::probe и mounts::volume::device_path через resolution::retry`

После трёх ошибок четвёртое открытие успешно. После четырёх — ошибка без пятого открытия. Поток, dirfd, имя и флаги совпадают.

- `rust:hics-fm-vfs:resolution::tests::three_retries_only_for_unstable_resolution`
- `rust:hics-fm-backend-local:namespace::tests::resolution_retries_only_again_three_times`
- `rust:hics-fm-storage:shares::tests::probe_refuses_redirected_ancestor_and_foreign_mount_id`
- `rust:hics-fm-vfs:mounts::volume::tests::device_alias_uses_path_handle`

### [P] Сохранение исходной ссылки при работе с расширенными атрибутами

`crates/hics-fm-backend-local/src/sys/xattr_fd.rs:33–69`

Не обращаться к заново собранному абсолютному имени. Подмена, удаление и висячая ссылка не затрагивают референт.

- `rust:hics-fm-backend-local:sys::xattr_fd::tests::pinned_symlink_alias_survives_path_substitution`
- `rust:hics-fm-backend-local:sys::xattr_fd::tests::removed_symlink_keeps_pinned_procfs_alias`
- `rust:hics-fm-backend-local:sys::xattr_fd::tests::symlink_fd_xattrs_never_operate_on_referent`

### [N] Граница между проверкой исходного имени и переименованием

`crates/hics-fm-backend-local/src/rename.rs:169–196`

Сверять идентичность после авторизации, не смешивать атомарность проверки назначения с проверкой исходного имени.

- `rust:hics-fm-backend-local:ancestry::tests::confined_trace_rejects_replaced_and_redirected_components`
- `rust:hics-fm-backend-local:ancestry::tests::reparented_ancestor_changes_chain_even_with_same_leaf_and_depth`
- `rust:hics-fm-backend-local:tests::guarded_directory_move_cancels_before_rename_and_reports_committed_name_afterwards`

## Дополнительные прогоны интегратора

В каталоге hics-files под общей блокировкой использовать один Cargo.lock и локальный
кэш зависимостей. Нужны strace с инъекцией ошибок, clang, cmake, ninja, Qt и зависимости
из [инструкции ownership](../OWNERSHIP.md). Взять функцию fast29_libtest и четыре переменные
из [отчёта](fast29-proc.md#одна-заявка-интегратору) после экспорта окружения ниже.
Для KVM нужны непривилегированный запуск, Btrfs, доступ к /dev/kvm, QEMU, установленная
пара ядра и модулей. OUT задаёт интегратор в новом каталоге на диске в /var/tmp/dpfm.
APP указывает на проверяемый бинарник той же ревизии. Сохранить SHA, хеши бинарников,
полный stdout, stderr и коды возврата.

```bash
set -eo pipefail
export TMPDIR=/var/tmp/dpfm/tmp CARGO_TARGET_DIR=/var/tmp/dpfm/target-base CARGO_INCREMENTAL=0
export CARGO_NET_OFFLINE=true
python3 -B scripts/test-path-boundaries.py --trace-dir "${OUT:?}/path-traces" --vfs "${VFS_LIBTEST:?}" --meta "${META_LIBTEST:?}" --storage "${STORAGE_LIBTEST:?}" --local "${LOCAL_LIBTEST:?}"
python3 -B scripts/test-descriptor-trace.py
bash scripts/test-mount-cache.sh
export HICS_FM_TEST_GUEST_RELEASE=7.4.0-3-cachyos
python3 -B scripts/ownership_acceptance.py policy "${APP:?}" "${OUT:?}/policy"
python3 -B scripts/ownership_acceptance.py file "$APP" "$OUT/file"
python3 -B scripts/acceptance.py --plan --requirements REQ-SEC-020 REQ-SEC-021 REQ-VFS-032 REQ-VFS-033
```

- R/F/E требуют обе ветви. На ядре с O_EMPTYPATH проверить строгие флаги, на 6.18.68-1-cachyos-lts проверить отказ или фактический fallback. Успех чтения при resolve=0 оставляет SEC-021 и VFS-033 открытыми. Для probe и UUID нужны 11 успешных проверок сценария в совокупности, включая отказ после четвёртого EAGAIN без пятого вызова. Инъекция проверяет предел повторов, гонку переименования проверяет A.
- W/S требуют трассу регистрации на закреплённом каталоге и pread64 на исходном дескрипторе. Отдельно выполнить замер RSS по отчёту без придуманного порога.
- M требует одного чтения на 10 000 обращений и четырёх чтений при принудительном обновлении с интервалом от секунды. Проверить ENOSPC, отказ unshare и сохранение POLLPRI. Для относительной метки после ef435181 нужна также проба sys::inotify::tests::mountinfo_events_stay_with_the_pinned_task из fast29-proc.md.
- P/N требуют ревью владельцев xattr и rename. Удержание ссылки и проверка назначения сами по себе не доказывают выполнение требования для всех операций. Для VFS-032 нужна также полная трасса операций внутри тома.
- Для SEC-020/021 и VFS-032 сверить `script:ownership-kvm-policy` и `script:ownership-kvm-file` на одном APP, включая оставшиеся строки соответствующих матриц. Отдельный успешный тест не закрывает общий маршрут.

## Совмещение с batch

Общая база `3f7640ae`, профиль proc `67453347`, профиль batch `467e7945`.
В batch сами матрицы изменил `b2db191a`. Связанные исходники и отчёт
`docs/implementation/audits/fast29-batch-admission.md` брать из batch на общей
ревизии. В отдельной ветке proc их нет.

| Условие | SEC-020 | SEC-021 | VFS-032 | VFS-033 |
|---|---|---|---|---|
| Удалённый источник и выдача портала | 54 | 53 | 53 | — |
| Строгое повторное открытие и EAGAIN | — | 54 | — | 51 |

Это строки NOT RUN. Для `portal_copy_uses_only_the_granted_inode` использовать
`cargo test --locked --offline -p hics-fm-backend-local --test copy portal_copy_uses_only_the_granted_inode -- --exact`.
Остальные имена из probes этих строк относятся к libtest соответствующего пакета.
Выполнить блок с `copy_reopen_trace.py` из отчёта batch на обоих ядрах.
Проба портала не заменяет проверку разрешения путей и проверки ownership.

В общих строках объединены имена проб обеих версий. Строка 42 SEC-020/021
остаётся без результата текущей сборки из-за смены регистрации inotify.
Историческое наблюдение сохранено. Проверка JSON по двум исходным снимкам
подтвердила сохранность всех условий, проб и заполненных observed.
Статус BLOCKED сохранён при совмещении с NOT RUN. Новых PASS нет.

## Проект четырёх записей реестра

Команда печатает полные записи без записи на диск. Сохраняет прежние свидетельства и добавляет
ссылки на планы. Точные имена проб берутся из поля probes связанных матриц. При интеграции
сохранить прочие незакрытые пункты и добавлять результаты только после их получения.

```bash
python3 -B - <<'PY'
import json
from pathlib import Path
root = Path("docs/implementation")
rows = json.loads((root / "requirements.json").read_text())["requirements"]
pending = {
    "REQ-SEC-020": "sys/xattr_fd.rs:33–69 собирает абсолютное имя /proc/self/fd для list/get/setxattr. Нужны устранение этого исключения, сквозной аудит остальных маршрутов и ownership одной сборки.",
    "REQ-SEC-021": "После EINVAL на O_EMPTYPATH резервное открытие в resolution.rs и namespace.rs выполняется с resolve=0. Нет доказательства строгого открытия на минимальном ядре и единой проверки ownership.",
    "REQ-VFS-032": "В sys/xattr_fd.rs:33–69 остаются абсолютные обращения после входа в том. Нужны аудит остальных операций по syscall, проверка границы rename и ownership на единой сборке.",
    "REQ-VFS-033": "На ветви совместимости с ядром без O_EMPTYPATH числовое открытие использует resolve=0. После cf316 нужны повтор на итоговой сборке, гонка rename и проверка полного набора открытий."
}
draft = []
for key, reason in pending.items():
    row = next(item.copy() for item in rows if item["id"] == key)
    assert row["status"] == "partial"
    row["remaining"] = row["remaining"].rstrip() + " " + reason
    for field, paths in {
        "implementation_evidence": [
            "crates/hics-fm-vfs/src/resolution.rs",
            "crates/hics-fm-vfs/src/mounts.rs",
            "crates/hics-fm-backend-local/src/namespace.rs",
            "crates/hics-fm-backend-local/src/sys/inotify.rs",
            "crates/hics-fm-search/src/durable/directory.rs",
        ],
        "verification_evidence": [
            f"docs/implementation/audits/criteria/{key}.json",
            "docs/implementation/audits/fast29-proc.md",
            "docs/implementation/audits/fast29-proc-admission.md",
        ],
    }.items():
        row[field] = list(dict.fromkeys(row[field] + paths))
    draft.append(row)
print(json.dumps(draft, ensure_ascii=False, indent=2))
PY
```

## Локальная проверка дополнения F

На текущем ядре в дисковом TMPDIR выполнена короткая проба python3 -B
с ctypes. После переименования и создания замены openat2 с O_PATH,
O_NOFOLLOW, O_CLOEXEC и маской разрешения 0x0f закрепил числовую ссылку.
readlinkat с пустым именем вернул новое имя исходного inode. linkat через
таблицу создал ссылку на исходный inode. fstatfs различил procfs и числовой
симлинк в обычном каталоге. Это проверка системных вызовов, без запуска Rust.
Прошли rustfmt --check для namespace.rs, git diff --check, синтаксис блоков
bash и проверка четырёх печатаемых записей через agent_work.validate и
acceptance_contract.probes. Интеграционный запуск на новой версии не выполнен.
