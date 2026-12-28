# Скелет архитектуры (обязателен для всех документов ТЗ)

Этот файл фиксирует **имена и границы**, которые обязаны использовать все документы
ТЗ. Он не заменяет `04-architecture.md` (тот раскрывает и обосновывает), но
устраняет расхождения в терминологии между документами, написанными параллельно.

## A. Cargo workspace

```
hics-files/
  Cargo.toml                  # workspace, resolver = "3"
  fuzz/                       # hics-uri-properties, отдельная сборка вне workspace
    archive/                  # hics-archive-fuzz, изолированная сборка
    parsers/                  # hics-parser-fuzz, изолированная сборка
  crates/
    hics-fm-core/             # доменные типы и чистая логика, без I/O
    hics-fm-vfs/              # трейты VFS, реестр бэкендов, таблица монтирований, Uri
    hics-fm-backend-local/    # локальная ФС: getdents64/statx/io_uring
    hics-fm-backend-gvfs/     # мост к GVfs через D-Bus (smb, sftp, mtp, google-drive…)
    hics-fm-backend-kio/      # опциональный мост к KIO-воркерам (совместимость)
    hics-fm-fuse/             # FUSE-мост «URI → локальный путь» для чужих приложений
    hics-fm-src/              # места, закладки, теги, недавние (см. 15)
    hics-fm-backend-archive/  # прямое чтение ZIP и ZIP64 через CLI. Остальные форматы запланированы
    hics-fm-backend-search/   # виртуальная ФС результатов поиска
    hics-fm-ops/              # движок операций: планировщик, задания, прогресс, undo
    hics-fm-api/              # фасад хоста, сеансы и отмена
    hics-fm-meta/             # xattr и SQLite-индекс пользовательских полей. MIME и миниатюры пока в других крейтах
    hics-fm-index/            # индексация и поиск (Tantivy + собственный writer)
    hics-fm-config/           # настройки, per-folder view properties, миграции
    hics-fm-trash/            # корзина по trash-spec 1.0
    hics-fm-qt/               # CXX-Qt мост: QObject-фасады, модели, invokables
    hics-fm-cli/              # `hics-fm --op copy …` для скриптов и тестов
    hics-fm-app/              # бинарь: wiring, QML engine, lifecycle
    hics-fm-storage/          # подключения, тома и операции сети
    hics-fm-unicode/          # подготовка текста
    hics-fm-search/           # поиск и индекс
    hics-fm-testkit/          # фейковые бэкенды, генераторы деревьев, бенч-харнесс F-01 → core, vfs, backend-local (только dev)
    hics-fm-test-fs/          # дисковые проверки имён без зависимостей от бэкендов (только dev)
    hics-fm-hics/             # адаптер HICS: схема цветов и запуск через hics-launch, далее поиск и панель задач
    # бинари:
    #   hics-fm-app     — приложение
    #   hics-fm-cli     — CLI
    #   hics-fm-thumbd  — изолированный генератор миниатюр (sandbox)
    #   hics-fm-helper  — привилегированные операции по fd (polkit), см. 20 §4.4
    #   hics-fm-bench   — бенчмарк-харнесс CLI
  qml/
    Hics/Files/               # QML-модуль, URI `Hics.Files`
  i18n/, data/, packaging/
```

Правила зависимостей (MUST): стрелки только вниз, циклов нет.

```
app → qt → ops → vfs → core
        ↘ meta ↘ trash ↘ backend-*
        ↘ index
config ← (все read-only через трейт ConfigView)
core   ← (ничего не зависит, кроме std + thiserror + serde)
```

`hics-fm-core` НЕ ЗАВИСИТ ни от tokio, ни от Qt, ни от libc. Это позволяет
тестировать доменную логику без ФС и без GUI.

## B. Ключевые типы домена (`hics-fm-core`)

```rust
pub struct EntryId(pub u64);          // стабильный в пределах поколения каталога
pub struct DirGeneration(pub u64);    // инкремент при каждом перечитывании каталога
pub struct VolumeId(pub u32);
pub struct JobId(pub u64);
pub struct Uri(pub Arc<str>);          // канонический URI: file:///…, sftp://…
pub struct EntryName(Box<[u8]>);       // байты имени; не обязательно UTF-8, не SmolStr
pub struct EntryIndex(pub u32);        // позиция в отсортированном списке
```

`EntryName` MUST хранить байты, а не `String` и не `SmolStr` (SmolStr — только UTF-8,
у него нет `from_bytes`). Реализация: `Box<[u8]>` с `SmallVec`-оптимизацией для
имён ≤ 22 байт. На Linux
имя файла — произвольная последовательность байт, кроме `/` и `\0`.

## C. Модель потоков

| Поток | Что делает | Кол-во |
|---|---|---|
| **Qt main thread** | event loop Qt, QML-рендер, все вызовы QML↔Rust | 1, всегда |
| **Runtime** | tokio multi-thread: оркестрация, таймеры, сеть, D-Bus | `ncpu` |
| **Blocking FS pool** | `getdents64`, `statx`, `openat`, `copy_file_range` через `spawn_blocking` | `clamp(ncpu, 2, 8)` |
| **Index writer** | изолированный поток; отдельный tokio runtime | 1 |
| **Thumbnail pool** | отдельный пул с пониженным приоритетом (`nice`) | `clamp(ncpu/2, 1, 4)` |

MUST NOT: любой syscall, который может заблокироваться, выполняется на Qt main thread
или на runtime-потоке без `spawn_blocking`.

## D. Границы UI ↔ ядро

- QML **никогда** не обращается к ФС напрямую (`FolderListModel`, `FileDialog` из
  `Qt.labs.platform` — запрещены).
- QML видит только: (1) `QAbstractItemModel`-производные модели, (2) `QObject`-фасады
  с `Q_INVOKABLE` и `Q_PROPERTY`, (3) value-типы, зарегистрированные как QML-типы.
- Все мутации модели приходят в Qt main thread **батчами** (coalesced), никогда
  по одному элементу из фонового потока.
- Rust-сторона владеет состоянием; QML-сторона — проекция. Обратной синхронизации
  «QML изменил список» не существует.

## E. Именование

- Крейты: `hics-fm-*`.
- Rust-типы: `UpperCamelCase`; QML-типы: `PascalCase` с префиксом `Hics` только
  для корневых (`HicsFileManager`), остальные — `FolderView`, `EntryDelegate`.
- D-Bus: `org.hics.Files`, объект `/org/hics/Files`, интерфейсы
  `org.hics.Files.Manager1`, `org.freedesktop.FileManager1`.
- GSettings-подобный ключ: `org.hics.files.<section>.<key>` в TOML-конфиге —
  плоские ключи `view.default_sort`, `ops.conflict_policy`.
- Переменные окружения: `HICS_FM_*`.

## F. Ошибки

Единый `VfsError` в `hics-fm-vfs`:

```rust
#[derive(Debug, thiserror::Error)]
pub enum VfsError {
    #[error("not found: {uri}")]            NotFound { uri: Uri },
    #[error("permission denied: {uri}")]    PermissionDenied { uri: Uri },
    #[error("not supported by backend")]    Unsupported { op: &'static str, scheme: &'static str },
    #[error("i/o error")]                   Io { source: std::io::Error, uri: Option<Uri> },
    #[error("cancelled")]                   Cancelled,
    #[error("timed out after {ms} ms")]     Timeout { ms: u64 },
    #[error("backend unavailable")]         BackendUnavailable { scheme: &'static str, reason: String },
    #[error("name too long")]               NameTooLong { max: usize },
    #[error("would overwrite")]             WouldOverwrite { uri: Uri },
    #[error("read-only filesystem")]        ReadOnly { uri: Uri },
    #[error("no space left")]               NoSpace { uri: Uri, needed: Option<u64> },
}
```

Каждый вариант MUST отображаться в понятное человеку сообщение (i18n) и в
машиночитаемый код для UI-логики.

## G. Наблюдаемость

- `tracing` + `tracing-subscriber`, JSON-режим по `HICS_FM_LOG=json`.
- Каждая операция имеет `op_id` (ULID), попадающий в логи, прогресс и undo-журнал.
- Метрики — `metrics` crate + экспорт в `HICS_FM_METRICS` (файл/сокет), без
  обязательного демона.

## H. Совместимость

- Версия публичного API (`hics-fm-qml-api`) — SemVer, отдельно от версии приложения.
- QML-модуль версионируется: `import Hics.Files 1.0`.
- Конфиг версионируется полем `config.version` + миграции.

## I. Запреты (сквозные)

- Никакого GTK, `gio-rs`, `glib` в обязательных зависимостях (допустимо только
  как опциональный бэкенд `hics-fm-backend-gvfs`).
- Никакого `unsafe` вне `backend-local` и `hics-fm-qt` (там, где нужен FFI).
- Никаких `block_on` в UI-потоке.
- Никаких относительных путей, разрешаемых от CWD процесса: только абсолютные
  или относительно явно открытого dirfd.
- Никакой macOS-специфики любого рода.