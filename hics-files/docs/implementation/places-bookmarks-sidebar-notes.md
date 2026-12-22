# Places/bookmarks vertical slice

This is an implementation note, not a status promotion or GUI acceptance report.

## Contract and scope

- REQ-SRC-001: read `$XDG_CONFIG_HOME/user-dirs.dirs`, use `XDG_*_DIR` rather than translated folder guesses.
- REQ-SRC-002: absent user-dirs configuration uses HOME/default English suffixes without writing the file.
- REQ-SRC-003: never create XDG directories implicitly.
- REQ-SRC-004: observe external replacement of user-dirs and locale without restarting.
- REQ-SRC-005: configured directory basenames are displayed when user-dirs.locale exists; absence uses the English role name. This is the existing xdg-user-dirs path parser, not shell execution or `xdg-user-dir` subprocesses. Full locale-specific default-name generation remains outside this slice.
- REQ-SRC-040: store bookmarks in `$XDG_CONFIG_HOME/hics-fm/bookmarks.toml`, version 1 readable TOML.
- REQ-SRC-041: preserve URI, label, optional icon, order and stable identity. New ids use the existing OS-random ULID generator `OpId::new()` (it creates only an identity, no journal operation).
- REQ-SRC-042: internal bookmark drag/drop and Alt+Up/Down/context actions dispatch immediate atomic writes. Actual pointer DnD still needs runtime evidence.
- REQ-SRC-043: missing local/unsupported-backend targets remain stored, visible and marked unavailable.

Mouse or keys → PlacesSidebar / BookmarkEditor → application-owned PlacesModel → serialized blocking worker → latest TOML read under nonblocking advisory lock → atomic publish → weak Qt callback → stable-id ListModel reconciliation. Navigation emits the existing root command to the current active FileView (including split/columns). The sidebar never opens an external application.

Storage reuses `preferences::write_atomic`, `view_store::read_bounded`, existing byte-safe Uri/parser policy and the existing ancestor-aware inotify observer. Configuration writes preserve unknown fields and comments via toml_edit, reject malformed/unsupported versions without overwriting them, and limit input to 1 MiB/500 bookmarks, URI 16 KiB, label 256 bytes. Application locks serialize cooperating instances; unrelated editors do not obey that lock. All reads, parsing, availability checks, locks and writes run on blocking workers. A busy model admits no second mutation; watcher bursts set one dirty bit and reread after completion. QObject destruction cancels observation/publication; queued callbacks have weak ownership. Already-dispatched bounded blocking operations may finish after UI destruction.

Three ancestor-aware observations watch user-dirs.dirs, user-dirs.locale and bookmarks.toml. Registration precedes an unconditional fresh read, including re-registration after atomic replacement. No polling timer runs in the product. The sidebar's Refresh action also rechecks directory availability; unrelated removal/recreation of bookmark target paths is not itself watched.

## UI

Pattern selected before implementation: [Material 3 navigation drawer](https://m3.material.io/components/navigation-drawer/overview), standard in a wide window and modal below 700 px; selected destination, explicit keyboard focus, separate groups and search. Reference read: HICS `shell/components/filedialog/Sidebar.qml`; existing HicsMenu/ToolbarButton/Theme/Motion supply controls and palette. Default width is 224 px (inside the specified 160–320 range). M04 controls drawer motion; reduced motion reaches final state immediately. F9 and toolbar toggle the sidebar/drawer; F6 includes the wide sidebar. Ctrl+D adds the active pane directory; F2 renames, Delete removes only a bookmark, Alt+Up/Down reorders. Mouse alternatives are the add button and context menu. Missing destinations expose an error rather than pretending navigation succeeded.

Stable-id reconciliation updates and moves rows without ListModel.clear/reset and retains current selection/contentY. Search filters locally. An open editor keeps its draft during outside updates; its save uses the latest document and stable bookmark id. Unknown icon names are retained as data and are never rendered as font ligatures.

## Root-owned integration

1. lib.rs: `mod bookmarks; mod places;`.
2. build.rs: add `src/places.rs` to the QML module's Rust bridge files.
3. qml/ui.qrc and qmldir: add PlacesSidebar.qml and BookmarkEditor.qml.
4. application.cpp: include smoke_places.inc in the early independent-probe section of SmokeProbe::check; include HICS_FM_SMOKE_PLACES in long_flow. The existing directory discovery tracks the new include.
5. Merge exact translation inputs from places-bookmarks-translations.json and regenerate the existing QM catalogs.

No application-global model/lifecycle binding is needed: the QML root owns one PlacesModel, both width presentations share it, QObject Drop cancels its observer.

## Verification and boundaries

Authored pure storage tests cover CRUD/order/reload, stable generated ids, unknown fields/comments, malformed version refusing overwrite, invalid local URI and label rejection, and non-UTF-8 unavailable path preservation. XDG tests cover byte-safe configured paths and English defaults. These tests require root's authorized Cargo pass, with TMPDIR on verified disk.

The dedicated `scripts/places-bookmarks-smoke.py` requires a fresh `/var/tmp/dpfm` output and disk-backed binary. It drives actual root controls in two fresh processes and independently inspects TOML/files, snapshots and PNGs. It supports en/ru, narrow and reduced motion. Offscreen Qt input is controlled synthetic input, not physical Wayland evidence. Review each PNG using view_image after functional fixes. No runtime or visual PASS is claimed by this implementation note.

Still partial: spec 15's UDisks, Trash/Recent destinations, tags, smart folders, new-tab/new-window modifiers, folder-source DnD, group hiding and target-path watchers are absent. No placeholders advertise them. Spec 12's adjustable/persisted sidebar width, collapsed/group persistence remain open. Spec 15 §5.2 asks for VFS canonicalize, but the existing VFS has no such API: this slice uses canonical local URI encoding/trailing-slash normalization and does not resolve symlink aliases. These omissions must remain explicit in requirement statuses.


## Importing bookmarks (SRC-044/045)

The download button in Places imports GTK 3 bookmarks followed by top-level
KDE XBEL bookmarks. It uses XDG_CONFIG_HOME/gtk-3.0/bookmarks and
XDG_DATA_HOME/user-places.xbel, with the usual home-directory defaults.
Existing destinations win, then the first imported occurrence wins.
Local file URI matching preserves non-UTF-8 bytes and ignores trailing slashes.
Matching does not resolve symlinks. Unsupported virtual entries and remote
addresses with credentials, query strings or fragments are skipped.
Remote locations remain subject to the sidebar's existing availability rules.

The sidebar reports added, duplicate and skipped counts. Each input is limited
to 1 MiB, total candidates to 4096 and the final store to 500 bookmarks.
A malformed XBEL or invalid GTK encoding stops the whole import before publication.
The source documents are never edited. Import uses the same exclusive lock,
version check and atomic TOML replacement as manual edits. No new parser
version is bundled. quick-xml 0.37.5 is already used by search and storage.

Run scripts/places-bookmarks-smoke.py --import-places with --binary and
--output. The three fresh processes exercise pointer import, Space to repeat,
then a malformed KDE file alongside a new GTK entry. The script compares
the source documents, retained custom TOML fields, labels and raw URIs.

## Секции панели и восстановление

Обе версии панели используют одну PlacesModel. Поиск временно раскрывает совпадения. Очистка фильтра восстанавливает сворачивание. Закреплённое системное место сохраняет исходный идентификатор и один раз показывается среди закладок в порядке bookmarkIndex. Строки секций и команда недавних не принимают файловые действия.

В панели стрелка влево возвращает к заголовку и сворачивает его, вправо раскрывает. В зеркальной раскладке направления меняются местами. Enter и пробел переключают секцию, Home и End выбирают края списка. Из фильтра вниз переводит фокус к результату.

В XDG_CONFIG_HOME/hics-fm/places-sections хранятся два байта. Первый равен 1, второй содержит биты скрытых групп (1 расположения, 2 закладки, 4 недавние). Бит 8 означает раскрытые теги. Так старые настройки не запускают чтение метаданных без действия пользователя. Чтение ограничено тремя байтами для обнаружения хвоста. Отсутствие файла означает раскрытые секции. Незнакомая версия, ссылка или нештатный тип файла дают отдельную ошибку. Изменение выполняется в рабочем потоке под общей блокировкой с закладками, затем публикуется атомарно. Независимые процессы считывают актуальную маску перед изменением. Синхронизация уже открытых окон разных процессов в реальном времени не проверялась.

Команда --places --json получает профиль явно без создания графической сессии. Она выдаёт полную модель, включая скрытые пользовательским фильтром строки, без служебных заголовков. Проверки находятся в scripts/places-bookmarks-smoke.py и smoke_places.inc.

## Теги папки

Раскройте «Теги папки» в «Местах», затем метку. Число рядом с ней показывает количество найденных записей текущей папки. Щелчок или Enter на результате выбирает объект в активном представлении через проверку URI и идентичности. В узком окне панель при этом закрывается. Фильтр мест ищет по названиям загруженных меток. Кнопка обновления повторно читает метаданные.

Рабочий поток читает user.xdg.tags у обычных файлов и каталогов, не обходит дочерние папки и пропускает симлинки. Группировка использует существующую нормализацию имён, цвета — tags.toml. Поддержаны скрытые файлы при включённом показе. Смена папки и закрытие секции отменяют предыдущий запрос, обработчик GUI отклоняет опоздавшие результаты. Одновременно выполняется один обход. Прерывание проверяется между записями и не останавливает уже начатый системный вызов.

Защита нагрузки ограничивает просмотр 10 000 записями, 1024 объектами с метками, 128 группами и 2048 связями. Для закодированных данных идентичности и имён выделен бюджет 1 МиБ. При исчерпании бюджета или пропуске ошибок чтения панель предупреждает о неполноте. Она не включает записи только из локальной базы без xattr, не заменяет глобальный поиск и не выполняет запросы к удалённым URI. Смонтированные ресурсы по локальным путям зависят от файловой системы.
