# 06. Слой VFS: абстракция файловой системы

> Часть ТЗ «HICS Files». См. [README](README.md).
> Область: трейт бэкенда, `Uri`, реестр схем, локальный бэкенд, таблица монтирований,
> кэши, наблюдение за изменениями, мост к GVfs, виртуальные схемы.
> Зависит от: [04-architecture](04-architecture.md) — модель потоков, MSRV,
> §B (`Uri`, `EntryName`, `VolumeId`), §F (`VfsError`).
> Влияет на: [07-file-operations](07-file-operations.md), [08-metadata](08-metadata.md),
> [09-search-and-index](09-search-and-index.md), [15-places-bookmarks-tags](15-places-bookmarks-tags.md),
> [17-network-remote](17-network-remote.md), [19-performance](19-performance.md).

## 1. Назначение и границы

### 1.1 Что делает VFS

VFS — единственная точка, через которую ядро приложения получает и изменяет
состояние файловых систем. Она решает ровно пять задач:

1. **Единая адресация.** Любой объект (локальный файл, запись на SFTP-сервере,
   файл внутри zip, результат поиска) адресуется `Uri`, а не `PathBuf`.
2. **Единый контракт доступа.** `VfsBackend` описывает, что можно сделать с
   объектом, и что бэкенд делать не умеет (`VfsCapabilities`).
3. **Разрешение схемы в реализацию.** `file://` → локальный бэкенд, `sftp://` →
   нативный SFTP или мост к GVfs, и т. д.
4. **Учёт реальности Linux.** Точки монтирования, `st_dev` vs `mnt_id`,
   проброс errno в типизированные ошибки, лимиты `inotify`, поведение при umount.
5. **Батчирование и отмена.** Листинг и `statx` идут пачками, любая операция
   отменяема и имеет дедлайн.

### 1.2 Что VFS категорически не делает

| Не делает | Где это делается |
|---|---|
| Не знает про Qt, QML, модели, делегаты, DPI, скролл | `hics-fm-qt`, `qml/` |
| Не знает про undo-журнал и историю операций | `hics-fm-ops`, `hics-fm-core` |
| Не решает, какой файл «новее» для сортировки | `hics-fm-core` (компараторы) |
| Не определяет MIME-тип | `hics-fm-meta` (shared-mime-info) |
| Не рисует иконки и не генерирует миниатюры | `hics-fm-meta` |
| Не решает конфликты имён в диалоге | `hics-fm-ops` (политика) |
| Не форматирует даты и размеры | `hics-fm-core` + i18n |
| Не хранит пользовательские закладки и теги | `hics-fm-config`, `hics-fm-src` |
| Не выполняет поиск (только отдаёт каталог результатов) | `hics-fm-index` |
| Не решает, показывать ли скрытые файлы | `hics-fm-config` + `ListOptions` |

Границы проверяемы: `hics-fm-vfs` MUST NOT зависеть от `qt`, `hics-fm-ops`,
`hics-fm-meta`, `hics-fm-config`. Проверка — `cargo deny check bans` +
`cargo tree -p hics-fm-vfs` в CI.

```mermaid
flowchart TD
    QML["QML / Qt main thread"] --> QT["hics-fm-qt<br/>QAbstractItemModel, QObject-фасады"]
    QT --> OPS["hics-fm-ops<br/>планировщик, прогресс, undo"]
    OPS --> FACADE["hics-fm-vfs::Vfs<br/>маршрутизация по схеме"]
    FACADE --> REG["Registry<br/>scheme → backend"]
    REG --> LOC["backend-local<br/>getdents64 / statx / io_uring"]
    REG --> GVFS["backend-gvfs<br/>zbus → org.gtk.vfs"]
    REG --> ARC["backend-archive<br/>libarchive"]
    REG --> SRCH["backend-search<br/>виртуальный"]
    LOC --> MNT["MountTable<br/>listmount/statmount"]
    LOC --> WATCH["Watcher<br/>inotify / fanotify / polling"]
    LOC --> CACHE["AttrCache / ListingCache"]
    FACADE --> ERRMAP["VfsError ← errno"]
```

## 2. Термины

| Термин | Определение |
|---|---|
| **Uri** | Канонический адрес объекта: `scheme://authority/path[?query]`. Хранится как `Arc<str>`, всегда нормализован (см. §5). |
| **scheme** | Первый компонент `Uri`: `file`, `sftp`, `smb`, `dav`, `davs`, `mtp`, `archive`, `search`, `recent`, `trash`, `computer`, `nfs`, `ftp`, `ftps`, `sshfs`. Регистронезависим, канонизируется в нижний регистр. |
| **authority** | Хост (и, для нативных схем, порт/userinfo не допускается). Для `file://` — пустой. Для `search://` — токен запроса. |
| **backend** | Реализация `VfsBackend`, обслуживающая один или несколько scheme. Одна scheme может иметь несколько бэкендов с разным приоритетом. |
| **volume** | Смонтированная ФС с устойчивым идентификатором `VolumeId`. У одного бэкенда много volume. |
| **mount** | Запись в таблице монтирований: `mnt_id`, `parent_id`, `major:minor`, `root`, `mount_point`, `fstype`, опции. |
| **dirfd** | Открытый файловый дескриптор каталога (`O_DIRECTORY`), относительно которого выполняются `openat`/`statx`/`unlinkat`. Основа всей безопасности и устойчивости к гонкам. |
| **entry** | Запись каталога: имя (байты) + тип + (опционально) метаданные. Не путать с `EntryId` модели — VFS отдаёт `RawDirEntry`. |
| **generation** | `DirGeneration` — монотонный счётчик перечитываний конкретного каталога. `EntryId` стабилен только внутри поколения. |
| **statx-like** | Нормализованный снимок метаданных (`StatxLike`), не зависящий от того, получен он через `statx`, `lstat` или `GFileInfo`. |
| **batch** | Пачка записей листинга (256…4096) или пачка `statx` (до 256 in-flight). |
| **dirty** | Состояние узла дерева, изменения в котором известны приблизительно (polling) и требуют перечитывания каталога. |

## 3. Модель

### 3.1 Общие типы

```rust
// crates/hics-fm-vfs/src/lib.rs
pub mod caps;
pub mod dir;
pub mod error;
pub mod list;
pub mod mount;
pub mod registry;
pub mod uri;
pub mod watch;

use std::any::Any;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use futures_core::Stream;
use tokio_util::sync::CancellationToken;

use hics_fm_core::{DirGeneration, EntryName, Uri, VolumeId};
pub use hics_fm_core::VfsError;

pub type Result<T, E = VfsError> = std::result::Result<T, E>;

/// Схема адреса. Хранится как статическая строка: набор схем закрыт
/// (`clippy::enum_variant_names` не при чём — нужен `Copy` и матчинг).
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub enum Scheme {
    File, Sftp, Smb, Dav, Davs, Mtp, Archive, Search,
    Recent, Trash, Computer, Nfs, Ftp, Ftps, Sshfs, Other(&'static str),
}

impl Scheme {
    pub fn as_str(self) -> &'static str { /* … */ }
    pub fn parse(s: &str) -> Option<Scheme> { /* … */ }
    /// Схемы, доступные только для чтения на уровне протокола.
    pub fn is_read_only_native(self) -> bool {
        matches!(self, Scheme::Recent | Scheme::Computer | Scheme::Archive)
    }
}
```

### 3.2 `StatxLike` и `EntryMeta`

`StatxLike` — это `statx(2)` без потерь и без привязки к libc-структуре: так
бэкенды, у которых нет `statx` (SFTP, GVfs, архив), заполняют те же поля.

```rust
/// Нормализованные метаданные. `mask` говорит, какие поля валидны;
/// отсутствующее поле НИКОГДА не подменяется нулём молча.
#[derive(Clone, Debug, Default)]
pub struct StatxLike {
    pub mask: StatMask,
    pub kind: EntryKind,          // из stx_mode >> S_IFMT
    pub mode: u32,                // права + тип (S_IFMT|07777)
    pub nlink: u32,
    pub uid: u32,
    pub gid: u32,
    pub ino: u64,
    pub size: u64,
    pub blocks: u64,              // всегда в 512-байтных единицах, как в statx
    pub blksize: u32,
    pub atime: Option<Timestamp>,
    pub mtime: Option<Timestamp>,
    pub ctime: Option<Timestamp>,
    pub btime: Option<Timestamp>, // STATX_BTIME; на ext4 нужен extra_isize
    pub dev: u64,                 // makedev(stx_dev_major, stx_dev_minor)
    pub rdev: u64,
    pub mnt_id: Option<u64>,      // STATX_MNT_ID / STATX_MNT_ID_UNIQUE
    pub attributes: u64,          // stx_attributes (IMMUTABLE, APPEND, NODUMP…)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timestamp { pub sec: i64, pub nsec: u32 }

bitflags::bitflags! {
    #[derive(Clone, Copy, Debug, Default)]
    pub struct StatMask: u32 {
        const TYPE  = 0x0000_0001;
        const MODE  = 0x0000_0002;
        const NLINK = 0x0000_0004;
        const UID   = 0x0000_0008;
        const GID   = 0x0000_0010;
        const ATIME = 0x0000_0020;
        const MTIME = 0x0000_0040;
        const CTIME = 0x0000_0080;
        const INO   = 0x0000_0100;
        const SIZE  = 0x0000_0200;
        const BLOCKS= 0x0000_0400;
        const BTIME = 0x0000_0800;
        const MNT_ID= 0x0000_1000;
        const BASIC = 0x0000_07ff;
    }
}
```

`EntryMeta` — то, что уходит в модель, уже с именем и с ленивыми полями:

```rust
pub struct EntryMeta {
    pub name: EntryName,          // байты, не String
    pub uri: Uri,                 // канонический адрес записи
    pub stat: StatxLike,
    pub symlink_target: Option<EntryName>,
    pub flags: EntryFlags,        // HIDDEN, BROKEN_LINK, VANISHED, NO_ACCESS, IMMUTABLE
    pub volume: VolumeId,
    pub generation: DirGeneration,
}
```

### 3.3 `VfsCapabilities`

Возможности **не** являются свойством бэкенда: они являются свойством пары
(бэкенд, volume). Пример: локальный бэкенд на ext4 умеет `XATTR` и `BTIME`,
на vfat — нет; SMB-бэкенд умеет `RENAME` на одной шаре и не умеет на другой.

```rust
bitflags::bitflags! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct VfsCapabilities: u64 {
        const LIST            = 1 << 0;
        const STAT            = 1 << 1;
        const STATX_BATCH     = 1 << 2;   // есть батчирование stat
        const READ_AT         = 1 << 3;   // позиционное чтение
        const WRITE_AT        = 1 << 4;   // позиционная запись
        const RANDOM_WRITE    = 1 << 5;   // запись в середину без полной перезаписи
        const TRUNCATE        = 1 << 6;
        const CREATE          = 1 << 7;
        const MKDIR           = 1 << 8;
        const REMOVE          = 1 << 9;
        const RENAME          = 1 << 10;
        const RENAME_NOREPLACE= 1 << 11;  // атомарный «не перезаписывать»
        const RENAME_EXCHANGE = 1 << 12;
        const SYMLINK         = 1 << 13;
        const HARDLINK        = 1 << 14;
        const COPY_RANGE      = 1 << 15;  // серверное/в-ядре копирование диапазона
        const REFLINK         = 1 << 16;
        const SPARSE          = 1 << 17;  // SEEK_HOLE/SEEK_DATA
        const SET_TIMES       = 1 << 18;
        const SET_MODE        = 1 << 19;
        const SET_OWNER       = 1 << 20;
        const XATTR           = 1 << 21;
        const ACL             = 1 << 22;  // POSIX ACL через system.posix_acl_*
        const BTIME           = 1 << 23;
        const WATCH           = 1 << 24;
        const WATCH_RECURSIVE = 1 << 25;
        const SPACE           = 1 << 26;  // fstatfs/statvfs
        const CANONICALIZE    = 1 << 27;
        const CASE_INSENSITIVE= 1 << 28;  // ФС не различает регистр (vfat, ntfs, cifs)
        const NON_UTF8_NAMES  = 1 << 29;  // имена — произвольные байты
        const STABLE_INODE    = 1 << 30;  // (dev,ino) устойчивы между сессиями
        const ATOMIC_SAVE     = 1 << 31;  // O_TMPFILE + linkat или rename N:1
    }
}
```

Правило, которое проверяется тестом: `caps.contains(WRITE_AT) == false` ⇒
`write_at` MUST вернуть `VfsError::Unsupported { op: "write_at", scheme }`,
а не `EACCES` и не «тихий» успех.

### 3.4 Трейт `VfsBackend`

```rust
/// Дескриптор открытого объекта. Внутренности непрозрачны для VFS-слоя:
/// бэкенд сам знает, что там — fd, канал D-Bus, объект libmtp.
#[derive(Clone)]
pub struct FileHandle {
    scheme: &'static str,
    raw: Arc<dyn Any + Send + Sync>,
}

impl FileHandle {
    pub fn new<T: Any + Send + Sync>(scheme: &'static str, v: T) -> Self {
        Self { scheme, raw: Arc::new(v) }
    }
    pub fn downcast<T: Any + Send + Sync>(&self) -> Result<&T> {
        self.raw.downcast_ref::<T>().ok_or(VfsError::Unsupported {
            op: "handle_type", scheme: self.scheme,
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct OpenOptions {
    pub read: bool,
    pub write: bool,
    pub append: bool,
    pub truncate: bool,
    pub create_new: bool,
    pub mode: u32,
    /// Подсказка: файл будут читать последовательно целиком (включает readahead).
    pub sequential: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Follow { Follow, NoFollow }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CreateKind { File, Dir, Symlink }

#[derive(Clone, Copy, Debug)]
pub enum RemoveKind { File, Dir, DirRecursive }

bitflags::bitflags! {
    #[derive(Clone, Copy, Debug)]
    pub struct RenameFlags: u32 {
        const NOREPLACE = 0b0001;
        const EXCHANGE  = 0b0010;
        const NOFOLLOW  = 0b0100;
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SetTimes {
    pub atime: Option<Timestamp>,
    pub mtime: Option<Timestamp>,
    /// `UTIME_OMIT`-семантика: None + false = «не трогать».
    pub follow: bool,
}

#[derive(Clone, Debug)]
pub struct SpaceInfo {
    pub total: u64,
    pub free: u64,
    pub available: u64,
    pub fs_type: FsType,
    pub read_only: bool,
    pub max_name_len: u32,
    pub max_path_len: u32,
}

/// Контекст любой операции: отмена, дедлайн, приоритет, прогресс.
pub struct OpContext {
    pub op_id: ulid::Ulid,
    pub cancel: CancellationToken,
    /// Жёсткий дедлайн всей операции.
    pub deadline: Option<Instant>,
    /// Таймаут «первого байта»: сколько ждём первого элемента листинга/первого
    /// байта чтения до того, как считать источник зависшим.
    pub first_byte: Duration,
    /// Таймаут простоя: нет прогресса столько — отмена с `Timeout`.
    pub idle: Duration,
    pub priority: Priority,
    pub progress: Option<Arc<dyn Fn(u64, Option<u64>) + Send + Sync>>,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Priority { Interactive, Visible, Background, Maintenance }

impl OpContext {
    pub fn check(&self) -> Result<()> {
        if self.cancel.is_cancelled() { return Err(VfsError::Cancelled); }
        if let Some(d) = self.deadline {
            if Instant::now() >= d { return Err(VfsError::Timeout { ms: 0 }); }
        }
        Ok(())
    }
    pub fn remaining(&self) -> Option<Duration> {
        self.deadline.map(|d| d.saturating_duration_since(Instant::now()))
    }
}

/// Поток записей каталога. Реализации обязаны прекращать работу при отмене
/// и не держать буфер больше `ListOptions::batch_max` записей.
pub type DirStream = Pin<Box<dyn Stream<Item = Result<DirEntryBatch>> + Send + 'static>>;

#[async_trait::async_trait]
pub trait VfsBackend: Send + Sync + 'static {
    // ---- идентификация -------------------------------------------------
    fn scheme(&self) -> Scheme;
    /// Возможности конкретного тома. Должны быть согласованы с поведением
    /// методов: см. инвариант в §3.3.
    fn capabilities(&self, volume: VolumeId) -> VfsCapabilities;
    /// Готов ли бэкенд принимать операции прямо сейчас (демон запущен,
    /// сеть есть, устройство подключено).
    fn is_available(&self) -> bool;

    // ---- чтение ---------------------------------------------------------
    /// Потоковый листинг. Первый батч MUST быть отдан не позже
    /// `cx.first_byte`, иначе `VfsError::Timeout`.
    async fn list(&self, dir: &Uri, opts: ListOptions, cx: &OpContext) -> Result<DirStream>;

    async fn stat(&self, uri: &Uri, follow: Follow, cx: &OpContext) -> Result<StatxLike>;

    /// Батч-`statx`. Реализации без нативного батчирования обязаны
    /// эмулировать его конкурентными запросами с ограничением параллелизма.
    /// Результаты приходят в `out` в порядке, не гарантирующем порядок входа:
    /// каждый результат несёт индекс.
    async fn statx_batch(
        &self,
        uris: &[Uri],
        follow: Follow,
        out: &mut StatBatch,
        cx: &OpContext,
    ) -> Result<()>;

    async fn open(&self, uri: &Uri, opts: OpenOptions, cx: &OpContext) -> Result<FileHandle>;
    async fn close(&self, h: FileHandle, cx: &OpContext) -> Result<()>;

    /// Позиционное чтение. Возвращает `Bytes` (не `&mut [u8]`): так трейт
    /// остаётся объектно-безопасным без lifetime-гимнастики, а срезы `Bytes`
    /// передаются в декодеры без копирования.
    async fn read_at(&self, h: &FileHandle, offset: u64, len: u32, cx: &OpContext)
        -> Result<Bytes>;

    async fn write_at(&self, h: &FileHandle, offset: u64, data: Bytes, cx: &OpContext)
        -> Result<u32>;

    async fn truncate(&self, h: &FileHandle, len: u64, cx: &OpContext) -> Result<()>;
    async fn fsync(&self, h: &FileHandle, cx: &OpContext) -> Result<()>;

    // ---- изменение пространства имён ------------------------------------
    async fn create(&self, uri: &Uri, kind: CreateKind, mode: u32, cx: &OpContext) -> Result<()>;
    async fn mkdir(&self, uri: &Uri, mode: u32, cx: &OpContext) -> Result<()>;
    async fn remove(&self, uri: &Uri, kind: RemoveKind, cx: &OpContext) -> Result<()>;
    async fn rename(&self, from: &Uri, to: &Uri, flags: RenameFlags, cx: &OpContext) -> Result<()>;

    /// Копирование диапазона. `src` — URI (может быть на другом томе того же
    /// бэкенда), `dst` — открытый дескриптор. Возвращает число скопированных
    /// байт (может быть меньше `len` — вызывающий обязан продолжить).
    async fn copy_range(
        &self,
        src: &Uri,
        src_off: u64,
        dst: &FileHandle,
        dst_off: u64,
        len: u64,
        cx: &OpContext,
    ) -> Result<u64>;

    /// CoW-клон (FICLONE). `Unsupported`, если ФС не умеет.
    async fn reflink(&self, src: &FileHandle, dst: &FileHandle, cx: &OpContext) -> Result<()> {
        let _ = (src, dst, cx);
        Err(VfsError::Unsupported { op: "reflink", scheme: self.scheme().as_str() })
    }

    async fn set_times(&self, uri: &Uri, times: SetTimes, cx: &OpContext) -> Result<()>;
    async fn set_mode(&self, uri: &Uri, mode: u32, cx: &OpContext) -> Result<()>;

    async fn set_owner(
        &self, uri: &Uri, uid: Option<u32>, gid: Option<u32>, cx: &OpContext,
    ) -> Result<()> {
        let _ = (uri, uid, gid, cx);
        Err(VfsError::Unsupported { op: "set_owner", scheme: self.scheme().as_str() })
    }

    // ---- xattr ----------------------------------------------------------
    async fn xattr_get(&self, uri: &Uri, name: &XattrName<'_>, cx: &OpContext)
        -> Result<Option<Bytes>>;
    async fn xattr_set(&self, uri: &Uri, name: &XattrName<'_>, value: Bytes,
                       flags: XattrFlags, cx: &OpContext) -> Result<()>;
    async fn xattr_remove(&self, uri: &Uri, name: &XattrName<'_>, cx: &OpContext) -> Result<()>;
    async fn xattr_list(&self, uri: &Uri, cx: &OpContext) -> Result<Vec<Vec<u8>>>;

    // ---- наблюдение -----------------------------------------------------
    async fn watch(
        &self, target: &Uri, mode: WatchMode, sink: WatchSink, cx: &OpContext,
    ) -> Result<WatchId>;
    async fn unwatch(&self, id: WatchId, cx: &OpContext) -> Result<()>;

    // ---- прочее ---------------------------------------------------------
    async fn space(&self, uri: &Uri, cx: &OpContext) -> Result<SpaceInfo>;

    /// Приведение к каноническому виду средствами ФС (аналог `realpath(3)`).
    /// Для сетевых схем — по возможности; иначе `Unsupported`.
    async fn canonicalize(&self, uri: &Uri, cx: &OpContext) -> Result<Uri>;
}
```

Замечания к контракту, которые обязан соблюдать каждый бэкенд:

1. **Никаких блокирующих вызовов в async-теле.** Всё, что может заблокироваться,
   уходит в `spawn_blocking` (`ARCH-SKELETON §C`).
2. **Идемпотентность отмены.** Отмена после завершения — не ошибка, а `Ok`.
3. **Ошибки не теряются.** `statx_batch` возвращает `Ok`, но каждый слот
   `StatBatch` содержит `Result` — частичный отказ не отменяет остальные.
4. **Никаких путей от CWD.** Только абсолютные URI или операции относительно
   явно открытого dirfd (`ARCH-SKELETON §I`).

### 3.5 `ListOptions`, батчи, отмена

```rust
#[derive(Clone, Debug)]
pub struct ListOptions {
    /// Максимум записей в батче. Допустимый диапазон: 256..=4096.
    pub batch_max: u16,
    /// Запрашивать ли метаданные сразу (дорого на сети).
    pub stat: StatPolicy,
    /// Включать скрытые (имена с ведущей точкой).
    pub include_hidden: bool,
    /// Не отдавать записи этих типов вовсе (экономия байтов на сети).
    pub kind_filter: EntryKindMask,
    /// Глубина рекурсии для `DirRecursive`-листинга; 1 = только этот каталог.
    pub depth: u16,
    /// Сколько записей можно «потерять» молча при гонке (файл исчез).
    pub tolerate_vanished: bool,
    /// Ограничение на общее число отданных записей (для превью).
    pub limit: Option<u64>,
}

impl Default for ListOptions {
    fn default() -> Self {
        Self {
            batch_max: 1024,      // обоснование: 1024 × ~200 Б ≈ 200 КиБ на батч
            stat: StatPolicy::CheapOnly,
            include_hidden: true,
            kind_filter: EntryKindMask::ALL,
            depth: 1,
            tolerate_vanished: true,
            limit: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatPolicy {
    /// Только то, что ФС отдаёт бесплатно (d_type, GFileInfo-минимум).
    CheapOnly,
    /// Плюс statx для записей с DT_UNKNOWN и для сортировки по размеру.
    Needed,
    /// Полные метаданные для всех записей (дорого; только по запросу колонок).
    Full,
}

pub struct DirEntryBatch {
    pub generation: DirGeneration,
    pub seq: u32,
    pub entries: Vec<RawDirEntry>,
    /// `true` — каталог дочитан. Отсутствие `done` в последнем батче
    /// означает, что поток можно продолжать.
    pub done: bool,
    /// Подсказка для прогресса/скелетона (`None`, если неизвестно).
    pub total_hint: Option<u64>,
    /// Сколько записей исчезло между `getdents64` и `statx`.
    pub vanished: u32,
}

pub struct RawDirEntry {
    pub name: EntryName,
    pub kind: EntryKind,
    /// Для `search://`, `recent://`: адрес объекта не выводится из родителя.
    pub uri_override: Option<Uri>,
    pub stat: Option<StatxLike>,
    pub flags: EntryFlags,
}
```

Почему 256…4096:

- 256 — нижняя граница: при 256 записях накладные расходы на один цикл
  «прочитать-отправить в UI» ещё меньше стоимости самого `readdir`-блока;
  меньше 256 — растёт число round-trip'ов в канал модели.
- 1024 — значение по умолчанию: `getdents64` с буфером 64 КиБ на типичном
  каталоге отдаёт 600–1200 записей ext4 (запись ~ 40–60 байт), то есть
  один syscall ≈ один батч.
- 4096 — верхняя граница: больше не даёт выигрыша (буфер `getdents64` —
  256 КиБ, см. §6.2), но увеличивает задержку до первого кадра и размер
  одной мутации модели, что ломает бюджет «≤ 16.7 мс на кадр» (`F-09`).

Таймауты (значения — стартовые, подлежат калибровке в 19-performance):

| Тип | Локально | Сеть | Смысл |
|---|---|---|---|
| `first_byte` (листинг) | 1200 ms | 8000 ms | до первого батча |
| `first_byte` (чтение файла) | 300 ms | 5000 ms | до первого байта данных |
| `idle` (нет прогресса) | 5000 ms | 30 000 ms | между двумя успешными шагами |
| `deadline` (вся операция) | 30 s | 30 min | жёсткий предел |
| `stat` одиночный | 500 ms | 4000 ms | — |
| `space` | 200 ms | 3000 ms | — |

`[ТРЕБУЕТ ЗАМЕРА]` — все значения в таблице; обоснование выбора: локальные
числа взяты как 10× от наблюдаемого p99 на NVMe, сетевые — как 3× от RTT
худшего поддерживаемого линка (3G, ~150 ms RTT → 8 s на листинг каталога
первого уровня).

### 3.6 Фасад `Vfs`

```rust
pub struct Vfs {
    registry: Arc<Registry>,
    mounts: Arc<MountTable>,
    cache: Arc<CacheSet>,
}

impl Vfs {
    /// Единственная точка входа для операций. Схема → бэкенд → вызов.
    pub fn backend_for(&self, uri: &Uri) -> Result<Arc<dyn VfsBackend>> {
        let scheme = uri.scheme();
        self.registry.resolve(scheme).ok_or(VfsError::BackendUnavailable {
            scheme: scheme.as_str(), reason: "no backend registered".into(),
        })
    }

    pub async fn list(&self, dir: &Uri, opts: ListOptions, cx: &OpContext)
        -> Result<DirStream>
    {
        let be = self.backend_for(dir)?;
        // Быстрый путь: свежий кэш листинга и режим «показать сразу».
        if let Some(stream) = self.cache.listing.stream_if_fresh(dir, &opts) {
            return Ok(stream);
        }
        be.list(dir, opts, cx).await
    }
}
```

## 4. Реестр бэкендов и разрешение схем

### 4.1 Алгоритм разрешения

```rust
pub struct Registry {
    /// Каждая схема — отсортированный по убыванию приоритета список бэкендов.
    map: HashMap<Scheme, Vec<Entry>>,
    overrides: RwLock<HashMap<Scheme, usize>>, // выбор пользователя
}

pub struct Entry {
    pub backend: Arc<dyn VfsBackend>,
    pub priority: u8,         // 0..=100, больше — предпочтительнее
    pub mandatory: bool,      // входит в обязательную поставку
    pub available: fn() -> bool,
}

impl Registry {
    pub fn resolve(&self, scheme: Scheme) -> Option<Arc<dyn VfsBackend>> {
        if let Some(&idx) = self.overrides.read().unwrap().get(&scheme) {
            if let Some(e) = self.map.get(&scheme).and_then(|v| v.get(idx)) {
                if (e.available)() { return Some(e.backend.clone()); }
            }
        }
        self.map.get(&scheme)?
            .iter()
            .find(|e| (e.available)())
            .map(|e| e.backend.clone())
    }
}
```

Порядок разрешения: (1) пользовательский override из конфига
`vfs.scheme.<scheme>.backend`; (2) самый приоритетный доступный бэкенд;
(3) если ни один не доступен — `VfsError::BackendUnavailable` с причиной,
которую UI показывает в баннере, а не в модальном диалоге.

Смена бэкенда для схемы MUST инвалидировать кэши этой схемы и все открытые
`DirStream` (они получают `Cancelled` и перечитываются).

### 4.2 Таблица схем

| Схема | Бэкенд | Обязателен | Приоритет | Запись | Примечание |
|---|---|---|---|---|---|
| `file` | `backend-local` | да | 100 | да | единственный, без альтернатив |
| `trash` | `backend-local` (trash-spec) | да | 100 | да (только удаление/восстановление) | см. `hics-fm-trash` |
| `computer` | `backend-local` (синтетический) | да | 100 | нет | корень = список томов |
| `sftp` | `backend-sftp` (нативный, russh) | да | 80 | да | приоритет ниже GVfs? нет: выше, см. §17 |
| `sftp` | `backend-gvfs` | нет | 40 | да | fallback при отсутствии нативного |
| `smb` | `backend-gvfs` | да | 60 | да | нативный `smb` — опция, §17.4.2 |
| `smb` | `backend-smb` (опция сборки) | нет | 70 | да | включается флагом |
| `dav` | `backend-webdav` (reqwest) | да | 75 | да | basic/digest/bearer |
| `davs` | `backend-webdav` | да | 75 | да | TLS обязателен |
| `dav` (GOA) | `backend-gvfs` | нет | 45 | да | если настроен аккаунт GNOME |
| `nfs` | `backend-local` (ядро) | да | 100 | да | NFS монтируется ядром, см. §17.4.3 |
| `ftp` | `backend-ftp` (`suppaftp`) | да | 50 | да | legacy, только явный выбор |
| `ftps` | `backend-ftp` | да | 50 | да | TLS |
| `mtp` | `backend-gvfs` | да | 55 | частично | libmtp напрямую — §17.4.6 |
| `archive` | `backend-archive` | да | 100 | нет (v1) | read-only |
| `search` | `backend-search` | да | 100 | нет | виртуальная, §11 |
| `recent` | `backend-local` (XBEL) | да | 100 | нет | виртуальная, §11 |
| `sshfs` | `backend-local` (обнаружение FUSE) | да | 100 | да | как локальная, но с пометкой |
| `kdeconnect` | — | нет | — | — | **не поддерживаем** в v1 |

Правила:

- Схема без зарегистрированного бэкенда — не «неизвестный файл», а
  `BackendUnavailable` с предложением установить пакет (для `smb`/`mtp` —
  `gvfs-backends`).
- Один URI MUST обслуживаться одним бэкендом на протяжении жизни операции.
  Смена бэкенда в середине копирования запрещена: источник и приёмник
  фиксируются в `OpContext`.

### 4.3 Требования

| ID | Требование | Ур. | Проверка |
|---|---|---|---|
| REQ-VFS-001 | `hics-fm-vfs` MUST NOT зависеть от `hics-fm-qt`, `hics-fm-ops`, `hics-fm-meta`, `gtk`/`glib`/`gio`. | MUST | `cargo tree -p hics-fm-vfs`, `cargo deny check bans` |
| REQ-VFS-002 | Любая операция MUST принимать `&OpContext` и проверять отмену и дедлайн до первого I/O и между батчами. | MUST | unit-тест с `CancellationToken`, отменённым до вызова; ожидается `VfsError::Cancelled` |
| REQ-VFS-003 | `VfsCapabilities` MUST вычисляться на пару (бэкенд, volume), а не на бэкенд. | MUST | тест: один и тот же локальный бэкенд на ext4 и на vfat даёт разные `caps` |
| REQ-VFS-004 | Если возможность не заявлена в `caps`, соответствующий метод MUST вернуть `Unsupported`, а не errno-производную ошибку. | MUST | property-тест по всем методам и всем бэкендам |
| REQ-VFS-005 | `list` MUST отдавать первый батч не позже `cx.first_byte`; иначе `Timeout` и закрытие ресурсов. | MUST | тест с искусственно медленным бэкендом (`hics-fm-testkit`) |
| REQ-VFS-006 | Размер батча листинга MUST быть в диапазоне 256…4096; значения вне диапазона отклоняются с `InvalidArgument`. | MUST | unit-тест границ |
| REQ-VFS-007 | Реестр MUST поддерживать несколько бэкендов на одну схему с приоритетом и пользовательский override. | MUST | тест: регистрация двух бэкендов `sftp`, проверка порядка |
| REQ-VFS-008 | Отсутствие бэкенда для схемы MUST давать `BackendUnavailable` с именем схемы и причиной. | MUST | unit-тест |
| REQ-VFS-009 | `statx_batch` MUST возвращать частичные результаты: отказ по одному URI не отменяет остальные. | MUST | тест: 100 URI, 10 несуществующих |
| REQ-VFS-010 | Все ошибки MUST быть `VfsError` из `ARCH-SKELETON §F`; `io::Error` не протекает через публичный API. | MUST | `#![deny(clippy::result_large_err)]` + grep по `io::Error` в публичных сигнатурах |
| REQ-VFS-011 | `FileHandle` MUST быть непрозрачным для вызывающего; downcast разрешён только внутри крейта бэкенда. | MUST | compile-fail тест |
| REQ-VFS-012 | `close` MUST быть идемпотентным и не возвращать ошибку, если дескриптор уже закрыт. | SHOULD | unit-тест двойного закрытия |
| REQ-VFS-013 | Каждая операция MUST логировать `op_id`, схему, длительность и результат в `tracing` на уровне `debug`. | MUST | проверка лога в интеграционном тесте |
| REQ-VFS-014 | Бэкенды MUST быть `Send + Sync + 'static` и не использовать `thread_local` для состояния соединения. | MUST | bound в трейте + тест с `Arc<dyn VfsBackend>` |

## 5. `Uri`

### 5.1 Грамматика

```
uri        = scheme "://" authority path [ "?" query ]
scheme     = 1*( ALPHA / DIGIT / "+" / "-" / "." )   ; канонизируется в lower-case
authority  = "" / host [ ":" port ]                  ; userinfo ЗАПРЕЩЁН
host       = IPv6-literal / reg-name                 ; reg-name в lower-case, IDNA — нет
path       = *( "/" segment )                        ; ведущий "/" обязателен, кроме file
segment    = *( pchar )                              ; pchar = unreserved / pct-encoded / sub-delims / ":" / "@"
query      = *( pchar / "/" / "?" )                  ; только у search://, recent://
```

Примеры канонических форм:

```
file:///home/user/Документы/отчёт 2026.pdf   →  file:///home/user/%D0%94%D0%BE%D0%BA…/…
sftp://files.example.org:2222/var/www        →  sftp://files.example.org:2222/var/www
smb://nas/share/Docs/report.docx             →  smb://nas/share/Docs/report.docx
archive:///home/u/a.zip!/src/main.rs         →  archive:///home/u/a.zip!/src/main.rs
search://01J8Z3QK0V/0                        →  search://01J8Z3QK0V/0
trash:///report.docx                         →  trash:///report.docx
```

Отклонения от RFC 3986, которые фиксируются явно:

1. **`!` как разделитель вложенности архива.** `archive://<uri-архива>!<внутренний путь>`.
   `!` допустим в `segment` по RFC, но его трактовка как разделителя —
   наше расширение. Экранирование: `%21` внутри имени.
2. **Байтовая прозрачность.** Path-сегменты кодируются побайтово; строка
   `Uri` не обязана быть валидным UTF-8 после percent-декодирования. Это
   осознанное отклонение: имена в Linux — произвольные байты (§5.4).
3. **Пустой authority для `file://`** обязателен (`file:///path`, не
   `file://localhost/path`). `localhost` принимается на входе и канонизируется
   в пустой.

### 5.2 Канонизация

Функция `Uri::canonicalize` идемпотентна: `f(f(x)) == f(x)`. Правила по порядку:

1. scheme → lower-case; неизвестная схема не отбрасывается, а помечается
   `Scheme::Other`.
2. Пустой путь → `/`. Хвостовой `/` снимается, кроме корня.
3. `.` и `..` в `path` **не** разрешаются лексически для сетевых схем
   (сервер может иметь другую семантику); для `file://` — разрешаются
   лексически, без обращения к ФС.
4. Percent-кодирование нормализуется: `%7e` → `~` (unreserved-символы
   декодируются), `%2f` в сегменте **не** декодируется в `/`, hex — upper-case.
5. Двойные `//` в пути схлопываются, кроме позиции после scheme.
6. Порт: `:22` для `sftp` и `:21` для `ftp` — дефолтные, снимаются.
7. Unicode: NFC/NFD **не** нормализуется (это работа i18n-слоя, документ 21);
   байты сохраняются как есть.

```rust
impl Uri {
    pub fn parse(input: &str) -> Result<Uri, UriError>;
    pub fn from_parts(scheme: Scheme, authority: &str, path_bytes: &[u8]) -> Uri;
    pub fn scheme(&self) -> Scheme;
    pub fn authority(&self) -> &str;
    /// Сырые байты пути (после percent-декодирования). Именно это уходит
    /// в `openat`, а не `str`.
    pub fn path_bytes(&self) -> Cow<'_, [u8]>;
    pub fn parent(&self) -> Option<Uri>;
    pub fn join(&self, name: &EntryName) -> Result<Uri, UriError>;
    pub fn file_name(&self) -> Option<EntryName>;
    pub fn with_query(&self, q: &str) -> Uri;
    pub fn to_local_path(&self) -> Result<PathBuf, UriError>; // только Scheme::File
}
```

### 5.3 Кодирование: `#`, `?`, `%`, юникод

| Символ | В path-сегменте | Причина |
|---|---|---|
| `#` | `%23` | иначе трактуется как fragment |
| `?` | `%3F` | иначе начинает query |
| `%` | `%25` | иначе ломает декодирование (двойное) |
| пробел | `%20` | не `+`: `+` — легальный символ имени файла |
| `/` | разделитель, в имени → `%2F` | единственный запрещённый байт имени |
| `\0` | невозможен | ядро не допускает в именах |
| `:` `@` `!` `$` `&` `'` `(` `)` `*` `+` `,` `;` `=` | как есть (sub-delims) | не конфликтуют |
| `<` `>` `"` `{` `}` `\|` `\` `^` `[` `]` `` ` `` | `%XX` | не входят в разрешённый набор, ломают некоторые парсеры |
| не-ASCII (UTF-8) | не кодируется | читаемость логов и адресной строки; декодирование и так побайтовое |

Функция кодирования одна на весь проект (`hics-fm-vfs::uri::encode_segment`),
чтобы не было расхождений между адресной строкой, CLI и D-Bus.

### 5.4 Не-UTF-8 имена

Имя файла в Linux — последовательность байт, кроме `/` и `\0`
(`ARCH-SKELETON §B`). Пример: `b"\xff\xfe.txt"` (результат распаковки
архива в cp866). Такое имя нельзя представить в `String`.

Решение: `Uri` хранит percent-кодированные байты (`%FF%FE.txt`), функция
`path_bytes()` возвращает `Cow<[u8]>` без потерь. Проверка round-trip
обязательна:

```rust
#[test]
fn non_utf8_roundtrip() {
    let raw = b"/tmp/\xff\xfe.txt";
    let uri = Uri::from_parts(Scheme::File, "", raw);
    assert_eq!(uri.path_bytes().as_ref(), raw);
    assert_eq!(uri.as_str(), "file:///tmp/%FF%FE.txt");
}
```

Для отображения в UI слой i18n делает `QString::fromUtf8` с заменой
невалидных последовательностей на U+FFFD **только в тексте**, никогда не
в обратном направлении. Сортировка и поиск используют байты (документ 21).

### 5.5 Почему `Uri` ≠ `PathBuf`

| Свойство | `PathBuf` | `Uri` |
|---|---|---|
| Схема и хост | нет | есть |
| Кодирование | платформенное, неявное | явное, обратимое |
| Годен для сети | нет | да |
| Хэшируемый стабильный ключ кэша | да, но с оговорками | да, канонический вид |
| Сериализация в конфиг/лог/буфер обмена | теряет смысл вне машины | переносима |
| Разрешение от CWD | неявное (`Path::new("a")`) | невозможно по конструкции |
| Не-UTF-8 | представлено (`OsString`) | представлено (percent-байты) |
| Сравнение | побайтовое | побайтовое после канонизации |

Конвертация ровно в двух местах:

1. **Вход в бэкенд:** `Uri::to_local_path()` / `path_bytes()` → `openat`/`statx`.
   Только для `Scheme::File` и `Scheme::Trash`.
2. **Выход из системных API:** `std::env::args`, `recently-used.xbel`,
   `XDG`-переменные, `QFileDialog`-результаты → `Uri::from_parts(File, …)`.
   Обратный путь (`PathBuf → Uri`) запрещён вне этих двух мест и проверяется
   `grep` в CI по `Uri::from_parts` (список разрешённых файлов — whitelist).

`PathBuf` MUST NOT появляться в публичных сигнатурах `hics-fm-vfs`.

### 5.6 Требования

| ID | Требование | Ур. | Проверка |
|---|---|---|---|
| REQ-VFS-015 | `Uri::canonicalize` MUST быть идемпотентной и сохранять семантику пути. | MUST | property-тест: 10 000 случайных имён, `f(f(x))==f(x)` |
| REQ-VFS-016 | Round-trip «байты имени → Uri → байты» MUST быть без потерь для любых байтов, кроме `/` и `\0`. | MUST | proptest по случайным байтовым строкам |
| REQ-VFS-017 | `#`, `?`, `%` в именах MUST кодироваться и MUST NOT менять структуру URI. | MUST | табличные тесты |
| REQ-VFS-018 | Публичный API `hics-fm-vfs` MUST NOT содержать `PathBuf`/`&Path`. | MUST | compile-fail + `grep -rn "PathBuf" crates/hics-fm-vfs/src/public` |
| REQ-VFS-019 | `Uri` MUST NOT содержать пароль или иные секреты в userinfo; попытка парсинга такого URI MUST давать `UriError::CredentialsForbidden`. | MUST | unit-тест `sftp://u:p@h/` |
| REQ-VFS-020 | Host в `authority` MUST канонизироваться в lower-case; IDNA-преобразование MUST NOT выполняться. | SHOULD | unit-тест |
| REQ-VFS-021 | `Uri::join` MUST отклонять имена, содержащие `/` или `\0`, с `InvalidName`. | MUST | unit-тест |
| REQ-VFS-022 | `Uri` MUST быть `Clone` за O(1) (`Arc<str>`) и `Hash + Eq`. | SHOULD | bench: 1 млн клонирований < 20 ms `[ТРЕБУЕТ ЗАМЕРА]` |
| REQ-VFS-023 | Для `file://` лексическое разрешение `..` MUST NOT выходить выше корня. | MUST | unit-тест `file:///../etc` |
| REQ-VFS-024 | Строковое представление `Uri` MUST быть стабильным между версиями (входит в формат undo-журнала и закладок). | MUST | golden-тесты |

## 6. Локальный бэкенд `hics-fm-backend-local`

### 6.1 Структура

```rust
pub struct LocalBackend {
    /// Пул блокирующих потоков: `clamp(ncpu, 2, 8)` (`ARCH-SKELETON §C`).
    pool: Arc<BlockingPool>,
    /// Один io_uring на процесс, разделяемый бэкендом (не на операцию).
    ring: OnceCell<Arc<IoUring>>,
    mounts: Arc<MountTable>,
    limits: FsLimits,          // NAME_MAX, PATH_MAX, inotify-бюджет
    caps_cache: DashMap<(u64, u64), VfsCapabilities>, // (dev, mnt_id) → caps
}
```

Состояние на том не хранится в самом бэкенде: всё, что нужно помнить —
это кэши (`CacheSet`) и таблица монтирований.

### 6.2 Листинг каталога

Открытие: `openat(dirfd_parent, name, O_RDONLY|O_DIRECTORY|O_CLOEXEC|O_NOFOLLOW)`.
`O_NOFOLLOW` обязателен: листинг симлинка на каталог — это ошибка вызывающего,
он должен был сделать `stat(follow)` и решить сам. Для корня тома `dirfd_parent`
= `AT_FDCWD` и путь абсолютный (единственное место, где допустим абсолютный
путь — вход в том).

Чтение: `getdents64` в выровненный буфер.

```rust
const DENTS_BUF: usize = 64 * 1024;      // обоснование ниже
const DENTS_BUF_MAX: usize = 256 * 1024;

#[repr(C)]
struct LinuxDirent64 {
    d_ino: u64,
    d_off: i64,
    d_reclen: u16,
    d_type: u8,
    // далее d_name: NUL-terminated, выровнено до d_reclen
}

const D_NAME_OFF: usize = 19; // 8 + 8 + 2 + 1

pub struct DirReader {
    fd: OwnedFd,
    buf: AlignedBuf,        // выравнивание 8, чтобы читать записи без unaligned-трюков
    filled: usize,
    pos: usize,
    eof: bool,
}

impl DirReader {
    /// Возвращает следующую пачку имён + d_type. Не делает stat.
    fn next_chunk(&mut self, out: &mut Vec<(u64, u8, EntryName)>) -> io::Result<usize> {
        out.clear();
        loop {
            while self.pos < self.filled {
                let p = self.buf.as_ptr().add(self.pos);
                // SAFETY: ядро пишет корректные linux_dirent64 подряд;
                // мы проверяем d_reclen до чтения имени.
                let reclen = unsafe { (*(p as *const LinuxDirent64)).d_reclen } as usize;
                if reclen == 0 || self.pos + reclen > self.filled { break; }
                let d_ino = unsafe { (*(p as *const LinuxDirent64)).d_ino };
                let d_type = unsafe { (*(p as *const LinuxDirent64)).d_type };
                let name_area = unsafe {
                    std::slice::from_raw_parts(p.add(D_NAME_OFF), reclen - D_NAME_OFF)
                };
                let name_len = name_area.iter().position(|&b| b == 0).unwrap_or(0);
                let name = &name_area[..name_len];
                self.pos += reclen;
                if name == b"." || name == b".." { continue; }
                out.push((d_ino, d_type, EntryName::from_bytes(name)));
                if out.len() == 512 { return Ok(out.len()); }
            }
            if self.eof { return Ok(out.len()); }
            self.pos = 0;
            self.filled = rustix::fs::getdents64(&self.fd, &mut self.buf[..])?;
            if self.filled == 0 { self.eof = true; return Ok(out.len()); }
        }
    }
}
```

Обоснование размера буфера:

- 64 КиБ — компромисс: один `getdents64` на типичном каталоге (10k записей
  ext4, ~48 байт на запись) возвращает ~1300 записей, что соответствует
  одному батчу модели; syscall-стоимость (~1.5 µs) амортизируется.
- Нижняя граница 32 КиБ (как в glibc `readdir`) — уже даёт 500+ записей,
  но требует вдвое большего числа syscall'ов на больших каталогах.
- Верхняя граница 256 КиБ: дальше выигрыш < 5 % `[ТРЕБУЕТ ЗАМЕРА]`, зато
  растёт время до первого батча (нужно заполнить весь буфер, если каталог
  большой) и портится отзывчивость отмены.
- `F-07` подтверждает диапазон 32–256 КиБ.

`d_type` и fallback:

| `d_type` | Действие |
|---|---|
| `DT_REG`, `DT_DIR`, `DT_LNK`, `DT_FIFO`, `DT_SOCK`, `DT_CHR`, `DT_BLK` | тип известен, `statx` не нужен для сортировки/иконки |
| `DT_UNKNOWN` (0) | нужен `statx`; типично для некоторых FUSE, NFS, старых сетевых ФС |
| `d_ino == 0` | запись «сломана»/невалидна на некоторых FUSE — пропускаем |

При `DT_UNKNOWN` бэкенд собирает список имён и делает батч-`statx` (§6.4).
Если доля `DT_UNKNOWN` в каталоге > 90 %, батч-`statx` выполняется для всех
записей без исключения — иначе получаются «дыры» в типах.

### 6.3 `statx`

```rust
const STATX_WANT: u32 = rustix::fs::StatxFlags::BASIC_STATS.bits()
    | rustix::fs::StatxFlags::BTIME.bits()
    | rustix::fs::StatxFlags::MNT_ID.bits();

const AT_STATX_DONT_SYNC: u32 = 0x4000;
const AT_SYMLINK_NOFOLLOW: u32 = 0x0100;

fn statx_at(dirfd: BorrowedFd<'_>, name: &CStr, follow: Follow) -> io::Result<StatxLike> {
    let flags = match follow {
        Follow::NoFollow => AT_SYMLINK_NOFOLLOW | AT_STATX_DONT_SYNC,
        // DONT_SYNC: для сетевых ФС не ждём ревалидации атрибутов у сервера;
        // при явном «обновить» (F5) используем FORCE_SYNC.
        Follow::Follow => AT_STATX_DONT_SYNC,
    };
    let mut stx = rustix::fs::Statx::default();
    rustix::fs::statx(dirfd, name, AtFlags::from_bits_truncate(flags),
                      StatxFlags::from_bits_truncate(STATX_WANT), &mut stx)?;
    Ok(StatxLike::from_statx(&stx))
}
```

Почему именно эта маска:

- `STATX_BASIC_STATS` (0x7ff) — тип, права, nlink, uid/gid, atime/mtime/ctime,
  ino, size, blocks. Без неё придётся делать `lstat` + `fstatat`, то есть
  два syscall'а и расхождение по времени.
- `STATX_BTIME` (0x800) — дата создания; нужна для колонки «Создан» и для
  эвристики identity (§6.6). На ФС без btime ядро просто не выставит бит
  в `stx_mask` — это нормальный путь, а не ошибка.
- `STATX_MNT_ID` (0x1000) — идентификатор монтирования. Даёт ответ на вопрос
  «на каком томе файл» без разбора строк путей и без гонок с umount.
- `AT_STATX_DONT_SYNC` — не запрашивать у сервера ревалидацию; для NFS это
  разница между 0.1 ms и 5 ms на файл. При явном обновлении (F5, «Показать
  информацию») используется `AT_STATX_FORCE_SYNC`.
- `AT_SYMLINK_NOFOLLOW` — по умолчанию для листинга: тип записи должен быть
  `symlink`, а не тип цели.

`STATX_MNT_ID_UNIQUE` (0x4000, Linux 5.17+) запрашивается дополнительно,
если ядро его поддерживает: 32-битный `stx_mnt_id` переполняется при
перемонтированиях в долгоживущей сессии. Определение — один пробный вызов
при старте.

### 6.4 Батчирование `statx` через io_uring

```rust
pub struct StatxBatcher {
    ring: Arc<IoUring>,
    max_inflight: usize,   // 256
    // Собственный буфер под CString-пути, чтобы не аллоцировать на каждый SQE.
    paths: Vec<CString>,
    results: Vec<StatxBuf>,
}

impl StatxBatcher {
    pub async fn run(&mut self, dirfd: RawFd, names: &[EntryName], cx: &OpContext)
        -> Result<Vec<Result<StatxLike>>>
    {
        let mut out = Vec::with_capacity(names.len());
        let mut next = 0usize;
        let mut inflight = 0usize;
        while next < names.len() || inflight > 0 {
            cx.check()?;
            while inflight < self.max_inflight && next < names.len() {
                let sqe = self.ring.submission().push()?;
                // IORING_OP_STATX: dirfd + относительный путь + маска.
                io_uring::opcode::Statx::new(
                    io_uring::types::Fd(dirfd),
                    self.paths[next].as_ptr(),
                    self.results[next].as_mut_ptr(),
                )
                .flags(AT_STATX_DONT_SYNC)
                .mask(STATX_WANT)
                .build()
                .user_data(next as u64)
                .push(sqe);
                next += 1;
                inflight += 1;
            }
            self.ring.submit()?;
            let cqe = self.ring.completion().next().await?;
            inflight -= 1;
            let idx = cqe.user_data() as usize;
            out.push(StatxLike::from_cqe(idx, cqe.result()));
        }
        Ok(out)
    }
}
```

Решения и их обоснование:

- **Один ring на процесс, а не на операцию.** Создание ring'а — это
  `mmap` трёх колец и несколько syscall'ов; на операцию это дороже, чем
  выигрыш. Ring создаётся лениво при первом батче и живёт до выхода.
- **Глубина ring'а 512, in-flight ≤ 256.** 256 — эмпирический предел, после
  которого на NVMe очередь блочного уровня уже насыщена, а задержка
  completion'ов растёт `[ТРЕБУЕТ ЗАМЕРА]`. 512 даёт запас, чтобы не упираться
  в `EBUSY` при подаче.
- **SQPOLL — нет.** Три причины: (1) поток SQPOLL крутится в busy-poll и
  сжигает целое ядро на десктопе, который 95 % времени простаивает —
  это несовместимо с бюджетом энергопотребления и с `nice`-моделью
  `ARCH-SKELETON §C`; (2) включение требует привилегий в части конфигураций
  и добавляет ветку отказа; (3) для нашего профиля (всплески по 10–100 тыс.
  `statx` при листинге, затем тишина) выигрыш SQPOLL не превышает стоимости
  пробуждения потока `[ТРЕБУЕТ ЗАМЕРА]`. Вместо него используются
  `IORING_SETUP_COOP_TASKRUN | IORING_SETUP_DEFER_TASKRUN`
  (`IORING_SETUP_SINGLE_ISSUER` — только если все SQE подаёт один поток),
  которые убирают лишние `io_uring_enter`-пробуждения без выделенного ядра.
- **Fallback.** Если `io_uring_setup` вернул `ENOSYS`/`EPERM` (seccomp в
  контейнере, старый kernel) — используется потоковый `statx` с параллелизмом
  `clamp(ncpu, 2, 8)` через `spawn_blocking`. Выбор фиксируется один раз
  при старте и логируется (`HICS_FM_LOG=info`).
- **`IORING_OP_GETDENTS`** (Linux 6.8+) используется, если доступен: он
  убирает копирование записей в user space. Проверка — пробная подача одной
  операции; при `EINVAL` — путь через `getdents64`.
- **Отмена** — `IORING_OP_ASYNC_CANCEL` по `user_data`, затем ожидание
  completion'ов с таймаутом 50 ms; по истечении ring пересоздаётся
  (незавершённые операции на файловых дескрипторах безопасны, но
  переиспользовать ring с «висящими» CQE нельзя).

### 6.5 fd-relative операции и `openat2`

Все операции выполняются относительно открытого каталога. Абсолютный путь
разрешается только один раз — при входе в том (`openat(AT_FDCWD, mount_root, …)`).

Правила:

| Операция | Syscall | Флаги |
|---|---|---|
| открыть файл в каталоге | `openat2` | `RESOLVE_BENEATH \| RESOLVE_NO_MAGICLINKS` |
| открыть без разыменования симлинков | `openat2` | `RESOLVE_BENEATH \| RESOLVE_NO_SYMLINKS` |
| создать файл | `openat` | `O_CREAT\|O_EXCL\|O_CLOEXEC`, mode 0666 & ~umask |
| атомарно создать без имени | `openat` | `O_TMPFILE\|O_CLOEXEC`, затем `linkat(AT_EMPTY_PATH)` |
| удалить | `unlinkat` | `0` или `AT_REMOVEDIR` |
| переименовать | `renameat2` | `RENAME_NOREPLACE` / `RENAME_EXCHANGE` |
| изменить права | `fchmodat2` (6.6+) / `fchmod` по fd | `AT_SYMLINK_NOFOLLOW` |
| изменить время | `utimensat` | `AT_SYMLINK_NOFOLLOW` |
| stat | `statx` | `AT_STATX_DONT_SYNC`, `AT_SYMLINK_NOFOLLOW` |

```rust
/// Безопасное открытие объекта внутри каталога-якоря.
fn open_beneath(anchor: BorrowedFd<'_>, rel: &CStr, flags: OFlags, mode: Mode)
    -> Result<OwnedFd, VfsError>
{
    let how = OpenHow::new()
        .flags(flags | OFlags::CLOEXEC)
        .mode(mode)
        .resolve(ResolveFlags::BENEATH | ResolveFlags::NO_MAGICLINKS);
    match openat2(anchor, rel, &how) {
        Ok(fd) => Ok(fd),
        // RESOLVE_BENEATH может вернуть EAGAIN при гонке с rename каталога:
        // спека прямо предписывает повторить попытку.
        Err(Errno::AGAIN) => retry_openat2(anchor, rel, &how),
        Err(Errno::EXDEV) => Err(VfsError::PermissionDenied { /* выход за якорь */ }),
        Err(e) => Err(map_errno(e)),
    }
}
```

- `RESOLVE_BENEATH` — запрет выхода за пределы каталога-якоря (в том числе
  через `..` и через симлинк). Основной режим для всех операций внутри тома.
- `RESOLVE_NO_SYMLINKS` — для операций, где симлинк недопустим по смыслу:
  рекурсивное удаление, обход дерева, любая запись в файл по имени.
- `RESOLVE_IN_ROOT` — для архивов и FUSE-моста (§17.6): путь трактуется как
  относительный от корня «песочницы», `..` за корень не выходит, и это
  не ошибка, а нормализация. Взаимоисключим с `RESOLVE_BENEATH`.
- `RESOLVE_NO_XDEV` — для обхода дерева, который не должен проваливаться в
  другие монтирования (например, сканирование размера папки).

### 6.6 Симлинки, `ELOOP`, identity

| Случай | Поведение |
|---|---|
| симлинк в листинге | тип `symlink`, `symlink_target` заполняется `readlinkat` (не более 4095 байт; длиннее — обрезается с флагом `TRUNCATED`) |
| битый симлинк | `stat(follow)` → `ENOENT` ⇒ `flags \|= BROKEN_LINK`, показывается как файл со специальной иконкой; НЕ ошибка листинга |
| цикл `a → b → a` | `stat(follow)` → `ELOOP` (после 40 переходов) ⇒ `VfsError::Io{ ELOOP }` → UI: «циклическая ссылка» |
| симлинк на каталог в дереве | раскрывается только по явному действию пользователя; в древовидном режиме — с защитой от повторного входа по `(dev,ino)` посещённых |
| симлинк на другой том | `stat(follow)` вернёт другой `mnt_id`; переход помечается как «переход на другой том» |

Identity:

```rust
/// «Тот же файл» = совпадают (dev, ino). НО: ino может быть переиспользован
/// после удаления, а на некоторых ФС (FAT/exFAT) ino синтетический.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct FileIdentity { pub dev: u64, pub ino: u64, pub btime: Option<Timestamp> }

impl FileIdentity {
    /// Строгое сравнение: dev+ino+btime (если btime есть у обоих).
    pub fn same(&self, other: &Self) -> bool {
        if self.dev != other.dev || self.ino != other.ino { return false; }
        match (self.btime, other.btime) {
            (Some(a), Some(b)) => a == b,
            _ => true, // btime нет — доверяем паре (dev,ino)
        }
    }
}
```

Hardlink identity: два имени с одинаковым `(dev, ino)` и `nlink > 1` —
жёсткие ссылки на один inode. Это используется в UI (значок «ссылка»,
предупреждение при удалении) и в движке копирования (не копировать дважды
один inode в пределах одной операции — оптимизация с сохранением семантики
через `linkat`).

Точка монтирования:

- `st_dev` меняется при переходе на другое монтирование, но **не** различает
  bind-mount того же тома и btrfs-сабтома.
- `stx_mnt_id` различает монтирования точно. Поэтому «перешли ли мы на другой
  том» решается сравнением `mnt_id`, а «тот же ли это inode» — парой `(dev, ino)`.
- Оба поля хранятся в `StatxLike` и в `EntryMeta`; UI не вычисляет это сам.

### 6.7 Определение ФС: `statfs` и таблица magic

```rust
fn classify(st: &rustix::fs::StatFs) -> FsType {
    match st.f_type as u64 {
        0xEF53          => FsType::Ext4,     // ext2/ext3/ext4
        0x9123_683E     => FsType::Btrfs,
        0x5846_5342     => FsType::Xfs,      // 'XFSB'
        0x0102_1994     => FsType::Tmpfs,
        0x0000_4D44     => FsType::Vfat,     // msdos/vfat
        0x2011_BAB0     => FsType::Exfat,
        0x5346_544E     => FsType::Ntfs,     // 'NTFS' (ntfs3 и старый ntfs)
        0x0000_6969     => FsType::Nfs,
        0xFF53_4D42     => FsType::Cifs,     // SMB_SUPER_MAGIC
        0x6573_5546     => FsType::Fuse,     // 'FUSE'
        0x794C_7630     => FsType::OverlayFs,// 'overlayfs'
        0x7371_7368     => FsType::SquashFs,
        0x0000_9660     => FsType::Iso9660,
        0x9FA0          => FsType::Proc,
        0x6265_6572     => FsType::SysFs,
        0x6367_7270     => FsType::Cgroup2,
        0x0027_E0EB     => FsType::Cgroup1,
        0x0000_1373     => FsType::DevTmpFs,
        0x8584_58F6     => FsType::RamFs,
        0x0102_1997     => FsType::NineP,
        0x2FC1_2FC1     => FsType::Zfs,
        0x00C3_6400     => FsType::Ceph,
        _               => FsType::Unknown,
    }
}
```

Магические числа — из `linux/magic.h` (`include/uapi/linux/magic.h`).

| ФС | magic | reflink | sparse | xattr | btime | следствие для стратегии копирования |
|---|---|---|---|---|---|---|
| ext4 | `0xEF53` | нет (кроме патчей) | да | да (user.*) | только при `extra_isize` | `copy_file_range` даёт ускорение только внутри ФС; мелкие файлы — батч |
| btrfs | `0x9123683E` | да | да | да | да | `FICLONE` первым делом; копия «мгновенная» |
| XFS | `0x58465342` | при `reflink=1` | да | да | да | `FICLONE`, при `EOPNOTSUPP` → `copy_file_range` |
| tmpfs | `0x01021994` | нет | да | ограниченно (`trusted.*` нужен CAP) | нет | всё в память; копирование = memcpy; `ENOSPC` при исчерпании |
| vfat | `0x4D44` | нет | нет | нет | нет | нет прав/владельца, `2 s` гранулярность mtime, регистронезависимость |
| exfat | `0x2011BAB0` | нет | нет | нет | да (Create) | нет POSIX-прав; время в UTC (в отличие от vfat) |
| ntfs3 | `0x5346544E` | нет | да | да (`user.*` через `ntfs3`) | да | ACL/права — эмуляция; имена в UTF-16 → конвертация |
| NFS | `0x6969` | серверный COPY (v4.2) | да | да | обычно нет | `AT_STATX_DONT_SYNC` обязателен; ждать `ESTALE` |
| CIFS | `0xFF534D42` | серверный COPY | частично | да | нет | нет POSIX-прав; `rename` не атомарен на некоторых серверах |
| FUSE | `0x65735546` | зависит от реализации | зависит | зависит | зависит | `d_type` часто `DT_UNKNOWN`; таймауты атрибутов — на стороне демона |
| overlayfs | `0x794C7630` | копия в upper | да | да | от lower | `copy_file_range` может «материализовать» файл в upper; `st_dev` один на всё |

Практическое следствие: `FsType` — часть `VfsCapabilities` (вычисляется один
раз на `(dev, mnt_id)`), и движок копирования (документ 07) выбирает стратегию
по паре `(FsType src, FsType dst)`.

### 6.8 Проба возможностей ФС

Возможности нельзя вывести только из `f_type`: btrfs с `nodatacow`,
XFS с `reflink=0`, ext4 с выключенными xattr'ами, tmpfs с `user_xattr`.
Поэтому — активная проба в **том же** каталоге (не в `/tmp`!), в подкаталоге
`.hics-probe-<pid>-<rand>`, с немедленной уборкой.

```rust
pub struct FsProbe { dir: OwnedFd, created: Vec<OsString> }

impl FsProbe {
    /// FICLONE: клонируем 4 КиБ файл. Успех → REFLINK.
    fn probe_reflink(&mut self) -> bool {
        let src = self.create_temp("src", 4096)?;
        let dst = self.create_temp("dst", 0)?;
        // FICLONE = _IOW(0x94, 9, int)
        ioctl_ficlone(dst.as_fd(), src.as_fd()).is_ok()
    }

    /// SEEK_HOLE/SEEK_DATA: создаём файл с дырой, ищем.
    fn probe_sparse(&mut self) -> bool {
        let f = self.create_temp("hole", 0)?;
        ftruncate(&f, 1 << 20)?;
        write_at(&f, &[1u8; 4096], 0)?;
        lseek(&f, 0, SeekFrom::Data).is_ok() && lseek(&f, 0, SeekFrom::Hole).is_ok()
    }

    /// xattr: setxattr("user.hics.probe") + getxattr + removexattr.
    fn probe_xattr(&mut self) -> bool { /* … */ }

    /// POSIX ACL: setxattr("system.posix_acl_access") — требует правого формата.
    fn probe_acl(&mut self) -> bool { /* … */ }

    /// btime: statx свежесозданного файла с STATX_BTIME.
    fn probe_btime(&mut self) -> bool {
        let f = self.create_temp("bt", 0)?;
        let stx = statx_fd(&f, StatxFlags::BTIME)?;
        stx.stx_mask & 0x800 != 0
    }

    /// Максимальная длина имени: fpathconf(_PC_NAME_MAX) на этом каталоге.
    fn name_max(&self) -> u32 { /* fpathconf */ }
}
```

Правила пробы:

1. Проба выполняется **один раз на `(dev, mnt_id)`** за сессию, результат
   кэшируется в `caps_cache`. Стоимость — до 8 syscall'ов + 4 файла.
2. Проба MUST NOT выполняться на read-only томе для пишущих возможностей —
   они сразу `false`.
3. Если создание пробного файла запрещено (каталог только для чтения для
   пользователя), все пишущие возможности = `false`, и это не ошибка.
4. Проба `FICLONE` в `/tmp` запрещена: она отвечает про tmpfs, а не про
   целевой том. Это классическая ошибка (см. `F-02`, где reflink — свойство
   пары ФС).
5. Результат пробы никогда не «повышает» возможности, заявленные ядром как
   отсутствующие: `openat2` с `RESOLVE_BENEATH` на ядре < 5.6 → `ENOSYS`,
   и это фиксируется в диагностике, а не маскируется.

### 6.9 Требования

| ID | Требование | Ур. | Проверка |
|---|---|---|---|
| REQ-VFS-025 | Листинг MUST использовать `openat`/`openat2` с `O_DIRECTORY\|O_CLOEXEC\|O_NOFOLLOW` и `getdents64`, а не `readdir(3)`. | MUST | code review + `strace -f` в тесте |
| REQ-VFS-026 | Буфер `getdents64` MUST быть 64 КиБ по умолчанию, в диапазоне 32…256 КиБ, конфигурируемо. | SHOULD | unit-тест конфигурации |
| REQ-VFS-027 | При `DT_UNKNOWN` MUST выполняться `statx` (батчем), а не `lstat` по одному. | MUST | тест на tmpfs/FUSE-моке, счётчик syscall'ов |
| REQ-VFS-028 | `statx` MUST запрашивать `STATX_BASIC_STATS\|STATX_BTIME\|STATX_MNT_ID` и `AT_STATX_DONT_SYNC`, кроме явного обновления. | MUST | `strace`-проверка маски в интеграционном тесте |
| REQ-VFS-029 | Батч-`statx` MUST использовать io_uring при его доступности и MUST иметь рабочий fallback без io_uring. | MUST | тест с `HICS_FM_DISABLE_IO_URING=1` |
| REQ-VFS-030 | Число незавершённых операций io_uring MUST быть ≤ 256 на процесс. | MUST | unit-тест счётчика + assert |
| REQ-VFS-031 | SQPOLL MUST NOT использоваться. | MUST | grep по `IORING_SETUP_SQPOLL` |
| REQ-VFS-032 | Все операции внутри тома MUST быть fd-relative; абсолютный путь допустим только при входе в том. | MUST | `strace`-аудит: нет `open("/…")` после первого |
| REQ-VFS-033 | Открытия MUST использовать `openat2` с `RESOLVE_BENEATH\|RESOLVE_NO_MAGICLINKS`; при `EAGAIN` — повтор (не более 3 раз). | MUST | тест с гонкой rename каталога |
| REQ-VFS-034 | Рекурсивный обход MUST использовать `RESOLVE_NO_XDEV`, если операция не должна пересекать границы монтирований. | SHOULD | тест с bind-mount внутри дерева |
| REQ-VFS-035 | Битый симлинк MUST отдаваться как запись с флагом `BROKEN_LINK`, а не как ошибка листинга. | MUST | тест с `ln -s /nonexistent` |
| REQ-VFS-036 | Цикл симлинков MUST давать `VfsError::Io{ELOOP}` и не более 40 переходов. | MUST | тест `a→b→a` |
| REQ-VFS-037 | «Тот же файл» MUST определяться по `(dev, ino[, btime])`; сравнение только по пути запрещено. | MUST | property-тест на hardlink'ах |
| REQ-VFS-038 | Тип ФС MUST определяться по `f_type` из `fstatfs`, а при `Unknown` — по `fstype` из mountinfo. | MUST | тест на 6 ФС в `hics-fm-testkit` |
| REQ-VFS-039 | Возможности ФС (reflink, sparse, xattr, ACL, btime) MUST проверяться активной пробой в каталоге тома, а не в `/tmp`. | MUST | тест: проба на tmpfs не влияет на caps ext4-тома |
| REQ-VFS-040 | Результат пробы MUST кэшироваться на `(dev, mnt_id)` и сбрасываться при размонтировании. | MUST | unit-тест инвалидации |
| REQ-VFS-041 | Проба MUST NOT создавать файлы вне подкаталога с префиксом `.hics-probe-` и MUST удалять их за собой даже при ошибке. | MUST | тест с прерыванием пробы |
| REQ-VFS-042 | `NAME_MAX` MUST читаться через `fpathconf(_PC_NAME_MAX)` на каталоге, а не считаться равным 255. | SHOULD | тест на ФС с `NAME_MAX=143` (эмуляция) |
| REQ-VFS-043 | Лимиты `inotify` MUST читаться из `/proc/sys/fs/inotify/*` при старте. | MUST | unit-тест с мок-чтением |

## 7. Таблица монтирований

### 7.1 Источник и формат

На минимальном ядре **6.18** доступен новый mount API, и он — основной путь:

| Механизм | Ядро | Что даёт | Наш выбор |
|---|---|---|---|
| `statmount(2)` + `listmount(2)` | 6.8+ | структурированные данные о монтировании (id, parent, fstype, options, `mnt_id`), без парсинга текста, с масками полей | **основной** |
| `/proc/self/mountinfo` | всегда | текстовый формат, требует ручного разбора и раскодирования `\040`-последовательностей | fallback и кросс-проверка в тестах |
| `statx(..., STATX_MNT_ID_UNIQUE)` | 6.8+ | уникальный id монтирования для файла, устойчивый к перемонтированию | **основной** для атрибуции |

Fallback на `mountinfo` остаётся, потому что (а) он нужен для тестов и
кросс-проверки, (б) он позволяет работать на других дистрибутивах, если
пользователь собирает пакет под более старое ядро. Но **обязательным**
источником он больше не является.

Историческая справка: формат строки `mountinfo` (`proc(5)`) выглядит так, и
его разбор всё ещё обязан быть корректным:

```
36 35 98:0 /mnt1 /mnt2 rw,noatime master:1 - ext3 /dev/root rw,errors=continue
│  │  │    │     │      │         │        │   │      │       └─ super options
│  │  │    │     │      │         │        │   │      └───────── mount source
│  │  │    │     │      │         │        │   └──────────────── fstype
│  │  │    │     │      │         │        └──────────────────── разделитель " - "
│  │  │    │     │      │         └───────────────────────────── optional fields (0..n)
│  │  │    │     │      └─────────────────────────────────────── per-mount options
│  │  │    │     └────────────────────────────────────────────── mount point
│  │  │    └──────────────────────────────────────────────────── root внутри ФС
│  │  └───────────────────────────────────────────────────────── major:minor
│  └──────────────────────────────────────────────────────────── parent mount ID
└─────────────────────────────────────────────────────────────── mount ID
```

Экранирование: пробел → `\040`, tab → `\011`, newline → `\012`,
backslash → `\134`. Разбор MUST выполнять декодирование; разбор «по пробелам»
без учёта экранирования — дефект (каталог `/home/user/My Documents`
встречается у большинства пользователей).

```rust
pub struct MountEntry {
    pub mnt_id: u64,
    pub parent_id: u64,
    pub dev: u64,             // makedev(major, minor)
    pub root: Vec<u8>,        // байты, не String
    pub mount_point: Vec<u8>,
    pub options: MountOptions, // rw, noatime, relatime, nosuid, nodev, ro
    pub optional: Vec<(String, Option<String>)>, // shared:N, master:N, propagate_from:N
    pub fs_type: String,
    pub source: Vec<u8>,
    pub super_options: Vec<String>,
}

pub struct MountTable {
    /// Плоский снимок, отсортированный по длине mount_point (для префиксного поиска).
    entries: Vec<MountEntry>,
    /// Индекс по `mnt_id` для быстрого ответа «чей это файл» из `statx`.
    by_id: HashMap<u64, usize>,
    /// Индекс по `(major, minor)` для ответа без statx.
    by_dev: HashMap<u64, SmallVec<[usize; 2]>>,
    generation: u64,
}
```

### 7.2 Инвалидация

Три независимых источника, все обязательны:

```mermaid
sequenceDiagram
    participant K as Ядро
    participant I as inotify (mountinfo)
    participant N as Netlink (mount ns)
    participant P as polkit/udisks2
    participant MT as MountTable
    participant C as CacheSet
    participant UI as UI-баннер

    K->>I: IN_MODIFY /proc/self/mountinfo
    I->>MT: invalidate(reason=MountinfoChanged)
    K->>N: NETLINK_ROUTE multicast (опц.)
    N->>MT: invalidate(reason=Netlink)
    P->>MT: udisks2 InterfacesAdded/Removed
    P->>MT: invalidate(reason=Device)
    MT->>MT: перечитать файл целиком, diff по mnt_id
    MT->>C: evict(volume_id изменённых томов)
    MT->>UI: VolumeAdded / VolumeRemoved / VolumeChanged
```

1. **inotify на `/proc/self/mountinfo`.** Один watch, событие `IN_MODIFY`
   (и `IN_ATTRIB`). Это дешёвый и всегда доступный путь. Ограничение:
   `/proc` может не поддерживать inotify в некоторых конфигурациях — тогда
   только (2) и (3).
2. **Netlink `NETLINK_ROUTE` с группой `RTNLGRP_IPV4_IFADDR`-аналогом для
   монтирований.** Ядро не рассылает события монтирования через rtnetlink;
   фактический механизм — `fanotify`/`poll` на `/proc/self/mountinfo`
   и периодическая проверка. Поэтому (2) реализуется как `poll(2)` на
   mountinfo с интервалом 1000 ms **только когда окно активно**, плюс
   перечитывание по любому `stat`-промаху `mnt_id`.
3. **udisks2** (`org.freedesktop.UDisks2`) — для съёмных носителей:
   сигналы `InterfacesAdded`/`InterfacesRemoved` на `/org/freedesktop/UDisks2/block_devices/*`,
   свойства `IdUuid`, `IdLabel`, `Drive`, `Size`, `Filesystem.Type`,
   `MountPoints`. Даёт `VolumeId` и человекочитаемое имя даже до того, как
   ядро обновило mountinfo.

Кэш `MountTable` инвалидируется целиком (файл маленький: 50–300 строк на
типичной системе, 2–10 КиБ). Diff по `mnt_id` порождает события
`VolumeAdded`/`VolumeRemoved`/`VolumeChanged` для UI.

Перечитывание mountinfo на каждую файловую операцию — **запрещено**:
`F-01` прямо называет это одним из трёх источников накладных расходов,
которые дали 20-кратное отставание KIO от `cp`. Таблица живёт в памяти
и обновляется только по событиям.

### 7.3 `VolumeId`

```rust
/// Устойчивый идентификатор тома. Переживает перемонтирование и перезагрузку.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct VolumeId(pub u32);

pub fn volume_id(entry: &MountEntry, udisks: Option<&UdisksInfo>) -> VolumeId {
    // 1. UUID файловой системы (udisks2 IdUuid / /dev/disk/by-uuid) — лучший ключ.
    // 2. Иначе: label + fstype + major:minor + root.
    // 3. Иначе: hash(mount_point + fstype + source).
    // mnt_id НЕ используется: он меняется при каждом перемонтировании.
}
```

Таблица полей:

| Поле `VolumeId` берётся из | Когда |
|---|---|
| `IdUuid` (udisks2) | съёмные носители, LUKS, разделы с UUID |
| `by-uuid` symlink | статические разделы без udisks2 |
| `label + fstype + dev` | FAT без UUID, tmpfs |
| `hash(mount_point, fstype, source)` | bind-mount, overlayfs, fuse, network |

### 7.4 Скрытие псевдо-ФС

По умолчанию (`vfs.mounts.show_pseudo=false`) в `computer://` и в дереве
не показываются: `proc`, `sysfs`, `devtmpfs`, `devpts`, `cgroup`, `cgroup2`,
`securityfs`, `debugfs`, `tracefs`, `pstore`, `bpf`, `configfs`, `fusectl`,
`mqueue`, `hugetlbfs`, `binfmt_misc`, `autofs`, `rpc_pipefs`, `nsfs`,
`efivarfs`.

Правила:

- Скрытие — по `fstype`, а не по пути (`/proc` может быть смонтирован куда
  угодно в контейнере).
- Явно запрошенный URI (`file:///proc/self/…`) **не** блокируется: скрытие —
  это фильтр списка, не запрет доступа.
- Тома, смонтированные в `$HOME` или `/media`, `/run/media`, `/mnt`,
  показываются всегда, независимо от `fstype`.
- `overlayfs` в корне (`/`) — показывается как «Система», а не как отдельный
  том; `squashfs` в `/snap/*` — скрывается по умолчанию (шум).

### 7.5 Требования

| ID | Требование | Ур. | Проверка |
|---|---|---|---|
| REQ-VFS-044 | Таблица монтирований MUST читаться через `listmount(2)`/`statmount(2)` и MUST NOT читаться на каждую операцию; при недоступности — fallback на `/proc/self/mountinfo`. | MUST | тест: 10 000 операций → 1 чтение; `strace` показывает `listmount`, не `open("/proc/self/mountinfo")` |
| REQ-VFS-045 | Fallback-разбор `mountinfo` MUST корректно декодировать `\040`, `\011`, `\012`, `\134`. | MUST | unit-тест на пути с пробелом и переводом строки |
| REQ-VFS-046 | Инвалидация MUST происходить по inotify на mountinfo и по сигналам udisks2, с дебаунсом 100 ms. | MUST | интеграционный тест с `mount -t tmpfs` |
| REQ-VFS-047 | `VolumeId` MUST быть устойчивым к перемонтированию (не производным от `mnt_id`). | MUST | тест: umount+mount → тот же `VolumeId` |
| REQ-VFS-048 | Псевдо-ФС MUST скрываться по `fstype`, а прямой URI к ним MUST оставаться рабочим. | MUST | тест: `file:///proc/self/status` открывается |
| REQ-VFS-049 | Удаление тома MUST порождать событие `VolumeRemoved` и инвалидировать кэши всех его путей. | MUST | интеграционный тест с флешкой в `hics-fm-testkit` (loop-устройство) |
| REQ-VFS-050 | `stx_mnt_id` (`STATX_MNT_ID_UNIQUE`) MUST использоваться для атрибуции файла тому; сравнение строк путей запрещено. | MUST | тест с bind-mount |
| REQ-VFS-096 | Проверка версии ядра MUST быть на старте: при ядре < 6.18 — отказ с сообщением (`REQ-UX-024`), а не тихая деградация. | MUST | тест: подмена `uname` в тест-харнессе |
| REQ-VFS-051 | Если `STATX_MNT_ID_UNIQUE` доступен, он MUST запрашиваться вместо `STATX_MNT_ID`. | SHOULD | проверка маски в `strace` |

## 8. Кэши

### 8.1 Атрибутный кэш

```rust
pub struct AttrCache {
    shards: [RwLock<LruCache<FileKey, AttrEntry>>; 16],
    budget_bytes: usize,       // 32 МиБ
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct FileKey { pub dev: u64, pub ino: u64 }

pub struct AttrEntry {
    pub stat: StatxLike,
    pub fetched_at: Instant,
    pub ttl: Duration,
    pub volume: VolumeId,
    /// Поколение таблицы монтирований на момент получения.
    pub mount_gen: u64,
}
```

Ключ — `(dev, ino)`, а не путь: один inode может иметь несколько имён
(hardlink), и путь меняется при rename, а inode — нет. TTL:

| Категория | TTL | Причина |
|---|---|---|
| каталог в активном окне | 1 s | цены ошибки нет, события inotify всё равно придут |
| файл в активном окне | 2 s | размер меняется при записи |
| фон (свёрнутое окно, другая вкладка) | 30 s | экономия батареи и сети |
| сетевой том (SFTP/SMB/DAV) | 5 s / 30 s | RTT дорог; см. §17.7 |
| `statfs`/`space` | 60 s | меняется медленно, дёшево перепроверить |
| проба `caps` | до umount | не меняется без перемонтирования |

Инвалидация: (1) по `ttl`; (2) по событию `Watcher` для соответствующего
имени (через обратный индекс `(volume, path) → FileKey`); (3) при смене
`mount_gen`; (4) принудительно при `F5` и при явном запросе свойств файла.

Обратный индекс нужен потому, что watcher сообщает путь, а кэш ключуется
inode'ом. Индекс хранится только для путей, которые сейчас видны в моделях
(≤ 100 тыс. записей), и чистится при уходе из каталога.

Лимит памяти: 32 МиБ ≈ 270 тыс. записей × ~120 байт `[ТРЕБУЕТ ЗАМЕРА]`.
При превышении — вытеснение LRU, а не отказ.

### 8.2 Кэш листинга

```rust
pub struct ListingCache {
    /// Ключ: (uri, hash(ListOptions-существенных полей)).
    entries: LruCache<ListingKey, CachedListing>,
    budget_bytes: usize,  // 32 МиБ
}

pub struct CachedListing {
    pub generation: DirGeneration,
    pub fetched_at: Instant,
    pub entries: Arc<[RawDirEntry]>,   // разделяемый, дешёвый клон в поток
    pub truncated: bool,               // листинг оборван лимитом
    pub total_hint: Option<u64>,
}
```

Политика:

- Глубина кэша — 32 каталога (должна покрывать Miller columns: [12](12-views.md) `REQ-VIEW-051`) (история «назад-вперёд» в одной вкладке плюс
  соседние).
- TTL мягкий: данные отдаются сразу («stale-while-revalidate»), параллельно
  запускается перечитывание; в UI это невидимо, если поколение совпало.
- Кэш листинга **не** является источником истины для операций: перед
  удалением/переименованием `stat` выполняется заново.
- Кэш инвалидируется полностью при: смене бэкенда схемы, `VolumeRemoved`,
  переполнении inotify-очереди для этого каталога, `F5`.

### 8.3 Кэш «размер папки»

Размер папки — дорогая агрегатная величина (рекурсивный обход). Кэш:

| Поле | Значение |
|---|---|
| Ключ | `(volume, path_bytes)` |
| Значение | `{ bytes, files, dirs, computed_at, complete: bool }` |
| TTL | 24 h для неизменённых каталогов; сбрасывается при любом событии в поддереве |
| Хранение | `hics-fm-index` (персистентно, SQLite), VFS только читает через трейт `FolderSizeStore` |
| Инвалидация | watcher-событие в поддереве → `complete=false` и пересчёт при следующем показе |
| Прогресс | пересчёт идёт как фоновая задача с приоритетом `Background`, отменяем |

VFS MUST NOT считать размер папки синхронно в `ListOptions`: это отдельная
операция с отдельным дедлайном (см. документ 12, колонка «Размер»).

### 8.4 Требования

| ID | Требование | Ур. | Проверка |
|---|---|---|---|
| REQ-VFS-052 | Атрибутный кэш MUST ключеваться `(dev, ino)`, а не путём. | MUST | unit-тест: rename не создаёт вторую запись |
| REQ-VFS-053 | Суммарный бюджет кэшей VFS (атрибуты + листинг + прочее) MUST быть ≤ 80 МиБ; кэш миниатюр учитывается отдельно ([10](10-thumbnails-and-preview.md) §7) и настраиваться. | MUST | `HICS_FM_MEMSTATS` в тесте: RSS-прирост < 64 МиБ |
| REQ-VFS-054 | TTL MUST быть конфигурируемым по категориям; значения по умолчанию — из таблицы §8.1. | SHOULD | unit-тест чтения конфига |
| REQ-VFS-055 | Любое событие watcher'а MUST инвалидировать атрибуты соответствующего имени. | MUST | интеграционный тест: `touch` → новый mtime |
| REQ-VFS-056 | Кэш листинга MUST отдавать данные немедленно и перепроверять их асинхронно. | SHOULD | тест задержки первого батча |
| REQ-VFS-057 | Кэш MUST NOT использоваться как основание для деструктивной операции без свежего `stat`. | MUST | code review + тест: удаление файла, переименованного извне |
| REQ-VFS-058 | Смена бэкенда схемы, `VolumeRemoved`, `IN_Q_OVERFLOW` MUST полностью очищать затронутые кэши. | MUST | интеграционный тест |
| REQ-VFS-059 | Размер папки MUST NOT вычисляться в `list`; только отдельной операцией. | MUST | сигнатура `ListOptions` (нет поля `folder_size`) |

## 9. Наблюдение за изменениями

### 9.1 Трейт `Watcher`

```rust
pub trait Watcher: Send + Sync {
    /// Подписка. `mode` определяет глубину и допустимую стоимость.
    fn watch(&self, target: &Uri, mode: WatchMode, sink: WatchSink) -> Result<WatchId>;
    fn unwatch(&self, id: WatchId);
    /// Смена режима без пересоздания подписки (например, окно потеряло фокус).
    fn set_mode(&self, id: WatchId, mode: WatchMode);
    /// Диагностика: какой механизм реально используется для этого id.
    fn mechanism(&self, id: WatchId) -> WatchMechanism;
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum WatchMode {
    /// Только сам каталог, без рекурсии.
    Shallow,
    /// Каталог + подкаталоги до глубины N с бюджетом на число watch.
    Recursive { depth: u8, max_dirs: u32 },
    /// Только признак «что-то изменилось» (для инвалидации кэшей).
    DirtyOnly,
}

#[derive(Clone, Debug)]
pub enum WatchEvent {
    Created  { name: EntryName, kind: EntryKind },
    Removed  { name: EntryName, kind: EntryKind },
    Modified { name: EntryName },
    Metadata { name: EntryName },
    Renamed  { from: EntryName, to: EntryName },
    /// Механизм не смог отследить точно: перечитать каталог.
    Rescan   { reason: RescanReason },
    /// Очередь переполнена — гарантированно потеряны события.
    Overflow,
    /// Том исчез (umount, отключение устройства, обрыв сети).
    Unmounted,
}

pub type WatchSink = tokio::sync::mpsc::Sender<WatchEvent>;
```

Требования к реализации: события **коалесцируются** (окно 200 ms — сквозное значение из [05](05-async-runtime.md) §5.4), порядок
внутри каталога сохраняется, «создан и сразу удалён» схлопывается в ноль
событий, если окно не истекло; при переполнении всегда приходит `Overflow`,
а не тишина.

### 9.2 inotify

Ограничения ядра (`F-07`): `max_user_watches`, `max_user_instances`,
`max_queued_events`; переполнение даёт `IN_Q_OVERFLOW`; inotify
**не рекурсивен** — рекурсия = по watch на каталог.

```rust
pub struct InotifyBudget {
    /// Сколько watch'ей мы имеем право занять: min(50 %, max_user_watches - used).
    pub soft_limit: u32,
    pub used: AtomicU32,
    pub instance: OwnedFd,
}

impl InotifyBudget {
    /// Рекурсивная подписка с бюджетом. Возвращает фактическую глубину
    /// и признак «пришлось остановиться».
    fn watch_tree(&self, root: &Path, depth: u8, max_dirs: u32, out: &mut WdMap)
        -> Result<TreeWatchOutcome>
    {
        let mut queue = VecDeque::from([(root.to_path_buf(), 0u8)]);
        let mut dirs = 0u32;
        while let Some((path, d)) = queue.pop_front() {
            if dirs >= max_dirs || self.used.load(Relaxed) >= self.soft_limit {
                // Бюджет исчерпан: дальше — polling для этого поддерева.
                return Ok(TreeWatchOutcome::BudgetExhausted { dirs, deepest: d });
            }
            let wd = add_watch(&self.instance, &path, WATCH_MASK)?;
            out.insert(wd, path.clone());
            dirs += 1;
            self.used.fetch_add(1, Relaxed);
            if d + 1 < depth {
                for child in read_subdirs(&path)? { queue.push_back((child, d + 1)); }
            }
        }
        Ok(TreeWatchOutcome::Complete { dirs })
    }
}

const WATCH_MASK: u32 = IN_CREATE | IN_DELETE | IN_MODIFY | IN_ATTRIB
    | IN_MOVED_FROM | IN_MOVED_TO | IN_DELETE_SELF | IN_MOVE_SELF
    | IN_ONLYDIR | IN_EXCL_UNLINK;
```

Правила:

1. Бюджет: `soft_limit = max(1024, min(max_user_watches/2, 65536))`.
   Половина — потому что в системе работают другие приложения (IDE, синк,
   резервное копирование), и «съесть все watch'и» = сломать их.
2. Если поддерево требует больше `max_dirs` (по умолчанию 2000) — рекурсия
   не делается, поддерево переводится в polling (§9.4). Решение принимается
   один раз и попадает в диагностику.
3. `IN_EXCL_UNLINK` обязателен: иначе события по уже удалённым файлам
   продолжают приходить и раздувают очередь.
4. `IN_Q_OVERFLOW` → немедленно `WatchEvent::Overflow` + полный `Rescan`
   всех подписанных каталогов; кэш листинга этих каталогов сбрасывается.
5. Папки, добавленные после подписки, подписываются динамически (на
   `IN_CREATE|IN_ISDIR`), но **не глубже** исходной глубины и с тем же
   бюджетом; при исчерпании — `Rescan` при следующем обращении.
6. Смерть watch'а (`IN_IGNORED`) из-за удаления каталога — не ошибка;
   запись удаляется из карты.

### 9.3 fanotify

Условия применения:

| Условие | Обязательность |
|---|---|
| `CAP_SYS_ADMIN` (для `FAN_MARK_FILESYSTEM`/`FAN_MARK_MOUNT`) | да, иначе только `FAN_CLASS_NOTIF` с ограничениями |
| Ядро ≥ 5.13 для непривилегированного `FAN_CLASS_NOTIF` | желательно |
| ФС поддерживает fsid / file handles | обязательно для `FAN_REPORT_FID` |
| `CAP_DAC_READ_SEARCH` для разрешения handle → путь | нужно, если требуется точный путь |

Ключевое ограничение: `FAN_REPORT_FID` отдаёт **file handle**, а не путь.
Преобразование handle в путь требует `open_by_handle_at(2)` с
`CAP_DAC_READ_SEARCH`. Без этой возможности fanotify годится только для
сигнала «на этом монтировании что-то изменилось» (`DirtyOnly`), а точные
события по именам даёт inotify.

Поэтому политика:

1. Если процесс привилегированный (запущен с `CAP_SYS_ADMIN` +
   `CAP_DAC_READ_SEARCH`, например в составе HICS-сессии с политикой
   polkit) — `fanotify` с `FAN_MARK_FILESYSTEM | FAN_REPORT_DFID_NAME`
   используется для `DirtyOnly`-инвалидации кэшей на весь том (один mark,
   без тысяч watch'ей).
2. Иначе — inotify + polling.
3. `FAN_OPEN_EXEC`/`FAN_ACCESS` не используются: они дают поток событий,
   не нужный файловому менеджеру, и стоят производительности.

### 9.4 Polling-fallback

```rust
pub struct PollScheduler {
    /// Каталоги, за которыми следим опросом.
    items: HashMap<Uri, PollItem>,
}

pub struct PollItem {
    pub last_mtime: Option<Timestamp>,
    pub last_size: u64,
    pub interval: Duration,
    pub state: PollState,
    pub idle_since: Instant,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PollState {
    Active,     // окно в фокусе, каталог виден: 1 s
    Visible,    // окно не в фокусе, но видно: 5 s
    Background, // другая вкладка/свёрнуто: 30 s
    Suspended,  // 10 min без обращений: не опрашиваем
}
```

Адаптивный переход:

```mermaid
stateDiagram-v2
    [*] --> Active
    Active --> Visible: окно потеряло фокус
    Visible --> Active: фокус вернулся
    Visible --> Background: вкладка неактивна
    Background --> Active: вкладка активирована
    Background --> Suspended: 10 min без обращений
    Suspended --> Active: любое обращение/фокус
    Active --> Active: mtime изменился → перечитать
```

Проверка дешёвая: `statx(dir)` с `AT_STATX_DONT_SYNC`; сравнение
`(mtime, size)`. Если изменилось — полный `Rescan`. Стоимость: 1 syscall
на каталог на тик; при 50 подписанных каталогах в `Background` это
~1.7 syscall/s — пренебрежимо.

Пауза при простое: если окно не в фокусе и пользователь не касался
приложения 10 минут — опрос прекращается полностью; возобновляется по
любому обращению. Экономия батареи важнее свежести невидимого списка.

### 9.5 Таблица «сценарий → механизм → интервал»

| Сценарий | Механизм | Интервал/лимит |
|---|---|---|
| Каталог открыт в активной вкладке, локальная ФС | inotify `Shallow` | событийно, коалесценция 200 ms |
| Каталог открыт, ФС — сеть (SFTP/SMB/DAV) | polling + `statx` | 5 s `[ТРЕБУЕТ ЗАМЕРА]` |
| Каталог открыт, ФС — NFS | polling + `statx(DONT_SYNC)` | 10 s (атрибутный кэш ядра всё равно 3–60 s) |
| Дерево в боковой панели (глубина 2) | inotify `Recursive{depth:2, max_dirs:2000}` | событийно |
| Дерево > 2000 каталогов | inotify на корень + polling поддеревьев | 30 s |
| Свёрнутое окно / фоновая вкладка | polling | 30 s |
| Приложение не в фокусе 10 min | опрос остановлен | — |
| Привилегированный режим, весь том | fanotify `DirtyOnly` | событийно (`Rescan` при событии) |
| Съёмный носитель | udisks2 + inotify на точку монтирования | событийно |
| Корзина | inotify на `Trash/files` + `Trash/info` | событийно |
| Монтирование/размонтирование | inotify на mountinfo | событийно, дебаунс 100 ms |
| Архив (`archive://`) | нет (immutable) | — |
| Результаты поиска (`search://`) | инвалидация по watcher'у индексируемых корней | 5 s |

### 9.6 Требования

| ID | Требование | Ур. | Проверка |
|---|---|---|---|
| REQ-VFS-060 | `Watcher` MUST быть отдельным трейтом; бэкенд может не поддерживать наблюдение (`WATCH` в `caps` отсутствует). | MUST | compile-тест + тест с бэкендом без watch |
| REQ-VFS-061 | Рекурсивная подписка MUST иметь бюджет: `min(max_user_watches/2, 65536)` watch'ей и ≤ 2000 каталогов по умолчанию. | MUST | unit-тест на дереве 5000 каталогов |
| REQ-VFS-062 | При исчерпании бюджета поддерево MUST переходить на polling, а не молча терять события. | MUST | интеграционный тест: создать файл в неподписанном подкаталоге, дождаться обновления |
| REQ-VFS-063 | `IN_Q_OVERFLOW` MUST приводить к `WatchEvent::Overflow` и полному `Rescan`. | MUST | тест с искусственным переполнением (`/proc/sys/fs/inotify/max_queued_events`=1) |
| REQ-VFS-064 | События MUST коалесцироваться в окне 200 ms (владелец окна — [05](05-async-runtime.md) §5.4) и не порождать больше одной мутации модели на каталог за окно. | MUST | unit-тест счётчика событий |
| REQ-VFS-065 | Polling MUST быть адаптивным по состояниям `Active/Visible/Background/Suspended` с интервалами 1/5/30/∞ s. | MUST | unit-тест переходов |
| REQ-VFS-066 | Опрос MUST прекращаться через 10 min без обращений и возобновляться по обращению. | SHOULD | тест с ускоренным временем |
| REQ-VFS-067 | fanotify MUST использоваться только при наличии привилегий и MUST NOT быть обязательным путём. | MUST | тест в непривилегированном контейнере |
| REQ-VFS-068 | `IN_EXCL_UNLINK` MUST быть установлен для всех watch'ей. | MUST | проверка маски в unit-тесте |
| REQ-VFS-069 | Удаление каталога (`IN_IGNORED`) MUST NOT приводить к ошибке или утечке watch'а. | MUST | интеграционный тест |
| REQ-VFS-070 | Диагностика (`HICS_FM_LOG=debug`) MUST показывать фактический механизм на каждый `WatchId`. | SHOULD | проверка лога |

## 10. Бэкенд `gvfs` через D-Bus

### 10.1 Зачем

GVfs (GNOME Virtual File System) — единственный практичный способ получить
SMB, MTP, Google Drive, OneDrive, Nextcloud, `admin://`, без реализации
каждого протокола. Мы используем его как **мост для схем, у которых нет
нативного бэкенда**, и как fallback (§4.2, §17.3).

Ограничения `ARCH-SKELETON §I`: `glib`/`gio` — запрещены в обязательных
зависимостях. Поэтому связь идёт через **D-Bus напрямую** (`zbus`), без
линковки с libgio.

### 10.2 Что вызывается

Шина: session bus. Демон: `org.gtk.vfs.Daemon`.

| Интерфейс | Объект | Что берём |
|---|---|---|
| `org.gtk.vfs.MountTracker` | `/org/gtk/vfs/mounttracker` | `ListMounts`, `LookupMount`, сигналы `Mounted`, `Unmounted` |
| `org.gtk.vfs.Mount` | `/org/gtk/vfs/mount/<id>` | `Mount`, `Unmount`, `Push`, `Pull`, `QueryInfo` |
| `org.gtk.vfs.FileHandle` | `/org/gtk/vfs/mount/<id>/<handle>` | `Open`, `Close`, `Read`, `Write`, `Seek`, `Truncate`, `QueryInfo`, `Enumerate`, `Delete`, `Move`, `CreateDirectory`, `SetDisplayName`, `SetAttribute`, `Copy` |
| `org.gtk.vfs.Enumerator` | `/org/gtk/vfs/mount/<id>/<enum>` | `NextFiles`, `Close` |
| `org.gtk.vfs.MountOperation` | `/org/gtk/vfs/mountoperation/<id>` | `AskPassword`, `AskQuestion`, `Abort`, сигналы `ShowProcess` |

Точные имена методов и сигнатур — из `gvfsdbus.h` в исходниках gvfs.
Привязка генерируется из introspection-XML на этапе сборки
(`zbus::proxy!` с фиксированным `interface`/`path`), чтобы не писать
строки вручную и ловить расхождения на компиляции. Детали, не описанные
в `gvfsdbus.h` (порядок полей, семантика флагов), помечены
`[ПРЕДПОЛОЖЕНИЕ]` и проверяются интеграционным тестом на живой системе.

```rust
#[zbus::proxy(
    interface = "org.gtk.vfs.FileHandle",
    default_service = "org.gtk.vfs.Daemon",
    default_path = "/org/gtk/vfs/mount"
)]
trait GvfsFileHandle {
    fn open(&self, mount_spec: &str, path: &str, flags: i32,
            mount_operation: &zbus::zvariant::ObjectPath<'_>, uri_exists: bool)
        -> zbus::Result<zbus::zvariant::OwnedFd>;
    fn query_info(&self, attributes: &str) -> zbus::Result<HashMap<String, OwnedValue>>;
    fn enumerate(&self, attributes: &str) -> zbus::Result<zbus::zvariant::OwnedObjectPath>;
    fn read(&self, requested: i64) -> zbus::Result<Vec<u8>>;
    fn write(&self, data: &[u8]) -> zbus::Result<i64>;
    fn close(&self) -> zbus::Result<()>;
}
```

### 10.3 Маппинг `GFileInfo` → `EntryMeta`

| Атрибут GIO | Поле | Замечание |
|---|---|---|
| `standard::name` | `EntryName` | байты из D-Bus `ay`; не `String` |
| `standard::display-name` | подпись | только для отображения, не ключ |
| `standard::type` | `EntryKind` | `GFileType`: 0 unknown, 1 regular, 2 directory, 3 symlink, 4 special, 5 shortcut, 6 mountable |
| `standard::size` | `stat.size` | для каталогов часто 0 или `-1` → `None` |
| `standard::allocated-size` | — | игнорируется (нет в `statx`) |
| `time::modified` + `time::modified-usec` | `mtime` | склейка двух полей, секунды + микросекунды |
| `time::access`, `time::created`, `time::changed` | `atime`, `btime`, `ctime` | `created` часто отсутствует → `None` |
| `unix::mode` | `mode` | маска `S_IFMT\|07777` |
| `unix::uid`, `unix::gid` | `uid`, `gid` | на не-POSIX бэкендах синтетические |
| `unix::device`, `unix::inode` | `dev`, `ino` | на SMB/GDrive бессмысленны; `STABLE_INODE` не выставляется |
| `unix::nlink` | `nlink` | часто 1 |
| `id::file` | ключ identity | «file id» от бэкенда — единственный стабильный id там, где нет inode |
| `id::filesystem` | `VolumeId` | стабильный id тома |
| `etag::value` | валидация кэша | меняется при изменении содержимого; используется как `generation`-токен |
| `access::can-read/write/delete` | `flags` | единственный способ узнать права на SMB/DAV |
| `filesystem::size/free/used/type/readonly` | `SpaceInfo` | запрашивается для корня тома, кэш 60 s |
| `xattr::*` | `xattr_*` | только при явной маске |

Маска атрибутов по умолчанию (листинг): `standard::name,standard::type,
standard::size,time::modified,access::can-read,access::can-write,id::file`.
Это минимум, без которого нельзя построить список; остальное — по запросу.

### 10.4 Ограничения и как их обходить

| Ограничение | Следствие | Обход |
|---|---|---|
| Листинг пачками по 100–200 записей (решает сервер) | 100k файлов = 500–1000 round-trip'ов | запрашивать `NextFiles(200)`; не блокировать UI; отменять при уходе из каталога |
| Нет батч-`statx` | каждая деталь = отдельный `QueryInfo` | не запрашивать детали, пока колонка не видима; `CheapOnly` по умолчанию |
| Атрибуты по маске | нельзя «попросить всё» | фиксированные наборы масок: `LIST`, `DETAILS`, `SPACE` |
| `Move`/`Copy` через демон медленнее локального | копирование в 3–10× медленнее `cp` | для локального источника и GVfs-приёмника — потоковая передача через `Pull`/`Push` с собственным буфером |
| Демон может умереть | все операции падают с `ServiceUnknown` | переподключение с экспоненциальной задержкой, состояние `BackendUnavailable` |
| Пароли — через `MountOperation` | диалог рисует GVfs, не мы | перехват `AskPassword` и показ своего диалога (иначе — чужой GTK-виджет в нашем окне) |

Кэширование: `etag::value` + `id::file` дают дешёвую валидацию —
`QueryInfo` с `etag::value` стоит один round-trip, но позволяет не
перечитывать список при неизменном каталоге. TTL — как в §8.1,
но не меньше 5 s (сеть).

### 10.5 Требования

| ID | Требование | Ур. | Проверка |
|---|---|---|---|
| REQ-VFS-071 | Связь с GVfs MUST идти через D-Bus (`zbus`), без линковки `libgio`/`glib`. | MUST | `cargo tree -p hics-fm-backend-gvfs` не содержит `glib-sys` |
| REQ-VFS-072 | Бэкенд MUST быть опциональным (`--features gvfs`) и не ломать сборку без него. | MUST | CI-матрица с/без feature |
| REQ-VFS-073 | `GFileInfo` MUST маппиться в `StatxLike` с сохранением «поле отсутствует» (`None`), а не нулём. | MUST | unit-тест на неполном `GFileInfo` |
| REQ-VFS-074 | Листинг MUST запрашивать не более 200 записей на `NextFiles`. | SHOULD | проверка аргумента в интеграционном тесте |
| REQ-VFS-075 | Детальные атрибуты MUST запрашиваться только при `StatPolicy::Full`. | MUST | тест: `CheapOnly` не делает `QueryInfo` |
| REQ-VFS-076 | Смерть `org.gtk.vfs.Daemon` MUST давать `BackendUnavailable` и автоматическое переподключение с backoff 1/2/4/8 s (max 30 s). | MUST | тест с `kill` демона |
| REQ-VFS-077 | Пароль MUST запрашиваться нашим диалогом через `MountOperation`, а не виджетом GVfs. | SHOULD | ручной тест по шагам |
| REQ-VFS-078 | `id::filesystem` MUST использоваться как `VolumeId` для GVfs-томов. | MUST | unit-тест |

## 11. Абстракция «виртуальных» схем

### 11.1 Где ломается иерархическая модель

Трейт `VfsBackend` неявно предполагает: (а) узел имеет родителя, (б) адрес
ребёнка выводится из адреса родителя и имени, (в) `stat(родитель)` осмыслен.
Для четырёх схем это неверно:

| Схема | (а) родитель | (б) join(parent, name) | (в) stat(родитель) | Следствие |
|---|---|---|---|---|
| `search://` | нет (плоский список) | не работает | не имеет смысла | запись несёт свой URI |
| `recent://` | нет | не работает | не имеет смысла | то же |
| `archive://` | есть, но внутри архива | работает | работает (виртуальный каталог) | ОК, кроме записи |
| `trash://` | есть | работает | работает | ОК |
| `computer://` | корень синтетический | работает | «корень компьютера» фиктивен | ОК с оговоркой |

Решение — явное поле `uri_override` в `RawDirEntry` (§3.5). Если оно
заполнено, VFS использует его как адрес записи и **не** вызывает
`parent().join(name)`. Это единственное расширение модели, и оно
обязательно для всех бэкендов: `None` означает «выводи обычным путём».

```rust
impl Uri {
    /// Адрес дочерней записи с учётом override.
    pub fn child_of(parent: &Uri, e: &RawDirEntry) -> Result<Uri, UriError> {
        match &e.uri_override {
            Some(u) => Ok(u.clone()),
            None => parent.join(&e.name),
        }
    }
}
```

### 11.2 `search://`

- URI: `search://<query-token>/<index>`; токен — ULID запроса, не сам текст
  (текст живёт в `hics-fm-index`, чтобы URI оставался коротким и без
  проблем кодирования).
- `list` отдаёт батчи результатов; `stat` по `search://…` — `Unsupported`.
- `caps`: `LIST | STAT` только для записей; `WATCH` нет; пишущие — нет.
- Каждая запись несёт `uri_override` = реальный `file:///…`; открытие файла
  из результатов идёт по реальному URI, а не по `search://`.
- `search://` не бывает «текущим каталогом» для операций: копирование
  из результатов работает, потому что источник — реальные URI.

### 11.3 `recent://`

- Источник: `~/.local/share/recently-used.xbel` (спецификация
  `recent-files` 0.3, `F-04`). Разбор — `quick-xml`, устойчивый к битым
  файлам (обрезанный XML → отдаём то, что успели разобрать, и
  `Rescan{reason: Corrupt}`).
- Записи: `uri_override` = URI из XBEL (`file://`, `sftp://`, …); `mtime`
  = `modified` атрибут; порядок — по нему.
- `list` не делает `stat` по каждой записи (иначе открытие «Недавних»
  порождает тысячи обращений к мёртвым сетевым путям). Вместо этого —
  ленивый `stat` при показе строки, с таймаутом 200 ms и пометкой
  «недоступен».
- `caps`: `LIST`; всё остальное — `Unsupported`.

### 11.4 `archive://`

- URI: `archive://<uri-архива>!<внутренний путь>`; `!` — разделитель,
  `%21` — литеральный `!` в имени.
- `backend-archive` (libarchive или чистый Rust) читает оглавление один раз
  и держит индекс в памяти: `Vec<(path_bytes, offset, size, mtime, mode)>`.
- `list` — виртуальный: для zip/tar индекс уже есть; для solid-архивов
  (7z, rar) листинг всё равно возможен, а чтение — только последовательное.
- `read_at` — через `Seek` в индексе (zip: локальный заголовок + смещение;
  tar: смещение данных). `write_at` — `Unsupported` в v1.
- `RESOLVE_IN_ROOT` применяется при распаковке (§6.5): защита от `../`
  внутри архива.
- Крайние случаи: архив изменён на диске во время чтения → `ESTALE`-аналог
  (`VfsError::Io{ ESTALE }`), перечитать индекс; архив с 5 млн записей →
  индекс в памяти ~300 МиБ → лимит 1 млн записей с отказом
  `Unsupported{op:"list", scheme:"archive"}` и понятным сообщением.
- `caps`: `LIST | STAT | READ_AT | SPACE(нет) | WATCH(нет)`.

### 11.5 `trash://`

- Физически: `$XDG_DATA_HOME/Trash/{files,info}` или
  `<mount>/.Trash/$uid/{files,info}` для съёмных томов (trash-spec 1.0, `F-04`).
- `list` — реальный листинг `files/` с подстановкой исходного пути и времени
  удаления из соответствующего `.trashinfo`.
- `remove` на `trash:///x` = окончательное удаление (и удаление `.trashinfo`).
  Восстановление — операция `rename` из `files/` в исходный путь; она
  выполняется `hics-fm-trash`, а не UI.
- `caps`: `LIST | STAT | REMOVE | RENAME(внутри)`; `WRITE_AT` нет.
- Каталог `Trash` на другом томе не виден как обычная папка (скрывается
  в листинге по имени `.Trash`/`.Trash-1000`).

### 11.6 `computer://`

- Синтетический корень: дети — тома из `MountTable` + «Домашний каталог»,
  «Корзина», «Сеть», «Недавние».
- `stat` корня возвращает фиктивные `mode = 0555`, `nlink = 2`, `ino = 1`.
- `caps`: `LIST | STAT`; всё остальное — `Unsupported`.
- Дети несут `uri_override` = URI точки монтирования.

### 11.7 Требования

| ID | Требование | Ур. | Проверка |
|---|---|---|---|
| REQ-VFS-079 | `RawDirEntry::uri_override` MUST поддерживаться всеми бэкендами; при `None` адрес выводится через `join`. | MUST | unit-тест на `search://` |
| REQ-VFS-080 | `search://` и `recent://` MUST NOT выполнять `stat` всех записей при листинге. | MUST | тест: 5000 записей, счётчик `statx` = 0 |
| REQ-VFS-081 | `archive://` MUST ограничивать число записей индекса (1 млн) и отказывать с понятной ошибкой сверх лимита. | MUST | тест с синтетическим архивом |
| REQ-VFS-082 | Чтение из архива MUST защищаться от выхода за корень (`RESOLVE_IN_ROOT` или эквивалентная проверка пути). | MUST | тест с `../evil` в архиве |
| REQ-VFS-083 | `trash://` MUST NOT позволять `write_at`/`create` в `files/`. | MUST | тест: попытка создания → `Unsupported` |
| REQ-VFS-084 | Битый `recently-used.xbel` MUST NOT ломать открытие «Недавних»: частичный разбор + предупреждение в лог. | SHOULD | тест с обрезанным XML |
| REQ-VFS-085 | `computer://` MUST NOT быть путём для операций копирования (только навигация). | MUST | тест: копирование в `computer:///` → `Unsupported` |

## 12. Крайние случаи и отказы

| Случай | Что происходит в ядре | Поведение VFS | Что видит пользователь |
|---|---|---|---|
| `umount` во время листинга | открытый dirfd продолжает работать (ленивое размонтирование); новые `openat` дают `ENOENT`/`ENODEV` | поток получает `Unmounted`, кэши тома сбрасываются | «Носитель отключён», список остаётся, действия блокируются |
| `umount -l` с открытыми файлами | данные доступны через fd, путь мёртв | чтение продолжается до `close`, затем `ESTALE` | копирование дочитывается, новое — ошибка |
| `ENOSPC` | `write`/`copy_file_range` частично | `VfsError::NoSpace`, `needed: None` (точный размер неизвестен) | «Недостаточно места», предложение очистить |
| `EDQUOT` | квота пользователя | `NoSpace` с `quota: true` | «Превышена квота» |
| `EACCES` в подкаталоге при рекурсии | нет прав на `openat` | запись пропускается, счётчик `skipped += 1` | «3 папки пропущены (нет доступа)» |
| `ELOOP` | > 40 переходов | `Io{ELOOP}` | «Циклическая ссылка» |
| `ENAMETOOLONG` (компонент > 255 байт) | имя отвергается | `NameTooLong{max}` из `fpathconf` | «Слишком длинное имя (макс. N байт)» |
| `ENAMETOOLONG` (путь > 4096) | путь отвергается | `NameTooLong`, но операция предлагается через dirfd-хождение | «Слишком длинный путь» |
| не-UTF-8 имя | валидное имя | percent-байты в URI, `EntryName` байты | имя с заменой невалидных байтов, но операции работают |
| имя с `\n` | валидное имя | логи экранируют `\n`; UI показывает как есть | перенос строки в ячейке |
| имя с `%` | валидное имя | `%25` в URI | `%` в имени |
| файл исчез между `getdents64` и `statx` | `ENOENT` | запись пропускается, `vanished += 1` | ничего (только счётчик в диагностике) |
| каталог с 5 млн записей | листинг идёт минутами | потоковый листинг, лимит памяти на батчи, отмена по уходу; `total_hint` неизвестен | прогресс «прочитано N», можно уйти |
| NFS `ESTALE` | stale file handle | `Io{ESTALE}` → пометка тома «устарел», повторный `stat` | «Сервер потерял файл, обновите» |
| FAT с временем 1980-01-01 / 0 | `mtime` = 0 или клампится | `Timestamp::clamp(vfat)` → `None` при 0 | «—» в колонке даты |
| FAT: mtime в локальном времени | ядро конвертирует через `tz=` | доверяем ядру, но помечаем `TIME_LOCAL` в диагностике | возможен сдвиг на 1 ч — предупреждение в свойствах |
| read-only ФС | `EROFS` | `ReadOnly{uri}` | действия записи неактивны, инструмент-совет |
| immutable-файл (`FS_IMMUTABLE_FL`) | `EPERM` на `unlink`/`rename`/`write` | `PermissionDenied` + `flags \|= IMMUTABLE` | «Файл защищён от изменения» с объяснением |
| append-only файл | `EPERM` на `truncate` | `PermissionDenied` | «Файл только для дописывания» |
| ФС без `d_type` и без `statx` (старое ядро) | `DT_UNKNOWN` везде | `lstat`-fallback, помедленнее | ничего |
| `inotify` не может добавить watch (`ENOSPC`) | лимит исчерпан | переход на polling для этого каталога | ничего (диагностика в лог) |
| два одинаковых имени с разным регистром на vfat | `EEXIST` | `WouldOverwrite` при `create_new` | диалог конфликта |
| rename каталога, открытого в другой вкладке | путь меняется, fd остаётся | watcher шлёт `Rescan`, вкладка переадресуется по `(dev,ino)` | вкладка следует за каталогом |
| переполнение `mnt_id` (32 бита) | коллизия id | `STATX_MNT_ID_UNIQUE` при наличии | ничего |

### 12.1 Требования к обработке отказов

| ID | Требование | Ур. | Проверка |
|---|---|---|---|
| REQ-VFS-086 | Каждый errno MUST маппиться в `VfsError` по таблице §12; необработанных `unwrap()` на I/O нет. | MUST | `#![deny(clippy::unwrap_used)]` в крейтах бэкендов |
| REQ-VFS-087 | Частичный отказ рекурсивного обхода MUST NOT отменять успешные записи; счётчик `skipped` попадает в результат. | MUST | тест: дерево с 1 недоступной папкой из 10 |
| REQ-VFS-088 | `ReadOnly` и `IMMUTABLE` MUST различаться в UI-сообщении. | SHOULD | snapshot-тест строк |
| REQ-VFS-089 | Имена MUST логироваться с экранированием `\n`, `\r`, `\t`, `\0` и невалидного UTF-8. | MUST | unit-тест форматтера лога |
| REQ-VFS-090 | Листинг MUST иметь верхний предел памяти, не зависящий от числа записей (только текущий батч + агрегаты). | MUST | тест: RSS-прирост на 5 млн записей ≤ 8 МиБ |
| REQ-VFS-091 | Запись с `vanished` MUST NOT считаться ошибкой и MUST NOT попадать в модель. | MUST | unit-тест |
| REQ-VFS-092 | Время с `0` или вне диапазона `1970..=2100` MUST отображаться как «—», а не как 1970-01-01. | SHOULD | unit-тест форматтера |

## 13. Метрики и приёмка

### 13.1 Целевые числа (VFS-слой, без UI)

| Сценарий | Бюджет | Как измеряется |
|---|---|---|
| `list` 10 000 записей, ext4, тёплый кэш, до последнего батча | ≤ 60 ms | `criterion`, `hics-fm-bench list` |
| `list` 100 000 записей, ext4 | ≤ 450 ms | то же |
| `list` 100 000 записей, XFS | ≤ 400 ms | то же |
| `list` 10 000 записей, tmpfs | ≤ 25 ms | то же |
| `statx` 100 000 записей, io_uring, in-flight 256 | ≤ 350 ms | `hics-fm-bench statx` |
| `statx` 100 000 записей, fallback без io_uring | ≤ 700 ms | то же с `HICS_FM_DISABLE_IO_URING=1` |
| `stat` одиночный (тёплый) | ≤ 4 µs | `criterion` |
| Первый батч листинга 100k | ≤ 25 ms | лог времени до первого `DirEntryBatch` |
| Память на листинг 100 000 записей (VFS-часть) | ≤ 12 МиБ | `jemalloc`-статистика в тесте |
| Память кэшей (attr + listing) | ≤ 64 МиБ | `HICS_FM_MEMSTATS` |
| Накладные расходы watcher'а, 50 каталогов в `Background` | ≤ 2 syscall/s | `strace -c` за 60 s |
| `openat2` + `read_at` 4 КиБ, тёплый | ≤ 20 µs | `criterion` |
| Инвалидация mountinfo | ≤ 5 ms от события до нового снимка | тест с `mount`/`umount` |

Все числа — `[ТРЕБУЕТ ЗАМЕРА]` на референсном железе, кроме унаследованных
из `F-09` (первый кадр 10k ≤ 100 ms, полный листинг 100k ≤ 700 ms — это
бюджеты «до модели», VFS-часть должна укладываться в 60–65 % от них).

### 13.2 Приёмка

1. **Юнит- и property-тесты** — в `hics-fm-vfs` (Uri, caps, registry,
   batch-инварианты) и `hics-fm-backend-local` (getdents64, statx, statfs).
2. **Интеграционные тесты на реальных ФС** — `hics-fm-testkit` создаёт
   loop-устройства с ext4, btrfs, XFS, vfat, exfat, tmpfs, а также FUSE-мок
   с `DT_UNKNOWN` и медленным `getdents`.
3. **Бенчмарки** — `cargo bench -p hics-fm-vfs` с порогами из §13.1;
   падение более чем на 15 % от базовой линии — красный CI.
4. **Аудит syscall'ов** — `strace -f -e trace=openat,openat2,statx,getdents64`
   на сценарии «открыть каталог, отсортировать, открыть файл»; проверяется
   отсутствие абсолютных путей после входа в том и отсутствие `stat` на
   каждую запись.
5. **Проверка отсутствия зависимостей** — `cargo tree`, `cargo deny`.
6. **Тест на 5 млн записей** — генерируется скриптом, проверяется бюджет
   памяти и работа отмены.
7. **Тест на не-UTF-8** — набор из 200 имён с байтами `0x80..0xFF`,
   проверяется round-trip и отсутствие паник.

### 13.3 Требования к метрикам

| ID | Требование | Ур. | Проверка |
|---|---|---|---|
| REQ-VFS-093 | VFS MUST экспортировать гистограммы: `vfs_list_duration{scheme}`, `vfs_list_batch_size`, `vfs_statx_batch_duration`, `vfs_cache_hit_ratio{cache}`, `vfs_watcher_events{mechanism}`. | MUST | `metrics`-экспорт в тесте |
| REQ-VFS-094 | Бенчмарк-пороги из §13.1 MUST быть в CI с допуском 15 %. | MUST | CI-конфиг |
| REQ-VFS-095 | Тест «5 млн записей» MUST быть в nightly-CI, не в pre-commit. | SHOULD | CI-конфиг |

## 14. Открытые вопросы

1. **Гранулярность `VolumeId` для btrfs-сабтомов.** Один `dev`, разные
   `mnt_id`. Показывать ли сабтомы как отдельные тома или как папки?
   Требует решения в 15-places; от этого зависит `caps` (у сабтома может
   быть свой `compress`/`nodatacow`).
2. **Цена `STATX_MNT_ID_UNIQUE`.** Насколько часто 32-битный `mnt_id`
   переполняется в реальной сессии с частыми `mount`/`umount` (контейнеры,
   snap)? Нужен замер на системе с 10 000 перемонтирований.
3. **Порог переключения на polling.** 2000 каталогов — предположение.
   Нужен замер: сколько watch'ей реально выдерживает сессия HICS при
   одновременно открытом IDE и синхронизаторе.
4. **`io_uring` под seccomp в типичных дистрибутивах 2026.** Есть ли
   дефолтные профили (Docker, Flatpak), где `io_uring_setup` запрещён?
   Если да — нужен ли «тёплый» fallback без деградации первого кадра.
5. **`IORING_OP_GETDENTS`**: реальный выигрыш на каталогах 100k+ на
   разных ФС. `[ТРЕБУЕТ ЗАМЕРА]`
6. **Формат `Uri` для вложенных архивов в архиве.** `a.zip!/b.zip!/c.txt` —
   поддерживаем или запрещаем глубину > 1? Влияет на парсер и на undo.
7. **Совместимость с `GVfs` по версиям D-Bus API.** `gvfsdbus.h` менялся
   между 1.44 и 1.56; нужен ли runtime-фиче-детект или достаточно
   минимальной версии в зависимостях пакета.
8. **Нужен ли `statx` с `AT_EMPTY_PATH` для ускорения листинга** (statx по
   fd вместо имени) — экономит разрешение имени, но требует открытия fd на
   каждую запись, что дороже. `[ТРЕБУЕТ ЗАМЕРА]`

## 15. Ссылки

- `statx(2)` — <https://man7.org/linux/man-pages/man2/statx.2.html>
- `openat2(2)`, `RESOLVE_*` — <https://man7.org/linux/man-pages/man2/openat2.2.html>
- `getdents64(2)` — <https://man7.org/linux/man-pages/man2/getdents.2.html>
- `name_to_handle_at(2)`, `open_by_handle_at(2)` — <https://man7.org/linux/man-pages/man2/open_by_handle_at.2.html>
- `proc(5)`, формат `/proc/self/mountinfo` — <https://man7.org/linux/man-pages/man5/proc.5.html>
- `inotify(7)` — <https://man7.org/linux/man-pages/man7/inotify.7.html>
- `fanotify(7)` — <https://man7.org/linux/man-pages/man7/fanotify.7.html>
- `io_uring(7)` — <https://man7.org/linux/man-pages/man7/io_uring.7.html>
- `io_uring` opcodes, `IORING_OP_STATX`, `IORING_OP_GETDENTS` —
  <https://github.com/axboe/liburing/wiki/io_uring-and-ebpf> и
  <https://man7.org/linux/man-pages/man2/io_uring_enter.2.html>
- Магические числа ФС — `include/uapi/linux/magic.h`,
  <https://git.kernel.org/pub/scm/linux/kernel/git/torvalds/linux.git/tree/include/uapi/linux/magic.h>
- `statfs(2)` — <https://man7.org/linux/man-pages/man2/statfs.2.html>
- `FICLONE`/`FICLONERANGE` — <https://man7.org/linux/man-pages/man2/ioctl_ficlonerange.2.html>
- `SEEK_HOLE`/`SEEK_DATA` — <https://man7.org/linux/man-pages/man2/lseek.2.html>
- `FS_IOC_GETFLAGS`, immutable/append — <https://man7.org/linux/man-pages/man2/ioctl_iflags.2.html>
- RFC 3986 (URI) — <https://www.rfc-editor.org/rfc/rfc3986>
- trash-spec 1.0 — <https://specifications.freedesktop.org/trash-spec/1.0/>
- recent-files 0.3 — <https://specifications.freedesktop.org/recent-files-spec/0.3/>
- basedir 0.8 — <https://specifications.freedesktop.org/basedir-spec/0.8/>
- GVfs, `gvfsdbus.h` — <https://gitlab.gnome.org/GNOME/gvfs/-/blob/master/daemon/gvfsdbus.h>
- udisks2 D-Bus API — <https://storaged.org/doc/udisks2-api/latest/>
- `zbus` — <https://docs.rs/zbus>
- `rustix` — <https://docs.rs/rustix>
- `io-uring` (Rust) — <https://docs.rs/io-uring>
- `tokio-util::sync::CancellationToken` — <https://docs.rs/tokio-util>
- Внутренние: [04-architecture](04-architecture.md),
  [07-file-operations](07-file-operations.md), [15-places-bookmarks-tags](15-places-bookmarks-tags.md),
  [17-network-remote](17-network-remote.md), [19-performance](19-performance.md)
