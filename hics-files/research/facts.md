# Фактологическая база (grounding) — HICS Files

Этот файл — источник проверенных фактов и цифр для всех документов ТЗ.
Все документы ТЗ обязаны либо ссылаться на факты отсюда, либо явно помечать
утверждение как `[ПРЕДПОЛОЖЕНИЕ]` / `[ТРЕБУЕТ ЗАМЕРА]`.

---

## F-01. Эталон производительности: KIO / Dolphin (2026)

Источник: Méven Car, «Making KIO copy many files fast», KDE Blogs, 2026-07-28
<https://blogs.kde.org/2026/07/28/making-kio-copy-many-files-fast/>

Методика: Intel Core i7-1365U, сборка RelWithDebInfo, реальный раздел ext4
(без reflink, `copy_file_range` копирует настоящие байты), медиана 5 прогонов
(3 для крупного набора), после прогрева. Эталон — `cp -r --preserve=mode,timestamps`.

**5000 файлов по 4 КиБ (many-small-files):**

| Версия | Медиана |
|---|---|
| `cp -r` (coreutils) | 81 ms |
| KIO 6.28.0 | 1616 ms |
| KIO 6.29-dev (master) | 396 ms |
| KIO 6.29-dev + batch-copy | 88 ms |
| KIO 6.29-dev + batch-copy-stat | 93 ms |

**1000 файлов по 5 МиБ (bulk data):**

| Версия | Медиана |
|---|---|
| `cp -r` | 1312 ms |
| KIO 6.28.0 | 1997 ms |
| KIO 6.29-dev (master) | 1687 ms |
| KIO 6.29-dev + batch-copy | 1506 ms |
| KIO 6.29-dev + batch-copy-stat | 1454 ms |

**Выводы, которые надо перенести в ТЗ:**

1. Стоимость на файл, а не пропускная способность, доминирует на мелких файлах.
   Разница `cp` vs KIO 6.28 — ~20x.
2. Три источника накладных расходов, найденные в profile (off-CPU flame graph
   по `sched:sched_switch`):
   - межпроцессный/межпоточный round-trip команды на каждый файл (~15 % blocking time);
   - чтение `/proc/self/mountinfo` на каждую операцию копирования;
   - `statx` на каждый исходный файл до копирования.
3. Что помогло:
   - in-process worker thread вместо отдельного процесса (KIO 5.95, David Faure, MR kio!740);
   - `ThreadConnectionBackend` — настоящий in-memory транспорт вместо socketpair,
     заявлен zero-copy для чтения (kio!2279);
   - batch-copy: один вызов worker'а на пачку файлов локальный→локальный,
     внутри `copy_file_range` + reflink на btrfs/XFS (kio!2282);
   - batch-stat: батчирование фазы `statx`.
4. Batch fast-path сознательно консервативен: только plain local-to-local на
   отзывчивой ФС; всё остальное (сеть, FAT/NTFS, конфликты с диалогом)
   падает на обычный per-file путь. «A hung mount can never freeze the batch».
5. KIO никогда не побьёт `cp` и не должен: он ещё делает per-file прогресс,
   pause/cancel, undo-запись, сохранение прав и времени, разрешение конфликтов
   и уведомление открытых файловых менеджеров об изменениях.
6. На btrfs/XFS batch-путь делает reflink вместо копирования — «это меняет
   картину для крупных файлов полностью».

Дополнительно, Dolphin 26.08 (Méven Car, 2026-08-26,
<https://blogs.kde.org/2026/08/26/dolphin-26.08-and-kio-perf-improvements/>):
- Группировка отвязана от сортировки: добавлена отдельная group role (bug 416134),
  «Same as Sort» / явный критерий; внутри группы вторичный ключ — обычная сортировка.
- Фильтр-бар: явные режимы Plain Text / Glob / Regex + переключатель регистра
  (раньше авто-детект `*`, `?`, `[` ломал фильтрацию файлов с такими именами;
  невалидное выражение теперь красит бар в красный).
- Колонка «Folder Name» в details view для результатов поиска/раскрытого дерева (bug 433937).
- Per-folder zoom (запоминание масштаба на папку).
- «Focus Other View» — отдельное действие вместо настройки «Tab переключает вид».
- Закрытие вкладок слева/справа.
- Type-ahead feedback в статус-баре: показываются набранные клавиши и выбранное имя.
- Natural sort: `file.2.txt` сортируется естественно (bug 411707).
- Icon overlays (эмблемы) рисуются фиксированного размера, а не композитятся
  в миниатюру и не масштабируются вместе с ней (bug 498211) — иначе размер
  эмблемы отличался от файла к файлу и обрезался при дробном масштабировании.
- Inline rename сохраняется, когда элемент уезжает из области видимости (bug 506884).
- Размер папки в колонке Size считался неверно для папок с 200+ элементами (bug 509150).
- Терминал-панель ресинхронизируется по F5, потому что Konsole не сигналит
  о завершении foreground-программы (bug 510557).
- Session restore для первого инстанса при `--new-window` (bug 464693).

---

## F-02. `copy_file_range(2)`

Источник: man7.org, <https://man7.org/linux/man-pages/man2/copy_file_range.2.html>

- In-kernel copy между двумя fd без переноса данных в user space и обратно.
- `flags` должен быть 0. `off_in`/`off_out` могут быть NULL (тогда используется
  и обновляется файловый offset).
- Может вернуть меньше запрошенного — нужен цикл.
- `fd_in` и `fd_out` могут указывать на один файл, но диапазоны не должны пересекаться.
- Оба fd должны быть regular files, иначе `EINVAL`.
- Linux 4.5+. Крупная переработка в 5.3 (уточнена семантика, строгая проверка границ).
- С 5.19 возможна кросс-ФС копия, если обе ФС одного типа и поддерживают её;
  иначе `EXDEV`. До 5.3 `EXDEV` при любой кросс-ФС.
- `EOPNOTSUPP` с 5.19 — ФС не поддерживает операцию.
- Даёт ФС возможность «copy acceleration»: reflink (copy-on-write shared extents)
  или server-side copy (NFS).
- **Разреженные файлы:** `copy_file_range` может развернуть (материализовать) дыры.
  Рекомендация из man-страницы: копировать в цикле, используя `lseek(SEEK_DATA/SEEK_HOLE)`
  для поиска сегментов с данными.
- glibc: с 2.30 user-space fallback удалён, при отсутствии в ядре — `ENOSYS`.

**Следствия для ТЗ:** движок копирования обязан (а) выбирать стратегию по типу ФС
и паре src/dst, (б) иметь fallback-цепочку reflink → copy_file_range → sendfile/splice →
read/write, (в) сохранять разреженность через SEEK_DATA/SEEK_HOLE, (г) корректно
обрабатывать частичное копирование и `EXDEV`.

---

## F-03. io_uring: где он реально помогает

Источники:
- «Zero-copy I/O with io_uring: performance limits in high-throughput network and
  file-system workloads», COLD SCIENCE №32/2026
  <https://cyberleninka.ru/article/n/zero-copy-i-o-with-io-uring-performance-limits-in-high-throughput-network-and-file-system-workloads>
- «High-Performance DBMSs with io_uring: When and How to use it», arXiv:2512.04859
  <https://arxiv.org/abs/2512.04859>

Ключевые тезисы (прямо применимы к нашему движку):

| Путь I/O | Что снимается | Что остаётся доминирующим | Ожидаемый выигрыш |
|---|---|---|---|
| TCP receive, zero-copy | копия kernel→user | split заголовков NIC, flow steering, RSS, affinity очередей, переиспользование буферов, обработка TCP | высокий для bulk на поддерживаемом NIC |
| Direct file I/O + registered buffers | повторный pin/map и трансляция адресов | ФС/блочный путь, очереди NVMe, обработка completion, планирование CPU | полезен при высоких IOPS и стабильном переиспользовании буферов |
| **Buffered file I/O** | **никакого полного устранения копии** | page-cache lookup/copy, readahead, writeback, блокировки, residency кэша | **в основном batching/concurrency** |

- «io_uring can improve concurrency and reduce control-path overhead, yet it does
  not generally turn a buffered read into a zero-copy device-to-application operation.»
- «At small message sizes, protocol processing, queue handling, application memory
  access, and notification costs can outweigh the removed copy.»
- Наивная замена традиционных I/O-интерфейсов на io_uring **не обязательно** даёт
  выигрыш; нужны guidelines. В кейсе PostgreSQL интеграция io_uring по guidelines
  дала +14 %.
- Существует zero-copy режим FUSE поверх io_uring (страницы запроса/folio page-cache
  через registered buffers), но нужны привилегии и пул буферов; не-page-backed
  метаданные запроса всё равно копируются.

**Следствие для ТЗ:** io_uring — не серебряная пуля для копирования файлов.
Его место: (1) массовый `statx`/`openat`/`readlink` при листинге и сканировании,
(2) параллельные мелкие операции, где важен syscall-batching, (3) отмена
in-flight операций (`IORING_OP_ASYNC_CANCEL`), (4) при наличии — FUSE-бэкенд
для архивов/сетевых ФС. Основной движок копирования должен строиться вокруг
`copy_file_range`/reflink + батчинга, а не вокруг io_uring.

---

## F-04. Спецификации freedesktop.org (обязательные к соблюдению)

Источник: <https://specifications.freedesktop.org/>

| Спецификация | Версия | Зачем нам |
|---|---|---|
| basedir | 0.8 | `XDG_DATA_HOME`, `XDG_CONFIG_HOME`, `XDG_CACHE_HOME`, `XDG_STATE_HOME`, `XDG_RUNTIME_DIR` |
| trash | 1.0 | корзина, `.trashinfo`, `Trash/files`, `Trash/info`, `%YYYY-%mm-%ddT%HH:%MM:%SS` |
| shared-mime-info | 0.22 | типы, glob-веса, magic, `mime.cache`, наследование, `sub-class-of` |
| thumbnail | 0.8.0 | `~/.cache/thumbnails/{normal,large,x-large,xx-large}`, PNG, `Thumb::URI`, `Thumb::MTime`, `Thumb::Size`, fail-файлы |
| icon-theme | 0.13 | поиск иконок, `index.theme`, наследование тем, `Inherits` |
| icon-naming | 0.8.90 | `folder`, `text-x-generic`, `image-x-generic`, ... |
| desktop-entry | 1.5 | `.desktop`, `MimeType`, `Exec`, `%f/%F/%u/%U`, `Actions`, `TryExec` |
| mime-apps | 1.0.1 | `mimeapps.list`, `default/list/added/removed` |
| recent-files | 0.3 | `recently-used.xbel` |
| clipboard | 1.0 | `CLIPBOARD`/`PRIMARY`, targets `text/uri-list`, `x-special/gnome-copied-files`, `application/x-kde-cutselection` |
| notification | 1.3 | прогресс и завершение операций |
| autostart | 0.5 | — |
| fhs | 3.0 | раскладка ФС |
| menu | 1.1 | категории |
| appstream | — | метаданные пакета |

Плюс не-freedesktop, но обязательные: XDG Desktop Portal
(<https://flatpak.github.io/xdg-desktop-portal/>), Wayland `wl_data_device`
+ `application/xdg-toplevel-drag` (drag-to-window), MPRIS (для медиа-превью),
`org.freedesktop.UDisks2`, `org.freedesktop.login1`, `org.freedesktop.FileManager1`
(ShowItems/ShowFolders/ShowItemProperties — обязательный интерфейс, которым
браузеры и мессенджеры открывают папки и подсвечивают файлы).

---

## F-05. Dolphin: структура функционала (по официальному handbook)

Источник: «The Dolphin Handbook», Revision KDE Gear 26.12 (2026-10-24),
<https://docs.kde.org/stable_kf6/en/dolphin/dolphin/>

Оглавление (это и есть минимальный функциональный паритет):

1. Introduction
2. Using Dolphin
   - Dolphin User Interface; The Dolphin View; Using the View; Dolphin View Appearance;
     Selecting Items in the View
   - Location Bar: Bread Crumb Mode / Editable Mode
   - Places and Context; Panels: Places, Information, Folders, Terminal
   - Quick Tips: Quick Bookmarking, Filtering Files, Finding Files and Searching in Files,
     Mounting Storage Media, Undo Actions, Renaming A Batch Of Files,
     Comparing A Selection Of Files or Folders
3. Configuring Dolphin
   - Preferences: Interface, View, Context Menu, Trash, User Feedback
   - Folder View Display Style; The View Display Style dialog
4. Command Reference — File / Edit / View / Go / Tools / Settings & Help menus
5. Miscellaneous Questions
6. Credits and License

Из README Dolphin (github.com/KDE/dolphin) — философия, которую надо унаследовать:
- Фокус на удобстве, но «Dolphin is quite full-featured, but the features are
  carefully chosen so as to not impede any of the users in the target user groups».
- Персоны: Lisa (10 лет опыта с ПК, не знает иерархию Linux, нужен менеджер
  для фото/документов/PDF) и Simon (разработчик, 8 лет, большая коллекция фото и музыки).
- Правило «Non-Intrusive Features»: перед добавлением фичи проверить, не обязательна ли
  она для целевой группы; если нет — проверить, неинтрузивна ли она; если добавляет
  много шума в главное меню, контекстные меню или тулбар — не добавлять.

Dolphin 26.08: три режима вида — grid (icons), details (compact/details), tree;
встроенный терминал; плагины (git, Nextcloud, Samba sharing, Zeroconf).
KDE Connect интеграция (схема `kdeconnect`).

---

## F-06. Nautilus / GNOME Files: что известно про архитектуру и боли

Из исследования экосистемы расширений (2026):
- «GNOME Files has no public API for adding custom views anymore» — расширения
  вынуждены внедряться в дерево виджетов в рантайме (пример: nautilus-my-computer),
  что ломается при смене внутренней раскладки (Zorin OS 18).
  **Вывод для нас: у нас должен быть публичный, версионированный API видов.**
- Nautilus Actions выпилен, заменён сторонними расширениями (actions-for-nautilus),
  которые эмулируют старое поведение, интерполяцию `%f/%F` и экранирование.
  **Вывод: меню действий должно быть декларативным, data-driven, с чётко
  определённой семантикой placeholder'ов и экранирования.**
- Column view (Miller columns) в Nautilus отсутствует как штатный режим; сторонний
  проект добавляет его как третий режим (Ctrl+3) рядом с grid/list и переделывает
  переключатель в сегментированный Grid/List/Column.
  **Вывод: Miller columns — обязательный штатный вид (это же ядро UX Finder).**

---

## F-07. Производительность чтения каталогов (общая теория)

- `getdents64` возвращает записи пачками; размер буфера влияет на число syscall.
  Разумно читать блоками по 32–256 КиБ, а не по одной записи.
- `statx(2)` (Linux 4.11+) умеет отдавать нужную маску полей (`STATX_BASIC_STATS`,
  `STATX_BTIME`, `STATX_MNT_ID`) и не требует `lstat`+`stat`+доп. вызовов.
  `AT_STATX_DONT_SYNC`/`AT_STATX_FORCE_SYNC` управляют синхронизацией с сервером
  для сетевых ФС.
- `d_type` из `getdents64` позволяет не делать `stat` для определения «папка/файл»
  на ФС, которые его заполняют (ext4, xfs, btrfs); `DT_UNKNOWN` — надо `statx`.
- `openat2(2)` (Linux 5.6+) с `RESOLVE_BENEATH`/`RESOLVE_NO_SYMLINKS`/`RESOLVE_NO_MAGICLINKS`
  — безопасное открытие относительно каталога без гонок симлинков.
- `renameat2(2)` с `RENAME_NOREPLACE` / `RENAME_EXCHANGE` — атомарные rename
  и «обмен» имён (нужно для безопасной перезаписи и для undo).
- `O_TMPFILE` + `linkat(AT_EMPTY_PATH)` — атомарное создание файла без появления
 半-записанного файла в каталоге.
- `fallocate(FALLOC_FL_PUNCH_HOLE|KEEP_SIZE)` — «дырявление»; `FALLOC_FL_ZERO_RANGE`.
- `FIEMAP`/`FICLONE`/`FICLONERANGE` ioctl — reflink. btrfs, XFS (reflink=1),
  и ФС с поддержкой `RENAME_*`/clone. Не работает на ext4 (без нестандартных патчей).
- `inotify` НЕ рекурсивен, лимиты `max_user_watches` (по умолчанию часто 8192…524288),
  `max_user_instances`, `max_queued_events`; переполнение даёт `IN_Q_OVERFLOW`.
  Рекурсивное наблюдение большого дерева — это тысячи watch-descriptor'ов.
- `fanotify` умеет `FAN_MARK_FILESYSTEM`/`FAN_MARK_MOUNT` — наблюдение за всей ФС
  без watch на каждый каталог, но требует `CAP_SYS_ADMIN` (в новых ядрах —
  `FAN_UNLIMITED_MARKS`, `FAN_UNLIMITED_QUEUE`; unprivileged fanotify появился
  в 5.13 для `FAN_CLASS_NOTIF` с ограничениями).
- `statx` даёт `stx_btime` (birth time) на ФС, которые его хранят
  (ext4 с `extra_isize` поддержкой, btrfs, xfs, f2fs, ntfs3).

---

## F-08. KIO: архитектура для наследования и как не повторять ошибки

- KIO родом из KDE 2 (~2000). Ответ на «как делать I/O, не морозя UI» тогда —
  отдельный процесс-worker (бывшие kioslave), общающийся с приложением по сокету.
  Это предшествует NPTL (Linux 2.6, 2003).
- Плюс: падение worker'а `smb://` не роняет файловый менеджер.
- Минус: каждый запрос/ответ сериализуется и идёт через сокет с event-loop hop
  на каждой стороне; для `file://` это чистые накладные расходы.
- 2022: in-process worker thread для `file` (KIO 5.95).
- 6.29: `ThreadConnectionBackend` — без сокета.
- Вывод: **гибридная модель**. Локальный бэкенд — in-process, zero-copy, батчи.
  Сетевые/ненадёжные — изолированный процесс (или отдельный поток с жёсткими
  таймаутами и kill-switch).

---

## F-09. Целевые числа (задаются этим ТЗ, обоснованы F-01…F-03)

Определяются как бюджеты, а не как обещания; подлежат проверке на референсном
железе (см. 19-performance.md). Все — для локальной ФС ext4/btrfs на NVMe,
тёплый кэш, релизная сборка.

| Сценарий | Бюджет |
|---|---|
| Копирование 5000 × 4 КиБ (local→local, batch) | ≤ 120 ms (не хуже 1.5× `cp`) |
| Копирование 5000 × 4 КиБ через UI-пайплайн с прогрессом | ≤ 250 ms |
| Копирование 1000 × 5 МиБ | ≤ 1.5× `cp` |
| Первый показ каталога с 10 000 записей (до первого кадра) | ≤ 100 ms |
| Полный листинг 100 000 записей (данные в модели) | ≤ 700 ms |
| Скролл списка 100 000 записей | 60 fps, p99 frame ≤ 16.7 ms |
| Фильтрация (type-ahead) 100 000 записей | ≤ 50 ms на нажатие |
| Сортировка 100 000 записей | ≤ 120 ms |
| Память на 100 000 записей | ≤ 60 МиБ сверх базового RSS |
| Старт приложения до интерактивности | ≤ 400 ms |
| Открытие нового окна/вкладки | ≤ 120 ms |
| Миниатюра 256×256 из кэша | ≤ 2 ms |
| Генерация миниатюры изображения 12 Мп | ≤ 80 ms |
| Поиск по имени в индексированном дереве 1 млн файлов | ≤ 80 ms |
| Разрешение конфликта (диалог) — открытие | ≤ 50 ms |
| Undo последней операции (rename/trash) | ≤ 100 ms |

---

## F-10. Что запрещено

- Никаких macOS-специфичных вещей: `.DS_Store`, Finder tags через xattr
  `com.apple.*`, `NSFileCoordinator`, Quick Look (`qlmanage`), `FSEvents`,
  `kqueue`, APFS-специфика, `.app` bundles, `~/Library`, AirDrop/Handoff.
  Всё, что похоже на Finder UX — это UX-паттерн, а не платформа.
- Никакого GTK в рантайме (только Qt/QML).
- Никакого синхронного I/O в UI-потоке, вообще. Даже `stat`.
---

## F-11. Целевая платформа: HICS Shell (факты из репозитория)

Источник: <https://github.com/Paperosino/horse-in-coat-shell> (клонирован
2026-11-27, `project(hics VERSION 1.1.1 LANGUAGES CXX)`, лицензия GPL-3.0).

### Что это технически

**HICS — оболочка для Hyprland на Quickshell**, а не самостоятельное DE с
собственным композитором и не GTK/Qt-Widgets-окружение.

| Факт | Значение | Следствие для нас |
|---|---|---|
| Композитор | **Hyprland 0.56.2** (жёстко проверяется по `--version-json` и `abiHash`) | Wayland-only; X11-путь не нужен |
| Runtime оболочки | **Quickshell v0.3.2** (пинован, патчится) | QML-модули `qs.*`, `Quickshell`, `Quickshell.Io` |
| Qt | **Qt 6.9** (`find_package(Qt6 6.9 REQUIRED COMPONENTS Core Qml Quick ShaderTools)`) | наш минимум — Qt 6.9, не 6.8 |
| Сборка | **CMake ≥ 3.27**, C++ | мы обязаны собираться тем же драйвером |
| Лицензия | **GPL-3.0** (полный текст GPLv3 в `LICENSE`) | наш продукт — GPL-3.0-or-later; зависимости только GPL-совместимые |
| Поставка | нативный пакет: `install.sh`, `packaging/arch`, `distribution/`, `flake.nix` | нативный пакет, не Flatpak |
| Язык UI | русский по умолчанию, английский и системный — опция | i18n с русским как первым классом |

### Тема и токены (обязательно к переиспользованию)

Оболочка построена на **Material 3**-палитре:

- `shell/Commons/Color.qml` — синглтон с ролями
  `mPrimary`, `mOnPrimary`, `mSecondary`, `mTertiary`, `mSurface`,
  `mSurfaceVariant`, `mSurfaceContainer{,High,Low}`, `mOnSurface`,
  `mOnSurfaceVariant`, `mOutline`, `mOutlineVariant`, `mError`, `mOnError`,
  `mShadow`, `mHover` = `Qt.alpha(mPrimary, 0.12)`.
- `shell/Commons/Style.qml` — `uiScaleRatio`, `margin{XXS,XS,S,M,L,XL}`,
  `radius{S,M,L,XL}`, `fontSize{XS,S,M,L,XL}`, `animation{Fast,Normal,Slow}`,
  всё выводится из `Tokens` (масштаб, отступы, скругления, тайминги).

**Следствие:** наши имена токенов темы должны совпадать с M3-ролями, а
значения — читаться из того же источника, что у оболочки, иначе файловый
менеджер будет визуально чужим.

### Контракты интеграции, которые уже существуют

| Контракт | Как выглядит | Как используем |
|---|---|---|
| **Запуск приложений** | `hics-launch -- ПРОГРАММА АРГУМЕНТЫ…` создаёт scope `hics-app-….scope` в `app.slice`, чистое окружение через временный файл `0600`, **аргументы массивом, раскрытие переменных systemd отключено** | «Открыть с» и `Terminal=true` идут через `hics-launch`, если он есть; иначе — прямой `posix_spawn` |
| **Значки рабочего стола** | «используют общую папку XDG и стандартные интерфейсы установленных файловых менеджеров» | наш `org.freedesktop.FileManager1` — это и есть тот «стандартный интерфейс» |
| **Плагины оболочки** | `hics-1` — QML в процессе; **`hics-2` — Python-worker в bubblewrap, декларативные элементы, JSON-lines протокол, `permissions`** | берём модель `hics-2` как образец изоляции для наших внешних плагинов |
| **Пути конфигурации** | `~/.config/hics/`, `~/.local/share/hics/`, дефолты в `distribution/defaults/hics/` | наш конфиг — отдельный `hics-fm`, но тема читается из `hics` |
| **IPC оболочки** | `hics-shell ipc call <объект> <метод> …` (Quickshell IPC), не D-Bus | мы даём D-Bus (стандарт) + свой CLI; в оболочку не встраиваемся |
| **Уведомления/прогресс** | сервисы оболочки (`NotifData`) поверх freedesktop | обычные `Notify`-вызовы |

### Явное ограничение от автора оболочки

`docs/DE_PLATFORM.md`: «Собственный магазин приложений, **файловый менеджер**
и служба техподдержки в проект не добавляются.»

**Следствие:** HICS Files — **отдельное приложение**, а не модуль оболочки.
Интеграция — через стандарты freedesktop, `FileManager1`, `hics-launch` и
общие токены темы. Встраиваться в дерево Quickshell мы не должны: это
неподдерживаемый контракт (урок `F-06` про Nautilus).

---

## F-12. Референсное железо и минимальные версии (решено заказчиком)

| Параметр | Значение |
|---|---|
| CPU | **AMD Ryzen 5 5600** — 6 ядер / 12 потоков, Zen 3 |
| GPU | **NVIDIA GeForce RTX 3080** (драйвер NVIDIA proprietary или nouveau — уточнить) |
| RAM | **32 ГиБ DDR4-2666** |
| Ядро Linux | **6.18 (минимум)** |
| Qt | **6.9 (минимум)** — как у оболочки |
| Сборка | CMake ≥ 3.27 |
| Лицензия продукта | **GPL-3.0-or-later** |
| Поставка | **нативный пакет** (Arch: `PKGBUILD`; плюс `install.sh`-совместимая установка) |

**Следствия, которые надо применить в ТЗ:**

1. Ядро 6.18 — это очень свежее ядро: доступны `statmount`/`listmount` (6.8),
   `openat2`, `io_uring` со всеми нужными операциями, `landlock` ABI ≥ 6,
   `fanotify` с `FAN_UNLIMITED_MARKS`/`FAN_UNLIMITED_QUEUE`, кросс-ФС
   `copy_file_range` (5.19+), `statx` с `STATX_DIOALIGN`/`STATX_MNT_ID_UNIQUE`,
   `fchmodat2` (6.6+), `mount_setattr`. **Легаси-ветки (5.15/6.1) не нужны
   как обязательные**; fallback остаётся только ради тестируемости и
   переносимости на другие дистрибутивы — но не как цель.
2. 12 потоков → `tokio` worker = 12, blocking-пул = `clamp(12, 2, 8)` = **8**,
   thumbnail-пул = `clamp(12/2, 1, 4)` = **4** (значения из `05` §3.3 совпадают).
3. 32 ГиБ RAM снимает необходимость агрессивной экономии: бюджеты `19` §4.7
   (база ≤ 90 МиБ + 60 МиБ на 100k + 192 МиБ миниатюры) остаются, но перестают
   быть на грани.
4. GPL-3.0-or-later → **`unrar` (несвободная лицензия) не может быть
   зависимостью**; RAR — только через внешний опциональный бинарь, если он
   установлен пользователем, либо не поддерживается.
5. Нативный пакет → Flatpak-путь не first-class; порталы поддерживаются ради
   совместимости, но не как обязательный сценарий.
6. Wayland-only (Hyprland) → X11-бэкенд, XDND и X11-специфика из ТЗ
   **удаляются из обязательных**; XWayland-приложения — обычные клиенты,
   DnD с ними идёт через Wayland-протокол композитора.

---

## F-13. Палитра HICS: точная схема и её границы

Проверено по коду оболочки (`shell/assets/theme_manager.py`,
`shell/Services/Colours.qml`, `shell/assets/feature_data/default-palette.json`).

### Где лежит

```
$XDG_STATE_HOME/hics/scheme.json      # по умолчанию ~/.local/state/hics/scheme.json
```

**Не** `~/.config/hics/` — там настройки оболочки (`shell.json`, `tokens.json`,
`plugins.json`, …), а палитра живёт в **state**.

Пишется атомарно (`atomic_json`: `NamedTemporaryFile` → `fsync` → `replace`),
поэтому внешнее чтение не увидит полузаписанный файл. Запись выполняет
`theme_manager.save_current()`.

Второй, производный артефакт того же вызова:

```
$XDG_CONFIG_HOME/hypr/scheme/current.lua   # тот же набор цветов как Lua-таблица
```

Он нужен Hyprland для рамок; для внешнего потребителя `scheme.json` удобнее.

### Схема файла

```json
{
  "name": "catppuccin-mocha",
  "flavour": "mocha",
  "mode": "dark",
  "accent": "default",
  "variant": "tonalspot",
  "paletteVersion": 3,
  "colours": {
    "primary": "cba6f7",
    "surface": "1e1e2e",
    "onSurface": "cdd6f4",
    "…": "……"
  }
}
```

| Поле | Тип | Обязательность | Замечание |
|---|---|---|---|
| `name` | string | да | id темы; может быть алиасом |
| `flavour` | string | да | вариант внутри темы (`mocha`, `latte`, …) |
| `mode` | `"dark"` \| `"light"` | да | иначе `save_current` бросает ошибку |
| `accent` | string | да | выбранный акцент |
| `variant` | string | нет | схема тонирования (напр. `tonalspot`) |
| `paletteVersion` | int | нет | ставится только для не-кастомных тем |
| `colours` | object | да | **HEX без `#`**, 6 знаков, нижний регистр |

### Роли в `colours`

Полный набор — **74 роли** (файл `default-palette.json`). Три группы:

1. **Material 3** (основное, что нам нужно):
   `primary`, `onPrimary`, `primaryContainer`, `onPrimaryContainer`,
   `primaryFixed`, `primaryFixedDim`, `onPrimaryFixed`, `onPrimaryFixedVariant`,
   `secondary*`, `tertiary*`, `error`, `onError`, `errorContainer`,
   `onErrorContainer`, `surface`, `onSurface`, `surfaceVariant`,
   `onSurfaceVariant`, `surfaceDim`, `surfaceBright`,
   `surfaceContainerLowest|Low|»|High|Highest`, `background`, `onBackground`,
   `outline`, `outlineVariant`, `inverseSurface`, `inverseOnSurface`,
   `inversePrimary`, `shadow`, `scrim`, `success`, `onSuccess`,
   `successContainer`, `onSuccessContainer`,
   `neutral_paletteKeyColor`, `neutral_variant_paletteKeyColor`,
   *term-роли* для терминала.
2. **Catppuccin-совместимые алиасы** (для старых шаблонов CLI):
   `base`, `mantle`, `crust`, `surface0..2`, `overlay0..2`, `text`,
   `subtext0/1`, `rosewater`, `flamingo`, `pink`, `mauve`, `red`, `maroon`,
   `peach`, `yellow`, `green`, `teal`, `sky`, `sapphire`, `blue`, `lavender`.
3. **Служебные `k*`**: `klink`, `kvisited`, `knegative`, `kneutral`, `kpositive`
   и их `*Selection`-варианты.

Валидатор (`validate_colours`) допускает **упрощённый формат из трёх цветов**
(`background`, `foreground`, `accent`) — тогда остальные роли выводятся
функцией `palette()` (контраст, `legible(...)`, mixing).

### Что публикует оболочка и чего она НЕ публикует

`shell/Services/Colours.qml` (singleton, следит за файлом):

| Свойство | Что содержит | Доступно внешнему приложению? |
|---|---|---|
| `Colours.current` | сохранённая палитра (то, что в `scheme.json`) | **да**, через файл |
| `Colours.palette` | активная: обычная **или временное превью темы**, **или high contrast** | **нет** — вычисляется в QML |
| `Colours.tPalette` | цвета с вычисленной прозрачностью и коррекцией слоёв | **нет** — вычисляется в QML |

**Честный вывод, который надо зафиксировать в ТЗ:** `scheme.json` — источник
**базовых** цветов. Точное текущее оформление им не исчерпывается: high
contrast, превью и прозрачные слои живут внутри QML-синглтона и наружу не
отдаются. Это внутренний контракт оболочки, а не публичный сервис палитры.

Следствия:

- мы **не** пытаемся повторить превью темы (во время превью в настройках
  оболочки наше окно покажет сохранённую палитру — это принятое ограничение);
- high contrast мы реализуем **сами**, выводя его из базовой палитры;
- `tPalette`-подобную прозрачность (альфа и коррекция слоёв) мы тоже считаем
  сами, по своим правилам, и не обещаем попиксельного совпадения.

---

## F-14. GPU: proprietary NVIDIA

Драйвер — **проприетарный NVIDIA** (не nouveau).

Следствия для ТЗ:

1. На Wayland проприетарный NVIDIA требует **explicit sync**
   (`linux-drm-syncobj-v1`) — Hyprland это поддерживает; без него возможны
   тиринг и «залипшие» кадры. Проверять в матрице тестов.
2. Историческая особенность: Qt Quick на NVIDIA чаще стабилен с
   **`QSG_RHI_BACKEND=opengl`**, чем с Vulkan; Vulkan-бэкенд — информационный
   прогон, не обязательный.
3. `QT_QUICK_BACKEND=software` — только как аварийный режим диагностики.
4. VRR/`nvidia-settings` vsync-off влияет на измерение p99 кадра: замеры
   делать с фиксированным режимом (VSync on, 60 Гц), иначе числа несравнимы.
5. VRAM 10 ГиБ: кэш текстур миниатюр не является ограничением, но
   фиксируется метрикой (`19` §3.2).
