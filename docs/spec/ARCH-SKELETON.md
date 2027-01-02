# Скелет архитектуры (обязателен для всех документов ТЗ)

Этот файл фиксирует **имена и границы**, которые обязаны использовать все документы
ТЗ. Он не заменяет `04-architecture.md` (тот раскрывает и обосновывает), но
устраняет расхождения в терминологии между документами, написанными параллельно.

## A. Cargo workspace

```
dpfm/
  Cargo.toml                  # workspace, resolver = "3"
  fuzz/                       # hics-uri-properties, отдельная сборка вне workspace
    archive/                  # hics-archive-fuzz, изолированная сборка
    parsers/                  # hics-parser-fuzz, изолированная сборка
  crates/
    dpfm-core/             # доменные типы и чистая логика, без I/O
    dpfm-vfs/              # трейты VFS, реестр бэкендов, таблица монтирований, Uri
    dpfm-backend-local/    # локальная ФС: getdents64/statx/io_uring
    dpfm-backend-gvfs/     # мост к GVfs через D-Bus (smb, sftp, mtp, google-drive…)
    dpfm-backend-kio/      # опциональный мост к KIO-воркерам (совместимость)
    dpfm-fuse/             # FUSE-мост «URI → локальный путь» для чужих приложений
    dpfm-src/              # места, закладки, теги, недавние (см. 15)
    dpfm-backend-archive/  # прямое чтение ZIP и ZIP64 через CLI. Остальные форматы запланированы
    dpfm-backend-search/   # виртуальная ФС результатов поиска
    dpfm-ops/              # движок операций: планировщик, задания, прогресс, undo
    dpfm-api/              # фасад хоста, сеансы и отмена
    dpfm-meta/             # xattr и SQLite-индекс пользовательских полей. MIME и миниатюры пока в других крейтах
    dpfm-index/            # индексация и поиск (Tantivy + собственный writer)
    dpfm-config/           # настройки, per-folder view properties, миграции
    dpfm-trash/            # корзина по trash-spec 1.0
    dpfm-qt/               # CXX-Qt мост: QObject-фасады, модели, invokables
    dpfm-cli/              # `dpfm --op copy …` для скриптов и тестов
    dpfm-app/              # бинарь: wiring, QML engine, lifecycle
    dpfm-storage/          # подключения, тома и операции сети
    dpfm-unicode/          # подготовка текста
    dpfm-search/           # поиск и индекс
    dpfm-testkit/          # фейковые бэкенды, генераторы деревьев, бенч-харнесс F-01 → core, vfs, backend-local (только dev)
    dpfm-test-fs/          # дисковые проверки имён без зависимостей от бэкендов (только dev)
    dpfm-hics/             # адаптер HICS: схема цветов и запуск через hics-launch, далее поиск и панель задач
    # бинари:
    #   dpfm-app     — приложение
    #   dpfm-cli     — CLI
    #   dpfm-thumbd  — изолированный генератор миниатюр (sandbox)
    #   dpfm-helper  — привилегированные операции по fd (polkit), см. 20 §4.4
    #   dpfm-bench   — бенчмарк-харнесс CLI
  qml/
    Dpfm/               # QML-модуль, URI `Dpfm`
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

`dpfm-core` НЕ ЗАВИСИТ ни от tokio, ни от Qt, ни от libc. Это позволяет
тестировать доменную логику без ФС и без GUI.

## B. Ключевые типы домена (`dpfm-core`)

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

- Крейты: `dpfm-*`.
- Rust-типы: `UpperCamelCase`; QML-типы: `PascalCase` с префиксом `Hics` только
  для корневых (`DpfmWindow`), остальные — `FolderView`, `EntryDelegate`.
- D-Bus: `org.dpfm.DPFM`, объект `/org/hics/Files`, интерфейсы
  `org.dpfm.DPFM.Manager1`, `org.freedesktop.FileManager1`.
- GSettings-подобный ключ: `org.hics.files.<section>.<key>` в TOML-конфиге —
  плоские ключи `view.default_sort`, `ops.conflict_policy`.
- Переменные окружения: `DPFM_*`.

## F. Ошибки

Единый `VfsError` в `dpfm-vfs`:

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

- `tracing` + `tracing-subscriber`, JSON-режим по `DPFM_LOG=json`.
- Каждая операция имеет `op_id` (ULID), попадающий в логи, прогресс и undo-журнал.
- Метрики — `metrics` crate + экспорт в `DPFM_METRICS` (файл/сокет), без
  обязательного демона.

## H. Совместимость

- Версия публичного API (`dpfm-qml-api`) — SemVer, отдельно от версии приложения.
- QML-модуль версионируется: `import Dpfm 1.0`.
- Конфиг версионируется полем `config.version` + миграции.

## I. Запреты (сквозные)

- Никакого GTK, `gio-rs`, `glib` в обязательных зависимостях (допустимо только
  как опциональный бэкенд `dpfm-backend-gvfs`).
- Никакого `unsafe` вне `backend-local` и `dpfm-qt` (там, где нужен FFI).
- Никаких `block_on` в UI-потоке.
- Никаких относительных путей, разрешаемых от CWD процесса: только абсолютные
  или относительно явно открытого dirfd.
- Никакой macOS-специфики любого рода.