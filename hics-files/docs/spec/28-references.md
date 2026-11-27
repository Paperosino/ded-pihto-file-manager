# 28. Источники и библиография

> Часть ТЗ «HICS Files». См. [README](README.md).
> Область: агрегированный список внешних источников, на которые опирается всё ТЗ.
> Зависит от: `research/facts.md` (`F-01`…`F-10`), [CONVENTIONS](CONVENTIONS.md) §7.
> Влияет на: все документы комплекта; особенно [06](06-vfs.md), [07](07-file-operations.md),
> [08](08-metadata.md), [09](09-search-and-index.md), [10](10-thumbnails-and-preview.md),
> [16](16-archives.md), [19](19-performance.md), [20](20-security.md), [22](22-testing-qa.md).

## 1. Как пользоваться

Этот документ — не «список литературы для вида». Это **инструмент проверки**:
любое утверждение ТЗ о поведении ядра, спецификации или библиотеки должно
разрешаться по одному из источников ниже, а не по памяти автора.

### 1.1. Уровни доверия

| Ур. | Тип источника | Доверие | Как использовать |
|---|---|---|---|
| **A** | Спецификация (freedesktop.org, W3C-подобные), man-страница ядра, документация ядра, RFC | истина по определению | на него ссылаемся как на норму; расхождение = наш дефект |
| **B** | Исходный код референсного продукта (Dolphin, KIO, Nautilus, yazi…) | истина о **поведении**, не о норме | «как сделано», «какие грабли»; не цитируется как требование |
| **C** | Блог, постмортем, статья с числами и методикой | факт с оговорками | только с указанием методики; числа перепроверяются замером |
| **D** | Обзор, документация библиотеки, вторичный пересказ | ориентир | не используется для требований; только для навигации |

Правило приоритета при конфликте: **A > B > C > D**. Если блог противоречит
man-странице — прав man; если исходник противоречит спецификации — это баг
исходника, и нам интересен именно как урок.

### 1.2. Что считается первичным для какой темы

| Тема | Первичный источник | Вторичный |
|---|---|---|
| URI, MIME, корзина, миниатюры, `.desktop` | §2 (freedesktop) | §9 (как сделано в KIO/Nautilus) |
| Syscall-семантика, версии появления | §3 (man7 + docs.kernel.org) | §8 (статьи о поведении) |
| Копирование, reflink, разреженность | §3 (`copy_file_range`, `fallocate`, `ioctl_fiemap`) | §8.1, §10 |
| DnD, буфер обмена, вставка в другое приложение | §4 (Wayland/X11), §2 (`clipboard`) | §9 |
| Интеграция с рабочим столом | §5 (D-Bus интерфейсы) | §9 |
| UI-модель, производительность QML | §6 (Qt) | §8.4 |
| Крейты и их поведение | §7 (+ docs.rs) | — |
| Числа производительности | `F-01`, §10 | §8 |
| UX-решения (выделение, навигация) | §8.4 (HCI), §9 (референсы) | — |

### 1.3. Как проверить актуальность

Каждая запись в §2–§7 имеет версию или дату. Проверка состоит из трёх шагов:

```bash
# 1. Жив ли URL и не изменился ли редирект (для версионированных путей).
curl -sIL -o /dev/null -w '%{http_code} %{url_effective}\n' \
  https://specifications.freedesktop.org/trash/latest/

# 2. Существует ли DOI (302 от doi.org = зарегистрирован; 404 = нет).
curl -sI -o /dev/null -w '%{http_code}\n' https://doi.org/10.1145/2501620.2501623

# 3. Совпадает ли работа с тем, на что мы ссылаемся (Crossref отдаёт метаданные).
curl -s "https://api.crossref.org/works/10.1145/2501620.2501623" \
  | python3 -c 'import json,sys; m=json.load(sys.stdin)["message"]; print(m["title"][0], m["issued"])'
```

Для arXiv то же самое делает API:

```bash
curl -s "http://export.arxiv.org/api/query?id_list=2512.04859" | grep -o '<title>[^<]*'
```

Результат проверки фиксируется в колонке «Проверено» (дата). Если источник
изменился — правится не только ссылка, но и утверждение, которое на нём стоит.

### 1.4. Формат записи

| Поле | Обязательность | Пример |
|---|---|---|
| Название | да | «Trash specification» |
| Версия / год | да | 1.0 / 2021 |
| URL | да, проверяемый | `https://specifications.freedesktop.org/trash/latest/` |
| Где используется в ТЗ | да | [16](16-archives.md) §4.5, [07](07-file-operations.md) §5.10 |
| Заметка | нет | «читать раздел `Trash/files` и `Trash/info`» |
| Проверено | да | 2026-11-27 |

Для статей обязателен **DOI или arXiv-id**; для книг — ISBN и каталожная
карточка (легального открытого текста обычно нет); для блогов — дата публикации,
потому что они правятся задним числом.

### 1.5. Чего в этом списке нет

- Учебников «Linux для начинающих» и обзорных статей без чисел — они ничего не
  разрешают.
- Ссылок на форумы и Stack Overflow: ответ может быть верным, но он не
  прослеживается до нормы.
- Ссылок на код без указания ветки/версии: поведение меняется, ссылка гниёт.
- Рекламы и вендорских обзоров «почему наш продукт быстрее».

## 2. Спецификации freedesktop.org

Соблюдаются буквально там, где указано «MUST по спеке»; частично — там, где
спецификация допускает варианты.

| Спецификация | Версия | URL | Где используется в ТЗ |
|---|---|---|---|
| Base Directory | 0.8 | <https://specifications.freedesktop.org/basedir/latest/> | [04](04-architecture.md) §конфиг, [15](15-places-bookmarks-tags.md), [10](10-thumbnails-and-preview.md) (кэш) |
| Trash | 1.0 | <https://specifications.freedesktop.org/trash/latest/> | [07](07-file-operations.md) §5.10, [15](15-places-bookmarks-tags.md) |
| Shared MIME-info | 0.22 | <https://specifications.freedesktop.org/shared-mime-info/latest/> | [08](08-metadata.md), [10](10-thumbnails-and-preview.md), [16](16-archives.md) |
| Thumbnail Managing Standard | 0.8.0 | <https://specifications.freedesktop.org/thumbnail/latest/> | [10](10-thumbnails-and-preview.md) §кэш и fail-файлы |
| Icon Theme | 0.13 | <https://specifications.freedesktop.org/icon-theme/latest/> | [11](11-ui-architecture.md) §3.10, [21](21-accessibility-i18n.md) |
| Icon Naming | 0.8.90 | <https://specifications.freedesktop.org/icon-naming/latest/> | [08](08-metadata.md), [10](10-thumbnails-and-preview.md) |
| Desktop Entry | 1.5 | <https://specifications.freedesktop.org/desktop-entry/latest/> | [18](18-system-integration.md), [20](20-security.md) §4.6 |
| MIME Applications | 1.0.1 | <https://specifications.freedesktop.org/mime-apps/latest/> | [08](08-metadata.md) §«чем открыть» |
| Recent Files | 0.3 | <https://specifications.freedesktop.org/recent-files/latest/> | [15](15-places-bookmarks-tags.md) |
| Clipboard | 1.0 | <https://specifications.freedesktop.org/clipboard/latest/> | [13](13-interaction.md) §буфер |
| Clipboard extensions | 1.0 | <https://specifications.freedesktop.org/clipboard-extensions/latest/> | [13](13-interaction.md) §cut/copy-разметка |
| Notification | 1.3 | <https://specifications.freedesktop.org/notification/latest/> | [07](07-file-operations.md) §5.9, [18](18-system-integration.md) |
| Autostart | 0.5 | <https://specifications.freedesktop.org/autostart/latest/> | [18](18-system-integration.md) |
| Menu | 1.1 | <https://specifications.freedesktop.org/menu/latest/> | [18](18-system-integration.md) |
| MPRIS | latest | <https://specifications.freedesktop.org/mpris/latest/> | [10](10-thumbnails-and-preview.md) (медиа-превью) |
| Secret Service | 0.2 | <https://specifications.freedesktop.org/secret-service/latest/> | [17](17-network-remote.md) §креды, [20](20-security.md) §4.5 |
| File System Hierarchy | 3.0 | <https://specifications.freedesktop.org/fhs/latest/> | [15](15-places-bookmarks-tags.md), [06](06-vfs.md) §7 |
| EWMH (Window Manager) | latest | <https://specifications.freedesktop.org/wm-spec/latest/> | [18](18-system-integration.md) (X11) |
| D-Bus specification | latest | <https://dbus.freedesktop.org/doc/dbus-specification.html> | [24](24-api-for-hics.md) §3.6, [18](18-system-integration.md) |
| File URI scheme | wiki | <https://www.freedesktop.org/wiki/Specifications/file-uri-spec/> | [06](06-vfs.md) §5 (`file://`-форма) |
| FileManager1 (D-Bus) | wiki | <https://www.freedesktop.org/wiki/Specifications/file-manager-interface/> | [18](18-system-integration.md) §«показать файл» |
| Shared file metadata (xattr) | wiki | <https://www.freedesktop.org/wiki/Specifications/shared-filemetadata-spec/> | [15](15-places-bookmarks-tags.md) (теги), [08](08-metadata.md) |
| XDND (X11 drag-and-drop) | wiki | <https://www.freedesktop.org/wiki/Specifications/XDND/> | [13](13-interaction.md) §DnD (X11-путь) |

### 2.1. Что именно читать в спецификациях

Спецификации длинные; в 90 % случаев нужны конкретные разделы. Список ниже
экономит время и уменьшает риск «прочитал не то».

| Спецификация | Раздел / объект | Зачем |
|---|---|---|
| Trash 1.0 | «Trash directories», «Contents of a trash directory», `.trashinfo` | точный формат файла и правила выбора каталога корзины |
| Trash 1.0 | «Trash directory for a volume», «Implementation notes» | поведение на чужих томах и при отсутствии прав |
| Shared MIME-info 0.22 | «The glob element», «The magic element», «weight», «sub-class-of» | приоритеты при конфликте расширения и magic |
| Shared MIME-info 0.22 | «The mime.cache file» | почему нельзя парсить XML на каждый файл |
| Thumbnail 0.8.0 | «Directory structure», «Thumb::\*», «Failed thumbnails» | имена, размеры, fail-файлы, срок жизни |
| Desktop Entry 1.5 | «The Exec key», «Field codes», «The TryExec key» | правила экранирования (наш SEC-10) |
| Desktop Entry 1.5 | «Additional application actions», «MimeType» | контекстное меню «Открыть с помощью» |
| MIME Applications 1.0.1 | «mimeapps.list», приоритет `added`/`removed` | почему пользовательский выбор побеждает системный |
| Icon Theme 0.13 | «Directory layout», «Inherits», «Directory keys» | поиск иконки по размеру и контексту |
| Clipboard 1.0 | «text/uri-list», «x-special/gnome-copied-files» | совместимость copy/cut с GNOME |
| Notification 1.3 | «Actions», «hints», «replaces_id» | прогресс операции без спама уведомлений |
| Secret Service 0.2 | «Collections», «Items», «prompt» | где и как хранить пароли SMB/SFTP |
| FileManager1 | `ShowItems`, `ShowFolders`, `ShowItemProperties` | что именно ждут браузеры и мессенджеры |
| Base Directory 0.8 | `XDG_STATE_HOME`, `XDG_RUNTIME_DIR` | где хранить сессию и сокеты (не в `$HOME` напрямую) |
| EWMH | `_NET_WM_STATE`, `_NET_ACTIVE_WINDOW` | X11: активация окна при `ShowItems` |

Замечания по соблюдению:

| Спецификация | Что именно соблюдаем | Где отступаем и почему |
|---|---|---|
| Trash 1.0 | пути, `.trashinfo`, формат времени, приоритет `$XDG_DATA_HOME/Trash` | не поддерживаем «домашнюю корзину на каждом томе» без прав — деградируем по §спецификации |
| Shared MIME-info 0.22 | glob-веса, наследование, `magic` | не реализуем устаревшие «literal»-правила, если они конфликтуют с 0.22 |
| Thumbnail 0.8.0 | каталоги, имена, `Thumb::*`, fail-файлы | пишем дополнительные метаданные в своих ключах пространства `X-Hics-*` |
| Desktop Entry 1.5 | `Exec`, `TryExec`, `MimeType`, `Actions` | не исполняем `Exec` через shell (см. [20](20-security.md) §4.6) |
| Icon Theme 0.13 | поиск, наследование, `Inherits` | кэшируем индексы в своём формате, но результат совпадает |
| Clipboard 1.0 | `text/uri-list`, `x-special/gnome-copied-files` | добавляем `application/x-kde-cutselection` для совместимости с Dolphin |

## 3. Спецификации и документация ядра Linux

### 3.1. Системные вызовы

Версия — минимальная, в которой поведение, на которое мы опираемся, доступно
в mainline. «Где» — документ ТЗ, который на этом syscall строит решение.

| Syscall / интерфейс | Версия ядра | Документация | Где используется |
|---|---|---|---|
| `copy_file_range(2)` | 4.5 (переработка 5.3; кросс-ФС 5.19) | <https://man7.org/linux/man-pages/man2/copy_file_range.2.html> | [07](07-file-operations.md) §5.2–5.4, `F-02` |
| `openat2(2)` | 5.6 | <https://man7.org/linux/man-pages/man2/openat2.2.html> | [06](06-vfs.md) §6.5, [20](20-security.md) §5.2 |
| `statx(2)` | 4.11 (`STATX_BTIME`, `STATX_MNT_ID` — позже) | <https://man7.org/linux/man-pages/man2/statx.2.html> | [06](06-vfs.md) §6.3–6.4, [08](08-metadata.md) |
| `renameat2(2)` | 3.15 (`NOREPLACE`, `EXCHANGE`) | <https://man7.org/linux/man-pages/man2/renameat2.2.html> | [07](07-file-operations.md) §5.3, §5.8 |
| `fallocate(2)` | 2.6.23 (`PUNCH_HOLE` — 2.6.38, `ZERO_RANGE` — 3.15) | <https://man7.org/linux/man-pages/man2/fallocate.2.html> | [07](07-file-operations.md) §5.3, разреженность |
| `getdents64(2)` | 2.4 | <https://man7.org/linux/man-pages/man2/getdents.2.html> | [06](06-vfs.md) §6.2 |
| `io_uring_setup(2)` / `io_uring(7)` | 5.1 | <https://man7.org/linux/man-pages/man2/io_uring_setup.2.html>, <https://man7.org/linux/man-pages/man7/io_uring.7.html> | [05](05-async-runtime.md) §5.2, `F-03` |
| `inotify(7)` | 2.6.13 | <https://man7.org/linux/man-pages/man7/inotify.7.html> | [06](06-vfs.md) §9.2 |
| `fanotify(7)` | 2.6.36 | <https://man7.org/linux/man-pages/man7/fanotify.7.html> | [06](06-vfs.md) §9.3 |
| `seccomp(2)` | 2.6.12 (BPF — 3.5) | <https://man7.org/linux/man-pages/man2/seccomp.2.html> | [20](20-security.md) §5.1 |
| `landlock` | 5.13 (ABI 1) | <https://docs.kernel.org/userspace-api/landlock.html> | [20](20-security.md) §4.1 |
| `statfs(2)` / `fstatfs` | — | <https://man7.org/linux/man-pages/man2/statfs.2.html> | [06](06-vfs.md) §6.7, §3.4 (`space`) |
| `sendfile(2)`, `splice(2)` | 2.2 / 2.6.17 | <https://man7.org/linux/man-pages/man2/sendfile.2.html> | [07](07-file-operations.md) §fallback-цепочка |
| `memfd_create(2)` | 3.17 | <https://man7.org/linux/man-pages/man2/memfd_create.2.html> | [10](10-thumbnails-and-preview.md) (передача буферов) |
| `O_TMPFILE`, `linkat(AT_EMPTY_PATH)` | 3.11 / 2.6.39 | <https://man7.org/linux/man-pages/man2/open.2.html> | [07](07-file-operations.md) §5.3 (атомарное создание) |
| `name_to_handle_at(2)` | 2.6.39 | <https://man7.org/linux/man-pages/man2/name_to_handle_at.2.html> | [06](06-vfs.md) §6.6 (identity) |
| `pidfd_open(2)` | 5.3 | <https://man7.org/linux/man-pages/man2/pidfd_open.2.html> | [20](20-security.md) §5.1 (убийство декодера) |
| `statmount(2)` / `listmount(2)` | 6.8 | <https://man7.org/linux/man-pages/man2/statmount.2.html> | [06](06-vfs.md) §7.1 (таблица монтирований) |
| `fsopen(2)` / `fsconfig(2)` | 5.2 | <https://man7.org/linux/man-pages/man2/fsopen.2.html> | [18](18-system-integration.md) (монтирование без `mount(8)`) |
| `utimensat(2)` | 2.6.22 | <https://man7.org/linux/man-pages/man2/utimensat.2.html> | [07](07-file-operations.md) §5.3 (`set_times`) |

### 3.2. `ioctl`-интерфейсы для reflink и карт экстентов

| Интерфейс | Документация | Где |
|---|---|---|
| `FICLONE` / `FICLONERANGE` | <https://man7.org/linux/man-pages/man2/ioctl_ficlonerange.2.html> | [07](07-file-operations.md) §5.2 (CoW-клон) |
| `FIEMAP` | <https://docs.kernel.org/filesystems/fiemap.html> | [08](08-metadata.md) (карта экстентов) |
| `FS_IOC_GETFLAGS` / `FS_IOC_SETFLAGS` | <https://www.kernel.org/doc/html/latest/filesystems/ext4/attributes.html> | [08](08-metadata.md) (immutable, `nodump`) |
| `FS_IOC_GETFSMAP` | <https://man7.org/linux/man-pages/man2/ioctl_fsmap.2.html> | диагностика фрагментации (не в 1.0) |

### 3.3. `/proc`, `/sys` и точки наблюдения

| Путь | Зачем | Где |
|---|---|---|
| `/proc/self/mountinfo` | таблица монтирований, `mount_id`, `superblock` | [06](06-vfs.md) §7.1; кэш ≥ 1 с ([19](19-performance.md) REQ-PERF-016) |
| `/proc/self/mounts` | fallback, когда `mountinfo` недоступен | [06](06-vfs.md) §7.1 |
| `/proc/self/fd/N` | передача fd в изолированный декодер | [20](20-security.md) §5.1 |
| `/proc/self/statm`, `/proc/self/smaps_rollup` | память: тесты, диагностика, `--diagnose` | [19](19-performance.md) §8.4, [22](22-testing-qa.md) §7.5 |
| `/proc/sys/fs/inotify/max_user_watches` | лимит watch'ей → стратегия наблюдения | [06](06-vfs.md) §9.2 |
| `/proc/sys/fs/inotify/max_queued_events` | риск `IN_Q_OVERFLOW` | [06](06-vfs.md) §9.2 |
| `/proc/pressure/io` | диагностика «диск занят» для честного ETA | [19](19-performance.md) §4.4 |
| `/sys/block/<dev>/queue/rotational` | HDD/SSD → параллелизм копирования | [07](07-file-operations.md) §5.1 |
| `/sys/block/<dev>/queue/nr_requests`, `scheduler` | диагностика пропускной способности | [19](19-performance.md) §6.2 |

Документация: `/proc` — <https://docs.kernel.org/filesystems/proc.html>,
`proc_pid_mountinfo(5)` — <https://man7.org/linux/man-pages/man5/proc_pid_mountinfo.5.html>.

### 3.4. cgroup v2

| Файл | Почему важно | Где |
|---|---|---|
| `cpu.max` | ограничение CPU меняет размеры пулов | [05](05-async-runtime.md) §6 |
| `io.max` | ограничение `iops`/`bps` меняет ETA и параллелизм | [07](07-file-operations.md) §5.9 |
| `memory.max` | риск OOM при больших каталогах | [19](19-performance.md) §4.7 |
| `memory.pressure` | ранний сигнал деградации | [19](19-performance.md) §8 |

Документация: <https://docs.kernel.org/admin-guide/cgroup-v2.html>.

### 3.5. Документация ядра по ФС

| Документ | URL | Зачем |
|---|---|---|
| Filesystems (индекс) | <https://docs.kernel.org/filesystems/index.html> | точка входа |
| ext4 | <https://www.kernel.org/doc/html/latest/filesystems/ext4/index.html> | `extra_isize`, `btime`, `htree`, флаги |
| btrfs | <https://www.kernel.org/doc/html/latest/filesystems/btrfs.html> | reflink, subvolume, `NOCOW`, компрессия |
| Landlock | <https://docs.kernel.org/userspace-api/landlock.html> | ABI и ограничения sandbox |
| cgroup v2 | <https://docs.kernel.org/admin-guide/cgroup-v2.html> | лимиты контейнера |
| `/proc` | <https://docs.kernel.org/filesystems/proc.html> | формат полей |
| Ядро, оглавление | <https://www.kernel.org/doc/html/latest/> | поиск по остальным подсистемам |

### 3.6. Исходники ядра, которые стоит читать

Иногда man-страницы недостаточно: поведение в крайних случаях видно только в
коде. Ниже — файлы, которые действительно отвечают на наши вопросы.

| Файл (mainline) | Что смотреть | Наш вопрос |
|---|---|---|
| `fs/read_write.c` | `vfs_copy_file_range`, проверки типов fd | почему `EINVAL` на не-regular и как считается частичный успех |
| `fs/open.c` | `build_open_flags`, `do_filp_open`, `O_TMPFILE` | какие флаги комбинируются, где `EINVAL` |
| `fs/namei.c` | `path_openat`, `RESOLVE_*` в `openat2`, `may_delete` | семантика `RESOLVE_BENEATH`, `ELOOP`, `ENOTEMPTY` |
| `fs/stat.c` | `vfs_statx`, маски `STATX_*` | какие поля реально заполняются на какой ФС |
| `fs/namespace.c` | `statmount`, `listmount`, формирование `mountinfo` | что попадает в `mount_id` и когда он меняется |
| `fs/remap_range.c`, `fs/ioctl.c` | `FICLONE`, `FICLONERANGE` | условия отказа reflink (включая `EXDEV`) |
| `fs/inode.c` | atime-политики, `RELATIME` | откуда «странные» даты доступа в списке |
| `mm/filemap.c` | readahead, `page_cache_sync_readahead` | почему мелкие чтения дают нелинейный рост |
| `fs/notify/inotify/` | очередь событий, `IN_Q_OVERFLOW` | что теряется при переполнении |
| `fs/notify/fanotify/` | права на `FAN_*`-марки | когда fanotify недоступен без root |

Дерево: <https://git.kernel.org/pub/scm/linux/kernel/git/torvalds/linux.git/tree/fs>.

## 4. Wayland, X11 и drag-and-drop

| Протокол / спецификация | URL | Где используется |
|---|---|---|
| Wayland core (`wayland.xml`, `wl_data_device`, `wl_output`) | <https://gitlab.freedesktop.org/wayland/wayland/-/blob/main/protocol/wayland.xml> | [13](13-interaction.md) §DnD, [11](11-ui-architecture.md) §3.11 |
| Документация протокола Wayland | <https://wayland.freedesktop.org/docs/html/> | общая семантика, `wl_surface`, ввод |
| `xdg-shell` | <https://gitlab.freedesktop.org/wayland/wayland-protocols/-/tree/main/stable/xdg-shell> | окна, popup, полноэкранный режим |
| `xdg-toplevel-drag` (staging) | <https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/main/staging/xdg-toplevel-drag/xdg-toplevel-drag-v1.xml> | перетаскивание вкладки в другое окно ([12](12-views.md)) |
| `fractional-scale-v1` (staging) | <https://gitlab.freedesktop.org/wayland/wayland-protocols/-/tree/main/staging/fractional-scale> | дробный масштаб 1.25/1.5 ([11](11-ui-architecture.md) §3.11) |
| `primary-selection` | <https://gitlab.freedesktop.org/wayland/wayland-protocols/-/tree/main/stable/primary-selection> | средняя кнопка мыши ([13](13-interaction.md)) |
| ICCCM (X11) | <https://www.x.org/releases/X11R7.7/doc/xorg-docs/icccm/icccm.html> | X11-семантика выделения и `WM_DELETE_WINDOW` |
| EWMH (X11) | <https://specifications.freedesktop.org/wm-spec/latest/> | `_NET_WM_*`, полноэкранный режим, список окон |
| XDND | <https://www.freedesktop.org/wiki/Specifications/XDND/> | DnD на X11 |
| D-Bus (транспорт для порталов и AT-SPI) | <https://dbus.freedesktop.org/doc/dbus-specification.html> | [18](18-system-integration.md), [22](22-testing-qa.md) §9 |

Замечание: Wayland-протоколы в `staging` могут меняться. Мы поддерживаем
`xdg-toplevel-drag` и `fractional-scale` **с детектом версии** и деградацией:
если композитор не отдаёт глобал, функция отключается, а не ломает запуск.

## 5. D-Bus-интерфейсы

| Интерфейс / сервис | Шина, имя | Документация | Где используется |
|---|---|---|---|
| XDG Desktop Portal: OpenURI | `org.freedesktop.portal.Desktop` | <https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.OpenURI.html> | [18](18-system-integration.md) §открытие файлов |
| Portal: FileChooser | то же | <https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.FileChooser.html> | [24](24-api-for-hics.md) §3.4 (диалог выбора) |
| Portal: Trash | то же | <https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Trash.html> | [07](07-file-operations.md) §4.4 (в Flatpak) |
| Portal: Notification | то же | <https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Notification.html> | [07](07-file-operations.md) §5.9 |
| Portal: Settings | то же | <https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Settings.html> | [21](21-accessibility-i18n.md) (тема, контраст) |
| Portal: DynamicLauncher | то же | <https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.DynamicLauncher.html> | [18](18-system-integration.md) (закладки в меню) |
| FileManager1 | `org.freedesktop.FileManager1` | <https://www.freedesktop.org/wiki/Specifications/file-manager-interface/> | [18](18-system-integration.md) — обязательный интерфейс (`ShowItems`, `ShowFolders`, `ShowItemProperties`) |
| UDisks2 | `org.freedesktop.UDisks2` | <https://udisks.freedesktop.org/docs/latest/> | [18](18-system-integration.md) §монтирование, [06](06-vfs.md) §7 |
| logind | `org.freedesktop.login1` | <https://www.freedesktop.org/software/systemd/man/latest/org.freedesktop.login1.html> | [05](05-async-runtime.md) §3.9 (сон/пробуждение) |
| polkit | `org.freedesktop.PolicyKit1` | <https://www.freedesktop.org/software/polkit/docs/latest/> | [20](20-security.md) §4.4 (привилегированные операции) |
| Notifications | `org.freedesktop.Notifications` | <https://specifications.freedesktop.org/notification/latest/> | [07](07-file-operations.md) §5.9 |
| Secret Service | `org.freedesktop.secrets` | <https://specifications.freedesktop.org/secret-service/latest/> | [17](17-network-remote.md) §креды |
| MPRIS | `org.mpris.MediaPlayer2.*` | <https://specifications.freedesktop.org/mpris/latest/> | [10](10-thumbnails-and-preview.md) |
| NetworkManager | `org.freedesktop.NetworkManager` | <https://networkmanager.dev/docs/api/latest/> | [17](17-network-remote.md) §оффлайн |

Правило: порталы — **приоритетный** путь в Flatpak-поставке; на нативном
пакете используем прямой интерфейс, если он доступен, иначе портал
(см. [18](18-system-integration.md) §3).

### 5.1. Как отлаживать эти интерфейсы

| Задача | Команда |
|---|---|
| Кто владеет именем на шине | `busctl --user list \| grep org.freedesktop` |
| Полный интерфейс объекта | `busctl --user introspect org.freedesktop.portal.Desktop /org/freedesktop/portal/desktop` |
| Вызвать метод вручную | `busctl --user call org.freedesktop.FileManager1 /org/freedesktop/FileManager1 org.freedesktop.FileManager1 ShowItems as 1 "file:///tmp/x"` |
| Смотреть трафик | `dbus-monitor --session "interface='org.freedesktop.portal.*'"` |
| Проверить права polkit | `pkcheck --action-id org.freedesktop.udisks2.filesystem-mount --process $$` |
| Убедиться, что портал есть | `systemctl --user status xdg-desktop-portal` |

Типичная ошибка: вызов портала **синхронный** и ждёт пользователя (диалог
выбора файла). В UI-потоке это недопустимо (см. `ARCH-SKELETON` §C) — все
вызовы идут через async-обёртку с таймаутом.

## 6. Qt 6 и QML

| Страница | URL | Зачем |
|---|---|---|
| Qt 6, оглавление | <https://doc.qt.io/qt-6/> | точка входа |
| Model/View Programming | <https://doc.qt.io/qt-6/model-view-programming.html> | контракт `QAbstractItemModel`, роли, сигналы |
| `QAbstractItemModel` | <https://doc.qt.io/qt-6/qabstractitemmodel.html> | точные правила `begin/end`, `layoutChanged` |
| `QAbstractItemModelTester` | <https://doc.qt.io/qt-6/qabstractitemmodeltester.html> | тесты модели ([22](22-testing-qa.md) §8.2) |
| Qt Quick Performance | <https://doc.qt.io/qt-6/qtquick-performance.html> | бюджеты кадра, `cacheBuffer`, `reuseItems` |
| Best practices (Qt Quick) | <https://doc.qt.io/qt-6/qtquick-bestpractices.html> | биндинги, делегаты, `Loader` |
| `ListView` | <https://doc.qt.io/qt-6/qml-qtquick-listview.html> | виртуализация, `reuseItems` |
| `TableView` | <https://doc.qt.io/qt-6/qml-qtquick-tableview.html> | details view ([12](12-views.md) §5) |
| `Image` | <https://doc.qt.io/qt-6/qml-qtquick-image.html> | `sourceSize`, `asynchronous`, кэш |
| `QQuickImageProvider` | <https://doc.qt.io/qt-6/qquickimageprovider.html> | миниатюры без копирования ([10](10-thumbnails-and-preview.md) §6) |
| Qt Quick Controls 2 | <https://doc.qt.io/qt-6/qtquickcontrols2-index.html> | стили, контролы, доступность |
| Accessibility (обзор) | <https://doc.qt.io/qt-6/accessible.html> | мост Qt → AT-SPI2 |
| `Accessible` (QML) | <https://doc.qt.io/qt-6/qml-qtquick-accessible.html> | роли, имена, состояния |
| HiDPI | <https://doc.qt.io/qt-6/highdpi.html> | `QT_SCALE_FACTOR`, дробный масштаб, `dpr` |
| QPA (платформенные плагины) | <https://doc.qt.io/qt-6/qpa.html> | `offscreen` для тестов и CI |
| Qt Quick Test | <https://doc.qt.io/qt-6/qtquicktest-index.html> | `qmltestrunner` ([22](22-testing-qa.md) §8.1) |
| `TestCase` (QML) | <https://doc.qt.io/qt-6/qml-qttest-testcase.html> | `compare`, `verify`, `keyClick`, `mouseClick` |
| `SignalSpy` | <https://doc.qt.io/qt-6/qml-qttest-signalspy.html> | проверка сигналов модели |
| Qt Test (C++) | <https://doc.qt.io/qt-6/qtest-overview.html> | тесты шима |

## 7. Rust-экосистема

Версии сознательно не фиксируются в этом документе (они протухают за недели);
фиксируются в `Cargo.lock` и в `rust-toolchain.toml`. Ссылка на `crates.io`
даёт актуальную версию, ссылка на `docs.rs` — API.

| Крейт | Назначение | Где используется | URL |
|---|---|---|---|
| `tokio` | async-runtime, `spawn_blocking`, таймеры | [05](05-async-runtime.md) §3.1 | <https://crates.io/crates/tokio> |
| `tokio-util` | `CancellationToken`, `codec` | [05](05-async-runtime.md) §3.5 | <https://crates.io/crates/tokio-util> |
| `zbus` | D-Bus: порталы, UDisks2, logind, GVfs | [18](18-system-integration.md), [17](17-network-remote.md) | <https://crates.io/crates/zbus> |
| `cxx` | C++ FFI-мост | [11](11-ui-architecture.md) §3.1 | <https://crates.io/crates/cxx> |
| `cxx-qt` | Qt-объекты из Rust | [11](11-ui-architecture.md) §3.1 | <https://crates.io/crates/cxx-qt> |
| `cxx-qt-lib` | типы Qt для `cxx-qt` | [11](11-ui-architecture.md) | <https://crates.io/crates/cxx-qt-lib> |
| `qmetaobject` | альтернативный мост (план Б) | [25](25-roadmap.md) §8 | <https://crates.io/crates/qmetaobject> |
| `tantivy` | полнотекстовый индекс | [09](09-search-and-index.md) | <https://crates.io/crates/tantivy> |
| `notify` | кросс-платформенный watcher (обёртка над inotify) | [06](06-vfs.md) §9.2 | <https://crates.io/crates/notify> |
| `ignore` | обход дерева с `.gitignore`-семантикой | [09](09-search-and-index.md) §индексация | <https://crates.io/crates/ignore> |
| `jwalk` | параллельный обход каталогов | [09](09-search-and-index.md) | <https://crates.io/crates/jwalk> |
| `rustix` | безопасные обёртки syscall'ов без `unsafe` у нас | [06](06-vfs.md) §6 | <https://crates.io/crates/rustix> |
| `nix` | оставшиеся syscall'ы и `ioctl` | [06](06-vfs.md) §6, [07](07-file-operations.md) | <https://crates.io/crates/nix> |
| `memmap2` | `mmap` индекса и больших файлов | [09](09-search-and-index.md) | <https://crates.io/crates/memmap2> |
| `rusqlite` | метаданные, undo-журнал, кэш тегов | [07](07-file-operations.md) §5.10, [15](15-places-bookmarks-tags.md) | <https://crates.io/crates/rusqlite> |
| `image` | декодирование изображений (в декодере) | [10](10-thumbnails-and-preview.md) | <https://crates.io/crates/image> |
| `resvg` | рендер SVG-миниатюр | [10](10-thumbnails-and-preview.md) | <https://crates.io/crates/resvg> |
| `ffmpeg-next` | видео-миниатюры | [10](10-thumbnails-and-preview.md) §видео | <https://crates.io/crates/ffmpeg-next> |
| `poppler-rs` | PDF-превью и текст | [10](10-thumbnails-and-preview.md) | <https://crates.io/crates/poppler-rs> |
| `zip` | zip-бэкенд | [16](16-archives.md) | <https://crates.io/crates/zip> |
| `tar` | tar-бэкенд | [16](16-archives.md) | <https://crates.io/crates/tar> |
| `sevenz-rust` | 7z-бэкенд | [16](16-archives.md) | <https://crates.io/crates/sevenz-rust> |
| `unrar` | rar-бэкенд (лицензия — см. §12) | [16](16-archives.md) §rar | <https://crates.io/crates/unrar> |
| `fuser` | FUSE-мост для архивов | [16](16-archives.md) §FUSE | <https://crates.io/crates/fuser> |
| `zeroize` | затирание секретов в памяти | [20](20-security.md) §4.5 | <https://crates.io/crates/zeroize> |
| `encoding_rs` | кодировки имён в архивах (cp866, Shift-JIS) | [16](16-archives.md) §кодировки | <https://crates.io/crates/encoding_rs> |
| `unicode-normalization` | NFC/NFD для поиска и сравнения имён | [21](21-accessibility-i18n.md) | <https://crates.io/crates/unicode-normalization> |
| `quick-xml` | `.xbel`, `recently-used.xbel`, SVG-метаданные | [15](15-places-bookmarks-tags.md) | <https://crates.io/crates/quick-xml> |
| `serde` + `serde_json` + `toml` | конфиг, сессия, `views.json` | [04](04-architecture.md) §конфиг | <https://crates.io/crates/serde> |
| `thiserror` | `VfsError` и доменные ошибки | `ARCH-SKELETON` §F | <https://crates.io/crates/thiserror> |
| `bitflags` | маски ролей, флагов, прав | `ARCH-SKELETON`, [11](11-ui-architecture.md) | <https://crates.io/crates/bitflags> |
| `bytes` | буферы чтения без копирования | [06](06-vfs.md) §3.4 | <https://crates.io/crates/bytes> |
| `ulid` | `op_id` | `ARCH-SKELETON` §G | <https://crates.io/crates/ulid> |
| `parking_lot` | мьютексы без poisoning | [05](05-async-runtime.md) REQ-ASY-027 | <https://crates.io/crates/parking_lot> |
| `tracing` + `tracing-subscriber` | структурные логи | [04](04-architecture.md) §наблюдаемость | <https://crates.io/crates/tracing> |
| `metrics` | счётчики и гистограммы | [19](19-performance.md) §6 | <https://crates.io/crates/metrics> |
| `num_cpus` | размеры пулов | [05](05-async-runtime.md) §3.3 | <https://crates.io/crates/num_cpus> |
| `proptest` | property-based тесты | [22](22-testing-qa.md) §4.2 | <https://crates.io/crates/proptest> |
| `insta` | golden-снапшоты | [22](22-testing-qa.md) §4.3 | <https://crates.io/crates/insta> |
| `loom` | проверка моделей конкурентности | [22](22-testing-qa.md) §7.4 | <https://crates.io/crates/loom> |
| `criterion` | бенчмарки | [22](22-testing-qa.md) §10 | <https://crates.io/crates/criterion> |
| `arbitrary` | генерация входов для фаззинга | [22](22-testing-qa.md) §11 | <https://crates.io/crates/arbitrary> |
| `libfuzzer-sys` | обвязка libFuzzer | [22](22-testing-qa.md) §11 | <https://crates.io/crates/libfuzzer-sys> |
| `cargo-fuzz` | запуск фаззинга | [22](22-testing-qa.md) §11 | <https://crates.io/crates/cargo-fuzz> |
| `cargo-deny` | лицензии, дубликаты, advisory | [20](20-security.md) §4.7 | <https://crates.io/crates/cargo-deny> |
| `cargo-audit` | RustSec-проверка | [20](20-security.md) §4.7 | <https://crates.io/crates/cargo-audit> |
| `cargo-llvm-cov` | покрытие | [22](22-testing-qa.md) §16 | <https://crates.io/crates/cargo-llvm-cov> |
| `tempfile` | временные каталоги в тестах | [22](22-testing-qa.md) §5.2 | <https://crates.io/crates/tempfile> |
| `cargo-nextest` | быстрый раннер тестов | [22](22-testing-qa.md) §14 | <https://crates.io/crates/cargo-nextest> |

### 7.1. Критерии выбора крейта

Список выше — не «что понравилось», а результат отбора по шести критериям.
Каждый новый крейт в дереве зависимостей проходит ту же проверку.

| Критерий | Порог | Как проверяется |
|---|---|---|
| Поддержка | коммит за последние 12 месяцев, ≥ 1 мейнтейнер с историей | `cargo outdated`, страница репозитория |
| Лицензия | MIT/Apache-2.0/BSD; GPL — только для опциональных бэкендов | `cargo deny check licenses` |
| `unsafe` | допустим, но должен быть локализован и обоснован | `cargo geiger`, ревью |
| Размер дерева зависимостей | ≤ 40 транзитивных крейтов на одну «крупную» зависимость | `cargo tree -e normal` |
| MSRV | не выше нашего (1.85) | `cargo msrv` |
| Поведение при ошибках | не паникует на невалидном входе (проверяется фаззером) | [22](22-testing-qa.md) §11 |

Отдельно: крейты, которые трогают **недоверенные байты** (`image`, `zip`,
`tar`, `sevenz-rust`, `quick-xml`, `poppler-rs`, `ffmpeg-next`), допускаются
только в изолированном процессе-декодере ([20](20-security.md) §4.1) — их
собственная безопасность не считается достаточной.

## 8. Научные статьи и исследования

### 8.1. Файловые системы, хранилища, метаданные

| # | Работа | Год | Идентификатор | Что даёт |
|---|---|---|---|---|
| S-01 | Rosenblum M., Ousterhout J. «The design and implementation of a log-structured file system», ACM TOCS 10(1) | 1992 | DOI [10.1145/146941.146943](https://doi.org/10.1145/146941.146943) | почему последовательная запись побеждает; цена GC; истоки btrfs/f2fs |
| S-02 | Rodeh O., Bacik J., Mason C. «BTRFS: The Linux B-Tree Filesystem», ACM TOS 9(3) | 2013 | DOI [10.1145/2501620.2501623](https://doi.org/10.1145/2501620.2501623) | CoW, subvolume, checksums; почему reflink бесплатен по данным |
| S-03 | McKusick M., Ganger G. «Soft updates: a solution to the metadata update problem in file systems», ACM TOCS 18(2) | 2000 | DOI [10.1145/350853.350863](https://doi.org/10.1145/350853.350863) | порядок метаданных и почему «записать всё» недостаточно |
| S-04 | Meyer D., Bolosky W. «A study of practical deduplication», ACM TOS 7(4) | 2012 | DOI [10.1145/2078861.2078864](https://doi.org/10.1145/2078861.2078864) | реальная доля дубликатов; аргумент за reflink и «не копировать зря» |
| S-05 | Traeger A., Zadok E., Joukov N., Wright C. «A nine year study of file system and storage benchmarking», ACM TOS 4(2) | 2008 | DOI [10.1145/1367829.1367831](https://doi.org/10.1145/1367829.1367831) | почему бенчмарки ФС врут; требования к методике ([19](19-performance.md) §6) |
| S-06 | Agrawal T. et al. «MetaCache: Efficient Metadata Caching in Linux file system» | 2014 | arXiv [1409.8239](https://arxiv.org/abs/1409.8239) | кэш метаданных: что именно кэшировать в VFS-слое ([06](06-vfs.md) §8) |
| S-07 | Kalita C., Barua G., Sehgal P. «DurableFS: A File System for Persistent Memory» | 2018 | arXiv [1811.00757](https://arxiv.org/abs/1811.00757) | атомарность и durable-семантика: цена гарантий (сравнить с нашим `fsync`-режимом) |

### 8.2. Асинхронный I/O, конкурентность, производительность

| # | Работа | Год | Идентификатор | Что даёт |
|---|---|---|---|---|
| S-08 | Jasny M., El-Hindi M., Ziegler T., Leis V., Binnig C. «High-Performance DBMSs with io_uring: When and How to use it» | 2025 | arXiv [2512.04859](https://arxiv.org/abs/2512.04859) | когда io_uring даёт выигрыш, а когда — нет; +14 % на PostgreSQL при правильных guidelines (`F-03`) |
| S-09 | Pestka C., Paradies M., Pohl M. «Asynchronous I/O — With Great Power Comes Great Responsibility» | 2024 | arXiv [2411.16254](https://arxiv.org/abs/2411.16254) | цена сложности async-API; почему adoption низкий (наш аргумент за «io_uring только для метаданных») |
| S-10 | Chowdhury R. «uringscope: Portable, Low-Overhead Observability for io_uring» | 2026 | arXiv [2606.15137](https://arxiv.org/abs/2606.15137) | как вообще наблюдать io_uring (0.7–9.9 % overhead); нужно для диагностики ([19](19-performance.md) §8) |
| S-11 | Dean J., Barroso L. «The tail at scale», CACM 56(2) | 2013 | DOI [10.1145/2408776.2408794](https://doi.org/10.1145/2408776.2408794) | p99, а не среднее: почему бюджеты кадра и отмены заданы в p99 |
| S-12 | Burns B. et al. «Borg, Omega, and Kubernetes», ACM Queue 14(1) | 2016 | DOI [10.1145/2898442.2898444](https://doi.org/10.1145/2898442.2898444) | жизненный цикл заданий, декларативное состояние, идемпотентность — переносится на движок операций ([07](07-file-operations.md) §3.3) |

### 8.3. Безопасность и sandbox

| # | Работа | Год | Идентификатор | Что даёт |
|---|---|---|---|---|
| S-13 | Alhindi M., Hallett J. «Playing in the Sandbox: A Study on the Usability of Seccomp» | 2025 | arXiv [2506.10234](https://arxiv.org/abs/2506.10234) | почему sandbox'ы пишут неправильно; аргумент за готовые профили и тесты SEC-01…04 |
| S-14 | «Making 'syscall' a Privilege not a Right» | 2024 | arXiv [2406.07429](https://arxiv.org/abs/2406.07429) | минимизация syscall-поверхности декодеров ([20](20-security.md) §5.1) |
| S-15 | «Automating Seccomp Filter Generation for Linux Applications» | 2020 | arXiv [2012.02554](https://arxiv.org/abs/2012.02554) | генерация фильтров из трассировки — путь для наших декодеров |
| S-16 | Yang H.-Y., Lin Y.-T. «Harvest Season for SLUB: From io_uring vulnerability to Novel Sheaf-Based Exploitation Techniques» | 2026 | arXiv [2609.37608](https://arxiv.org/abs/2609.37608) | io_uring как источник LPE; почему `io_uring` у нас опционален и отключаем (REQ-ASY-030) |

### 8.4. HCI: файлы, организация, поиск

| # | Работа | Год | Идентификатор | Что даёт |
|---|---|---|---|---|
| S-17 | Barreau D., Nardi B. «Finding and reminding: file organization from the desktop», SIGCHI Bulletin 27(3) | 1995 | DOI [10.1145/221296.221307](https://doi.org/10.1145/221296.221307) | люди ищут «по месту» и «по напоминанию»; отсюда places + недавние ([15](15-places-bookmarks-tags.md)) |
| S-18 | Whittaker S., Sidner C. «Email overload: exploring personal information management of email», CHI'96 | 1996 | DOI [10.1145/238386.238530](https://doi.org/10.1145/238386.238530) | цена ручной раскладки по папкам; аргумент за теги и поиск |
| S-19 | Dumais S., Cutrell E., Cadiz J., Jancke G., Sarin R., Robbins D. «Stuff I've Seen: A system for personal information retrieval and re-use», SIGIR'03 | 2003 | DOI [10.1145/860435.860451](https://doi.org/10.1145/860435.860451) | единая точка поиска по «всему, что видел»; сценарий `recent://` ([06](06-vfs.md) §11.3) |
| S-20 | Rodden K., Wood K. «How do people manage their digital photographs?», CHI'03 | 2003 | DOI [10.1145/642611.642682](https://doi.org/10.1145/642611.642682) | папки + метаданные одновременно; обоснование тегов и рейтингов |
| S-21 | Bergman O., Beyth-Marom R., Nachmias R. «The user-subjective approach to personal information management systems», JASIST 54(9) | 2003 | DOI [10.1002/asi.10283](https://doi.org/10.1002/asi.10283) | почему одна и та же папка значит разное для разных задач; аргумент за «умные папки» |
| S-22 | Abrams D., Baecker R., Chignell M. «Information archiving with bookmarks», CHI'98 | 1998 | DOI [10.1145/274644.274651](https://doi.org/10.1145/274644.274651) | как люди хранят ссылки; форматы закладок и «папки-свалки» ([15](15-places-bookmarks-tags.md)) |
| S-23 | Furnas G., Landauer T., Gomez L., Dumais S. «The vocabulary problem in human-system communication», CACM 30(11) | 1987 | DOI [10.1145/32206.32212](https://doi.org/10.1145/32206.32212) | почему поиск по точному имени не работает; обоснование fuzzy/type-ahead ([09](09-search-and-index.md)) |

Как эти работы используются: они не задают требований (это делает ТЗ), но
объясняют, **почему** требования именно такие. В тексте документов ссылка
вида «см. S-17» означает «решение опирается на этот результат».

### 8.5. Как проверить, что статья применима к нам

| Вопрос | Почему важен | Пример |
|---|---|---|
| На каком железе измеряли? | числа с NVMe не переносятся на HDD и наоборот | S-08 измеряет на NVMe; для наших бюджетов это совпадает с [19](19-performance.md) §3 |
| Какая ФС и какие опции? | reflink/`noatime` меняют результат в разы | S-02 применим только к CoW-ФС |
| Это микробенч или реальная нагрузка? | микробенч не видит планировщик | S-05 прямо об этом предупреждает |
| Какой размер объекта? | «маленькие файлы» и «bulk» ведут себя противоположно | `F-01`: 5000×4 КиБ vs 1000×5 МиБ |
| Воспроизводится ли методика? | без методики число — анекдот | S-11 требует p99, а не среднее |

Если хотя бы на один вопрос нет ответа в тексте работы — она идёт в уровень **D**
и не используется для требований.

## 9. Документация и исходный код референсных продуктов

Смотреть нужно не «весь продукт», а конкретные места. Пути указаны по
состоянию веток 2026 года; при обновлении проверяйте, что файл существует —
переименования в KIO/GNOME происходят регулярно.

| Продукт | Репозиторий | Что смотреть | Чему учит |
|---|---|---|---|
| **Dolphin** | <https://github.com/KDE/dolphin> | `src/kitemviews/` (модель и делегаты), `src/views/dolphinview.*`, `src/dolphinmainwindow.*`, `src/panels/` | как устроена модель списка, per-folder view properties, панели (`F-05`) |
| **KIO** | <https://github.com/KDE/kio> | `src/core/` (job'ы: copy/move/delete), `src/kioworker/file/` (локальный воркер), `src/widgets/` | эволюция «процесс → поток → батч»; цена per-file round-trip (`F-01`, `F-08`) |
| **KIO, MR про batch-copy** | <https://invent.kde.org/graphics/kio/-/merge_requests/2282> | дифф целиком | как выглядит реальный батч-путь и его условия отключения |
| **Nautilus** | <https://github.com/GNOME/nautilus> | `src/` (views, `nautilus-list-model`, `nautilus-files-view`), `extensions/` | почему отсутствие публичного API видов — боль (`F-06`) |
| **GVfs** | <https://github.com/GNOME/gvfs> | `monitor/` (inotify-мониторы), `daemon/` (бэкенды: smb, sftp, mtp), `common/` | как устроен мост « D-Bus ↔ GIO», какие схемы реально живут |
| **Thunar** | <https://gitlab.xfce.org/xfce/thunar> | `thunar/` (`thunar-list-model`, `thunar-standard-view`, `thunar-file`) | лёгкая модель без KIO; поведение при недоступной ФС |
| **Nemo** | <https://github.com/linuxmint/nemo> | `libnemo-private/` (иконки, DnD), `src/` | наследие Nautilus 3.x и что из этого живёт |
| **PCManFM-Qt** | <https://github.com/lxqt/pcmanfm-qt> | `src/folderview.*`, `src/fileoperation.*`, `src/mainwindow.*` | минималистичный движок операций на libfm-qt |
| **Krusader** | <https://github.com/KDE/krusader> | `krusader/Panel/`, `krusader/FileSystem/`, `krusader/VFS/` | двухпанельная модель, очередь операций, «сравнение каталогов» |
| **ranger** | <https://github.com/ranger/ranger> | `ranger/core/` (`actions.py`, `fm.py`), `ranger/gui/widgets/` (`browsercolumn.py`) | Miller columns и клавиатурная модель «из коробки» |
| **yazi** | <https://github.com/sxyazi/yazi> | `yazi-core/src/` (tabs, manager), `yazi-fm/src/` (UI), `yazi-plugin/` | современный async-TUI: как устроены задачи, отмена, превью |
| **nnn** | <https://github.com/jarun/nnn> | `src/nnn.c` (один файл), `plugins/` | минимализм и цена «всё в одном файле» |
| **Haiku Tracker** | <https://github.com/haiku/haiku> | `src/kits/tracker/` (`PoseView.cpp`, `Model.cpp`, `ContainerWindow.cpp`) | 25-летний файловый менеджер: модель, отрисовка, поведение выделения |
| **Double Commander** | <https://github.com/doublecmd/doublecmd> | `src/fileviews/`, `src/platform/` | кросс-платформенная абстракция ФС и цена этой абстракции |

Как читать чужой код для ТЗ: фиксируем **инвариант**, а не реализацию.
Например, из `kio/src/core/copyjob.cpp` берём не структуру классов, а правило
«батч отключается при любом признаке ненадёжности» ([07](07-file-operations.md) §5.4).

### 9.1. Шаблон извлечения знания из референса

При чтении чужого кода заполняется карточка; без неё знание не попадает в ТЗ.

| Поле | Что писать | Пример (KIO batch-copy) |
|---|---|---|
| Продукт, версия, коммит | точная точка отсчёта | KIO 6.29-dev, MR !2282 |
| Наблюдаемое поведение | что делает система | локальный→локальный копируется батчем |
| Условие применимости | когда это работает | только plain local-to-local, «отзывчивая» ФС |
| Условие отказа | когда падает на обычный путь | сеть, FAT/NTFS, конфликт с диалогом |
| Измеримый эффект | числа и методика | 1616 → 88 мс на 5000×4 КиБ (`F-01`) |
| Цена | сложность, риск, поддержка | два пути в коде, отдельные тесты |
| Что берём | инвариант или идея | «батч никогда не ждёт зависший mount» |

## 9a. Целевая платформа (оболочка и композитор)

| Источник | URL | Что смотреть |
|---|---|---|
| **HICS Shell** (целевая оболочка) | <https://github.com/Paperosino/horse-in-coat-shell> | `CMakeLists.txt` (Qt 6.9, Hyprland 0.56.2, Quickshell v0.3.2), `shell/Commons/{Color,Style}.qml` (M3-роли и токены), `PLUGINS.md` (`hics-1`/`hics-2`), `docs/DE_PLATFORM.md` (`hics-launch`, значки рабочего стола), `distribution/` (нативная поставка) |
| Quickshell | <https://quickshell.org/> | QML-модель оболочки (`qs.*`), IPC |
| Hyprland | <https://hyprland.org/> | Wayland-протоколы, `hyprctl`, ABI плагинов |
| Material 3 color roles | <https://m3.material.io/styles/color/roles> | имена ролей, которые мы обязаны переиспользовать (`REQ-INT-143`); фактический список ролей — `theme_manager.py`/`default-palette.json` в репозитории оболочки |
| `hics-launch` контракт | `docs/DE_PLATFORM.md` в репозитории | systemd-scope, чистое окружение, аргументы массивом |

## 10. Блоги и постмортемы с числами

Числа из этих источников используются только с указанием методики; наши
собственные бюджеты — `F-09` и [19](19-performance.md) §4.

| Источник | Дата | Числа, которые берём | URL |
|---|---|---|---|
| Méven Car, «Making KIO copy many files fast» (KDE Blogs) | 2026-07-28 | `cp` 81 мс vs KIO 6.28 1616 мс vs batch-copy 88 мс на 5000×4 КиБ; 1312/1997/1506 мс на 1000×5 МиБ; три источника накладных расходов | <https://blogs.kde.org/2026/07/28/making-kio-copy-many-files-fast/> |
| Méven Car, «Dolphin 26.08 and KIO perf improvements» | 2026-08-26 | группировка отдельно от сортировки, режимы фильтра, natural sort, per-folder zoom, эмблемы фиксированного размера | <https://blogs.kde.org/2026/08/26/dolphin-26.08-and-kio-perf-improvements/> |
| «Zero-copy I/O with io_uring: performance limits in high-throughput network and file-system workloads», COLD SCIENCE №32/2026 | 2026 | buffered I/O не становится zero-copy; на малых размерах сообщений выгода исчезает | <https://cyberleninka.ru/article/n/zero-copy-i-o-with-io-uring-performance-limits-in-high-throughput-network-and-file-system-workloads> |
| KDE bug 416134 — группировка vs сортировка | — | воспроизведение проблемы и принятое решение | <https://bugs.kde.org/show_bug.cgi?id=416134> |
| KDE bug 411707 — natural sort (`file.2.txt`) | — | ожидаемый порядок имён | <https://bugs.kde.org/show_bug.cgi?id=411707> |
| KDE bug 498211 — размер эмблем при дробном DPR | — | почему эмблемы рисуются фиксированными | <https://bugs.kde.org/show_bug.cgi?id=498211> |
| KDE bug 506884 — inline rename при уходе из вида | — | сохранение состояния редактирования | <https://bugs.kde.org/show_bug.cgi?id=506884> |
| KDE bug 509150 — размер папки при 200+ элементах | — | почему «размер папки» — отдельная подсистема | <https://bugs.kde.org/show_bug.cgi?id=509150> |
| KDE bug 510557 — терминал не сигналит о завершении | — | почему нужен F5-ресинк | <https://bugs.kde.org/show_bug.cgi?id=510557> |
| KDE bug 464693 — session restore при `--new-window` | — | порядок восстановления сессии | <https://bugs.kde.org/show_bug.cgi?id=464693> |
| KDE bug 433937 — колонка «Folder Name» | — | зачем в результатах поиска отдельная колонка | <https://bugs.kde.org/show_bug.cgi?id=433937> |

Правило цитирования чисел из блогов: всегда указывать **что** измерялось
(медиана/среднее), **на чём** (CPU, ФС, диск) и **сколько** прогонов. Без этого
число не переносится в ТЗ (`CONVENTIONS` §1).

### 10.1. Как читать постмортем

| Вопрос | Что искать в тексте | Чего не делать |
|---|---|---|
| Какая версия? | точный тег/коммит до и после | не переносить числа между версиями |
| Что было узким местом? | профиль (off-CPU, `sched_switch`) | не верить выводу без профиля |
| Что помогло? | конкретный MR/патч | не копировать вывод без своего замера |
| Что не помогло? | отвергнутые гипотезы | не повторять их у себя «на всякий случай» |
| Что осталось? | известные ограничения | не считать решение полным |

Ценность `F-01` именно в последних двух колонках: авторы явно перечислили, что
не сработало (например, что io_uring не ускоряет buffered I/O, `F-03`), и это
экономит нам недели.

## 11. Книги и монографии

Открытого легального текста у большинства нет, поэтому URL ведёт на
каталожную карточку или на официальную страницу книги.

| Книга | Автор(ы), год | ISBN | URL | Зачем |
|---|---|---|---|---|
| The Design of the UNIX Operating System | M. Bach, 1986 | 0-13-201757-1 | <https://openlibrary.org/search?q=The+Design+of+the+UNIX+Operating+System> | базовые абстракции VFS (inode, dentry-подобные структуры) |
| The Linux Programming Interface | M. Kerrisk, 2010 | 978-1-59327-220-3 | <https://man7.org/tlpi/> | точная семантика syscall'ов; эталон объяснения (`openat`, `rename`, `fcntl`) |
| Linux System Programming | R. Love, 2013 (2-е изд.) | 978-1-449-34053-1 | <https://openlibrary.org/search?q=Linux+System+Programming> | практика: буферизация, `mmap`, `O_DIRECT`, сигналы |
| Linux Kernel Development | R. Love, 2010 (3-е изд.) | 978-0-672-32946-3 | <https://openlibrary.org/search?q=Linux+Kernel+Development> | как устроены page cache, writeback, VFS внутри |
| Understanding the Linux Kernel | D. Bovet, M. Cesati, 2005 (3-е изд.) | 978-0-596-00565-8 | <https://openlibrary.org/search?q=Understanding+the+Linux+Kernel> | детали inode/dentry, dcache |
| Practical File System Design | D. Giampaolo, 1999 | 978-0-12-282660-1 | <https://openlibrary.org/search?q=Practical+File+System+Design> | как проектировать ФС: блоки, журнал, аллокаторы (полезно для понимания btrfs/xfs) |
| Systems Performance | B. Gregg, 2020 (2-е изд.) | 978-0-13-682305-4 | <https://www.brendangregg.com/systems-performance-2nd-edition-book.html> | методология измерений, USE, off-CPU анализ ([19](19-performance.md) §8) |
| The Art of Unix Programming | E. Raymond, 2003 | 0-13-142901-9 | <http://catb.org/esr/writings/taoup/html/> | философия «текстовые форматы, маленькие инструменты» — обоснование CLI ([24](24-api-for-hics.md) §3.7) |
| Database Internals | A. Petrov, 2019 | 978-1-492-04034-7 | <https://openlibrary.org/search?q=Database+Internals> | B-tree/LSM, индексы, сегменты — для [09](09-search-and-index.md) |
| Designing Data-Intensive Applications | M. Kleppmann, 2017 | 978-1-449-37332-0 | <https://openlibrary.org/search?q=Designing+Data-Intensive+Applications> | идемпотентность, журналы, повторные попытки — для undo-журнала |

## 12. Что проверять при обновлении ТЗ

Часть источников «протухает» предсказуемо. Ниже — список с процедурой
проверки и периодичностью. Владелец по умолчанию — архитектор ТЗ.

Записи этого раздела — не новые источники, а те же записи из §2–§7, сгруппированные
по признаку «ломается само по себе». Поэтому URL здесь не дублируются: он в
таблице, где источник впервые описан.

| Источник | Почему протухает | Как проверить | Частота |
|---|---|---|---|
| **Версия Qt** | LTS-ветки сменяются; API Quick Controls меняется | `qmake6 -query QT_VERSION` / `qtpaths6 --qt-query`; сверять с [19](19-performance.md) §3 | каждый релиз + квартал |
| **Минимальное ядро** | новые syscall'ы (`statmount`, `landlock` ABI) меняют доступные пути | `uname -r` на целевых дистрибутивах; таблица §3.1 | полгода |
| **freedesktop-спецификации** | выходят минорные версии (desktop-entry 1.5 → 1.6 и т.п.) | `curl -sI https://specifications.freedesktop.org/desktop-entry/latest/` и сравнение номера в заголовке | полгода |
| **shared-mime-info** | база типов обновляется ежемесячно | `shared-mime-info --version`, `update-mime-database` | каждый релиз дистрибутива |
| **Крейты** | мажорные версии ломают API (`tantivy`, `zbus`, `cxx-qt`) | `cargo outdated`, `cargo deny check` | каждый спринт |
| **Формат индекса Tantivy** | несовместимость между мажорами → нужен полный ре-индекс | `docs.rs/tantivy` changelog, поле `index.format` | при обновлении `tantivy` |
| **Wayland-протоколы** | `staging` → `stable`, переименования | `git log` в `wayland-protocols` по нужному XML | полгода |
| **Порталы XDG** | добавляются методы и версии интерфейсов | `busctl introspect org.freedesktop.portal.Desktop /org/freedesktop/portal/desktop` | полгода |
| **Числа из блогов KDE** | цифры относятся к другой машине и другой версии | перепроверять своим бенчмарком, а не доверять | при каждом релизе KIO |
| **Статьи (DOI/arXiv)** | у arXiv бывают новые версии (v2, v3), меняющие выводы | `curl -s "http://export.arxiv.org/api/query?id_list=…"` | год |
| **Референсные репозитории** | переименования каталогов, переезд KIO на `kioworker` | `git ls-remote --heads <url>` + `git log -1` | год |
| **Лицензии крейтов** | `unrar`, `libheif`, `ffmpeg` — несвободные/смешанные | `cargo deny check licenses` | каждый спринт |
| **Минимальный Rust (MSRV)** | edition 2024 требует 1.85+ | `rustc --version`, `rust-toolchain.toml` | полгода |
| **Flatpak runtime** | версии `org.kde.Platform`/`org.freedesktop.Platform` уходят из поддержки | `flatpak remote-ls --runtime` | полгода |

Процедура ревизии (раз в полгода, а также перед каждым мажорным релизом):

1. Прогнать линк-чекер по всем URL этого документа.
2. Для каждой «протухшей» записи — обновить версию/URL и **проверить
   утверждение**, которое на неё ссылается.
3. Если утверждение перестало быть верным — не молча править ссылку, а заводить
   тикет на пересмотр требования (по `CONVENTIONS` §8).
4. Обновить колонку «Проверено» и записать в журнал ревизий
   (`docs/spec/28-references.md`, раздел истории — ведётся в git-логе файла).

Линк-чекер (запускается в nightly, не в PR — внешние сайты нестабильны):

```bash
#!/usr/bin/env bash
# tools/check-links.sh — проверяет все URL из docs/spec/*.md
set -uo pipefail
fail=0
grep -rhoE 'https?://[^ )>"]+' docs/spec/*.md | sort -u | while read -r url; do
  code=$(curl -s -o /dev/null -L -A 'hics-spec-linkcheck/1.0' \
         -w '%{http_code}' --max-time 20 "$url")
  case "$code" in
    200|301|302) ;;
    403|406|429) echo "WARN $code $url" ;;
    *)           echo "FAIL $code $url"; fail=1 ;;
  esac
done
exit $fail
```

Исключения (бот-защита, требующая браузера) перечисляются в
`tools/link-allowlist.txt` с причиной — иначе job будет красным всегда и его
перестанут читать.

### 12.1. Журнал ревизий библиографии

Каждая ревизия фиксируется в таблице; история также видна в git-логе файла.

| Дата | Что проверено | Что изменилось | Кто |
|---|---|---|---|
| 2026-11-27 | все URL §2–§7, DOI §8, arXiv §8 | создан документ; сверены версии спецификаций и крейтов | архитектор |
| (следующая) | — | — | — |

Правила ведения:

1. Одна строка — одна ревизия, а не одна ссылка.
2. Если изменилось утверждение (а не только URL) — в строке указывается, какое
   требование пересмотрено и в каком документе.
3. Ревизия без прогона линк-чекера не считается выполненной.
4. Раз в год — «глубокая» ревизия: перечитываются §8 и §9 (статьи и референсы),
   потому что именно они задают обоснования решений, а не только ссылки.

## 13. Ссылки

Внутренние:

- `F-01`…`F-10` — `research/facts.md` (фактологическая база).
- [CONVENTIONS](CONVENTIONS.md) §7 — требования к ссылкам.
- [22](22-testing-qa.md) §14 — CI, где живёт линк-чекер.

Внешние точки входа, с которых удобно начинать поиск:

- freedesktop specifications: <https://specifications.freedesktop.org/>
- XDG Desktop Portal: <https://flatpak.github.io/xdg-desktop-portal/docs/>
- man-pages: <https://man7.org/linux/man-pages/>
- Документация ядра: <https://docs.kernel.org/>
- Wayland: <https://wayland.freedesktop.org/docs/html/>
- Qt 6: <https://doc.qt.io/qt-6/>
- docs.rs: <https://docs.rs/>
- crates.io: <https://crates.io/>
- arXiv API: <http://export.arxiv.org/api/query>
- Crossref API: <https://api.crossref.org/works>
- RustSec advisory DB: <https://github.com/rustsec/rustsec>
- AT-SPI2: <https://www.freedesktop.org/wiki/Accessibility/AT-SPI2/>
