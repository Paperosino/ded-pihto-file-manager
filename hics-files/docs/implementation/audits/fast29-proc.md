# Проверка procfs в разрешении путей, наблюдении и поиске

База 3f7640ae, ветка feat/fast29-proc. REQ-SEC-020, REQ-SEC-021,
REQ-VFS-032 и REQ-VFS-033 имеют статус partial. Переходов нет.

## Изменения и границы

* VFS проверяет числовой компонент текущей таблицы через O_PATH,
  O_NOFOLLOW, BENEATH, NO_MAGICLINKS, NO_SYMLINKS и NO_XDEV.
  Проверяются тип ссылки и PROC_SUPER_MAGIC. Для path_hint используется
  readlinkat с пустым именем на самой ссылке. Подсказка не даёт прав доступа.
  При EAGAIN остаются три повтора. Только резервный путь read_pin
  использует последний переход по magic link с resolve=0. Вход
  ограничен живым fd обычного файла, затем сверяются тип, mount ID,
  устройство и inode. Для link_anonymous первичен AT_EMPTY_PATH.
  Резервный linkat с SYMLINK_FOLLOW по числу также остался.
  Предварительная проверка и переход не атомарны. Подстановка имени из
  path_hint нарушила бы работу после unlink или переименования.
* Локальные наблюдатели используют fchdir по удерживаемому каталогу и
  inotify_add_watch для точки. Отдельный поток сначала отделяет fs_struct
  через unshare(CLONE_FS). Маркер доступа не передаётся между потоками.
  Для рекурсивного обхода поток один на проход, дочерние открытия идут
  относительно родительских fd. При запрете unshare используется polling.
  Требование права поиска для fchdir может дать EACCES. Общий cwd не меняется.
  API наблюдения copy и остальные пользователи inotify не пересматривались.
* Tantivy 0.22.1, tantivy-common 0.7.0. Адаптер FileHandle читает диапазоны
  по исходному fd после проверок владельца, типа и числа ссылок. Сохраняет
  длину при открытии и возвращает ошибку для выхода за границы и усечения.
  Историческое имя теста catalog_writes_and_mappings_survive_slot_replacement
  сохранено для контракта приёмки. Теперь он проверяет также отложенное
  чтение диапазона после замены. Вместо mmap выделяется буфер запроса,
  удерживается fd на открытый сегмент. Нужны замеры RSS, числа fd и времени
  поиска при слиянии крупных индексов. Независимый анализ адаптера выполнен
  одним субагентом без записи.

Полнота операций внутри каждого тома, гонки при подмене между проверкой и
изменением, xattr, mounted_read и copy этим срезом не подтверждаются.

## Локальная диагностика

План выдал DIAGNOSTIC, реестр на базе содержит 28 partial и один unassessed.
Проверены синтаксис двух Python-сценариев и распознавание синтетической
последовательности unshare, fchdir, inotify_add_watch с отрицательными
контролями. В отдельной пробе Python на Linux сработали readlinkat пустого
имени, unshare(CLONE_FS), fchdir и регистрация точки при неизменном cwd
основного потока. Это не запуск Rust-тестов.

```sh
python3 -B scripts/acceptance.py --plan --requirements REQ-SEC-020 REQ-SEC-021 REQ-VFS-032 REQ-VFS-033
python3 -B scripts/check-requirements.py
python3 -B scripts/check-unsafe-rationale.py
git diff --check
```

## Команды интегратору

Из hics-files под общей блокировкой сборки, последовательно. В этой ветке
сборка, libtest, strace на бинарниках и общая приёмка не запускались.

```sh
export TMPDIR=/var/tmp/dpfm/tmp CARGO_TARGET_DIR=/var/tmp/dpfm/target-base CARGO_INCREMENTAL=0
cargo test --locked -p hics-fm-vfs --lib resolution::tests::
cargo test --locked -p hics-fm-backend-archive --lib namespace::tests::
cargo test --locked -p hics-fm-backend-local --lib watch::tests::
cargo test --locked -p hics-fm-backend-local --test recursive_watch
cargo test --locked -p hics-fm-search --lib durable::directory::
python3 -B scripts/test-descriptor-trace.py
python3 -B scripts/test-path-boundaries.py --vfs "$VFS_LIBTEST" --meta "$META_LIBTEST" --storage "$STORAGE_LIBTEST" --local "$LOCAL_LIBTEST"
```

Последняя команда принимает полные пути к свежим libtest соответствующих
пакетов hics-fm-vfs, hics-fm-meta, hics-fm-storage и hics-fm-backend-local.

## Вторая волна поверх 02d81f67

Повторное открытие read_pin теперь начинается с openat2 по исходному fd
с пустым именем, O_EMPTYPATH, O_RDONLY, O_NONBLOCK и O_CLOEXEC. Ограничения
BENEATH, NO_MAGICLINKS, NO_SYMLINKS и NO_XDEV действуют вместе. После
открытия сохраняется полная сверка идентичности. Число флага взято из
[Linux UAPI](https://github.com/torvalds/linux/blob/master/include/uapi/asm-generic/fcntl.h).
В исходниках закреплённых rustix 1.1.6 и libc 0.2.192 имени ещё нет.

Минимум по REQ-UX-024 — Linux 6.18. При EINVAL, который старые ядра
возвращают для неизвестного флага, остаётся проверенный путь первой волны.
Сам код EINVAL не доказывает версию ядра. При EPERM, EACCES, EXDEV,
исчерпании повторов EAGAIN и других ошибках перехода к procfs нет.
Независимая проверка подтвердила, что dup и поиск по старому имени
нарушили бы контракт архивного декодера. Резервный linkat относится
к публикации и не изменён.

В локальной пробе Python через syscall openat2 на Linux 7.3.8-1-cachyos
сработали O_PATH и повторное открытие безымянного временного файла.
Чтение началось с нуля при позиции автора 7, запись вернула EBADF.
Синтетические проверки трассировок прошли для нового флага по имени и
числу, EINVAL со всеми проверками старого пути и отказа при подстановке
EPERM, снятии NOFOLLOW или NO_MAGICLINKS и неожиданном переходе в procfs.
Физического прогона на 6.18 не было.

В Tantivy после первой волны больше нет MmapDirectory для открытия сегмента.
Проверка test-descriptor-trace.py теперь связывает fd открытия one с pread64
диапазона 1..4 после замены. Синтетически проверены отказ при другом fd
и повторном входе в thread-self/fd. Измерения памяти остаются открытыми.
Команды интегратору выше покрывают и новый тест resolution, и оба сценария
трассировки. Повторить test-path-boundaries.py на минимальном ядре и на
ядре с O_EMPTYPATH. Статусы четырёх требований не пересматривались.

## Изолированный замер памяти читателя Tantivy

Для REQ-SEC-020, REQ-SEC-021, REQ-VFS-032 и REQ-VFS-033 добавлен
измеритель стоимости чтения диапазонов через Catalog. Он доступен
только в libtest. В отличие от examples/million.rs здесь нет обхода
исходных файлов, фонового обновления и поиска через пользовательский API.

Обычный libtest создаёт через tempfile приватный подкаталог штатного TMPDIR.
Два коммита по 16 документов ограничивают работу двумя сегментами и двумя
запросами. Дочерний процесс проверяет все 32 ключа, группы и 32 КиБ данных.
Его маркер catalog_reader_small не подходит для отчёта полного профиля.
Время отдельного прогона готового бинарника ограничено командой ниже.
Сборка не входит в этот интервал. В обычном запуске пакета действует таймаут CI.

Команды интегратору из hics-files под общей блокировкой QA в Bash.
Использовать fast29_libtest из раздела «Одна заявка интегратору».
Для полного профиля TMPDIR должен быть на Btrfs, ext4 либо XFS.
Только HICS_FM_CATALOG_RSS_FULL=1 включает полный профиль. Другие заданные
значения вызывают ошибку. Дочерний процесс наследует профиль родителя.

```bash
export TMPDIR=/var/tmp/dpfm/tmp CARGO_TARGET_DIR=/var/tmp/dpfm/target-base CARGO_INCREMENTAL=0
set -eo pipefail
SEARCH_LIBTEST=$(fast29_libtest hics-fm-search)
env -u HICS_FM_CATALOG_RSS_CHILD -u HICS_FM_CATALOG_RSS_FULL timeout -k 5s 60s "$SEARCH_LIBTEST" --exact durable::tests::reader_rss::large_catalog --nocapture | grep -E '^catalog_reader_small docs=32 bytes=[1-9][0-9]* segments=2 .* peak_kib=[0-9]+$'
env -u HICS_FM_CATALOG_RSS_CHILD HICS_FM_CATALOG_RSS_FULL=1 cargo test --offline --locked --release -p hics-fm-search --lib durable::tests::reader_rss::large_catalog -- --exact --nocapture | grep -E '^catalog_reader_rss docs=100000 .* peak_kib=[0-9]+$'
```

Полный профиль

* Родитель создаёт отдельный каталог 0700 и 100 000 синтетических документов.
  Поле listing содержит ровно 1024 байта на документ, всего 102 400 000 байт.
  Это нагрузочные данные, не сериализация реальной записи. Десять коммитов
  по 10 000 документов, один поток записи, автоматическое слияние отключено.
  Логический объём файлов индекса проверяется после каждого коммита, после
  завершения записи и перед чтением. 192 МиБ — предел размера образца,
  не квота ФС на промежуточные записи и не бюджет памяти.
* Отдельный процесс libtest открывает готовый индекс через Catalog с ручным
  обновлением. Десять запросов по parent получают через TopDocs по 10 000
  записей с одним дополнительным местом для выявления лишнего совпадения.
  Проверяются число сегментов и документов, группа, уникальность ключа,
  полнота множества и каждый байт listing. При ошибке дочернего процесса
  или отсутствии отчёта родитель не выдаёт итог. После успеха он удаляет
  временный каталог до печати отчёта.
* bytes и segments характеризуют фактический индекс. baseline_kib, opened_kib
  и end_kib — VmRSS до открытия, после создания читателя и после запросов.
  peak_before_kib и peak_kib — VmHWM до открытия и после чтения. Единица
  измерения памяти — КиБ. Это пик всего процесса читателя с libtest и
  проверкой результатов, без построителя. Страничный кэш не сбрасывается.
  Сценарий не измеряет одновременное слияние, heap писателя или весь UI.
  Ориентир поиска 64 МиБ указан в docs/spec/09-search-and-index.md:1413.
  Отдельного порога приёмки для этого синтетического теста не вводили.

Перед изменением reader_rss совпал побайтово с 8113e8de. Дельта Rust затрагивает
только этот модуль. Проверены форматирование, применение дельты в памяти
к 8113e8de и разделение маркеров. Сборка и запуск оставлены интегратору. Значений RSS и вывода о соответствии нет.

## Профильная передача после 1712aafe

В resolution начальный fd корня получен через openat2 с NO_MAGICLINKS
и NO_SYMLINKS. BENEATH применяется ко всем относительным компонентам.
При ENOENT state_directory сохраняет тот же fd до создания первого
компонента. Для REQ-VFS-033 добавлена гонка RENAME_EXCHANGE каталога
и ссылки на другое дерево с собственным валидным индексом. До гонки
отдельно проверяется отказ при ссылке, после неё — возврат оригинала.
Успешные открытия во время обмена обязаны вернуть исходные dev и ino.

Для REQ-SEC-020, REQ-SEC-021 и REQ-VFS-032 проверен также второй вход
inotify. Публичный add для абсолютных каталогов XDG раньше передавал
исходное имя ядру. Теперь каталог проходит namespace::entry, затем
используется общая регистрация по fd через приватный cwd. Обычная ссылка
допустима, перенаправление через дескриптор запрещено. Единственный
найденный клиент в important_places_watch проверяет абсолютность пути
и работает в spawn_blocking. Для него возможны дополнительные затраты
на отдельный поток на каждый наблюдаемый компонент. При недоступном
CLONE_FS этот вызов возвращает EOPNOTSUPP. В отличие от WatchSubscription,
сам наблюдатель XDG не имеет собственного опроса на этот случай.
Относительный путь этим API больше не принимается.

Проверены реальные системные вызовы входа в корень и открытия рабочего
каталога по fd через Python, совпадение dev и ino, синтетические
положительный и отрицательные журналы для регистрации XDG, а также
python3 -B scripts/check-unsafe-rationale.py и git diff --check.
Повторный --plan для четырёх ID выдал DIAGNOSTIC. Это не протокол
интеграционной сборки. Матрицы исторических запусков не заменялись.

### Одна заявка интегратору

Последовательно выполнить блок «Команды интегратору» и замер RSS выше
на одной интеграционной ревизии. Для последних изменений добавить

```bash
cargo test --offline --locked -p hics-fm-search --lib durable::slot::tests::
cargo test --offline --locked -p hics-fm-backend-local --lib sys::inotify::tests::application_watch_accepts_alias_but_rejects_descriptor_redirect -- --exact
cargo test --offline --locked -p hics-fm-qt --lib view_store::important_places_watch::tests::
```

Получить пути для test-path-boundaries.py можно перед его вызовом так

```bash
set -eo pipefail
fast29_libtest() {
    cargo test --offline --locked --lib --no-run --message-format=json -p "$1" |
        python3 -B -c 'import json,sys
paths = [r["executable"] for r in map(json.loads, sys.stdin)
         if r.get("executable") and r["profile"]["test"] and r["target"]["name"] == sys.argv[1].replace("-", "_")]
if len(paths) != 1: raise SystemExit("expected exactly one libtest")
print(paths[0])' "$1"
}
VFS_LIBTEST=$(fast29_libtest hics-fm-vfs)
META_LIBTEST=$(fast29_libtest hics-fm-meta)
STORAGE_LIBTEST=$(fast29_libtest hics-fm-storage)
LOCAL_LIBTEST=$(fast29_libtest hics-fm-backend-local)
```

Граница передачи остаётся partial. Нужны libtest и настоящие трассировки
собранных бинарников, в том числе на минимальном ядре. Для него остались
числовой переход read_pin и резервная публикация linkat. Реестр требует
также проверки остальных путей, включая чужие области. В частности,
на момент a0fed216 вне среза оставались монитор таблицы монтирований VFS
(разобран ниже в следующем блоке), повторные открытия в copy,
работа с xattr и сквозные интервалы до замены. Здесь не изменялись
политика инвалидации монтирований, mounted_read, copy и Cargo-манифесты.

## Монитор таблицы монтирований поверх a0fed216

Профильный блок REQ-SEC-020, REQ-SEC-021, REQ-VFS-032 и REQ-VFS-033.
На каждую попытку снимка общий помощник resolution проверяет тип procfs
через fstatfs и закрепляет self с BENEATH, NO_MAGICLINKS и NO_XDEV.
Обычная ссылка self нужна для выбора процесса. Для mounts и mountinfo
дополнительно действуют NO_SYMLINKS и O_NOFOLLOW. Оба файла открываются
через openat2 с одним dirfd. Повторяется только EAGAIN до трёх раз.
Подмену отдельного файла bind-монтированием запрещает NO_XDEV.
Без стенда с подменой монтирования этот случай экспериментально не проверен.

В этой версии Monitor сначала открывал mounts для POLLPRI. Абсолютную
регистрацию inotify позднее заменили в разделе «Относительная метка mountinfo». Путь этого API не используется для чтения данных.
При ошибке регистрации продолжают работать POLLPRI и счётчик инвалидации.
Новый dirfd живёт только на время попытки. Загрузчик native вызывается
первым, а открытие mountinfo осталось внутри отложенного чтения table
после проверки секундного лимита, включая ошибки. Сохранены 100 мс
объединения уведомлений, три попытки снимка, предел 8 МиБ с дополнительным
байтом для обнаружения превышения и отказ при незавершённой строке.
Методы MountPlan не изменялись. Независимый субагент проверил порядок
наблюдения, отложенного чтения и тесты лимитов.

Локально выполнены bash -n scripts/test-mount-cache.sh и git diff --check.
Проба Python через Linux openat2 проверила тип procfs, общий fd self,
оба открытия, полноту ограниченного чтения, регистрацию inotify и poll
без изменения монтирований. Открытие cwd дало ELOOP, отсутствующего имени
— ENOENT. Встроенная проверка трассы на синтетических строках приняла
один снимок и четыре с секундными интервалами. Отклонены отсутствие
O_NOFOLLOW, чужой dirfd, слишком частое чтение, абсолютное открытие,
отсутствие NO_XDEV и чтение без предшествующего открытия mounts.
Эти пробы не подтверждают срабатывание реального события монтирования.

Команды интегратору под общей блокировкой QA из hics-files

```bash
export TMPDIR=/var/tmp/dpfm/tmp CARGO_TARGET_DIR=/var/tmp/dpfm/target-base CARGO_INCREMENTAL=0
cargo test --offline --locked -p hics-fm-vfs --lib mounts::tests::
cargo test --offline --locked -p hics-fm-vfs --lib resolution::tests::
bash scripts/test-mount-cache.sh
```

Сценарий strace по-прежнему требует одно чтение за 10 000 стабильных
запросов и четыре чтения с интервалами от секунды при внедрении событий
ppoll. Добавлена отдельная синтетическая ошибка ENOSPC при регистрации
watch с требованием сохранить одно чтение. Нужен также интеграционный
стенд для действительных событий монтирования и udisks2. Сборка,
Rust-тесты и strace в этой ветке не запускались. Статусы остались partial.

## Общее повторное открытие и проверка EAGAIN после 18578ab2

Обычный namespace::reopen_pin теперь открывает удерживаемый файл через
строгий openat2 с O_EMPTYPATH без предварительного входа в procfs. Для
переданного ProcDirectory сначала проверяется поколение процесса, в том
числе при прямом открытии. Проверки типа и идентичности остаются с обеих
сторон. Разрешены только режим чтения и чтение с записью, без усечения.
Сохранены CLOEXEC, NONBLOCK и NOCTTY. Старый вариант после EINVAL
дополнительно проверяет числовую ссылку тем же descriptor_link, что VFS.
Сам вызов по числу на старом ядре остаётся исключением для SEC-021/VFS-033.
На Linux 7.3.8 проба Python с удалением исходного имени, созданием другого
файла на его месте и открытием O_RDONLY и O_RDWR по исходному O_PATH
подтвердила независимые позиции, исходный inode и неизменность замены.

Сценарий test-path-boundaries.py теперь требует четвёртый libtest VFS.
К исходным проверкам добавлены устройство null из маршрута UUID, два
независимых открытия после unlink и отказ при подмене числовой ссылки
обычной ссылкой с диска. Порядок конкретного openat2 для probe и UUID
берётся из успешной трассы нужного потока. Подстановка трёх EAGAIN должна
оставить четвёртый вызов успешным. При четырёх EAGAIN целевой libtest
обязан завершиться ошибкой без пятого вызова, иначе обёртка отклонит
результат. Это контролируемые отказы, не естественная гонка rename.
Указанные выше команды и список переменных обновлены. Матрицы приёмки
и единый перечень проб приведены в fast29-proc-admission.md.

### Подготовка к приёмке

Новые тесты inotify, Segment и замер RSS перенесены в inline mod tests
по ENG-100. Обновлены точное имя дочернего теста, фильтры выше и проверка
трасс. Исходный catalog_writes_and_mappings_survive_slot_replacement ещё
объявлен вне tests в durable/directory.rs на базе 3f7640ae. Перенос требует
синхронного изменения центрального scripts/acceptance_contract.py и имён
в протоколах. Его имя сохранено до согласованной миграции интегратором.

[Матрицы и проект записей](fast29-proc-admission.md) проверены через
agent_work.validate, acceptance_contract.probes, bash -n и печать четырёх
JSON-записей со статусом partial. Диагностический --plan не выдаёт квитанций.
Загрузка CASES в python3 -B подтвердила 11 сценариев и обновлённый фильтр.
Проверены rustfmt и git diff --check. Прогон Rust, трассы, RSS, KVM и общая
приёмка остаются за интегратором.

### Коррекция инъекции готовности M

У интегратора cf278 прошли стабильный режим и ENOSPC, затем получено одно
чтение вместо четырёх. В /var/tmp/dpfm/integrate-b4a0255c/trace279 все три
подмены вернули 1 для fd 4 без revents. Monitor::changed проверяет именно
revents. Скрипт теперь берёт fd из стабильной пробы, кодирует первый pollfd
в нативном формате и через poke_exit выставляет POLLPRI. Проверяются все три
входных и выходных fd, четыре чтения и каждый интервал от секунды.
Код монитора не менялся.

Локально bash -n scripts/test-mount-cache.sh и git diff --check прошли.
На трёх вызовах ppoll через python3 -B с ctypes и strace для fd 4 проверены
байты 0400000002000200, получение POLLPRI и три совпадения. Старую трассу
и подмену выходного fd проверка отклонила. Это контроль инъекции.
Повтор на VFS выполняет интегратор с дисковым TMPDIR.

```bash
bash scripts/test-mount-cache.sh /var/tmp/dpfm/target-base/debug/deps/hics_fm_vfs-09fb2dcf65aa1711
```

### cf310 и открытие метаданных по имени

После UUID в cf310 остановилась проверка трассы метаданных. Разрешённый
одиночный запуск готового libtest прошёл (1 passed, 24 filtered out).

```bash
strace -f -qq -s 512 -e trace=unshare,fchdir,open,openat,openat2,readlinkat,inotify_add_watch /var/tmp/dpfm/target-base/debug/deps/hics_fm_meta-bad79c88dcd74b10 --exact file::tests::metadata_rejects_redirects_and_keeps_original_inode
```

В этой сборке исходный O_PATH и две пары O_PATH и O_RDONLY относятся
к одному относительному имени и dirfd 5. Между парами тест создаёт замену.
Вызова с пустым именем нет. Для этого маршрута проверяются все пять
успешных открытий, их типы, запрет ссылок, BENEATH, замена между парами,
отсутствие числового обхода и открытие каталога с NO_XDEV.
При наличии пустого имени сохранена исходная проверка O_EMPTYPATH.
Сопоставление трассы не доказывает тождество inode само по себе.

Реальная трасса прошла проверку через runpy в python3 -B. Десять изменений
трассы отклонены (пропуск, дубликат, другой dirfd, две подмены флагов защиты,
ошибка открытия, запись, другое имя, числовое и пустое открытие).
git diff --check прошёл. Полный сценарий cf310 остаётся за интегратором.
По сообщению ведущего в 302 прошли 17 трасс дескрипторов. Эти данные
не переносились в статусы матриц.

## Граница EAGAIN и совместимого открытия

Срез SEC-021 и VFS-033, базовая реализация сверена с 6e4d299d.
Ранее оба потребителя рассматривали любой конечный EINVAL как основание
для открытия по числу. После одного, двух или трёх EAGAIN это позволяло
начать новую попытку с resolve=0. В resolution::try_open_empty_path теперь
только первый EINVAL даёт Ok(None). Оба потребителя сохраняют все остальные
ошибки, включая поздний EINVAL. Исходная сигнатура open_empty_path и её
строгая семантика сохранены. Единственный цикл retry по-прежнему ограничен
тремя повторами. Первый EINVAL сам по себе не доказывает версию ядра.

Контроль на 7.3.8-1-cachyos через python3 -B, ctypes и дисковый TMPDIR.
После unlink и замены исходного имени у удерживаемого файла st_nlink равен
нулю. При BENEATH, NO_MAGICLINKS, NO_SYMLINKS и NO_XDEV для O_RDONLY и
O_RDWR пустое имя без O_EMPTYPATH дало ENOENT, точка дала ENOTDIR,
числовая ссылка procfs дала ELOOP. Чтение из dup исходного O_PATH дало
EBADF. Строгое открытие прежнего имени вернуло замену. С O_EMPTYPATH оба
дескриптора читали старые байты. Это контроль альтернатив на новом ядре.

Для 6.18 общего строгого перехода от одного удалённого O_PATH к новому
читаемому либо записываемому файловому описанию здесь не подтверждено.
Вариант для владельцев вызывающих операций — до потери имени получать
независимые дескрипторы нужных режимов через строгий openat2 с проверкой
типа и идентичности, затем передавать их потребителям. Для уже переданного
безымянного файла или дескриптора портала нужен отдельный контракт владельца
доступа. Обычный dup не даёт независимую позицию и не снимает право записи.
Нельзя выдавать такой вариант за замену для произвольного O_PATH.

Остаётся resolve=0 после первого EINVAL. Отказ от него без миграции
потребителей повредит совместимости с минимальным ядром UX-024. Прогон
на 6.18 отсутствует. Новая проверка моделирует последовательности ошибок,
а не их естественное воспроизведение. Rust-тесты здесь не запускались.
Команды для единой интеграционной версии на обоих ядрах

```bash
set -eo pipefail
export TMPDIR=/var/tmp/dpfm/tmp CARGO_TARGET_DIR=/var/tmp/dpfm/target-base CARGO_INCREMENTAL=0
proc_check_exact() {
    local package=$1 name=$2 log
    log=$(mktemp "$TMPDIR/proc-guard.XXXXXXXX")
    cargo test --locked --offline -p "$package" --lib "$name" -- --exact --show-output --color never 2>&1 | tee "$log"
    test "$(grep -Fxc "test $name ... ok" "$log")" = 1
    grep -Fq 'test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured;' "$log"
    if grep -Eiq '^[[:space:]]*(skip(ped)?|blocked)\b' "$log"; then return 1; fi
}
proc_check_exact hics-fm-vfs resolution::tests::only_initial_einval_can_select_numeric_reopen
proc_check_exact hics-fm-vfs resolution::tests::read_pin_opens_path_only_file_with_independent_cursors
proc_check_exact hics-fm-backend-local namespace::tests::reopening_survives_unlink_and_keeps_offsets_independent
proc_check_exact hics-fm-backend-archive namespace::tests::decoder_pin_survives_replacement_without_sharing_access
proc_check_exact hics-fm-backend-local copy::reopen::tests::detached_pin_keeps_read_only_cursor_and_rejects_replacement_link
```

Отдельно сохранить REOPEN из test-path-boundaries и вывод copy_reopen_trace.py.
Успех этих функциональных тестов при legacy не подтверждает строгую политику.

## Отдельная проверка O_EMPTYPATH на двух ядрах

В `server-qa/dpfm-qa-1798511536.log` строки 236–240 относятся к
Linux 6.8.0-90-generic. Испытание закрепило существующий Cargo.toml с O_PATH.
Первый openat2 с пустой строкой, 0x4000000, O_RDONLY, O_NOCTTY, O_NONBLOCK,
O_LARGEFILE, O_CLOEXEC и четырьмя строгими RESOLVE вернул ENOENT.
Тест read_pin_opens_path_only_file_with_independent_cursors завершился FAILED.
На этом основании не добавлялся переход по числу после ENOENT.

В двух guest349 проверены версии 6.18.68-1-cachyos-lts и 7.4.0-3-cachyos.
Журналы совпали по SHA-256 с runner-guest349.md. По сценарию
test-copy-mounts-guest.sh из 6e4d299d это copy_mounts_native и copy_mixed_window.
Проверены копии с FAT и NTFS и отказ смешанного окна. В журналах нет
параметров и результата пустого openat2. Поведение 6.18 из них вывести нельзя.

Для прямой проверки запускать из hics-files той же сборки, что и VFS_LIBTEST
(функция fast29_libtest выше). Скрипт переносит один готовый libtest и
настоящий Cargo.toml по пути CARGO_MANIFEST_DIR в одноразовый ext4-образ.
Тест выполняется под UID 1000 без сети, на диске гостя, под strace. Нужны
Btrfs TMPDIR, qa.lock, KVM, QEMU, e2fsprogs, strace, setpriv, bash, ldd,
Python и установленные пары ядра и модулей. Скрипт не собирает приложение.

```bash
set -eo pipefail
export TMPDIR=/var/tmp/dpfm/tmp
# VFS_LIBTEST из текущего каталога сборки, OUT — существующий каталог на диске.
vfs=$(realpath -e -- "${VFS_LIBTEST:?}")
reports=$(mktemp -d "${OUT:?}/proc-kernels.XXXXXXXX")
echo "$reports"
failed=0
for release in 6.18.68-1-cachyos-lts 7.4.0-3-cachyos; do
    if ! HICS_FM_TEST_GUEST_RELEASE="$release" bash scripts/test-proc-empty-path-guest.sh "$vfs" 2>&1 | tee "$reports/$release.log"; then
        failed=1
    fi
done
sha256sum "$reports"/*.log
test "$failed" = 0
```

Сверить одинаковые хеши libtest и манифеста. В каждом отчёте нужны правильный
uname, один успешный тест без ignored, два строгих чтения от закреплённого fd
и строка PASS strict O_EMPTYPATH. Диагностика NOT STRICT указывает errno
и наличие числового resolve=0. Такая ветвь не засчитывается даже при
функциональном успехе libtest. Отсутствие ожидаемого pin означает проблему
с исходным путём или стендом. Эта проба не проверяет удалённый файл и O_RDWR.

Здесь выполнены bash -n для обоих сценариев, контроль анализатора на фрагменте
6.8 с добавленной рамкой отчёта, синтетическом EINVAL с числовым переходом,
двух формах успешной записи флага и 12 отрицательных вариантах. Гости не
запускались. Без их протоколов результат обеих проб остаётся NOT RUN.

## Относительная метка mountinfo на ef435181

Новая ветка feat/fast29-proc-events от ef4351817e4698c8819f1581b13b5c9ec6cee9de.
REQ-SEC-020/021 и REQ-VFS-032/033, маршрут M. В backend-local и Tantivy
регистрация каталогов и чтение сегментов уже не требуют повторного открытия
по абсолютному пути procfs. Исключением оставалась регистрация mountinfo.

VFS открывает mounts относительно проверенного каталога процесса для POLLPRI.
Приложение и CLI вызывают install_mount_reader до первого снимка. Там же
подключается наблюдатель backend-local через install_mount_watch. При первой
установке меняется поколение, чтобы ранее созданный снимок обновил наблюдатель.
Для каждой новой таблицы отдельный короткоживущий поток изолирует CLONE_FS,
делает fchdir по тому же каталогу процесса и регистрирует только mountinfo
с IN_MODIFY, IN_ATTRIB и IN_DONT_FOLLOW. После join остаётся один fd наблюдения.
На 10 000 попаданий в действующий кэш новых потоков регистрации не требуется.
Номер поколения считывается до установки метки, чтобы не потерять инвалидацию
во время запуска потока. VFS сохраняет запрет unsafe.

Если платформа запрещает unshare, исчерпаны метки либо потребитель VFS
не установил локальный адаптер, действуют POLLPRI и явная инвалидация
без inotify. UDisks продолжает передавать уведомления в приложении.
У автономного потребителя VFS для inotify теперь необходим вызов
install_mount_reader локального backend. Нет возврата к абсолютной метке.
Нативный загрузчик таблицы, бюджет чтений, debounce и MountPlan не изменялись.

Локальные наблюдения на диске через python3 -B, ctypes и strace

- Регистрация на настоящем procfs прошла в отдельном потоке с тем же
  dirfd, что использовался для mounts и mountinfo. Cwd вызывающего потока
  не изменился. Реального перемонтирования в этой пробе не было.
- Подмена имени каталога на диске не перенаправила метку. Изменение файла
  замены дало EAGAIN при чтении очереди, запись и chmod исходного файла
  дали реальные IN_MODIFY и IN_ATTRIB.
- При инъекции EPERM в unshare не было fchdir и установки метки. При ENOSPC
  регистрация вернула ошибку. В обоих случаях ppoll с POLLPRI остался доступен.
- Проверены bash -n, rustfmt --check, check-unsafe-rationale.py, git diff --check.
  Анализатор volume-table проверен на реальных строках регистрации с
  синтетическими перечислениями и 15 отрицательными контролями. Для кэша
  проверены синтетические времена одного и четырёх чтений. Это не запуск Rust.

Команды интегратору в hics-files под общей блокировкой QA

```bash
set -eo pipefail
export TMPDIR=/var/tmp/dpfm/tmp CARGO_TARGET_DIR=/var/tmp/dpfm/target-base CARGO_INCREMENTAL=0
case_name=sys::inotify::tests::mountinfo_events_stay_with_the_pinned_task
log=$(mktemp "$TMPDIR/proc-events.XXXXXXXX")
cargo test --offline --locked -p hics-fm-backend-local --lib "$case_name" -- --exact --show-output --color never 2>&1 | tee "$log"
test "$(grep -Fxc "test $case_name ... ok" "$log")" = 1
grep -Fq 'test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured;' "$log"
if grep -Eiq '^[[:space:]]*(skip(ped)?|blocked)\b' "$log"; then exit 1; fi
bash scripts/test-mount-cache.sh
bash scripts/test-volume-table.sh
```

Нужен один точный ok с нулём ignored. В test-mount-cache.sh можно передать
готовые VFS libtest и пример volume_check первым и вторым аргументами.
Ожидаются 1/1/1/4 чтения для стабильного VFS, ENOSPC, EPERM и трёх
инъекций POLLPRI, интервалы повторных чтений от секунды. В test-volume-table.sh
проверяются успешные метки из приватного cwd до каждого перечисления,
относительный openat2 при запасном чтении и существующий сценарий реального
bind/remount в изолированном пространстве имён. Локально Rust и этот сценарий
не запускались. Смена источника после проверки rename и режим старого ядра
не относятся к дельте. Статусы требований не менялись.

## Слот Tantivy на базе 87149eb3

REQ-SEC-020, REQ-SEC-021, REQ-VFS-032, REQ-VFS-033. В этой базе
`durable.rs` уже передаёт `Catalog` в `Index::open` и `Index::create`.
В `durable/directory.rs` сегмент удерживает файл и читает диапазон через
`read_exact_at`. У Tantivy 0.22 путь через `MmapDirectory` выбирает
`Index::open_in_dir`. В search его вызывают только тесты совместимости
в execution.rs и lib.rs. Исключения procfs при открытии сегмента в этом
коде не обнаружено. Независимые проверки формата на диске сохранены.

При проверке состава открытого индекса и уборке временных слотов
`rustix 1.1.6/src/backend/linux_raw/fs/dir.rs::_read_from` открывал
точку через обычный openat. Теперь `slot::cursor` передаёт в `Dir::new`
отдельный файл от `child` с BENEATH, NO_MAGICLINKS, NO_SYMLINKS, NO_XDEV
и максимум тремя повторами EAGAIN. Каждый обход получает своё смещение.
Тест подмены слота дважды проверяет размер исходного файла после публикации
(5 байт против 7 в подмене). Трасса требует два открытия точки относительно
родителя сегмента и успешный getdents64 на каждом выданном дескрипторе.

Локально прошли git diff --check, rustfmt --edition 2024 --config
skip_children=true --check для slot.rs и directory.rs и компиляция Python
в памяти. Отдельная проба Python ctypes под strace на Linux 7.3.8-1-cachyos
x86_64 в TMPDIR закрепила каталог, переименовала его и создала подмену.
Оба openat2 с resolve=15 и getdents64 вернули исходный набор имён.
Проверка трассы отвергла отсутствие BENEATH, пропуск getdents64, обычный
openat, другой fd чтения и другой родитель. Это проверка syscall и анализатора.
Rust и полный набор трасс локально не запускались.

Команды интегратору из hics-files на одной ревизии

```sh
cargo test --locked --offline -p hics-fm-search --lib durable::directory::catalog_writes_and_mappings_survive_slot_replacement -- --exact --show-output --color never
cargo test --locked --offline -p hics-fm-search --lib durable::slot::tests:: -- --show-output --color never
python3 -B scripts/test-descriptor-trace.py
```

Нужны точный ok, оба теста slot, ноль ignored и полный набор DESCRIPTOR_MARKERS
без пропусков. Старая трасса не проверяла курсоры. Прочие обходы вне слота
индекса, другие ядра и общая приёмка четырёх ID этим результатом не покрыты.
