# Источники, границы и журнал исследования

Дата доступа: **27 ноября 2026 года**. Использовались официальная документация, стандарты, исходники и материалы авторов проектов. Поисковые результаты вторичных обзоров не используются как основание архитектурных требований.

[Навигация](README.md) · [ТЗ](SPECIFICATION.md) · [Дизайн](HICS_DESIGN.md) · [Атлас](TECHNOLOGY_ATLAS.md)

## 1. Продуктовые референсы

| ID | Первичный источник | Для чего использован |
|---|---|---|
| S01 | [Dolphin Handbook](https://docs.kde.org/stable_kf6/en/dolphin/dolphin/index.html) | Структура руководства и область возможностей |
| S02 | [Dolphin View](https://docs.kde.org/stable_kf6/en/dolphin/dolphin/dolphin-view.html) | Представления, split, поля и выделение |
| S03 | [Dolphin Commands](https://docs.kde.org/stable_kf6/en/dolphin/dolphin/command-reference.html) | Операции, вкладки, filter/search, admin prerequisites |
| S04 | [Dolphin Configuration](https://docs.kde.org/stable_kf6/en/dolphin/dolphin/configuring-dolphin.html) | Настройки и границы кастомизации |
| S05 | [Dolphin Panels](https://docs.kde.org/stable_kf6/en/dolphin/dolphin/panels.html) | Панели и terminal integration |
| S06 | [GNOME Files](https://apps.gnome.org/Nautilus/) | Текущая официальная карточка приложения |
| S07 | [GNOME Files help](https://help.gnome.org/users/gnome-help/stable/files.html.en) | Карта пользовательских задач |
| S08 | [Nautilus source](https://github.com/GNOME/nautilus) | README и зависимости, не runtime testing |
| S09 | [Apple: организация файлов](https://support.apple.com/guide/mac-help/organize-your-files-in-the-finder-mchle9f0a1b2/mac) | Представления, preview, tags, Smart Folders |
| S10 | [Apple: виды папок](https://support.apple.com/en-kw/guide/mac-help/mchldaafb302/mac) | Колонки и галерея |
| S11 | [Apple: теги](https://support.apple.com/en-ie/guide/mac-help/mchlp15236/27/mac/27) | Работа с тегами |
| S12 | [Apple: переименование](https://support.apple.com/en-ca/guide/mac-help/-mchlp1144/mac) | Batch rename |
| S13 | [Apple Quick Look](https://developer.apple.com/documentation/quicklook/) | Платформенная модель preview |
| S14 | [GNOME Sushi](https://github.com/GNOME/sushi/blob/main/README.md) | Отдельный preview service и interface |
| S15 | [Midnight Commander](https://github.com/MidnightCommander/mc/blob/master/doc/README) | Ортодоксальный workflow и VFS |
| S16 | [ranger](https://github.com/ranger/ranger) | Иерархические колонки и preview |
| S17 | [Yazi](https://yazi-rs.github.io/) | Наличие современного async TUI направления; не доказательство benchmark |
| S18 | [Directory Opus flat view](https://www.gpsoft.com.au/help/opus12/Documents/Flat_View.htm) | Рекурсивное представление; руководство версии 12 |
| S19 | [Directory Opus collections](https://www.gpsoft.com.au/help/opus10/Documents/File_Collections.htm) | Ссылочная подборка; историческое руководство версии 10 |
| S20 | [Dolphin service menus](https://develop.kde.org/docs/apps/dolphin/service-menus/) | Декларативные действия, не binary ABI compatibility |
| S21 | [Dolphin plugins](https://apps.kde.org/is/dolphin_plugins/) | Внешние VCS-интеграции |

Старые руководства Opus применены как свидетельство существования концепций, а не обещание состояния последней версии. URL Apple с номером версии относится к конкретной редакции справки. Stable/trunk документация Dolphin может обновляться независимо от пакетов дистрибутива.

## 2. Backend и системные механизмы

| ID | Первичный источник | Область |
|---|---|---|
| S22 | [KIO overview](https://api.kde.org/kio-index.html) | Модули и зависимости |
| S23 | [KIO CopyJob](https://api.kde.org/kio-copyjob.html) | Составные операции и сигналы |
| S24 | [GIO GFile](https://docs.gtk.org/gio/iface.File.html) | Контракт операций и ограничения recursion |
| S25 | [GIO async copy](https://docs.gtk.org/gio/method.File.copy_async.html) | Callback/main context |
| S26 | [GIO overview](https://docs.gtk.org/gio/overview.html) | Async и VFS |
| S27 | [GVfs architecture](https://wiki.gnome.org/Projects/gvfs/doc) | Процессы и взаимодействие; архив wiki |
| S28 | [GFileMonitor](https://docs.gtk.org/gio/class.FileMonitor.html) | Изменения файлов |
| S29 | [Linux inotify](https://man7.org/linux/man-pages/man7/inotify.7.html) | Overflow и границы наблюдения |
| S30 | [Linux copy_file_range](https://man7.org/linux/man-pages/man2/copy_file_range.2.html) | Short copies и kernel-assisted I/O |
| S31 | [UDisks2](https://storaged.org/doc/udisks2-api/latest/) | Устройства, тома, D-Bus |
| S32 | [Baloo](https://docs.kde.org/stable_kf6/en/plasma-desktop/kcontrol/baloo/) | Индексирование KDE |
| S33 | [libarchive source](https://github.com/libarchive/libarchive) | Готовая архивная библиотека |
| S34 | [libarchive project manual](https://github.com/libarchive/libarchive/wiki/) | Streaming API и форматы |
| S35 | [rclone mount](https://rclone.org/commands/rclone_mount/) | FUSE/VFS cache |
| S36 | [rclone remote control](https://rclone.org/rc/) | Управление через API |
| S37 | [Syncthing synchronization](https://docs.syncthing.net/users/syncing) | Отдельная модель sync/conflicts |
| S38 | [Btrfs send](https://btrfs.readthedocs.io/en/latest/btrfs-send.html) | Snapshots и replication |
| S39 | [Windows Cloud Files API](https://learn.microsoft.com/en-us/windows/win32/cfapi/cloud-files-api-portal) | Платформенный аналог placeholders |
| S40 | [Apple File Provider](https://developer.apple.com/documentation/fileprovider) | Платформенный provider lifecycle |

Низкоуровневые optimizations в атласе классифицированы как кандидаты, а не реализованный стек. Перед использованием io_uring, clone/hole syscalls и descriptor-relative security paths необходим отдельный ADR с документацией конкретной целевой версии. Исследование не фиксирует неподтверждённый набор таких syscalls в KIO/GIO.

## 3. Совместимость, доступность и безопасность

| ID | Первичный источник | Область |
|---|---|---|
| S41 | [Trash 1.0](https://specifications.freedesktop.org/trash/1.0/) | Совместимость корзины |
| S42 | [Thumbnail standard](https://specifications.freedesktop.org/thumbnail/latest/) | Хранение и инвалидация миниатюр |
| S43 | [FileManager1](https://wiki.freedesktop.org/www/Specifications/file-manager-interface/) | ShowFolders/ShowItems/ShowItemProperties |
| S44 | [XDG FileChooser portal](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.FileChooser.html) | Контракт file chooser и sandbox access |
| S45 | [Secret Service](https://specifications.freedesktop.org/secret-service/latest/) | Хранение секретов, текущая опубликованная спецификация |
| S46 | [Desktop Entry](https://specifications.freedesktop.org/desktop-entry/latest/) | Запуск приложений и метаданные |
| S47 | [MIME Applications](https://specifications.freedesktop.org/mime-apps/latest/) | Ассоциации приложений |
| S48 | [Shared MIME-info](https://specifications.freedesktop.org/shared-mime-info/latest/) | Определение типов |
| S49 | [XDG Base Directory](https://specifications.freedesktop.org/basedir/latest/) | Разделение config/data/state/cache/runtime |
| S50 | [XDND](https://www.freedesktop.org/specifications/xdnd/) | X11 drag-and-drop |
| S51 | [XDS](https://www.freedesktop.org/specifications/xds/) | X11 direct save |
| S52 | [Qt Quick accessibility](https://doc.qt.io/qt-6/accessible-qtquick.html) | Семантическая доступность |
| S53 | [Flatpak permissions](https://docs.flatpak.org/en/latest/sandbox-permissions.html) | Границы application sandbox |

Qt URL указывает на живую документацию Qt 6, которая может описывать API новее 6.9. Проверять `since` каждого метода и feature test в сборке. Нельзя повысить минимальную версию приложения незаметно из-за копирования современного примера.

Дополнительные первичные материалы для исторических ветвей атласа:

| ID | Источник | Область |
|---|---|---|
| S54 | [Total Commander plugins](https://www.ghisler.com/plugins.htm) | Типы расширений и каталоги носителей |
| S55 | [Haiku queries](https://i18n.haiku-os.org/userguide/data/export/docs/userguide/en/queries.html) | Атрибуты и query builder |
| S56 | [Windows Shell Namespace](https://learn.microsoft.com/en-us/windows/win32/shell/namespace-intro) | Виртуальная иерархия |
| S57 | [Android SAF](https://developer.android.com/guide/topics/providers/document-provider) | Document providers и capabilities |

## 4. Доступность источников и ограничения

Часть страниц freedesktop перемещена с `*-spec/latest` на короткие canonical URLs; в таблицах приведены найденные canonical URLs. FileManager1 присутствует в поисковом индексе официального wiki, но прямое открытие во время исследования вернуло 404. Его точную XML-сигнатуру и актуальное размещение необходимо перепроверить по upstream XML до реализации; существующий HICS код подтверждает только используемый вызов ShowItems, не весь контракт.

Основная страница организации Finder вернулась в поиске с содержимым, но повторное прямое открытие получило HTTP 429. Она используется вместе с доступными официальными страницами, а не как единственное подтверждение. Это ограничение получения материала, не вывод о недоступности функции Finder.

Не скачивались и не запускались актуальные бинарники Dolphin/Nautilus/Finder, не исследовался каждый git commit их истории. Доступ к macOS-стенду не подтверждён. Никаких сравнительных цифр скорости, памяти и стабильности референсов не заявлено.

Документы содержат проектные рекомендации, выходящие за содержание источников. Например, выбор KIO первым кандидатом — инженерный вывод из задач и стека HICS; источники не утверждают, что KIO объективно лучше любой альтернативы для этого проекта.

## 5. Исследованное состояние локального проекта

Рабочее дерево в начале задачи чистое. Проверены корневые AGENTS.md, CMakeLists.txt, INSTALL.md, `native/desktop/integration.cpp`, README экспериментального portal runtime, перечисленные в дизайн-документе QML/C++ файлы.

Факты:

- CMake project называется hics, минимальный CMake 3.27 и Qt 6.9; native build закреплён на Hyprland 0.56.2.
- Файловый менеджер сейчас внешний: integration.cpp определяет default `inode/directory` через GIO; раскрытие файла вызывает FileManager1 ShowItems с fallback открытия родителя.
- INSTALL.md оставляет выбор файлового менеджера и архиватора пользователю; автоматическая установка всех альтернатив не требуется.
- HICS использует частный runtime, поэтому новое независимое приложение не должно случайно использовать shell ABI/Qt environment при запуске внешних программ.
- Каталог отдельного проекта `ded-pihto-file-manager` при осмотре пуст. На момент исследования название ещё не было закреплено; позднее пользователь утвердил «Дед Пихто File Manager». Готовой кодовой базы при осмотре не было.
- StyledWindow — PanelWindow, а не обычное окно приложения. Это важная граница переиспользования.
- Motion wrappers неоднородны по локальной обработке reducedMotion. Нельзя заявить полное покрытие по одному компоненту.

В рамках задачи создаётся только документация. Зависимости, defaults, установщик, версия пакета, нативные плагины, AGENTS.md и код существующей оболочки не изменяются.

## 6. Проверка полноты требований

| Запрос пользователя | Где раскрыт |
|---|---|
| Функциональность уровня Dolphin | ТЗ §§2–20 и матрица отличий |
| Простота без чрезмерной кастомизации | ТЗ §§1,4,21 |
| Finder без излишних ограничений | ТЗ §§2,6,7,13–15 |
| Всё доступно мышью | PR-01, INPUT-01…03, таблица команд, DoD |
| Полное клавиатурное управление | ТЗ §7, §26, матрица UI tests |
| Исследование внешнего вида HICS | HICS_DESIGN целиком с путями исходников |
| Исследование анимаций | HICS_DESIGN §§8–14 и motion QA |
| Технологическая полнота | TECHNOLOGY_ATLAS §§2–28 |
| Огромное ТЗ для разработки | Требования, IDs, states, faults, gates, spikes |
| Отдельное приложение сейчас, зависимость позднее | README, ТЗ §§1,20,29–30 |

## 7. Что требуется проверить далее

ТЗ готово как исследовательская база и проект требований. Для статуса замороженной спецификации реализации нужно закрыть семь решений из ТЗ §31 и восемь прототипов из атласа §25. Эти проверки не проведены в этой задаче и не маскируются под выполненную реализацию.

План следующего прохода по референсам: поставить зафиксированные версии в disposable VM, записать одинаковые задачи на одной ФС и сети, собрать screenshots и interaction notes, сверить матрицу мыши/клавиатуры, проверить optional packages, измерить конкретные операции без переноса результатов с другой машины. Для Finder нужен отдельный легальный macOS-стенд; Linux-имитация не заменяет его.


## 8. Углубление дизайн-части, редакция 0.2

Добавлены отдельные нормативные требования и acceptance plan. Их источники E01…E45/W01…W13 перечислены в [HICS_DESIGN_EVIDENCE.md](HICS_DESIGN_EVIDENCE.md); точный срез локальных исходников — в [JSON manifest](HICS_DESIGN_SOURCE_MANIFEST.json). Этот реестр дополняет S01…S57 и не изменяет их номера.

Выполнено: чтение исходников и внешних первичных документов, формализация требований, проверка внутренних ссылок/ID/манифеста. Не выполнено: запуск нового UI, screenshot/input/Orca/motion/performance acceptance. Все runtime-проверки имеют NOT RUN.
