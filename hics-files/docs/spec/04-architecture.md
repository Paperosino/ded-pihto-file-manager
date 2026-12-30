# 04. Архитектура системы

> Часть ТЗ «HICS Files». См. [README](README.md).
> Область: структура кода, границы слоёв, модель потоков, жизненный цикл.
> Зависит от: [00](00-vision.md), [ARCH-SKELETON](ARCH-SKELETON.md).
> Влияет на: [05](05-async-runtime.md), [06](06-vfs.md), [07](07-file-operations.md), [11](11-ui-architecture.md), [24](24-api-for-hics.md).

## 1. Назначение и границы

Документ фиксирует **скелет**, внутри которого пишется весь остальной код:
какие крейты существуют, что им разрешено знать друг о друге, как устроены
потоки, как протекают данные от ядра ФС до экрана, как живёт приложение от
запуска до выхода.

Документ **не** описывает: детали VFS (→ [06](06-vfs.md)), алгоритмы операций
(→ [07](07-file-operations.md)), устройство QML-делегатов (→ [11](11-ui-architecture.md)),
политику планировщика (→ [05](05-async-runtime.md)).

## 2. Термины

| Термин | Значение |
|---|---|
| **Крейт** | Cargo-пакет workspace. |
| **Слой** | Группа крейтов с одинаковыми правилами зависимостей. |
| **Порт** | Трейт, объявленный во внутреннем слое и реализуемый внешним (порты и адаптеры). |
| **Адаптер** | Реализация порта: конкретный бэкенд, конкретный индекс, конкретная тема. |
| **Реестр** | Динамическая таблица «имя → фабрика» (бэкенды, генераторы миниатюр, действия, провайдеры поиска). |
| **Сессия** | Состояние одного запущенного процесса: окна, вкладки, операции, кэши. |
| **Хэндл** | Непрозрачный идентификатор ресурса ядра, которым владеет UI (`FolderHandle`, `JobHandle`). |

## 3. Модель

### 3.1. Слои

Четыре слоя, зависимости строго вниз, без циклов.

```mermaid
graph TD
  subgraph L4[L4 · Приложение]
    APP[hics-fm-app]
    CLI[hics-fm-cli]
    QML[qml/Hics/Files]
  end
  subgraph L3[L3 · Мост и оболочка]
    QT[hics-fm-qt]
  end
  subgraph L2[L2 · Сервисы]
    OPS[hics-fm-ops]
    META[hics-fm-meta]
    INDEX[hics-fm-index]
    TRASH[hics-fm-trash]
    CFG[hics-fm-config]
  end
  subgraph L1[L1 · VFS]
    VFS[hics-fm-vfs]
    BL[backend-local]
    BG[backend-gvfs]
    BA[backend-archive]
    BS[backend-search]
  end
  subgraph L0[L0 · Домен]
    CORE[hics-fm-core]
  end

  APP --> QT
  APP --> CFG
  CLI --> OPS
  CLI --> VFS
  QML -.->|только через| QT
  QT --> OPS
  QT --> META
  QT --> INDEX
  QT --> CFG
  OPS --> VFS
  OPS --> TRASH
  OPS --> CFG
  META --> VFS
  META --> CFG
  INDEX --> VFS
  INDEX --> CFG
  TRASH --> VFS
  VFS --> CORE
  BL --> VFS
  BG --> VFS
  BA --> VFS
  BS --> VFS
  CFG --> CORE
```

### 3.2. Правила зависимостей (MUST)

| # | Правило | Проверка |
|---|---|---|
| D1 | `hics-fm-core` не зависит ни от чего, кроме `std`, `thiserror`, `serde`, `smallvec` (для `EntryName`). `smol_str` **не используется**: он UTF-8-only. | `cargo tree -p hics-fm-core` в CI |
| D2 | Ни один крейт L1–L3 не зависит от `hics-fm-qt`, `hics-fm-app`, `qt_core`, `cxx_qt`. | `cargo deny` + кастомная проверка |
| D3 | `hics-fm-vfs` не знает про UI, undo, прогресс-диалоги. | ревью API |
| D4 | `hics-fm-ops` не знает про Qt и QML; прогресс отдаётся через канал. | компиляция без feature `qt` |
| D5 | Бэкенды не зависят друг от друга. | `cargo tree` |
| D6 | Циклов в графе зависимостей нет. | `cargo-deps`/`cargo machete` |
| D7 | Опциональные тяжёлые зависимости (`libheif`, `libraw`, `ffmpeg`, `unrar`, `libarchive`) включаются feature-флагами и не попадают в минимальную сборку. | сборка `--no-default-features` |

### 3.3. Крейты: назначение и публичная поверхность

| Крейт | Отвечает за | Публично (для внешних) | Ключевые типы |
|---|---|---|---|
| `hics-fm-core` | доменные типы, сортировка, natural sort, форматирование, история навигации, выделение (чистая логика) | да | `EntryId`, `Uri`, `EntryName`, `SortKey`, `NavigationStack`, `Selection` |
| `hics-fm-vfs` | трейты бэкендов, реестр, таблица монтирований, кэши атрибутов, наблюдатели | да | `VfsBackend`, `VfsCapabilities`, `DirStream`, `EntryMeta`, `Watcher` |
| `hics-fm-backend-local` | локальная ФС | нет | `LocalBackend`, `IoUringDriver`, `MountTable` |
| `hics-fm-backend-gvfs` | мост к GVfs по D-Bus | нет | `GvfsBackend` |
| `hics-fm-backend-archive` | ZIP и ZIP64, чтение через CLI | нет | `Archive`, `Address` |
| `hics-fm-backend-search` | виртуальная ФС результатов | нет | `SearchBackend` |
| `hics-fm-ops` | планировщик, задания, прогресс, undo, конфликты | да | `OperationEngine`, `Job`, `JobHandle`, `Progress`, `ConflictPolicy` |
| `hics-fm-api` | фасад хоста над VFS, операциями и поиском | да | `FileManager`, `DirSession`, `JobHandle`, `WatchHandle`, `SearchSession` |
| `hics-fm-meta` | Пользовательские xattr и SQLite-индекс, CLI. Остальные провайдеры запланированы | да | `own` |
| `hics-fm-index` | индексация и поиск | да | `Indexer`, `SearchProvider`, `SearchQuery` |
| `hics-fm-trash` | корзина по trash-spec 1.0 | да | `Trash`, `TrashInfo`, `RestorePlan` |
| `hics-fm-config` | настройки, миграции, per-folder view props | да | `Settings`, `ConfigView`, `ViewProps` |
| `hics-fm-qt` | C++/QML мост | да (QML API) | `AppController`, `FolderModel`, `PlacesModel`, `SelectionController` |
| `hics-fm-backend-kio` | опциональный мост к KIO-воркерам (совместимость с KDE) | нет | `KioBackend` |
| `hics-fm-fuse` | FUSE-мост «URI → локальный путь» для чужих приложений | да | `UriMount` |
| `hics-fm-src` | места, закладки, теги, недавние | да | `PlacesModelCore`, `TagStore` |
| `hics-fm-hics` | адаптер к HICS: схема цветов, запуск приложений, провайдер поиска, панель задач | да | `HicsTheme`, `HicsSearchProvider` |
| `hics-fm-app` | бинарь, wiring | нет | `main` |
| `hics-fm-cli` | CLI-операции | да (бинарь) | — |
| `hics-fm-thumbd` | бинарь: изолированный генератор миниатюр (sandbox) | нет | `main` |
| `hics-fm-helper` | бинарь: привилегированные операции по fd (polkit) | нет | `main` |
| `hics-fm-bench` | бинарь: бенчмарк-харнесс | нет | `main` |
| `hics-fm-storage` | подключения и тома | нет | сети и устройства |
| `hics-fm-unicode` | подготовка текста | нет | Unicode |
| `hics-fm-search` | локальный поиск и индекс | нет | поиск |
| `hics-uri-properties` | тесты F-07 вне workspace | нет | проверка URI |
| `hics-archive-fuzz` | отдельная тестовая сборка вне workspace | нет | архивные контракты в памяти |
| `hics-parser-fuzz` | отдельная тестовая сборка вне workspace | нет | проверка парсеров на корпусе |
| `hics-fm-testkit` | фейки, генераторы, харнессы F-01 поверх core, vfs и backend-local | да (dev) | `FakeVfs`, `TreeGen`, `FaultInjector` |
| `hics-fm-test-fs` | проверка отсутствия записи без разыменования ссылок | да (dev) | `assert_absent!` |

Состав крейтов и бинарей определяет [ARCH-SKELETON](ARCH-SKELETON.md) §A. CI проверяет соответствие таблицы.

### 3.4. Потоки данных

Главный путь «каталог → экран»:

```mermaid
sequenceDiagram
  participant QML as QML View
  participant FM as FolderModel (C++ shim)
  participant RC as Rust FolderController
  participant VFS as VfsBackend
  participant P as Blocking pool

  QML->>FM: setDirectory(uri)
  FM->>RC: open_dir(uri) -> FolderHandle
  RC->>VFS: list(dir, opts)
  VFS->>P: spawn_blocking(getdents64)
  P-->>VFS: batch 512 entries
  VFS-->>RC: DirStream item
  RC->>RC: decode meta, sort key, append
  RC-->>FM: queued: rowsInserted(first,last)  [батч 256]
  FM-->>QML: beginInsertRows/endInsertRows
  QML->>FM: data(index, NameRole)
  FM->>RC: row(index) -> &RowSnapshot
  RC-->>FM: леизи-строка/число
```

Правила:

- **R1.** QML видит только `QAbstractItemModel` и `QObject`-контроллеры.
- **R2.** Строки модели живут в Rust; C++-шим только транслирует индексы.
- **R3.** Данные для `data()` должны быть готовы к моменту вызова: `RowSnapshot`
  содержит уже декодированные имя, размер, тип, флаги; тяжёлое (иконка,
  миниатюра, размер папки) — лениво по отдельным ролям с плейсхолдером.
- **R4.** Никаких «дерни Rust из `data()`» — `data()` не должен пересекать границу языка, если это можно предвычислить.

### 3.5. Модель потоков (сводно)

| Поток | Владелец | Что можно | Что нельзя |
|---|---|---|---|
| Qt main | Qt | QML, модели, вызовы `Q_INVOKABLE` | любые блокирующие syscall |
| tokio worker × N | runtime | оркестрация, таймеры, каналы, сеть, D-Bus | `std::fs` напрямую |
| blocking pool × M | `tokio::task::spawn_blocking` | `getdents64`, `statx`, `openat`, `copy_file_range`, `read/write` | удержание `&mut` доменных структур без синхронизации |
| index runtime | отдельный | скан, запись Tantivy | касание UI-состояния |
| thumbnail pool | отдельный | декодирование, рендер | касание модели напрямую (только через канал) |

Подробности бюджета потоков и очередей — [05](05-async-runtime.md).

### 3.6. Жизненный цикл процесса

```mermaid
stateDiagram-v2
  [*] --> Boot
  Boot --> ConfigLoad: разбор argv, $HICS_FM_*
  ConfigLoad --> SessionRestore: чтение state
  SessionRestore --> Ready: первое окно отрисовано
  Ready --> Ready: операции/навигация
  Ready --> Draining: закрытие окна / SIGTERM
  Draining --> [*]: операции отменены или доведены до чекпоинта
```

| Фаза | Бюджет | Что происходит | Что запрещено |
|---|---|---|---|
| `Boot` | ≤ 30 мс | `argv`, env, `main`, инициализация `tracing` | чтение ФС, кроме `stat` на бинарь |
| `ConfigLoad` | ≤ 40 мс | чтение TOML, миграции, дефолты | сеть, D-Bus-синхронные вызовы |
| `SessionRestore` | ≤ 100 мс на окно, ≤ 300 мс для сессии из 5 окон ([12](12-views.md) §11) | восстановление окон/вкладок/панелей | блокирующее открытие каталогов |
| `Ready` | — | первое окно показано до завершения листинга | ждать листинг перед показом окна |
| `Draining` | ≤ 2 с | отмена заданий, чекпоинт undo-журнала, flush конфига | новые операции |

Ключевое требование: **окно показывается до того, как прочитан каталог.**
Скелетон + прогресс-индикатор в заголовке, наполнение — по мере поступления.

### 3.7. Обработка ошибок: три уровня

| Уровень | Что | Куда |
|---|---|---|
| Внутренний | `VfsError`, `OpsError` — типизированные, с контекстом | `Result`, логируется с `op_id` |
| Пользовательский | `UiError` — код, текст (i18n), действие, детали | диалог/тост/бейдж |
| Диагностический | цепочка `source()` + `backtrace` | лог-файл, диагностический отчёт |

Правило: **ни один `unwrap`/`expect`/`panic!` в путях, достижимых из
пользовательского ввода или состояния ФС.** `#![deny(clippy::unwrap_used)]`
в крейтах L1–L3, кроме тестов и `main`.

### 3.8. `unsafe` и FFI

Разрешено только:

| Место | Зачем | Изоляция |
|---|---|---|
| `backend-local` | `getdents64`, `statx`, `io_uring`, `openat2`, ioctl `FICLONE`/`FIEMAP` | модуль `sys/` с инвариантами в doc-комментариях; безопасная обёртка на выходе |
| `hics-fm-qt` | CXX-Qt/`cxx` граница | генерируется `cxx`, `unsafe` не пишется руками |
| `hics-fm-meta` (opc.) | `libheif`, `libraw`, `unrar`, `libarchive` | один модуль на библиотеку, все вызовы через RAII-обёртки |
| `hics-fm-trash` | нет нужды — только std | — |

Требования: `#![deny(unsafe_op_in_unsafe_fn)]`, `// SAFETY:` на каждом блоке,
`cargo miri` на чистом домене, `cargo geiger` в CI с порогом.

### 3.8.1. Исключение REQ-META-060 для O_PATH-симлинков

Обычные файлы и каталоги читают имена xattr через `flistxattr` по
удерживаемому дескриптору. Для симлинка, закреплённого
`O_PATH | O_NOFOLLOW`, ядро не предоставляет fd-only xattr API (`EBADF`);
допускается только descriptor-anchored `/proc/self/fd/<fd>` с удержанием
дескриптора на всю операцию. Исходный пользовательский путь не
используется как fallback; при недоступности procfs возвращается явная
ошибка. Переход к целевому объекту симлинка запрещён. Исключение
ограничено симлинками и подлежит пересмотру при появлении fd-only API.
Реализация: `backend-local/src/sys/xattr_fd.rs`; нормативное условие —
`08-metadata.md` §6.3; регрессии — матрица `REQ-META-060`.

### 3.9. Конфигурация

Формат — TOML, потому что читается глазами, поддерживает комментарии и
секции; JSON не прощает правок руками, бинарный формат мешает отладке.

Раскладка:

```
$XDG_CONFIG_HOME/hics-fm/
  config.toml            # настройки
  views.json             # per-folder view properties (часто меняется)
  bookmarks.toml         # закладки/места
  actions.toml           # пользовательские действия
  shortcuts.toml         # переопределения клавиш
$XDG_STATE_HOME/hics-fm/
  session.json           # окна/вкладки
  undo.jsonl             # журнал undo
  history.sqlite         # история навигации и поиска
$XDG_CACHE_HOME/hics-fm/
  thumbs/                # L2-кэш миниатюр
  index/                 # Tantivy
  mime.cache             # разобранный shared-mime-info
  icons.sqlite           # кэш разрешения иконок
```

Правила:

| ID | Требование | Ур. |
|---|---|---|
| REQ-CFG-001 | Конфиг MUST быть версионирован полем `version`; при несовпадении MUST выполняться миграция или сохранение старого файла рядом (`.bak`) и старт с дефолтами. | MUST |
| REQ-CFG-002 | Повреждённый конфиг MUST NOT приводить к падению: ошибка логируется, используются дефолты, пользователь уведомляется. | MUST |
| REQ-CFG-003 | Запись конфига MUST быть атомарной (temp + `rename`), MUST NOT оставлять половинчатый файл. | MUST |
| REQ-CFG-004 | `views.json` MUST NOT расти неограниченно: лимит 5 000 записей, LRU-эвикция. | MUST |
| REQ-CFG-005 | Все ключи MUST иметь документированный тип, дефолт и диапазон; неизвестные ключи MUST сохраняться при перезаписи (forward compatibility). | MUST |
| REQ-CFG-006 | Настройки MUST применяться без перезапуска, кроме явно помеченных «требует перезапуска». | SHOULD |
| REQ-CFG-007 | Ключи MUST быть плоскими (`view.default_sort`), без вложенных структур глубже 2 уровней. | MUST |

### 3.10. Логирование и диагностика

- `tracing` с полями `op_id`, `dir`, `job_id`, `dur_ms`, `err.kind`.
- Уровни: `error` — только то, что требует действий человека; `warn` —
  деградация; `info` — операции и переходы; `debug` — детали протоколов;
  `trace` — syscall-уровень (только в dev).
- `HICS_FM_LOG=debug,sqlx=warn` — фильтр `EnvFilter`.
- Ротация: файл `$XDG_STATE_HOME/hics-fm/log/hics-fm.log`, 10 МиБ × 3.
- Диагностический отчёт (`--diagnose`): версии, ядро, ФС, монтирования,
  Qt, GPU, включённые бэкенды, счётчики производительности. **Без**
  содержимого файлов и без путей пользователя за пределами `$HOME`
  (пути внутри `$HOME` — с заменой на `~`).
- Crash-handler: `std::panic::set_hook` + `backtrace` в файл; на Linux
  также `core_pattern`-независимый отчёт.

### 3.11. Реестры и плагины

Единый механизм расширения — реестры, заполняемые при старте.

```rust
pub trait Registry<T: ?Sized> {
    fn register(&self, id: &'static str, factory: Box<dyn Fn() -> Arc<T>>);
    fn get(&self, id: &str) -> Option<Arc<T>>;
    fn ids(&self) -> Vec<&'static str>;
}

pub struct Registries {
    pub backends:      Registry<dyn VfsBackend>,
    pub thumbnailers:  Registry<dyn Thumbnailer>,
    pub actions:       Registry<dyn FileAction>,
    pub search:        Registry<dyn SearchProvider>,
    pub columns:       Registry<dyn ColumnProvider>,
    pub views:         Registry<dyn ViewKind>,
}
```

Правила:

| ID | Требование | Ур. |
|---|---|---|
| REQ-API-001 | Встроенные и внешние расширения MUST регистрироваться одним механизмом; у встроенных нет привилегий. | MUST |
| REQ-API-002 | Плагин MUST объявлять `api_version`; несовместимый плагин MUST NOT загружаться, ошибка — в лог и в UI-список плагинов. | MUST |
| REQ-API-003 | Падение плагина MUST NOT ронять приложение: вызовы через `catch_unwind`, отключение после N падений. | MUST |
| REQ-API-004 | Плагины MUST NOT получать доступ к `&mut` внутренним структурам; только через публичные трейты. | MUST |
| REQ-API-005 | Внешние плагины MUST быть отдельными cdylib с явным манифестом (`plugin.toml`), подписанными/проверяемыми по политике. | SHOULD |

### 3.12. Сборка

- Rust edition 2024, MSRV 1.85 (фиксируется в `rust-toolchain.toml`).
- Workspace `resolver = "3"`, единый `Cargo.lock` в репозитории.
- Профили: `dev` (`opt-level=1`, `debug=1` для скорости итераций),
  `release` (`lto="thin"`, `codegen-units=1`, `panic="abort"` — но см. ниже),
  `release-debug` (`debug=true`, `strip=false`) для профилирования.
- `panic = "abort"` **не** используется: нужен `catch_unwind` для плагинов
  и для изоляции FFI-вызовов. Вместо этого — `panic="unwind"` и явные
  обработчики на границах.
- Qt: CMake-обёртка (`cxx-qt-build`) поверх Cargo; альтернатива —
  `corrosion`. Решение: **CMake как внешний драйвер** (даёт `qmllint`,
  `lrelease`, установку QML-модуля и упаковку в один шаг), Cargo —
  внутренний сборочный движок.
- Feature-флаги: `gvfs`, `archive`, `heif`, `raw`, `ffmpeg`, `unrar`,
  `libarchive`, `io-uring`, `fanotify`, `index`, `terminal`.

## 4. Требования

### 4.1. Структурные

| ID | Требование | Ур. |
|---|---|---|
| REQ-ARC-001 | Граф зависимостей крейтов MUST соответствовать §3.1; нарушение — ошибка сборки, а не ревью. | MUST |
| REQ-ARC-002 | Каждый крейт MUST собираться отдельно (`cargo build -p <crate>`). | MUST |
| REQ-ARC-003 | Каждый публичный крейт MUST иметь doc-тесты на примерах из документации. | MUST |
| REQ-ARC-004 | `hics-fm-core` MUST NOT содержать I/O: ни одного `std::fs`, `std::net`, `libc`. | MUST |
| REQ-ARC-005 | Крейты L2 MUST NOT зависеть от `tokio::runtime::Handle` напрямую: только через трейт `Spawner`, передаваемый при конструировании. | MUST |
| REQ-ARC-006 | Все фоновые задачи MUST быть отменяемыми и MUST завершаться при `Draining`. | MUST |

### 4.2. Поведенческие

| ID | Требование | Ур. |
|---|---|---|
| REQ-ARC-020 | Первое окно MUST быть показано до завершения первого листинга. | MUST |
| REQ-ARC-021 | Приложение MUST корректно завершаться по `SIGTERM`/`SIGINT` за ≤ 2 с, сохраняя состояние. | MUST |
| REQ-ARC-022 | Второй экземпляр MUST активировать первый через D-Bus, а не запускать новое приложение. | MUST |
| REQ-ARC-023 | Приложение MUST работать без D-Bus-сессии (с деградацией). | MUST |
| REQ-ARC-024 | Любая паника в фоновой задаче MUST логироваться и MUST NOT оставлять «висящий» прогресс в UI. | MUST |

## 5. Детали реализации

### 5.1. C++-шим модели

CXX-Qt не умеет генерировать `QAbstractItemModel`. Поэтому — тонкий
C++-класс, объявленный в `hics-fm-qt/cpp/folder_model_shim.h`, связанный
с Rust через `cxx`.

```cpp
// hics-fm-qt/cpp/folder_model_shim.h
#pragma once
#include <QAbstractItemModel>
#include <memory>

struct RustFolderModel;   // opaque, определён в Rust

class FolderModelShim final : public QAbstractItemModel {
    Q_OBJECT
public:
    explicit FolderModelShim(QObject* parent = nullptr);
    ~FolderModelShim() override;

    QModelIndex index(int row, int col, const QModelIndex& parent) const override;
    QModelIndex parent(const QModelIndex& child) const override;
    int rowCount(const QModelIndex& parent) const override;
    int columnCount(const QModelIndex& parent) const override;
    QVariant data(const QModelIndex& index, int role) const override;
    QHash<int, QByteArray> roleNames() const override;
    Qt::ItemFlags flags(const QModelIndex& index) const override;
    bool setData(const QModelIndex&, const QVariant&, int role) override;
    QMimeData* mimeData(const QModelIndexList&) const override;
    QStringList mimeTypes() const override;
    bool canDropMimeData(const QMimeData*, Qt::DropAction, int, int, const QModelIndex&) const override;
    bool dropMimeData(const QMimeData*, Qt::DropAction, int, int, const QModelIndex&) override;

    // вызывается из Rust через cxx
    void notifyRowsInserted(int first, int last);
    void notifyRowsRemoved(int first, int last);
    void notifyDataChanged(int first, int last, const QVector<int>& roles);
    void notifyReset();

private:
    std::unique_ptr<RustFolderModel> d;
};
```

В Rust модели соответствует `FolderModelCpp` с `#[cxx::bridge]`, где
методы `notify*` вызываются из главного потока через
`QMetaObject::invokeMethod(..., Qt::QueuedConnection)`.

Почему так, а не иначе:

| Альтернатива | Почему нет |
|---|---|
| `QAbstractListModel` из QML + JS-массив | нет виртуализации данных, память × 10, нет сортировки на стороне ядра |
| `qmetaobject-rs` с `QAbstractItemModel` | не поддерживает абстрактные модели; пришлось бы писать C++ всё равно |
| `QStandardItemModel` + наполнение из Rust | двойное хранение, 300+ байт на элемент, неприемлемо для 1M |
| Полностью C++-модель, Rust только как «сервис» | теряется типобезопасность и владение; сложнее тестировать |

### 5.2. Регистрация QML-типов

```rust
// hics-fm-qt/src/lib.rs
#[cxx_qt::bridge(namespace = "hics")]
mod qml {
    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml(name = "AppController")]
        type AppController = super::AppControllerRust;
    }
}

// единственная точка регистрации
pub fn register_qml_types(engine: &QQmlEngine) -> Result<()> {
    engine.register_module("Hics.Files", 1, 0);
    // qmlRegisterType для синглтонов и value-типов — в cpp/registration.cpp
    Ok(())
}
```

Правила:

| ID | Требование | Ур. |
|---|---|---|
| REQ-ARC-040 | Регистрация типов MUST быть в одном месте; никаких `qmlRegisterType` в случайных модулях. | MUST |
| REQ-ARC-041 | Все типы, видимые в QML, MUST иметь `QML_ELEMENT`/`QML_NAMED_ELEMENT` и попадать в `qmldir`. | MUST |
| REQ-ARC-042 | Версия QML-модуля MUST быть объявлена; удаление типа — только в мажорной версии. | MUST |
| REQ-ARC-043 | QML MUST NOT иметь доступа к файловой системе, процессам, сети напрямую (`XMLHttpRequest` к `file://` запрещён). | MUST |

### 5.3. Владение состоянием

Три категории состояния и место их жизни:

| Категория | Пример | Где живёт | Время жизни |
|---|---|---|---|
| Долговременное | настройки, закладки, сессия | диск (`config`, `state`) | между запусками |
| Сессионное | открытые каталоги, куски, кэши | Rust, `Session` | до выхода |
| Эфемерное | hover, drag, анимации, inline-edit | QML | до конца взаимодействия |

Правило: **состояние, влияющее на корректность (выделение, стек навигации,
очередь операций), живёт в Rust.** QML может иметь копию для отрисовки, но
источник истины — Rust. Это снимает класс багов «UI и модель разошлись».

### 5.4. Многооконность

- Отдельный процесс для каждого главного окна. В процессе одна `Session`, один `WindowState` и несколько вкладок.
- Вкладки разделяют реестры, кэши атрибутов, индекс, движок операций и корзину в рамках процесса.
- Раздельные: навигационные стеки, выделение, view state, фильтр, поиск.
- D-Bus-имена: одно подключение на процесс, объекты `/org/hics/Files/window/N`.
- Закрытие главного окна = завершение его процесса (если нет активных операций;
  иначе — диалог «операции ещё выполняются»).

## 6. Крайние случаи и отказы

| Ситуация | Поведение |
|---|---|
| Паника в blocking-задаче | `JoinError` → `OpsError::Internal`, задание помечается failed, прогресс снимается, пользователь уведомляется, приложение продолжает работу. |
| Зависание в syscall (сетевой mount) | Операция не может быть прервана извне; поэтому для сетевых бэкендов — отдельный процесс, убиваемый SIGKILL (см. [17](17-network-remote.md)). |
| `ENOMEM` в момент вставки строк | Отдаём частичный результат, показываем баннер «показано N из M», повторяем позже. |
| Диск переполнен при записи конфига | Логируем, работаем с in-memory, не теряем сессию. |
| D-Bus умер | Помечаем места/порталы недоступными, операции продолжают работать; периодическая попытка переподключения с backoff. |
| Смена пользователя/`$HOME` во время работы | Не поддерживается; ошибка в лог, работаем до конца сессии со старым путём. |
| Отключение дисплея/сессии (logind `PrepareForSleep`) | Пауза фоновых задач, чекпоинт undo-журнала, при пробуждении — ре-валидация открытых каталогов. |

## 7. Метрики и приёмка

| Метрика | Цель | Как |
|---|---|---|
| Время до первого кадра | ≤ 400 мс | встроенный таймер, CI-бенч |
| Время до первого содержимого каталога 1 000 записей | ≤ 100 мс (см. [19](19-performance.md) §4.2) | бенч |
| Число syscall на листинг 1 записи | ≤ 2 (getdents + statx при `DT_UNKNOWN`) | `strace -c` |
| Главный поток занят I/O | 0 случаев | `LD_PRELOAD`-хук на `stat`/`open` в debug-сборке, паникует при вызове из main thread |
| Нарушения зависимостей крейтов | 0 | CI-job `cargo-deps-check` |
| `unsafe`-блоки без `// SAFETY:` | 0 | CI-job `unsafe-audit` |

## 8. Открытые вопросы

1. CXX-Qt против `qmetaobject-rs`: нужен spike на 2 недели с замером
   накладных расходов на `Q_INVOKABLE` и `Q_PROPERTY` (см. [11](11-ui-architecture.md)).
2. CMake против `corrosion` как драйвера сборки — влияет на упаковку и
   на интеграцию с HICS-сборкой.
3. Нужен ли отдельный процесс для локального бэкенда ради устойчивости к
   `libc`-багам? Предварительно — нет, но при появлении FUSE/сетевых
   бэкендов — да (см. [17](17-network-remote.md)).
4. Формат `views.json`: JSON против SQLite. JSON проще, но растёт; решить
   после профиля 5 000 папок.

## 9. Ссылки

- `F-01`, `F-08` — `research/facts.md`: KIO-архитектура и её цена.
- CXX-Qt: <https://github.com/KDAB/cxx-qt>
- `qmetaobject-rs`: <https://github.com/woboq/qmetaobject-rs>
- Rust `cxx`: <https://cxx.rs/>
- Qt Model/View: <https://doc.qt.io/qt-6/model-view-programming.html>
- Corrosion: <https://github.com/corrosion-rs/corrosion>