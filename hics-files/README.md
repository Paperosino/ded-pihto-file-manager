# HICS Files

Файловый менеджер для Linux/HICS. Ядро — Rust, интерфейс — Qt 6 / QML.

**Платформа:** Wayland-only, Hyprland 0.56.2+, оболочка
[HICS](https://github.com/Paperosino/horse-in-coat-shell) на Quickshell,
Qt 6.9, ядро Linux 6.18. Лицензия — GPL-3.0-or-later, поставка — нативный пакет.
Эталонное железо — Ryzen 5 5600 / RTX 3080 / 32 ГиБ.

Это репозиторий технического задания и **начатой реализации**. Полная спецификация ещё не реализована; работа идёт по [`docs/spec/25-roadmap.md`](docs/spec/25-roadmap.md), текущее состояние — в [`docs/IMPLEMENTATION_STATUS.md`](docs/IMPLEMENTATION_STATUS.md).

## Что здесь

| Путь | Содержимое |
|---|---|
| [`docs/spec/`](docs/spec/) | ТЗ: нормативные главы, служебные документы и реестр требований |
| [`docs/spec/README.md`](docs/spec/README.md) | **точка входа**: карта документов, порядок чтения по ролям, ключевые решения |
| [`docs/spec/REVIEW-2026-11-27.md`](docs/spec/REVIEW-2026-11-27.md) | независимое ревью комплекта и статус правок |
| [`research/facts.md`](research/facts.md) | фактологическая база: числа, замеры, ссылки (`F-01`…`F-10`) |

## С чего начать

- **Понять, что строим** → [`docs/spec/00-vision.md`](docs/spec/00-vision.md)
- **Понять, чем отличаемся** → [`docs/spec/01-competitive-analysis.md`](docs/spec/01-competitive-analysis.md) §7–§8
- **Начать проектировать** → [`docs/spec/ARCH-SKELETON.md`](docs/spec/ARCH-SKELETON.md) → [`docs/spec/04-architecture.md`](docs/spec/04-architecture.md)
- **Начать писать код** → [`docs/spec/29-engineering-guidelines.md`](docs/spec/29-engineering-guidelines.md)

## Ключевые технические ставки

1. Копирование — `reflink` → `copy_file_range` → `sendfile` → `read/write`,
   батчинг и выбор стратегии проверяются на реальных рабочих наборах, без
   обещания универсального ускорения.
2. `io_uring` для metadata/IO рассматривается по измерениям; его наличие
   само по себе не считается ускорением buffered-копирования.
3. Модель каталога — плоские snapshots в Rust; Qt-модель —
   тонкая проекция с батчированными сигналами.
4. Декодеры и распаковщики — в изолированных процессах (bwrap + seccomp +
   landlock + rlimits по классам).
5. Тема — Material 3-роли оболочки HICS; запуск приложений — через `hics-launch`;
   интеграция с оболочкой — только через стандарты и `FileManager1`, без
   встраивания в Quickshell.
6. Miller columns — обязательный штатный вид; паритет мыши и клавиатуры —
   критерий приёмки, а не пожелание.


## Начало реализации

Исходники находятся в `crates/`, QML — в `qml/Hics/Files/`.

[Теги, рейтинги и комментарии](docs/implementation/OWN_METADATA.md) можно читать в свойствах и менять через `hics-fm-cli --meta`. Для сборки нужны заголовки системной SQLite и pkg-config.

[Операции, поиск и сохранённые запросы без графической сессии](docs/implementation/HEADLESS_SEARCH.md) доступны через `hics-fm-cli`.

Для [чтения ZIP и ZIP64](docs/implementation/ARCHIVE_READER.md) в CLI используйте команды `list`, `stat` и `read` с адресом `archive://`. Для распаковки в новую папку используйте `hics-fm-cli --op extract /path/data.zip --beside`.

```sh
cargo test --workspace --locked
cargo run -p hics-fm-cli -- list /абсолютный/путь --json
cargo run -p hics-fm-app
```

Cargo требует закреплённый Rust 1.85.0, ICU ≥70 (`icu-uc` development headers), libacl ≥2.3 (`libacl` pkg-config development package), libsecret (`libsecret-1`) и GIO ≥2.66, wayland-client ≥1.20 development headers, libseccomp ≥2.5 development headers, `pkg-config` и Qt ≥6.9 development tools (`qmake6`, `moc`, `rcc`, Qt Quick/QML). Если Cargo установлен rustup и отсутствует в PATH, используйте `$HOME/.cargo/bin/cargo`.

В «Сеть и диски» прямое подключение SMB2/3 требует `/usr/bin/python3` и системный модуль `samba.samba3.libsmb_samba_internal`. Для записи дополнительно требуется [smbprotocol в том же окружении Python](docs/implementation/search-storage-acceptance.md#окружение-для-записи-smb). Доступ через GVfs остаётся отдельным вариантом. Прямой клиент SMB создаёт новые файлы и папки. Для замены и удаления обычных файлов требуется отдельное подтверждение. Удаление на сервере не использует локальную корзину. При обрыве замены проверьте папку на наличие hics-backup-… и hics-part-… до повторной попытки. Для FTP и FTPS используется suppaftp с rustls. Укажите ftps:// для AUTH TLS или выберите «Неявный TLS» для шифрования с первого байта (автоматически на порту 990). Обычный FTP передаёт данные и пароль без шифрования. Для защищённой передачи используйте FTPS, SFTP или WebDAV через HTTPS. См. [проверки FTP и SMB](docs/implementation/search-storage-acceptance.md#ftp-и-smb).


Сборка `hics-fm-qt` проверяет каталоги переводов. Нужны Python 3, `findmnt` (util-linux) и Qt 6 Linguist (`lupdate`, `lrelease`, `lconvert`). Если задан `TMPDIR`, укажите доступный для записи каталог на диске. Проверку можно выполнить отдельно командой `python3 -B scripts/check-translations.py`. После изменения TS обновите соответствующий QM командой Qt 6 `lrelease i18n/hics-files_ru.ts -qm i18n/hics-files_ru.qm` с именем нужной локали.

[Настройки миниатюр, поиск и восстановление config.toml](docs/implementation/THUMBNAIL_PREFERENCES_ACCEPTANCE.md)

Для адаптера жизненного цикла меню нужны также Qt Quick Templates 2 и private
development headers **той же версии SDK** для Core, Gui, Qml, QmlModels, Quick и
QuickTemplates2. `build.rs` получает версию и пути через pkg-config и выдаёт явную
ошибку при отсутствии заголовков. Адаптер обходит guard повторного открытия Menu
во время exit в Qt 6.12; он не читает private-поля и не подменяет layout объектов.
Это зависимость от private API Qt: сборку и GUI необходимо перепроверять при смене SDK.

Фильтр, type-ahead и поиск в отчётах используют общий `hics-fm-unicode` (ICU без Qt). Поэтому сборка ядра/CLI также требует C++ компилятор и ICU. [Формат размеров в интерфейсе](docs/implementation/DISPLAY_SIZES.md).

Для предпросмотра сборка создаёт отдельный `hics-fm-preview` рядом с приложением. `bubblewrap` используется при доступности; фактическая изоляция и ограничения описаны в [описании среза](docs/implementation/VIEWS_AND_PREVIEW.md).

Для асинхронного чтения внешнего файлового буфера и текста в имени
(Clipboard/PRIMARY) на Qt 6.12.0 и 6.12.1 используется приватный Wayland runtime v2;
системный Qt не заменяется. Обычный `cargo run` использует системный Qt и не
подтверждает доступность этого транспорта. Встраивание runtime в штатную поставку
и поддержка минимальной Qt 6.9 пока не завершены.

Перед созданием каталогов проверить дисковую ФС через `findmnt -T /var/tmp`;
`/tmp`, tmpfs и ramfs запрещены для рабочих файлов и тестов.

```sh
export TMPDIR=/var/tmp/dpfm/tmp
export CARGO_TARGET_DIR=/var/tmp/dpfm/target-base
cargo build --offline --locked -p hics-fm-app
python3 tooling/qt-wayland-runtime/build.py --work /var/tmp/dpfm/hics-qt-wayland-v2-$(pkg-config --modversion Qt6Gui) --jobs 2
python3 tooling/qt-wayland-runtime/run.py --runtime /var/tmp/dpfm/hics-qt-wayland-v2-$(pkg-config --modversion Qt6Gui)/runtime --binary "$CARGO_TARGET_DIR/debug/hics-fm-app"
```

[Контракт, зависимости и ограничения](tooling/qt-wayland-runtime/README.md).
Транспорт проходит native cut/copy сценарий. Пользовательская [вставка файлов](docs/implementation/PASTE.md)
подключена к операциям Copy/Move; полный lifecycle Cut и остальные перечисленные ограничения ещё открыты.
Общий Undo также не завершён; доступно ограниченное
[восстановление сохранённого источника](docs/implementation/RESTORE_SOURCE.md).

Альтернативный драйвер: `cmake -S . -B build -G Ninja`, затем `cmake --build build`.

[Текущий статус, проверки и незавершённые требования](docs/IMPLEMENTATION_STATUS.md).

Для настоящего Qt Wayland clipboard добавлен изолированный Weston harness; текущий транспорт использует точный Qt-owned offer через приватный runtime. Историческая несовместимость второго data_device устранена удалением второго устройства. [Воспроизведение и границы проверки](docs/implementation/NATIVE_CLIPBOARD.md). Реализация только начата; описание ТЗ выше не является перечнем уже работающих функций.

Локальные метаданные через тот же VFS backend:

```sh
cargo run --locked -p hics-fm-cli -- stat /absolute/path --json
cargo run --locked -p hics-fm-cli -- stat /absolute/symlink --json --follow --refresh
python3 scripts/test-cli-metadata.py
```

По умолчанию описывается сама ссылка; отсутствующие поля возвращаются как `null`.

В текущем интерфейсе масштаб вида меняется через меню «Вид», Ctrl+=/− и
Ctrl+колесо над списком/сеткой; Ctrl+0 возвращает уровень M. Размеры значков —
16/24/32/48/64 px. Сохранение масштаба для каждой папки пока не реализовано.

В списке и сетке можно набирать часть имени: type-ahead перемещает курсор,
сохраняя выделение и полный список. n/N остаются буквами. F3/Shift+F3 переходят между совпадениями,
Backspace редактирует префикс, Escape очищает его; после паузы 1000 мс он
сбрасывается. Большие каталоги и native IME пока не прошли полную приёмку.

Выделение в виде: Ctrl+Space переключает текущий объект, Shift+Space строит
диапазон, Ctrl+Shift+Space снимает выделение, Ctrl+Shift+A инвертирует только
видимые объекты. Инверсия также доступна в меню «Выделение» и контекстном меню.

PageUp/PageDown перемещают курсор на страницу, Shift расширяет выделение.
Backspace при пустом префиксе type-ahead переходит к родительской папке;
в адресной строке и при наборе префикса он остаётся редактированием текста.

Ctrl+C / Ctrl+Insert, кнопка «Копировать» и контекстное меню экспортируют
выбранные файлы в системный буфер (URI-list + GNOME/KDE formats + text).
Вставка пока не подключена; [форматы, ограничения и проверки](docs/implementation/FILE_CLIPBOARD.md).

F6/Shift+F6 переключают фокус между видом и адресной строкой, Ctrl+L выделяет
весь путь. Escape или кнопка отмены возвращают текущий путь и фокус в вид.
Enter с принятым адресом начинает переход; ошибка формата оставляет фокус в поле.

Тема читает все 74 базовые роли из `$XDG_STATE_HOME/hics/scheme.json`
(по умолчанию `~/.local/state/hics/scheme.json`) и обновляется без перезапуска.
При превью темы в настройках HICS используется сохранённая палитра.
High contrast и прозрачные слои оболочки пока не воспроизводятся полностью.

При исчезновении файла палитры применяются встроенные цвета HICS; повторное
создание файла или его каталога обнаруживается автоматически.

Папку можно создать кнопкой на панели, через контекстное меню или
Ctrl+Shift+N / F7. Введите имя в строке создания и нажмите Enter либо ✓;
Escape или × отменяет черновик. После успеха новая папка выделяется.
Пустой файл создаётся кнопкой «Создать файл», через ПКМ по фону или
Ctrl+Shift+M. Имя можно изменить перед Enter/✓; Escape отменяет черновик.
Существующий объект не перезаписывается. Новый файл выделяется после создания.
Undo уже созданных папок и файлов пока не реализован.

Один выбранный объект можно переименовать через F2, панель или контекстное
меню. У файла по умолчанию выделяется имя без последнего расширения.
Enter применяет имя, Escape отменяет ввод; конфликт не перезаписывает цель.
Пакетное переименование и undo пока не реализованы.

Создание папок/пустых файлов и одиночное переименование записываются в `$XDG_STATE_HOME/hics-fm/undo.jsonl` через `hics-fm-ops`: [формат, границы и ограничения](docs/implementation/JOURNAL.md). Незавершённый/повреждённый журнал блокирует новые изменения. Для просмотра незавершённых записей доступна команда `hics-fm-cli journal /абсолютный/путь/undo.jsonl --json`; явное подтверждение одной записи — `--ack-reviewed ULID`. Подтверждение сохраняет историю, не меняет пользовательские файлы и не означает успех операции. Кнопка «Журнал операций» открывает просмотр и подтверждение выбранной незавершённой записи, а также сохранённые предупреждения завершённых копий. CLI возвращает их в отдельном поле `warnings`. Undo и ротация ещё не реализованы.

Одиночное копирование regular-file подключено к журналируемому OperationEngine: [атомарная публикация, transfer paths и текущие ограничения](docs/implementation/COPY.md). Команда «Копировать в…» на панели/в контекстном меню выполняет копирование файлов, папок и символических ссылок с выбором/созданием каталога, политикой «Сохранять оба» при совпадении имён, проверкой доступного места, явным подтверждением предупреждений, отменой и отчётом; [границы и проверки UI](docs/implementation/COPY_UI.md). Жёсткие связи внутри дерева сохраняются; отдельно выделенные группы и специальные файлы пока отклоняются. Частичные результаты сохраняются и явно отмечаются в отчёте. Подробный живой прогресс дерева, grouped Undo/resume и Clipboard Paste пока не подключены.

Особые имена показаны без реальных переводов строки и bidi overrides; обратимое переименование и просмотр bytes: [формат и ограничения](docs/implementation/NAMES.md).

F5, создание/переименование и завершённое копирование в открытый каталог используют [согласование снимков без сброса выбора/прокрутки](docs/implementation/REFRESH.md). Внешние изменения открытого локального каталога отслеживает [inotify observer](docs/implementation/WATCHER.md); при потере подписки/ресурсных ошибках работает [адаптивный polling](docs/implementation/POLLING.md). Рекурсия и сетевые политики ещё не реализованы.

Переименование [проверяет captured source identity](docs/implementation/RENAME_PRECONDITIONS.md) перед Begin и повторно через pinned descriptor в backend. Это предварительные проверки; атомарный запрет overwrite назначения не является атомарным compare-by-inode источника.

«Копировать в…» [фиксирует URI и идентичность выделенных источников](docs/implementation/COPY_SOURCE_SNAPSHOT.md) при открытии диалога; несовпадение с сохранённой идентичностью при preflight отклоняет элемент.

Прогресс текущего файла и его границы: [COPY_PROGRESS.md](docs/implementation/COPY_PROGRESS.md).

Кооперативная пауза текущего копирования и её ограничения: [COPY_PAUSE.md](docs/implementation/COPY_PAUSE.md).

Отчёт последнего копирования после закрытия диалога и явный JSON export: [COPY_REPORTS.md](docs/implementation/COPY_REPORTS.md).

## Локальная приёмка

Из каталога `hics-files` выполните `just check` (проверено с just 1.59).
Команда использует общий с CI сценарий `scripts/workspace-acceptance.sh` и
прогон псевдолокали. Нужны зависимости сборки, подготовленный офлайн-кэш
Cargo, утилиты Qt в PATH, Weston и дисковый TMPDIR. Привилегии, perf и
bpftrace в локальный минимум не входят. Для тестов между файловыми
системами задайте `HICS_FM_TEST_SECOND_FS` на другом дисковом томе.
Папка сборки задаётся через `CARGO_TARGET_DIR`, по умолчанию это target.

- `just quick` запускает проверки перед коммитом. Сам хук можно подключить
  из корня репозитория через `git config --local core.hooksPath hics-files/.githooks`,
  если нет своего набора хуков. CI запускает тот же файл независимо от конфигурации Git.
- `just nightly` добавляет проверку времени жизни задач к сценарию workspace.
- `just pseudo` собирает приложение и проверяет псевдолокаль отдельно.
- `just network` запускает специализированные сетевые стенды. Проверьте
  готовность тестового хоста по скриптам из network-acceptance.yml.
- `just performance` требует выделенного хоста и пути HICS_PERF_BASELINE.
  Отчёт записывается в TMPDIR/t7.json.

CMake генерирует compile_commands.json для своих нативных целей в каталоге
сборки. Сборка CXX-Qt через Cargo остаётся отдельной.
[Переход на обновлённый API VFS](docs/implementation/VFS_MIGRATION.md).

Перед выпуском обязателен [ручной протокол Orca](docs/qa/ORCA.md).

### Изолированные проверки

Для проверки нативной установки после сборки выполните
`bash scripts/test-standalone.sh /путь/к/weston/usr`. Нужны Ninja,
зависимости FUSE и MTP, пользовательские пространства имён Linux и Weston
с headless backend. Сценарий использует частный DESTDIR, проверяет режим
пяти исполняемых файлов, отказ GUI при UID 0 внутри user namespace и запуск
обычным пользователем без X11, оболочки и шины сеанса. Профиль рабочего
стола при этом не меняется. Ограничение UID относится к hics-fm-app.
Диагностический hics-fm-cli остаётся доступен в том числе в тестовой ВМ.

`just palette-benchmark` отдельно выполняет пять измерений палитры на 500
командах. Обычная приёмка проверяет действия и фокус без порога времени.
Задания CI с меткой hics-performance требуют установки как Qt и инструментов
сборки, так и зависимостей scripts/test-net-budget.sh для сетевого измерения.
Локальный прогон не подтверждает доступность этого узла CI.

Проверка TEST-006 требует непустое пояснение в каждом вызове `assert!`
в тестовых Rust-файлах. Укажите инвариант и вход, выведите неожиданное
значение. Для прямого сравнения предпочтительны `assert_eq!` и `assert_ne!`.
Отсутствие записи проверяйте через `hics_fm_test_fs::assert_absent!`.
В отличие от `try_exists()`, эта проверка замечает и битую ссылку.
Ошибки доступа и ввода-вывода не подтверждают отсутствие файла.
Смысл пояснений проверяется при ревью.
При сбое Cargo журнал содержит выдержки из первых 12 блоков отказа и конец вывода.
