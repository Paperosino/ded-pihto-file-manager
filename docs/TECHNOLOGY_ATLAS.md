# Технологический атлас файловых менеджеров

27.11.2026 · исследование для самостоятельного файлового менеджера HICS.

[Навигация](README.md) · [ТЗ](SPECIFICATION.md) · [Первичные источники](SOURCES.md)

## 1. Метод и смысл технологической полноты

Ниже — карта парадигм, API, алгоритмов и интеграций, которые относятся к файловым менеджерам и смежным системам хранения. Это не утверждение, что каждая технология применялась каждым продуктом или что все перечисленные механизмы нужны в одной программе.

Три уровня доказательности: **факт** — подтверждён первичным источником; **проект** — предлагаемое применение в HICS; **исследование** — гипотеза, требующая прототипа. Технологии разных ОС сопоставляются по сценарию, но не объявляются переносимыми API Linux.

Статусы совпадают с ТЗ: P0/P1 — основа и 1.0; P2 — развитие; R — исследование; OUT — исключено. Предел исследования — основные семейства настольных/TUI менеджеров и системные технологии вокруг них. Не составляется неподтверждённая хронология «кто первым изобрёл» каждую функцию.

«Все технологии» в продуктовом смысле означает: важный класс задач не потерян, для него есть зрелая реализация или честный план исследования. Одновременно включить все альтернативные backend, все устаревшие протоколы и все способы отображения означало бы ухудшить надёжность и сопровождаемость.

## 2. Эволюция взаимодействия

| Семейство | Технологическая идея | Польза для HICS | Решение |
|---|---|---|---|
| Командные оболочки | Пути и операции задаются текстом | Точный CLI/URI, автоматизация | P1 как дополнение |
| Ортодоксальные двухпанельные | Явные источник/назначение, marked selection, function keys | Быстрые массовые действия, split | P0 |
| Пространственные | Папка как отдельное устойчивое окно | Память положения и локального вида | P1 частично, режим «окно на каждую папку» OUT |
| Навигационные browser-like | История, адресная строка, вкладки | Понятная ежедневная навигация | P0 |
| Дерево + список | Контекст иерархии и содержимое | Работа с глубокими проектами | P1 |
| Miller columns | Несколько уровней иерархии рядом | Быстрая навигация с предпросмотром следующего уровня | P1 |
| Галерея / filmstrip | Содержимое важнее имени | Фото/документы/медиа | P1 |
| Виртуальные подборки | Результат не равен физической папке | Метки, поиск, временная полка | P1/P2 |
| Flat/branch view | Рекурсивное дерево как единый список | Разбор проектов и коллекций | P2 |
| Командная палитра / fuzzy finder | Поиск действий и объектов | Клавиатурное ускорение без скрытых функций | P2 |
| Zoomable/3D/VR интерфейс | Пространственная метафора масштаба/сцены | Экспериментальная визуальная навигация | R, не основной UI |
| Пакетные правила/макросы | Повторяемые цепочки операций | Организация больших наборов | P2 после dry-run и undo |

Примеры первичных свидетельств: Midnight Commander документирует VFS; ranger описывает многостолбцовую иерархию и preview; Directory Opus — flat view и ссылочные коллекции. [MC](https://github.com/MidnightCommander/mc/blob/master/doc/README), [ranger](https://github.com/ranger/ranger), [flat view](https://www.gpsoft.com.au/help/opus12/Documents/Flat_View.htm), [коллекции](https://www.gpsoft.com.au/help/opus10/Documents/File_Collections.htm).

Проектный вывод: полезные концепции сосуществуют в единой модели Location/Entry/Command. Не делать отдельный движок операций для каждого вида.

## 3. Сравнение технических платформ UI

| Платформа | Сильные стороны | Цена/ограничения | Вывод |
|---|---|---|---|
| Qt Widgets + KDE Frameworks | Зрелые desktop widgets и KIO integration | Труднее воспроизвести пластичный QML язык HICS | Кандидат отдельных инструментов, не основной UI |
| Qt Quick/QML + C++ | Scene graph, animation, native models, близость HICS | Виртуализация, selection и accessibility требуют тщательной работы | Основная рекомендация |
| GTK4/libadwaita + GIO | GNOME integration, штатные async/VFS | Иной visual/component stack, перенос дизайна | Рабочая альтернатива при смене стратегии |
| Rust + native UI | Memory safety и async ecosystem | Новый стек и bindings; язык сам не решает семантику операций | R для ограниченных модулей |
| Electron/WebView | Web tooling, rich previews | Runtime footprint, IPC security и интеграция файлов | OUT для основного приложения |
| TUI/ncurses | SSH/TTY, низкая зависимость от GPU | Иной продукт, ограниченная media/desktop доступность | Не писать второй интерфейс в 1.0 |
| Cross-platform toolkit | Потенциал нескольких ОС | Разная семантика ACL/links/URIs и большой тестовый объём | Linux-first; перенос после стабильного ядра |

Нельзя утверждать, что C++/Rust автоматически быстрее Python или QML автоматически быстрее Widgets. Решение основано на интеграции и измеряемых путях, не на универсальном рейтинге языков.

## 4. Виртуальные файловые системы и единый доступ

### 4.1. KIO

KIO — Qt/KDE abstraction для ресурсов и сети. Core/Gui/Widgets/FileWidgets дают различную степень desktop coupling. CopyJob — высокоуровневая задача copy/move/link; workers реализуют схемы. [Обзор](https://api.kde.org/kio-index.html), [CopyJob](https://api.kde.org/kio-copyjob.html).

Проект: один основной KIO adapter, QML dialogs для конфликтов/credentials, свой presentation layer jobs. Проверить, какие default UI delegates могут открывать QWidget-диалоги, и где публичного API достаточно для замены. Не использовать private ABI ради своего внешнего вида.

Не обещать, что установка KIOCore автоматически приносит SMB/SFTP/admin/archive workers, kio-fuse и весь UX. Для каждой схемы — package manifest, версия, capability и тест.

### 4.2. GIO/GVfs

GIO предоставляет `GFile`, async enumerate/read/write/copy/move, monitors и cancellation; GVfs добавляет backends и сеансовые сервисы. В архитектурной документации GVfs описаны отдельные backend-процессы и D-Bus interaction. [GIO overview](https://docs.gtk.org/gio/overview.html), [архитектура GVfs](https://wiki.gnome.org/Projects/gvfs/doc).

Проектная альтернатива: C++ bridge с явным GLib main context и передачей результатов в Qt thread. Риск — собственная orchestration recursive copy, batch conflicts и единый журнал. GFile.copy не копирует дерево сам; асинхронность не равна завершённому файловому движку.

### 4.3. POSIX, FUSE и kernel mounts

Native path полезен для совместимости внешних приложений; URI позволяет не притворяться, что любой удалённый ресурс локален. FUSE bridges дают POSIX-like доступ, но могут блокировать stat/read и иметь особую семантику кеша/rename/permissions.

Проект: хранить исходный URL и provider identity, не заменять навсегда URL временным mount path. NFS/CIFS/SSHFS, rclone mounts, encrypted FUSE directories доступны как места; управление системным mount не включается автоматически.

### 4.4. Object storage

S3-подобное хранилище работает с keys, prefixes, versions и requests, а не обязательно с POSIX directories/atomic rename. Переименование может быть copy+delete, «папка» — префикс, timestamps/ETag не универсальные POSIX метаданные.

P2: через зрелый провайдер, интерфейс показывает стоимость/длительность больших операций, поддержку conditional writes и результат по объектам. Не маскировать массовое облачное удаление под мгновенное локальное перемещение.

## 5. Файловые операции и сохранность

| Технология | Что даёт | Существенная граница | Статус |
|---|---|---|---|
| Atomic rename | Публикация/смена имени в допустимой области | Не транзакция между ФС; backend-specific | P0 |
| Temporary + replace | Сокращение окна неполной записи | Нужно владение temporary, disk budget и recovery | P0 |
| Per-item journal | Отчёт и сверка после crash | Не exactly-once remote execution | P0/P1 |
| Undo/redo | Обратные действия при известных предпосылках | Внешние изменения и permanent delete необратимы | P1 |
| Conflict policy | Массовая безопасная работа | «Для всех» ограничено типом и заданием | P0 |
| Checkpoint/resume | Возобновление transfer | Нужны offset, версия и поддержка протокола | P2 |
| Hash verification | Сравнение содержимого | Дополнительный I/O; не authenticity | P1 по запросу |
| Snapshot-backed protection | Возврат предшествующего состояния | Только при наличии backend и прав | P2 |
| Dry-run | Просмотр плана пакетных изменений | План стареет, commit перепроверяет | P1/P2 |
| Transaction/rollback дерева | Согласованное групповое изменение | Универсального механизма между ФС/сервером нет | R ограниченно |

Определить уровни результата: подготовлено, передано, закрыто backend, опубликовано, подтверждено удаление источника, подтверждена удалённая синхронизация при наличии API. Уровень fsync durability не обещать каждому сетевому провайдеру. Индикатор 100% байт не означает прохождение всех фаз.

## 6. Ускорение копирования и файловые примитивы

### 6.1. Reflink / CoW clone

Копия разделяет блоки до изменения, экономит время/место на поддерживаемой ФС; это всё равно независимые имена файлов, а не hardlink. Поддержка зависит от файловой системы и операции. Проект P1: использовать через backend, fallback без изменения смысла.

### 6.2. copy_file_range / sendfile / splice

Kernel-assisted transfer может уменьшать копирование через userspace; корректный loop обрабатывает short returns, ошибки и fallback. В документации `copy_file_range` прямо разрешён результат меньше запрошенного. [Linux API](https://man7.org/linux/man-pages/man2/copy_file_range.2.html).

Не писать собственный мегадвижок поверх KIO ради названия syscall. Сначала проверить реализацию выбранной версии backend и профиль. sendfile/splice не гарантируют универсальный zero-copy, ускорение любых накопителей или сохранение xattrs.

### 6.3. Sparse, holes и allocated size

Нулевые области не обязаны занимать блоки. Копирование образа VM без учёта sparse может заполнить диск. P1: сохранить holes через backend/проверенный путь; показать logical/allocated sizes. Утверждение о наличии дырок не делать только по нулевому содержимому одного прочитанного блока.

### 6.4. io_uring и async I/O

R: исследовать лишь после профилирования конкретного bottleneck и с fallback. Это способ подачи I/O, а не готовый API рекурсивной копии, конфликтов, отмены и ACL. Новый собственный async storage engine не входит в стартовую архитектуру.

### 6.5. mmap, prefetch и page cache

mmap подходит не каждому файлу и может давать fault latency; network/FUSE и изменяющиеся файлы усложняют работу. P2/R: только ограниченные preview/index workloads. Не читать все файлы в RAM ради «мгновенного» интерфейса; не очищать системный page cache.

### 6.6. Parallelism и адаптивная очередь

Параллельные streams могут помогать сети/SSD и мешать HDD/серверу. P1: bounded concurrency и fairness, приоритет интерактивных запросов. P2: адаптация по измерениям, ручной предел, отсутствие starvation. Не обещать фиксированный процент ускорения.

## 7. Семантика файловых систем

Обязательная карта: case sensitive/insensitive; byte names/Unicode normalization; максимальный component/path; reserved names; links; timestamps; executable bits; ownership; ACL/xattr; sparse/reflink; read-only; quotas; compression; encryption; copy-on-write; subvolumes; mount points.

Проект: capability matrix влияет на UI до команды и на обработку отказа после неё. На FAT нет честной универсальной POSIX chmod-модели; ctime не дата создания; owner на сетевом ресурсе может быть отображением серверной идентичности.

Special files: FIFO, socket, block/char device не открывать для вычисления preview как обычный файл. Корректный file type query не должен зависнуть на FIFO. Создание устройств не входит в desktop workflow. Пересечение bind mounts и рекурсивные loops ограничиваются.

## 8. Watchers и согласование модели

inotify/GFileMonitor и аналоги позволяют реагировать на изменения; события могут теряться/объединяться. В Linux man-pages описаны overflow и невозможность надёжно считать каждое событие. [inotify](https://man7.org/linux/man-pages/man7/inotify.7.html), [GFileMonitor](https://docs.gtk.org/gio/class.FileMonitor.html).

P0: читать начальный snapshot, подписываться по корректному порядку, согласовывать изменения и переустанавливать после atomic replace. Watch не на каждый файл, а на открытые directory scopes. После overflow — ограниченный rescan с generation. Нет вечного «файл всё ещё существует» из устаревшего кэша.

Remote sources могут не иметь notifications. P1: ручное обновление, bounded polling только при активном потребителе и explicit freshness. Существование watcher API не доказывает remote consistency.

Identity: inode+device полезны локально в рамках поколения; hardlink и reuse требуют дополнительных признаков. Remote etag/version/file ID помогают, но не одинаковы между протоколами. Равенство display name не означает равенство объекта.

## 9. Поиск и индексы

| Технология | Применение | Решение |
|---|---|---|
| Type-ahead | Найти ближайший видимый элемент | P0 |
| Substring/glob filter | Быстро сузить текущий список | P0 |
| Recursive traversal | Искать без index | P1 с бюджетами |
| Inverted full-text index | Быстрое содержимое документов | P1 через доступный provider |
| Metadata index | Типы, даты, EXIF, теги | P1 |
| Structured query AST | AND/OR, поля, сохранённый запрос | P1 |
| Fuzzy matching | Опечатки и неполный ввод | P2, deterministic exact mode |
| OCR | Текст сканов | P2 opt-in, sandbox/resource budget |
| Speech transcript | Поиск аудио | R, explicit installation/consent |
| Embeddings/semantic search | Смысловая близость | R, локально по умолчанию |
| Vector+lexical hybrid | Объединение сигналов | R с объяснением результата |
| Duplicate hashes | Найти одинаковое содержимое | P2, не auto-delete |
| Perceptual hashes | Похожие фото, не идентичные файлы | P2, порог и ручное решение |

В Linux нет обязательного одного desktop index. Baloo — кандидат при KF stack; GNOME LocalSearch/Tracker — отдельная ecosystem integration с проверкой версии, областей и API. Не запускать оба индекса ради полноты списка технологий. [Baloo](https://docs.kde.org/stable_kf6/en/plasma-desktop/kcontrol/baloo/), [исходники Nautilus о зависимостях](https://github.com/GNOME/nautilus).

P1: fallback по именам работает без установки индекса. Content search сообщает supported types и неполноту. Результаты индекса валидируются перед destructive commands. Текущая папка, весь home и все доступные ресурсы — разные scopes.

Semantic/OCR pipeline не включается тайно и не отправляет документы в облако. Индекс приватен, очищается по требованию, исключает скрытые/секретные места по политике, имеет storage/CPU budget. Ни LLM, ни embedding не получают право выполнять удаление.

## 10. Метаданные, теги и коллекции

xattrs хранят дополнительные атрибуты рядом с файлом на поддерживаемой ФС; SQLite может хранить связи, состояние и portable references; index store ускоряет query. Ни один вариант сам по себе не даёт универсальную идентичность после внешнего перемещения между носителями.

P1: один канонический tag owner, чёткая семантика copy/move, экспорт/импорт, индикатор unsupported persistence. Совместимость с чужими namespaces проверять по реальным форматам и лицензиям, не объявлять «теги универсальны».

Virtual collections ссылаются на объекты без физического переноса; Directory Opus прямо описывает такую модель и собственную границу совместимости. Проект P2: открытый экспорт списка URI/метаданных, видимая разница remove reference/trash original, repair broken references.

Ratings/comments — P2, если есть сценарий и понятная переносимость. Произвольная graph database для простых тегов не нужна. Knowledge graph и автоматическая классификация — R после доказательства пользы.

## 11. Предпросмотр: четыре разных слоя

1. MIME/type discovery: системная база и bounded sniffing.
2. Thumbnail: маленький кэшируемый raster для viewport.
3. Quick preview: интерактивный read-only просмотр без запуска редактора.
4. Editor action: явное изменение оригинала или создание нового файла.

Их нельзя смешивать: thumbnail decoder не обязательно безопасен, а preview не должен незаметно редактировать документ. Quick Look Apple и Sushi GNOME демонстрируют самостоятельный preview contract; Sushi имеет D-Bus activated interface. [Quick Look](https://developer.apple.com/documentation/quicklook/), [Sushi](https://github.com/GNOME/sushi/blob/main/README.md).

| Форматы | Зрелый класс backend | Риски | Приоритет |
|---|---|---|---|
| Raster images | Qt image plugins/изолированный decoder | Decompression bomb, ICC, orientation | P1 |
| SVG | Ограниченный renderer | External refs, active content | P1 при безопасном профиле |
| PDF | Готовый renderer в worker | Fonts, scripts, huge pages | P1 |
| Text/code | Bounded text reader, syntax highlight | Encoding, very long lines, binary | P1 |
| Audio/video | Qt Multimedia/GStreamer/FFmpeg ecosystem | Codec policy, parser bugs, autoplay | P1 |
| Office | Готовый converter/preview provider | Macros, network links, worker footprint | P2 |
| RAW/HEIF/AVIF/JXL | Доступные codecs/plugins | Версии, legal/package availability | P1/P2 по матрице |
| Fonts | Готовый font rasterizer в worker | Untrusted font parser | P2 |
| ePub/Markdown/HTML | Sanitized renderer | Script, external resources, path escape | P2 |
| 3D/CAD | Специализированный provider | GPU/memory и сложные parser formats | P2/R |
| Disk images | Read-only metadata/list provider | Mount privilege и hostile FS | P2 |

Нельзя обещать все форматы без установленного decoder. Preview endpoints ограничивают input bytes, output dimensions, page count, time и memory; font/office/3D parser не исполняется в привилегированном процессе.

## 12. Графический конвейер

Qt scene graph и виртуализация позволяют рисовать видимые элементы; images должны иметь разумный sourceSize и кэш. Основные задачи — стабильная геометрия, upload budget, batching, правильный DPR, color management и asynchronous decode.

P0/P1: GPU textures освобождаются при давлении памяти/закрытии; размер thumbnail учитывает DPR и zoom, ключ — URL/версия/размер/цветовой профиль. Live media не замораживается static cache. Рендер не запрашивается бесконечно в idle.

Собственный texture atlas поверх Qt batching — R после профиля. GPU-compressed thumbnails, FP16 и reduced-resolution surfaces — R с проверкой качества и ICC. Никакой претензии на zero-copy end-to-end без проверки каждого шага decode→GPU→present.

SDF, shader effects, blur и пружины берутся из языка HICS ограниченно; общий shader на каждый файл не требуется. Native compositor plugins Hyprland не нужны для стандартного окна файлового менеджера.

## 13. Архивы, контейнеры и виртуальное содержимое

libarchive даёт streaming read/write множества форматов, но поддержка конкретного compression/encryption и модификации не универсальна. [Официальные исходники](https://github.com/libarchive/libarchive), [руководство проекта](https://github.com/libarchive/libarchive/wiki/).

P1: архив read-only как location, извлечение с проверками и создание поддерживаемого архива. KArchive, Ark, File Roller — альтернативные готовые компоненты/приложения; выбор после тестов и package budget. Не устанавливать все одновременно.

P2: изменяемый archive location через safe rewrite, explicit commit и конфликт при внешней замене; nested archives с глубиной и временным лимитом. Multivolume, encrypted header, recovery records и solid archives требуют точной capability matrix.

ISO, package contents, OCI/container layers — P2 read-only providers при пользовательском сценарии. Просмотр пакета не означает установку; менеджер не становится package manager. Подключение container namespace/VM guest FS — R с проверкой безопасности и существующих инструментов.

## 14. Сеть: протоколы и обнаружение

| Семейство | Использование | Решение и граница |
|---|---|---|
| SFTP | Файлы по SSH | P1, system host-key/agent mechanisms |
| SMB | NAS/Windows shares | P1 через зрелый worker; credentials и browse отдельно |
| WebDAV HTTPS | Remote document storage | P1, TLS и conditional writes |
| FTP/FTPS | Legacy servers | P2; FTP без шифрования обозначен явно |
| NFS | Системные сети | P1 доступ к смонтированным, не собственный mount daemon |
| SSHFS/FUSE | POSIX bridge | P1 доступ к mount; семантика не считается локальной автоматически |
| MTP/PTP/gphoto | Телефоны/камеры | P1/P2 по backend; не обычный random-access disk |
| Bluetooth OBEX | Передача на устройство | P2 через штатный стек, не собственный Bluetooth |
| HTTP download | Получить ресурс | P2 явная команда, не directory browse по любому URL |
| Zeroconf/mDNS/WS discovery | Найти доступные места | P2 opt-in/стандартные службы |
| UPnP/DLNA | Медиаисточники | P2 read-only при provider support |
| WebRTC/LAN transfer | Передача другому человеку | P2 через существующий продукт/API |

Протокол подключения и обнаружение сервера — разные задачи. SMB browse может быть недоступен при работающем прямом адресе. Автоматическое сканирование сети не включается без настройки. VPN/private network не обходится через сторонний relay.

## 15. Облако, placeholders и offline

Windows Cloud Files API и Apple File Provider показывают зрелую модель provider-owned placeholders/hydration. Это платформенные API Windows/macOS; их нельзя вызвать в Linux вместо интеграции реального провайдера. [Microsoft](https://learn.microsoft.com/en-us/windows/win32/cfapi/cloud-files-api-portal), [Apple](https://developer.apple.com/documentation/fileprovider).

Для Linux P2: provider adapter к установленному sync client/rclone, отображение offline/local/uploading/conflicted при подтверждённом статусе. rclone mount предоставляет FUSE и VFS cache с собственными ограничениями; кэш может занимать диск, а rename/upload завершаться не одновременно с локальной записью. [rclone mount](https://rclone.org/commands/rclone_mount/), [RC API](https://rclone.org/rc/).

Требования: бюджет cache и free space, warning при offline changes, отдельная очередь upload, retry policy, пользовательская команда «Держать локально» только если provider умеет. Не обещать единую универсальную Linux Files On-Demand службу.

## 16. Синхронизация, сравнение и резервные копии

| Технология | Сценарий | Решение |
|---|---|---|
| Directory compare | Различия двух папок | P2 с режимом name/size/time/hash |
| One-way mirror | Копия источника в назначение | P2 через готовый backend, dry-run удаления |
| Bidirectional sync | Две изменяемые стороны | P2 интеграция зрелого движка |
| Delta transfer | Сокращение повторной передачи | P2 через rsync/provider, не universal promise |
| Versioning | Сохранение прошлых версий | P2 provider-owned |
| Snapshots | Состояние ФС на момент | P2 integration |
| Deduplicating backup | Экономное хранение копий | P2 через готовые backup tools |
| Secure erase | Удаление без восстановления | OUT как универсальная гарантия на SSD/CoW/cloud |

Syncthing документирует самостоятельную модель согласования и конфликтов. Проект не пишет замену sync engine: «показать статус / открыть настройку / показать конфликт» предпочтительнее скрытой самодельной синхронизации. [Syncthing](https://docs.syncthing.net/users/syncing).

Для Btrfs send/receive требуется корректная работа со snapshots, в частности read-only участников send. Это не универсальное undo одного файла на любой ФС. [Btrfs send](https://btrfs.readthedocs.io/en/latest/btrfs-send.html).

Снимок не равен независимой резервной копии; доступ к прошлой версии не гарантирует восстановление application session. Нельзя обещать восстановление чужих внутренних документов/вкладок без API приложения.

## 17. Linux desktop interoperability

Основные классы стандартов: XDG Base Directories, user dirs, Desktop Entry, shared MIME, MIME Applications, icon theme, thumbnail cache, Trash, bookmarks, FileManager1, startup/activation, notifications, Secret Service, portals и AT-SPI.

P0/P1: пользоваться существующими libraries и desktop app launcher, не писать свой parser `.desktop` Exec и свой keyring. Уведомление о завершении имеет действие «Показать», но успешный action dispatch не доказывает focus окна.

FileManager1 — команды показать/выделить/свойства, а FileChooser — запрос выбора и выдачи доступа sandboxed app. Эти роли раздельны. Разработка общего chooser возможна P2, с сохранением Request cancellation, parent window и document grants. [FileManager1](https://wiki.freedesktop.org/www/Specifications/file-manager-interface/), [FileChooser](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.FileChooser.html).

## 18. Clipboard, DnD и direct save

`text/uri-list` — основной перенос файловых адресов; desktop-specific cut conventions проверяются межприложенческими тестами. Qt abstractions должны корректно отработать Wayland data offers и X11 XDND. Drag изображения из браузера может быть URI, bytes или обещанием данных; это разные операции.

XDND/XDS относятся к X Window System и не являются универсальным Wayland API. XDS описывает direct save через drag, но поддержка требует проверки обеих сторон. P2 для совместимости X11, не блокер основной Wayland версии. [XDND](https://www.freedesktop.org/specifications/xdnd/), [XDS](https://www.freedesktop.org/specifications/xds/).

Проверки: local→local, local→remote, remote→native app, browser→folder, image bytes→new file, несколько URIs, cut ownership после закрытия, modifier changes during drag, исчезновение назначения, cancel и nested popup. Source deletion определяется протоколом и результатом, не только курсором move.

## 19. Расширения и автоматизация

Dolphin service menus используют desktop entries и определённые места установки; это зрелая точка референса. [Документация KDE](https://develop.kde.org/docs/apps/dolphin/service-menus/).

P2 для HICS: ограниченный action manifest, MIME/location filters, command ID, argv placeholders с точной семантикой, режим запуска и права. Пользователь видит происхождение и может отключить действие. Нет shell expansion пути без явного shell-action и предупреждения.

Не обещать загрузку бинарных Dolphin/Nautilus plugins в QML-приложение: это чужие ABI. Возможен importer части декларативных actions после проверки формата и field codes; несовместимые элементы помечаются.

Native C++ plugins в основном процессе — R/OUT для начальной версии из-за crash/security/ABI. Out-of-process providers с versioned IPC предпочтительнее, если расширяемость действительно нужна. Lua/JS/WASM — R, не обязательная зависимость только ради списка технологий.

Automation P2: presets batch rename, saved queries и operation recipes с dry-run; scheduled sync делегируется внешнему инструменту. Макрос не получает root и сетевой доступ автоматически. Редактор произвольных команд не обязателен для новичка.

## 20. Терминал и разработческие сценарии

P0: «Открыть терминал здесь» для текущей/выбранной папки, через подходящее приложение и cwd; путь не вставляется в shell command text. Remote URI не выдаётся за local cwd, возможен штатный SSH workflow по явной команде.

P2: встроенный terminal component после проверки зрелого варианта, лицензии, Qt compatibility, focus/selection и lifecycle. Встраивание чужого top-level под Wayland не считать нормальным компонентом. Двустороннее слежение cwd не ломает terminal job и не исполняет текст из имени папки.

P2: Git overlays/status cache и запуск diff/commit UI существующего инструмента. Не рекурсивно вызывать `git status` при каждом hover; bounded async и invalidation. Весь Git клиент, IDE, debugger и container manager — OUT.

## 21. Безопасность и изоляция

Файловый менеджер обрабатывает недоверенные имена, архивы, метаданные, изображения, документы и сетевые ответы. Основные технологии: privilege separation, out-of-process decoders, namespace/sandbox policy, FD-based access, bounded IPC, cancellation, generations, secure temp files и secret storage.

Flatpak описывает модель permissions и portals, но широкое filesystem permission само по себе не делает file manager защищённым от всех входных данных. Packaging sandbox и parser sandbox — разные уровни. [Flatpak permissions](https://docs.flatpak.org/en/latest/sandbox-permissions.html).

P0: preview worker без сети/secret bus и лишнего доступа к ФС; передача ограниченного файла/FD где возможно. Не приравнивать обычный subprocess к sandbox. Выбор sandbox mechanism подтверждается на целевых kernels/distros и тестом отказа.

Admin P2: узкие операции broker/polkit, явный target, identity recheck, timeout и аудит без секретов. Пользовательское окно не root. Собственный PAM/keyring/auth stack — OUT.

Защита от path traversal, symlink TOCTOU, confused deputy, URI/password leakage и malicious desktop launch должна быть самостоятельной threat model, а не строкой «используем Qt, значит безопасно».

## 22. Доступность и универсальное управление

AT-SPI через Qt accessibility, semantic roles, focus/selection, keyboard navigation, high contrast, reduced motion, scalable text и альтернативы drag — P0/P1. [Qt Quick accessibility](https://doc.qt.io/qt-6/accessible-qtquick.html).

Touch/pen и multi-touch — P2: большие targets и gesture alternatives, без зависимости повседневных функций от жеста. Voice command через системную accessibility integration — R; не записывать микрофон постоянно.

Нельзя требовать keyboard modifiers для мышиного workflow. Доступность относится и к batch conflict, permissions, credentials, network timeout и jobs, а не только к home screen.

## 23. AI и экспериментальная организация

| Возможность | Польза | Условия допуска | Статус |
|---|---|---|---|
| Natural-language query | Упростить сложный поиск | Визуальный разбор scope/filters, не скрытый запрос | R |
| Automatic tags | Разбор коллекции | Opt-in, provenance и отмена | R |
| Filename suggestions | Помощь при переименовании | Preview и ручное подтверждение | R |
| OCR/transcription | Находить сканы/записи | Local-first, budgets и исключения | P2/R |
| Similar image search | Поиск дублей/вариантов | Похожие не считаются одинаковыми | P2 |
| Suggested cleanup | Снизить мусор | Только предложения; без auto-delete | R |
| Agentic operations | Цепочки действий | Ограниченный план, dry-run, явные destructive steps | R |
| 3D/AR workspace | Новая метафора организации | Проверяемое преимущество в задачах | R |

Ни одна AI-функция не обязательна для базового доступа к файлам. Prompt injection внутри имени/документа не является инструкцией. Семантический поиск не должен отправлять данные внешнему сервису без явной настройки и показанной области.

## 24. Матрица технологических решений

| Слой | Выбор для старта | Альтернатива/эволюция | Почему |
|---|---|---|---|
| UI | Qt Quick + C++23 | Widgets/GTK лишь при пересмотре ADR | Совместимость языка HICS |
| File backend | KIO spike первым | GIO/GVfs spike | Максимум готовых механизмов |
| Jobs | Один owner + bounded journal | Отдельный user job service по необходимости | Lifecycle без лишних демонов |
| Directory data | C++ incremental model | Provider-specialized listing | Большие каталоги без rebuild |
| Search | Backend/index adapter + traversal fallback | Hybrid semantic после оценки | Не зависеть от индекса для имён |
| Metadata | Решение xattr/DB после portability spike | Importers чужих namespaces | Один owner и явная переносимость |
| Preview | Sandbox workers, mature parsers | Новые providers | Изоляция сложных входов |
| Archives | Готовая библиотека + выбранный архиватор | Safe update позже | Не писать архивный формат |
| Devices | UDisks2 и backend mounts | Системная дисковая утилита | Не создавать disk manager |
| Secrets | Secret Service/штатный credential store | Доступный desktop backend | Не своё хранилище |
| Sync/backup | Внешние engines | Provider API adapters | Не изобретать консистентность |
| Branding | Переносимые theme tokens | Shared UI package после аудита | Автономный запуск |
| Shell integration | Desktop standards | Optional HICS IPC | Не Hyprland ABI dependency |
| Low-level fast I/O | Возможности выбранного backend | Targeted optimization после profile | Не второй copy engine |
| AI | Выключено/не требуется | Отдельные opt-in исследования | Сохранность и приватность |

## 25. Прототипы, которые должны закрыть неопределённость

### SP-01: KIO/QML operations

Собрать отдельный минимальный executable без Plasma/Quickshell. Проверить list local/SFTP/SMB, recursive copy, conflict hook, credential prompt, cancel, suspend, worker death и раскрытие per-item результатов. Зафиксировать exact versions, public APIs, dependency tree и возникающие QWidget dialogs. Выход — ADR, не рекламный demo.

### SP-02: GIO/GVfs counterpart

Те же datasets и faults. Отдельно recursive orchestration, GLib main context ownership и закрытие Qt owner. Сравнить объём собственного кода/зависимостей и фактически решённых ошибок, не только throughput одного файла.

### SP-03: Model scale

10k/100k entries, bursts of rename/create/delete, user selection/inline rename при watcher events. Измерить first batch/full sorted model, peak RAM, frame trace и fd. Screenshot не заменяет latency trace.

### SP-04: Parser isolation

PDF/image/text/media в sandbox, malformed/huge inputs, worker crash, timeout, network denial, close preview before response. Проверить bounded decoded pixels и отсутствие утечки temporary files.

### SP-05: Tag portability

ext4→FAT→SMB, archive round-trip, rename outside app, hardlinks, inode reuse. Выход — точная таблица что сохраняется и где теряется, форматы экспорта и восстановление ссылок.

### SP-06: Remote editing

Native URI app, FUSE bridge, private local copy; offline и серверная параллельная правка. Выход — совместимая матрица приложений и решение, какой сценарий безопасно обещать.

### SP-07: Theme extraction

Собрать обычное Qt Quick окно с theme tokens, шрифтом, popup и blob без shell services. Проверить high contrast, 125/150% scale, два экрана, reduced motion, licensing и отсутствие dependence на Hyprland ABI.

### SP-08: Jobs lifecycle/recovery

Закрыть все окна, продолжить/отменить, crash в фазах copy/publish/unlink, восстановить из bounded journal. Проверить, что обновление пакета не убивает job owner и старый процесс не загружает несовместимый новый plugin.

## 26. Что означает лидерство для этого проекта

Лидерство подтверждается не числом технологий в зависимостях, а результатами: новичок выполняет задачу мышью; опытный пользователь не упирается в отсутствующее действие; большие папки не блокируют ввод; неизвестный формат не роняет приложение; сетевой сбой не теряет оригинал; интерфейс честно объясняет неполный результат; любая глубокая функция имеет понятный entry point и проверенную границу.

Технологический атлас остаётся расширяемым: новая находка добавляется вместе с первичным источником, сценарием, зрелостью, ценой интеграции и тестом. Непроверенная возможность не превращается в обязательное обещание релиза только из-за того, что она существует в чужом продукте.

## 27. Дополнительные исторические и платформенные ветви

### 27.1. Total Commander: разделение типов расширений

Официальный каталог Total Commander выделяет архивные, файловые и просмотрные расширения; плагины также могут предоставлять содержательные поля и каталоги носителей. Это полезное свидетельство разделения задач расширяемости. [Каталог автора](https://www.ghisler.com/plugins.htm).

Проектный вывод: actions, locations, metadata и previews — разные контракты. Не давать каждому плагину полный доступ к UI и jobs только ради одного дополнительного поля. Бинарные WCX/WFX/WLX/WDX Windows не являются нативными Linux plugins; их совместимость не входит в продукт. Можно реализовать аналогичный пользовательский сценарий через отдельный provider.

### 27.2. Tracker/Haiku: атрибуты и запросы как часть среды

Руководство Haiku описывает запросы по атрибутам в Tracker, режим конструктора и формулу. Это важная ветвь развития: метаданные могут быть полноценным способом навигации, а не только декоративными тегами. [Haiku queries](https://i18n.haiku-os.org/userguide/data/export/docs/userguide/en/queries.html).

Проектный вывод P1/P2: один query AST для визуального конструктора и advanced syntax; сохранённый запрос открывается как location. Но Linux xattrs не становятся автоматически индексируемой query engine: нужны реальный индекс, актуализация и границы покрытия.

### 27.3. Windows Shell Namespace

Microsoft описывает namespace как дерево файловых и нефайловых объектов, включая виртуальные места. [Описание Shell Namespace](https://learn.microsoft.com/en-us/windows/win32/shell/namespace-intro).

Проектный вывод: модель location должна допускать virtual collections и backend-specific entry kinds, но не притворяться, что всё дерево одинаково поддерживает write/rename/trash. Встраивание принтеров, панели управления и служб в файловый менеджер HICS не является целью только потому, что это возможно в другой ОС.

### 27.4. Android Storage Access Framework

SAF объединяет providers и picker, использует document IDs и per-document flags. Это пример capability-oriented доступа без обязательного native filesystem path. [Документация Android](https://developer.android.com/guide/topics/providers/document-provider).

Проектный вывод: внешнему приложению может быть нужен предоставленный доступ/stream, а не физический путь. Linux portal contracts решают собственную платформенную задачу; Android `content://` нельзя объявить поддержанным схемой KIO без отдельного адаптера. Сценарий работы с телефоном на Linux осуществляется через доступный MTP/backend, а не прямым вызовом Android SAF.

### 27.5. Каталоги offline-носителей

Каталог имён и метаданных отключённого носителя позволяет искать, не подключая его. В plugin ecosystem Total Commander встречаются catalog/disk directory workflows. Для HICS P2: snapshot каталога с датой, идентичностью тома, индикатором stale/offline и командой подключения. Из него нельзя открыть отсутствующее содержимое или удалить оригинал на отключённом диске.

### 27.6. Наследуемые признаки и неподдерживаемые форматы

Resource forks, alternate data streams, Finder aliases, `.lnk`, extended attributes, executable capabilities и platform-specific metadata — разные механизмы. Перед копированием между ОС необходимо определить, что выбранный backend сохраняет, игнорирует или представляет отдельными файлами. В первой версии поддержка round-trip каждого формата не обещается.

P1: symlink и hardlink; P2: read-only разбор известных shortcuts/aliases через безопасный parser; R: fidelity-профили архивирования между ОС. Из значка «ярлык» нельзя делать вывод, что его безопасно исполнить. Скрытые потоки и неизвестные metadata не превращаются в скрытую исполняемую команду.

### 27.7. Файлы как пакеты и документы-контейнеры

Некоторые документы физически представлены каталогом или архивом. Проект P2: MIME/provider может предлагать «Открыть» и отдельно «Показать содержимое пакета». Нельзя рекурсивно разворачивать такой объект в галерее без намерения пользователя; нельзя скрыть его реальные файловые свойства. Это presentation policy, не изменение типа inode.

### 27.8. Дисковое пространство и проверка целостности

P2: treemap/список размеров через существующий анализатор либо bounded directory-size service с явным стартом. Нет постоянного обхода home. SHA-256 manifests, сравнение содержимого, verification downloaded files — отдельные действия; проверка цифровой подписи требует доверенного ключа и готовой криптографической библиотеки.

Recovery удалённых секторов, filesystem repair, undelete после permanent delete и forensic imaging — OUT для собственного движка. Возможен переход в профильный инструмент с честным объяснением; нельзя обещать восстановление после TRIM, encrypted storage или overwriting.

## 28. Правило включения следующей технологии

Для каждой новой технологии заполнять карточку: пользовательская задача → первичный источник → зрелая библиотека/служба → точные версии → capabilities и потери семантики → mouse/keyboard entry points → privacy/security → бюджеты → failure/recovery test → статус P1/P2/R/OUT.

Если хотя бы один пункт неизвестен, технология остаётся исследовательской. Это позволяет расширять амбициозный продукт без превращения дорожной карты в непроверяемый перечень обещаний.
