# 08. Метаданные, права и сохранение атрибутов

> Часть ТЗ «HICS Files». См. [README](README.md).
> Область: полная модель метаданных файла в Linux, получение через `statx(2)`,
> права/владение/ACL/xattr, собственные метаданные приложения, политика
> сохранения атрибутов при copy/move/archive/restore.
> Зависит от: [04](04-architecture.md), [07](07-file-operations.md).
> Влияет на: [09](09-search-and-index.md), [19](19-performance.md).

## 1. Назначение и границы

Документ фиксирует, **какие** метаданные файла мы читаем, **откуда** (какой
syscall/ioctl/xattr), **сколько это стоит**, **когда** мы их грузим (eager при
листинге или lazy по запросу) и **как** показываем. Второй предмет — политика
**сохранения** атрибутов: что переносится при копировании, что при перемещении,
что при архивации, а что не переносится физически, потому что в Linux нет API.

Границы документа:

**Входит в область:**

- локальный бэкенд `hics-fm-backend-local` и его слой метаданных;
- модель `EntryMeta` в `hics-fm-core` и её проекция в QML (`EntryDelegate`);
- права POSIX, владение, ACL, xattr, file flags, project quota XFS/ext4;
- разреженные файлы, reflink/COW, жёсткие ссылки — в той части, в которой они
  влияют на показ размера и на операции;
- определение MIME-типа через `shared-mime-info` и показ типа/иконки;
- собственные метаданные приложения (теги, рейтинг, комментарий, цвет метки,
  счётчик открытий, пользовательские поля) и их хранение (UX разметки —
  [15](15-places-bookmarks-tags.md));
- форматирование значений для UI (размер, дата, права, владелец, тип).

**Не входит в область (см. другие документы):**

- движок копирования, планировщик, прогресс, undo — [07](07-file-operations.md);
- миниатюры и превью — [10](10-thumbnails-and-preview.md); здесь только MIME как вход для них;
- индексация содержимого и полнотекстовый поиск — [09](09-search-and-index.md);
- сетевые бэкенды (GVfs/KIO), кроме таблицы деградации `statx` на NFS/CIFS;
- корзина по trash-spec 1.0 — [07](07-file-operations.md) §корзина;
- политика безопасности приложения целиком — [20](20-security.md); здесь только
  SUID/SGID/capabilities как атрибуты.

**Что мы сознательно НЕ делаем:**

1. Не показываем «размер с учётом сжатия» на ФС с прозрачным сжатием (btrfs
   `zstd`, ZFS): ядро не отдаёт `compressed size` через `statx`, а `FIEMAP`
   не даёт объёма после сжатия. Показываем `st_blocks * 512` и подписываем его
   как «занято на диске», а не «сжатый размер».
2. Не пытаемся восстановить/выставить `btime` (см. §8): API нет.
3. Не редактируем ACL «в сыром виде» через `setxattr` на `system.posix_acl_*`
   без валидации: только через `acl(5)`-совместимый разбор и повторную сборку.
4. Не читаем `trusted.*` под непривилегированным пользователем: ядро всё равно
   вернёт `EPERM`/`ENODATA`, а лишний syscall на каждую запись — это стоимость.
5. Не вычисляем checksum при листинге, никогда (см. §3, строка «checksum»).
6. Не показываем SELinux-метку в основной колонке: только в панели свойств и
   только если `security.selinux` читается.

## 2. Термины

| Термин | Значение в этом документе |
|---|---|
| `EntryMeta` | Доменный тип `hics-fm-core`, полный набор известных метаданных одной записи каталога. |
| `MetaTier` | Класс стоимости метаданных: `T0` (из `getdents64`), `T1` (один `statx`), `T2` (syscall/ioctl, требующий `open` или доп. вызова), `T3` (обход дерева или чтение данных файла). |
| `eager` | Загружается в составе листинга каталога, до первого кадра. |
| `lazy` | Загружается по запросу (видимая область, панель свойств, сортировка по этому полю). |
| `btime` | Birth time, время создания inode. `statx` поле `stx_btime`, бит маски `STATX_BTIME`. |
| `ctime` | Inode change time: меняется при любом изменении inode (в т.ч. `chmod`, `chown`, xattr). Не путать с «временем создания». |
| `mnt_id` | Идентификатор монтирования, `stx_mnt_id`. Нужен, чтобы отличить два разных монтирования одного устройства и не путать `dev`. |
| `d_type` | Поле типа записи в `getdents64`: `DT_REG`, `DT_DIR`, `DT_LNK`, `DT_UNKNOWN`… |
| xattr | Extended attribute: именованный атрибут файла в пространстве имён (`user.`, `security.`, `trusted.`, `system.`). |
| ACL | POSIX ACL, хранится в xattr `system.posix_acl_access` (и `system.posix_acl_default` для каталогов). |
| file flags | Флаги inode, доступные через `FS_IOC_GETFLAGS`/`FS_IOC_SETFLAGS` (`immutable`, `append`, `nodump`, `compressed`…). |
| project quota | Проектный идентификатор XFS/ext4, `FS_IOC_FSGETXATTR` → `fsx_projid`. |
| sparse | Разреженный файл: логические дыры, не занимающие блоков. |
| extent | Непрерывный физический диапазон блоков, выделенный файлу. |
| hole | Диапазон внутри `[0, size)`, не отображённый ни на один extent. |
| reflink | Разделение экстентов между двумя inode (copy-on-write). `FICLONE`/`FICLONERANGE`. |
| COW | Copy-on-write: запись в разделяемый экстент создаёт его приватную копию. |
| hardlink | Второе имя того же inode: `st_nlink > 1`, `(dev, ino)` совпадает. |
| NSS | Name Service Switch: `getpwuid_r`/`getgrgid_r`, за ними могут стоять `sssd`, LDAP, `winbind`. |
| NSS-кэш | Наш процессный кэш «uid → имя» с TTL и жёстким таймаутом. |
| `magic` | Сигнатура содержимого для определения MIME (правила `magic` в shared-mime-info). |
| glob | Правило сопоставления по имени файла (`*.tar.gz`) с весом. |
| `sub-class-of` | Отношение наследования MIME-типов (`text/x-python` → `text/plain`). |

## 3. Полная модель метаданных файла в Linux

### 3.1. Классы стоимости

Стоимость получения метаданных — главный проектный ограничитель. Источник
правды: [F-01](../../research/facts.md) — в KIO 6.28 на 5000 мелких файлов
доминировала именно «стоимость на файл», а не пропускная способность, и одним
из трёх найденных источников накладных расходов был `statx` на каждый исходный
файл. Поэтому любое поле, которое можно не читать, не читается.

| Класс | Что это | Типичная стоимость | Где допустимо |
|---|---|---|---|
| `T0` | Данные уже пришли в `getdents64` (`d_name`, `d_type`, `d_ino`, `d_off`) | 0 дополнительных syscall | всегда, в составе листинга |
| `T1` | Один `statx(2)` с маской `STATX_BASIC_STATS` | единицы µs, тёплый кэш [ТРЕБУЕТ ЗАМЕРА] | листинг, но батчем |
| `T2` | Доп. syscall/ioctl: `listxattr`, `getxattr`, `FS_IOC_GETFLAGS`, `FIEMAP`, `SEEK_DATA` | десятки µs, требует `openat` [ТРЕБУЕТ ЗАМЕРА] | lazy: панель свойств, сортировка, операция |
| `T3` | Обход дерева или чтение содержимого: размер папки, checksum, MIME по magic для всех файлов | мс–секунды | только по явному запросу, в фоне, с отменой |

Правило: **в листинге допустимы только `T0` и `T1`**. `T2` в листинге допустим
только для видимой области (≤ 200 записей) и только если пользователь включил
соответствующую колонку.

### 3.2. Таблица «поле → источник → стоимость → загрузка → показ»

Колонки: `REQ` — идентификатор требования, `Ур.` — уровень обязательности
(RFC 2119, см. [CONVENTIONS](CONVENTIONS.md) §3).

| Поле | Источник | Стоимость | Загрузка | Как показываем | REQ | Ур. |
|---|---|---|---|---|---|---|
| Имя | `getdents64` → `d_name` (байты) | `T0` | eager | как есть; невалидный UTF-8 — через replacement-символы, байты сохраняются | REQ-META-001 | MUST |
| Тип (файл/каталог/симлинк/…)* | `d_type`; при `DT_UNKNOWN` → `statx` `STATX_TYPE` | `T0`, редко `T1` | eager | локализованное имя типа + иконка | REQ-META-002 | MUST |
| Размер | `statx` `STATX_SIZE` (`stx_size`) | `T1` | eager | IEC-формат (§13.1); для каталогов — «—» до подсчёта | REQ-META-003 | MUST |
| Размер на диске | `statx` `STATX_BLOCKS` × 512 | `T1` | eager (только если колонка включена) | «Занято»; для sparse показывает расхождение с размером | REQ-META-004 | SHOULD |
| Права | `statx` `STATX_MODE` → `mode & 0o7777` | `T1` | eager | `rwxr-xr-x` + восьмеричное в подсказке (§13.3) | REQ-META-005 | MUST |
| Владелец (uid → имя) | `statx` `STATX_UID` + NSS `getpwuid_r` | `T1` + `T2` (NSS) | uid eager, имя lazy | имя; при провале NSS — числовой uid | REQ-META-006 | MUST |
| Группа (gid → имя) | `statx` `STATX_GID` + NSS `getgrgid_r` | `T1` + `T2` | uid eager, имя lazy | имя; при провале — числовой gid | REQ-META-007 | MUST |
| atime | `statx` `STATX_ATIME` | `T1` | lazy | только в свойствах | REQ-META-008 | MAY |
| mtime | `statx` `STATX_MTIME` | `T1` | eager | дата по §13.2; ключ сортировки по умолчанию | REQ-META-009 | MUST |
| ctime | `statx` `STATX_CTIME` | `T1` | lazy | свойства, «изменён» | REQ-META-010 | SHOULD |
| btime | `statx` `STATX_BTIME` (если бит в `stx_mask`) | `T1` | lazy | «Создан»; если бита нет — строка скрыта, не «—» | REQ-META-011 | SHOULD |
| inode | `statx` `STATX_INO` | `T1` | eager (для идентичности и hardlink-учёта) | не показываем, кроме свойств | REQ-META-012 | MUST |
| nlink | `statx` `STATX_NLINK` | `T1` | eager | в свойствах; бейдж «ссылка» при `nlink > 1` | REQ-META-013 | SHOULD |
| dev (major:minor) | `statx` `stx_dev_major`/`stx_dev_minor` | `T1` | eager | не показываем; ключ группировки по устройствам | REQ-META-014 | MUST |
| rdev | `statx` `stx_rdev_major`/`stx_rdev_minor` | `T1` | lazy | для устройств: «блочное 8:1» | REQ-META-015 | MAY |
| Блочность (`stx_blksize`) | `statx` `stx_blksize` | `T1` | lazy | свойства, «оптимальный I/O» | REQ-META-016 | MAY |
| Sparse-карта | `lseek(SEEK_DATA/SEEK_HOLE)` или `FIEMAP` | `T2`/`T3` | только свойства | карта «данные/дыры» + суммарно занято | REQ-META-017 | SHOULD |
| Список xattr | `listxattr(2)` (+ `llistxattr`) | `T2` | lazy | счётчик + список имён в свойствах | REQ-META-018 | SHOULD |
| ACL | `getxattr("system.posix_acl_access")` | `T2` | lazy | таблица в свойствах, редактор ACL | REQ-META-019 | MUST |
| SELinux label | `getxattr("security.selinux")` | `T2` | lazy | строка в свойствах, только при наличии | REQ-META-020 | MAY |
| Capabilities | `getxattr("security.capability")` | `T2` | lazy | разобранный набор `cap_*` + бейдж | REQ-META-021 | SHOULD |
| File flags | `ioctl(FS_IOC_GETFLAGS)` на открытом fd | `T2` | lazy | бейджи `immutable`, `append`, `nodump`, `compressed` | REQ-META-022 | SHOULD |
| Project quota (XFS/ext4) | `ioctl(FS_IOC_FSGETXATTR)` → `fsx_projid` | `T2` | lazy | номер проекта в свойствах | REQ-META-023 | MAY |
| Checksum | чтение всего файла + CRC32C / xxh3 | `T3` | только по кнопке | hex-строка + алгоритм; в листинге — никогда | REQ-META-024 | MAY |
| MIME-тип (по имени) | `mime.cache`: glob/reverse-suffix | µs, без syscall (ниже `T1`) | eager | иконка + тип в свойствах | REQ-META-025 | MUST |
| MIME-тип (по содержимому) | `mime.cache` magic: `open`+`read` 8 КиБ | `T2` | lazy (только для файлов без расширения или по «Определить тип») | уточнённый тип | REQ-META-026 | SHOULD |
| Иконка | MIME → `icon-naming` → тема | `T0` из кэша | eager | иконка в делегате | REQ-META-027 | MUST |
| Число элементов папки | подсчёт из `d_type`/`nlink - 2` | `T1`…`T3` | lazy/async | «12 элементов»; при неточности — `12+` | REQ-META-028 | SHOULD |
| Размер папки | рекурсивный обход `st_blocks` с дедупом по `(dev,ino)` | `T3` | только по запросу, отменяемо | «12,4 МиБ» + индикатор «считается» | REQ-META-029 | SHOULD |
| Занятое место с учётом hardlink | агрегация `(dev,ino)` → `st_blocks` один раз | `T3` | по запросу | «занято 3,1 ГиБ (уникально)» | REQ-META-030 | SHOULD |

\* `d_type` — не «тип файла» в смысле `st_mode`: он не содержит прав, на части ФС
(и на части записей) равен `DT_UNKNOWN`, а для `DT_LNK` не говорит, куда ведёт
ссылка. Поэтому «тип» в модели — это `EntryKind`, собранный из `d_type` и
`stx_mode`, а не одно поле ядра.

### 3.3. Тип `EntryMeta`

```rust
// crates/hics-fm-core/src/meta.rs
use bitflags::bitflags;

/// Стоимость получения поля — используется планировщиком загрузки.
#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum MetaTier { T0, T1, T2, T3 }

bitflags! {
    /// Что уже известно про запись. Позволяет не читать повторно.
    #[derive(Copy, Clone, PartialEq, Eq, Debug, Default)]
    pub struct MetaHave: u32 {
        const TYPE   = 1 << 0;
        const SIZE   = 1 << 1;
        const MODE   = 1 << 2;
        const OWNER  = 1 << 3;
        const TIMES  = 1 << 4;
        const BTIME  = 1 << 5;
        const INO    = 1 << 6;
        const MIME   = 1 << 7;
        const XATTR  = 1 << 8;
        const ACL    = 1 << 9;
        const FLAGS  = 1 << 10;
        const SPARSE = 1 << 11;
    }
}

#[derive(Clone, Debug, Default)]
pub struct EntryMeta {
    pub have: MetaHave,
    /// `stx_mode & 0o7777`.
    pub mode: u32,
    pub uid: u32,
    pub gid: u32,
    pub nlink: u32,
    pub ino: u64,
    pub dev: u64,          // makedev(major, minor)
    pub rdev: u64,
    pub size: u64,
    pub blocks_512: u64,
    pub blksize: u32,
    pub mtime: Timestamp,
    pub atime: Option<Timestamp>,
    pub ctime: Option<Timestamp>,
    pub btime: Option<Timestamp>,   // None = ФС не хранит
    pub flags: FileFlags,
    pub projid: Option<u32>,
    pub mime: Option<Arc<MimeType>>,
    pub mime_from_magic: bool,
    /// Имена xattr: только имена, значения — по запросу.
    pub xattr_names: Option<SmallVec<[Arc<str>; 8]>>,
    pub acl: Option<AclSummary>,
    pub selinux_label: Option<Arc<str>>,
    pub capabilities: Option<CapSet>,
    pub sparse: Option<SparseSummary>,
    pub owner_name: Option<Arc<str>>,  // из NSS-кэша
    pub group_name: Option<Arc<str>>,
}
```

`EntryMeta` живёт в `hics-fm-core` и не содержит `std::fs::Metadata`: домен не
зависит от I/O (см. [ARCH-SKELETON](ARCH-SKELETON.md) §A). Заполняется
адаптером `backend-local`.

### 3.4. Требования к модели

| ID | Требование | Ур. | Проверка |
|---|---|---|---|
| REQ-META-031 | `EntryMeta` MUST NOT содержать `std::fs::Metadata`, `PathBuf` или файловых дескрипторов. | MUST | `grep` по `hics-fm-core/src/meta.rs`; CI-линт на запрещённые типы |
| REQ-META-032 | Любое поле с `MetaTier::T2`/`T3` MUST иметь признак «не загружено» отдельно от «значение отсутствует» (`Option`/`MetaHave`). | MUST | unit-тест: `btime=None` при отсутствии `STATX_BTIME` и `mtime=0` — различимы |
| REQ-META-033 | Заполнение `EntryMeta` MUST быть идемпотентным: повторный `statx` не сбрасывает уже загруженные `T2`-поля. | MUST | property-тест на merge |
| REQ-META-034 | `MetaHave` MUST быть согласован с `Option`-полями; рассинхрон — дефект. | MUST | `debug_assert!` в конструкторе + тест |
| REQ-META-035 | Размер структуры `EntryMeta` SHOULD быть ≤ 192 байт. | SHOULD | `std::mem::size_of` в тесте, порог в CI |

## 4. `statx(2)` — детально

`statx` — единственный способ получить метаданные без открытия файла и без
нескольких round-trip'ов. Linux 4.11+. Мы используем его вместо `stat`/`lstat`
везде, кроме случая, когда нужен только `d_type`.

### 4.1. Сигнатура и маски

```c
int statx(int dirfd, const char *restrict pathname, int flags,
          unsigned int mask, struct statx *restrict statxbuf);
```

Маска запроса — то, что мы **хотим**; `stx_mask` в ответе — то, что ядро
**реально заполнило**. Это не одно и то же: ФС может не поддержать поле, и
тогда соответствующий бит в `stx_mask` будет снят, а поле — нулевым.

| Бит | Значение | Поле в `struct statx` | Комментарий |
|---|---|---|---|
| `0x00000001` | `STATX_TYPE` | `stx_mode` (тип) | приходит и с `MODE` |
| `0x00000002` | `STATX_MODE` | `stx_mode` | тип + права |
| `0x00000004` | `STATX_NLINK` | `stx_nlink` | |
| `0x00000008` | `STATX_UID` | `stx_uid` | |
| `0x00000010` | `STATX_GID` | `stx_gid` | |
| `0x00000020` | `STATX_ATIME` | `stx_atime` | |
| `0x00000040` | `STATX_MTIME` | `stx_mtime` | |
| `0x00000080` | `STATX_CTIME` | `stx_ctime` | |
| `0x00000100` | `STATX_INO` | `stx_ino` | |
| `0x00000200` | `STATX_SIZE` | `stx_size` | |
| `0x00000400` | `STATX_BLOCKS` | `stx_blocks` | в 512-байтных единицах |
| `0x000007ff` | `STATX_BASIC_STATS` | всё выше | наш дефолт для листинга |
| `0x00000800` | `STATX_BTIME` | `stx_btime` | не на всех ФС |
| `0x00001000` | `STATX_MNT_ID` | `stx_mnt_id` | Linux 5.8+ |
| `0x00002000` | `STATX_DIOALIGN` | `stx_dio_mem_align`, `stx_dio_offset_align` | Linux 6.1+ |
| `0x00004000` | `STATX_MNT_ID_UNIQUE` | `stx_mnt_id` уникален | Linux 6.8+; **без него `mnt_id` переиспользуется** |

Флаги `flags`:

| Флаг | Значение | Когда используем |
|---|---|---|
| `AT_SYMLINK_NOFOLLOW` `0x100` | не разыменовывать симлинк | всегда для записей каталога: мы показываем сам симлинк |
| `AT_EMPTY_PATH` `0x1000` | `pathname=""` → stat по `dirfd` | когда fd уже открыт (после `openat2`) |
| `AT_NO_AUTOMOUNT` `0x800` | не триггерить автомонтирование | по умолчанию для путей, где не нужен автомоунт (например, обход `~`) |
| `AT_STATX_SYNC_AS_STAT` `0x0000` | поведение по умолчанию | дефолт для локальных ФС |
| `AT_STATX_FORCE_SYNC` `0x2000` | принудительно синхронизировать с сервером | после нашей же операции записи на сетевой ФС |
| `AT_STATX_DONT_SYNC` `0x4000` | не синхронизировать, отдать кэш | листинг больших сетевых каталогов; кэш может быть устаревшим |

### 4.2. Атрибуты inode (`stx_attributes`)

`stx_attributes` — не права и не флаги `FS_IOC_GETFLAGS`, а отдельный набор
битов «свойств», которые ядро знает про inode. Набор поддерживаемых битов
сообщается в `stx_attributes_mask`.

| Бит | Имя | Значение для UI |
|---|---|---|
| `0x00000004` | `STATX_ATTR_COMPRESSED` | «сжатый» (ФС с прозрачным сжатием) |
| `0x00000010` | `STATX_ATTR_IMMUTABLE` | «только чтение, неизменяемый» — блокирует delete/rename |
| `0x00000020` | `STATX_ATTR_APPEND` | «только дописывание» |
| `0x00000040` | `STATX_ATTR_NODUMP` | «не архивировать» (учитывает `dump`) |
| `0x00000800` | `STATX_ATTR_ENCRYPTED` | зашифрован (fscrypt) |
| `0x00001000` | `STATX_ATTR_AUTOMOUNT` | точка автомонтирования |
| `0x00002000` | `STATX_ATTR_MOUNT_ROOT` | корень монтирования |
| `0x00100000` | `STATX_ATTR_VERITY` | fs-verity включён |
| `0x00200000` | `STATX_ATTR_DAX` | DAX |

Важно: `STATX_ATTR_IMMUTABLE`/`APPEND` приходят бесплатно в `statx`, тогда как
те же флаги через `FS_IOC_GETFLAGS` требуют `open`+`ioctl`. Для показа бейджа
«immutable» в листинге используем `statx`, а `FS_IOC_GETFLAGS` — только в
свойствах, где нужен полный набор (`nodump`, `compressed`, `noatime`,
`projinherit`).

### 4.3. Код вызова

```rust
// crates/hics-fm-backend-local/src/statx.rs
use rustix::fs::{statx, AtFlags, Statx, StatxFlags};
use rustix::fd::AsFd;

/// Тёплый путь листинга: базовая маска, без btime.
pub fn stat_basic(dirfd: impl AsFd, name: &std::ffi::OsStr) -> std::io::Result<Statx> {
    let mut buf = Statx::default();
    statx(
        dirfd,
        name,
        AtFlags::SYMLINK_NOFOLLOW | AtFlags::NO_AUTOMOUNT,
        StatxFlags::BASIC_STATS,
        &mut buf,
    )?;
    Ok(buf)
}

/// Ленивый путь: btime + mnt_id, только для видимой области.
pub fn stat_full(dirfd: impl AsFd, name: &std::ffi::OsStr) -> std::io::Result<Statx> {
    let mut buf = Statx::default();
    statx(
        dirfd,
        name,
        AtFlags::SYMLINK_NOFOLLOW | AtFlags::NO_AUTOMOUNT,
        StatxFlags::BASIC_STATS | StatxFlags::BTIME | StatxFlags::MNT_ID,
        &mut buf,
    )?;
    Ok(buf)
}

/// Проверка «есть ли btime на этой ФС» — один раз на точку монтирования.
pub fn probe_btime(dirfd: impl AsFd, name: &std::ffi::OsStr) -> std::io::Result<bool> {
    Ok(stat_full(dirfd, name)?.stx_mask.contains(StatxFlags::BTIME))
}
```

Требования по вызову:

| ID | Требование | Ур. | Проверка |
|---|---|---|---|
| REQ-META-036 | Маска `statx` MUST быть минимально достаточной: `BASIC_STATS` для листинга, `+BTIME+MNT_ID` только для lazy-пути. | MUST | code review + бенч: листинг 10k с `BTIME` и без, разница фиксируется |
| REQ-META-037 | `AT_SYMLINK_NOFOLLOW` MUST использоваться для всех записей каталога. | MUST | тест на симлинке: размер = длина цели, тип = `LNK` |
| REQ-META-038 | Результат `statx` MUST проверяться по `stx_mask`, а не по «нулевому значению» поля. | MUST | тест на tmpfs: `btime` отсутствует, `stx_btime.tv_sec == 0` |
| REQ-META-039 | `statx` MUST вызываться только из `spawn_blocking`-пула (см. [ARCH-SKELETON](ARCH-SKELETON.md) §C). | MUST | `#[deny]`-обёртка + тест на `Send`-границе |

### 4.4. `stx_btime`: где есть, где нет

| ФС | `btime` | Условие |
|---|---|---|
| ext4 | да | inode ≥ 256 байт и `extra_isize` достаточен; для старых inode — нет |
| XFS | да | с версии ядра 4.11 |
| btrfs | да | всегда |
| f2fs | да | всегда |
| ntfs3 | да | из `CreationTime` NTFS |
| tmpfs | **нет** | `shmem` не хранит btime |
| ext2/ext3 | нет | нет места в inode |
| vfat | нет | ФС не хранит creation time |
| exfat | нет (ядро не отдаёт) | creation time есть в формате, но `statx` его не возвращает [ТРЕБУЕТ ЗАМЕРА] |
| overlayfs | зависит от нижнего слоя | в `stx_mask` бит появляется, если нижняя ФС его отдаёт |
| NFS | обычно нет | `GETATTR` без `time_create`; NFSv4.1+ `time_create` появился в RFC 7862, поддержка серверов фрагментарна |
| CIFS/SMB | да (часто) | из `CreationTime` SMB |
| FUSE | зависит от реализации | бит выставляет сама ФС |

Следствие: **наличие `btime` — не гарантия, а свойство пары (ФС, inode)**.
UI обязан скрывать строку «Создан», если бит снят, а не показывать «01.01.1970».

### 4.5. `stx_mnt_id`

`stx_mnt_id` (Linux 5.8) — идентификатор монтирования. Зачем он нужен:

1. `dev` (`st_dev`) одинаков для всех монтирований одного блочного устройства
   (bind-mount, btrfs subvolume, overlay). Два разных «места» на одном `dev`
   выглядят одинаково.
2. Кэш миниатюр, кэш MIME и undo-журнал должны различать монтирования:
   путь `/mnt/a/x` и `/mnt/b/x` при bind-mount — разные URI.
3. `mount_id` переиспользуется после `umount`. Начиная с 6.8 есть
   `STATX_MNT_ID_UNIQUE`, который этого не делает. Мы запрашиваем `MNT_ID`
   всегда, а `MNT_ID_UNIQUE` — если ядро поддерживает; при отсутствии
   уникальности к `(mnt_id)` добавляем `st_dev` и время монтирования из
   `/proc/self/mountinfo`.

| ID | Требование | Ур. | Проверка |
|---|---|---|---|
| REQ-META-040 | Ключ «тома» в кэшах MUST быть `(mnt_id, st_dev, fs_type, root_path)`, а не `st_dev`. | MUST | тест с bind-mount: два URI не смешиваются |
| REQ-META-041 | При отсутствии `STATX_MNT_ID_UNIQUE` MUST быть предусмотрена инвалидация кэшей по событию `mount`/`umount` через `POLLPRI` на `/proc/self/mounts` или эквивалентные уведомления ядра об изменении пространства монтирования. | SHOULD | интеграционный тест с реальным `umount` во время работы |

### 4.6. `AT_STATX_DONT_SYNC` vs `AT_STATX_FORCE_SYNC`

На локальных ФС оба флага почти ничего не меняют: атрибуты уже в памяти, а
`FORCE_SYNC` для ext4/XFS лишь гарантирует, что не будет отдано «грязное»
значение из журнала. Смысл появляется на сетевых ФС.

| Сценарий | Флаг | Почему |
|---|---|---|
| Листинг каталога на NFS/CIFS, пользователь листает | `DONT_SYNC` | не хотим RPC на каждую запись; допускаем устаревший размер/время в пределах `actimeo` |
| Только что завершили нашу операцию записи | `FORCE_SYNC` | иначе UI покажет старый размер и «операция не сработала» |
| Панель свойств по явному запросу | `FORCE_SYNC` | пользователь ждёт точных данных |
| Фоновый обход дерева (размер папки) | `DONT_SYNC` | скорость важнее точности |
| Проверка «не изменился ли файл перед перезаписью» | `FORCE_SYNC` | иначе конфликт не будет обнаружен |

```rust
pub enum SyncPolicy { AsStat, Force, DontSync }

impl SyncPolicy {
    fn to_at_flags(self) -> AtFlags {
        match self {
            SyncPolicy::AsStat  => AtFlags::empty(),
            SyncPolicy::Force   => AtFlags::STATX_FORCE_SYNC,
            SyncPolicy::DontSync => AtFlags::STATX_DONT_SYNC,
        }
    }
}
```

| ID | Требование | Ур. | Проверка |
|---|---|---|---|
| REQ-META-042 | Перед деструктивной операцией над существующим файлом MUST выполняться `statx` с `FORCE_SYNC` для проверки «не изменился ли объект». | MUST | тест: изменить файл в обход приложения, попытаться перезаписать — конфликт обнаружен |
| REQ-META-043 | Фоновые обходы MUST использовать `DONT_SYNC`. | SHOULD | бенч на NFS-стенде: число RPC на каталог |

### 4.7. Кэш атрибутов ядра и его влияние на UI

Мы не управляем кэшем ядра напрямую, но обязаны знать его параметры, потому что
от них зависит «свежесть» того, что мы показываем.

| ФС | Параметр | Значение по умолчанию | Что означает |
|---|---|---|---|
| NFSv3 | `acregmin`/`acregmax` | 3 s / 60 s | кэш атрибутов регулярного файла |
| NFSv3 | `acdirmin`/`acdirmax` | 30 s / 60 s | кэш атрибутов каталога |
| NFSv4 | `actimeo` | задаёт все четыре сразу | — |
| NFS | `lookupcache` = `pos`/`none`/`all` | `all` (для v4.1+) | кэш результатов lookup по имени |
| NFS | `noac` | выключен | полностью отключает кэш, каждый `statx` — RPC |
| CIFS | `actimeo` | 1 s (по умолчанию с ядра 3.x) | аналогично |
| CIFS | `cache` = `strict`/`none`/`loose` | `strict` | влияет на `read`/`write`, не на `statx` |

Следствия, которые MUST быть в поведении:

1. На сетевой ФС «файл только что создан, но его ещё не видно» — нормальное
   явление в пределах `actimeo`. Мы не показываем ошибку, а делаем
   `FORCE_SYNC`-перечитку после своей операции.
2. Переименование на NFS может временно дать `ESTALE` при обращении по старому
   пути. Это не «файл удалён» — это устаревший file handle; UI показывает
   «обновляется» и перечитывает каталог.
3. При `noac` листинг каталога на 10 000 записей превращается в 10 000 RPC.
   Мы обязаны ограничить параллелизм (см. §15) и показывать прогресс.

| ID | Требование | Ур. | Проверка |
|---|---|---|---|
| REQ-META-044 | Для ФС, определённых как сетевые (`nfs`, `nfs4`, `cifs`, `smb3`, `9p`, `fuse.sshfs`), `statx` в листинге MUST идти с ограничением параллелизма ≤ 8 и с `DONT_SYNC` по умолчанию. | MUST | тест с задержкой в фейковом бэкенде (`hics-fm-testkit`) |
| REQ-META-045 | `ESTALE` MUST транслироваться в «каталог устарел, обновить», а не в «файл не найден». | MUST | unit-тест на маппинг errno |

### 4.8. Ограничения и деградация

| Ограничение | Проявление | Наше поведение |
|---|---|---|
| ФС не поддерживает `STATX_*` бит | бит снят в `stx_mask` | поле скрыто, не «0» |
| Ядро < 4.11 | `statx` → `ENOSYS` | fallback на `lstat` + `statx`-эмуляцию (без `btime`/`mnt_id`), фиксируем в логе `OBS` |
| `statx` на `O_PATH`-fd без `AT_EMPTY_PATH` | `EBADF` | всегда передаём `AT_EMPTY_PATH` вместе с `""` |
| `d_type == DT_UNKNOWN` | нельзя определить тип без `statx` | `statx` с `STATX_TYPE` (дешевле, чем `BASIC_STATS`) |
| Автомонтирование (autofs) | `statx` может «дёрнуть» монтирование и подвиснуть | `AT_NO_AUTOMOUNT` для обходов; явное монтирование — только по действию пользователя |
| Таймаут на «залипшей» NFS-точке | `statx` в D-состоянии, не отменяется | операция в отдельном потоке, UI не блокируется; жёсткий таймаут 5 с [ТРЕБУЕТ ЗАМЕРА] → показываем «том не отвечает» |

## 5. Права и владение

### 5.1. POSIX mode и umask

`mode` — 16 бит: тип (`S_IFMT`) + права (`0o7777`, включая sticky/setuid/setgid).

| Бит | Имя | Смысл для каталога | Смысл для файла |
|---|---|---|---|
| `0o4000` | `S_ISUID` | игнорируется | выполнение от имени владельца |
| `0o2000` | `S_ISGID` | новые объекты наследуют gid каталога | выполнение от имени группы |
| `0o1000` | `S_ISVTX` | удалять может только владелец объекта/каталога/root | игнорируется |
| `0o0400`…`0o0004` | `rwx` | чтение/вход/запись в каталог | чтение/запись/исполнение |

`umask` процесса влияет **только на момент создания** и только если у каталога
нет default ACL. Наша политика:

1. При создании файла в результате операции (копирование) мы **не полагаемся
   на umask**: создаём с `0o600` (или `0o700` для каталога), затем явно
   выставляем итоговый режим через `fchmod`.
2. Причина: между `open(…, 0o666)` и `fchmod` файл существует с правами,
   определяемыми umask пользователя, что для setuid-бита и для группового
   доступа — окно безопасности.
3. Итоговый режим = `src_mode & 0o7777`, но `S_ISUID`/`S_ISGID` **снимаются**
   до завершения копирования и восстанавливаются последним шагом (см. §8).

```rust
/// Безопасная последовательность: создать закрытым, наполнить, выставить режим.
pub fn create_private(path: &Path) -> std::io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
}

pub fn apply_mode(f: &std::fs::File, mode: u32) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    // Сначала снять suid/sgid, выставить остальное, потом вернуть спец-биты.
    f.set_permissions(std::fs::Permissions::from_mode(mode & 0o777))?;
    if mode & 0o7000 != 0 {
        f.set_permissions(std::fs::Permissions::from_mode(mode & 0o7777))?;
    }
    Ok(())
}
```

### 5.2. `chmod`: `fchmodat` и `fchmodat2`

| Вызов | Появился | Особенность |
|---|---|---|
| `chmod(2)` | всегда | по пути, следует симлинкам |
| `fchmod(2)` | всегда | по fd, без гонок; **предпочтительный** |
| `fchmodat(2)` | всегда | на Linux **не поддерживает** `AT_SYMLINK_NOFOLLOW` (возвращает `ENOTSUP`) |
| `fchmodat2(2)` | Linux 6.5 | поддерживает `AT_SYMLINK_NOFOLLOW` и `AT_EMPTY_PATH` |

На Linux **нельзя** изменить права симлинка: `chmod` на симлинк всегда
работает с целью. Это надо явно говорить в UI («права символической ссылки
неизменяемы, изменены права цели»), а не молча менять цель.

| ID | Требование | Ур. | Проверка |
|---|---|---|---|
| REQ-META-046 | Изменение прав MUST выполняться через `fchmod` на уже открытом fd, а не через `chmod(path)`. | MUST | code review; тест на гонку подмены пути |
| REQ-META-047 | Для симлинка MUST NOT предлагаться изменение прав; в диалоге свойств поле прав заблокировано с пояснением. | MUST | UI-тест |
| REQ-META-048 | При `EPERM` на `chmod` MUST показываться причина («не владелец»), а не общее «ошибка». | SHOULD | тест на чужом файле |

### 5.3. Владение: только root

`chown(2)` требует `CAP_CHOWN`. Обычный пользователь может изменить **группу**
файла, если он владелец и состоит в целевой группе (и файл не setuid при
смене группы — ядро снимает setuid/setgid при `chown` для непривилегированного).

Отсюда архитектура: смена владельца — **отдельная привилегированная операция**.

```text
UI (диалог «Свойства → Владелец»)
  │  D-Bus: org.hics.Files.Helper1.Chown(fd, uid, gid, recursive) — только huub, без путей (§20)
  ▼
polkit-хелпер (отдельный процесс, системная шина, без setuid)
  │  активная локальная сессия отправителя, polkit org.hics.files.chown по sender, повторная проверка UID/GID
  │  вложенные записи через openat2(RESOLVE_BENEATH|RESOLVE_NO_SYMLINKS|RESOLVE_NO_XDEV)
  │  fchownat по fd, отмена только от того же sender, до 100 000 объектов с корнем
  ▼
ответ: список успехов/ошибок, без вывода errno наружу как строки
```

| ID | Требование | Ур. | Проверка |
|---|---|---|---|
| REQ-META-049 | Смена владельца MUST NOT выполняться в основном процессе приложения. | MUST | code review: нет `chown` вне `hics-fm-helper` |
| REQ-META-050 | Хелпер MUST проверять polkit-action `org.hics.files.chown` и MUST NOT принимать произвольные `uid`/`gid` без повторной валидации. | MUST | тест: вызов без авторизации → отказ |
| REQ-META-051 | Хелпер MUST открывать пути через `openat2` с `RESOLVE_BENEATH` и работать по fd. | MUST | тест с симлинком-ловушкой |
| REQ-META-052 | Рекурсивная смена владельца MUST иметь лимит (100 000 объектов) и отчёт о частичном успехе. | SHOULD | тест на дереве 200k |

### 5.4. ACL: формат и семантика

ACL хранится в xattr:

- `system.posix_acl_access` — ACL доступа;
- `system.posix_acl_default` — ACL по умолчанию (только у каталогов).

Бинарный формат — `posix_acl_xattr_header` + массив `posix_acl_xattr_entry`:

```c
struct posix_acl_xattr_header { __le32 a_version; };   /* 0x0002 */

struct posix_acl_xattr_entry {
    __le16 e_tag;    /* ACL_USER_OBJ=0x01, ACL_USER=0x02, ACL_GROUP_OBJ=0x04,
                        ACL_GROUP=0x08, ACL_MASK=0x10, ACL_OTHER=0x20 */
    __le16 e_perm;   /* ACL_READ=0x04, ACL_WRITE=0x02, ACL_EXECUTE=0x01 */
    __le32 e_id;     /* uid/gid для USER/GROUP, 0xFFFFFFFF для остальных */
};
```

Порядок записей фиксирован и обязателен: `USER_OBJ`, `USER*`, `GROUP_OBJ`,
`GROUP*`, `MASK`, `OTHER`. Ядро отвергает неправильный порядок с `EINVAL`.

```rust
// crates/hics-fm-meta/src/acl.rs
pub const ACL_XATTR_VERSION: u32 = 0x0002;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AclTag { UserObj, User, GroupObj, Group, Mask, Other }

#[derive(Clone, Copy, Debug)]
pub struct AclPerm { pub read: bool, pub write: bool, pub exec: bool }

#[derive(Clone, Debug)]
pub struct AclEntry { pub tag: AclTag, pub id: Option<u32>, pub perm: AclPerm }

#[derive(Clone, Debug)]
pub struct PosixAcl { pub entries: Vec<AclEntry> }

impl PosixAcl {
    /// Разбор сырого значения xattr. Возвращает `Err` на любой неизвестный тег:
    /// молча игнорировать записи ACL нельзя — это скрытая потеря прав.
    pub fn parse(raw: &[u8]) -> Result<Self, AclError> { /* … */ }

    /// Сборка значения для setxattr с проверкой порядка записей.
    pub fn encode(&self) -> Result<Vec<u8>, AclError> { /* … */ }

    /// Эквивалент ли ACL «обычным» правам 0o755 (минимальная ACL, без mask).
    pub fn is_minimal(&self) -> bool { /* … */ }
}
```

Наследование при создании (правила ядра, не наши):

| Ситуация | Результат |
|---|---|
| Каталог без default ACL | права ребёнка = `mode_requested & ~umask` |
| Каталог с default ACL | права ребёнка = default ACL, а `mode_requested & ~umask` уходит **в `ACL_MASK`** для файла; umask игнорируется |
| Создание **подкаталога** в каталоге с default ACL | default ACL наследуется и как access, и как default |
| `mkdir` с `mode=0o777` в каталоге с default ACL `u::rwx,g::r-x,o::---` | ребёнок получит `u::rwx,g::r-x,m::r-x,o::---` |
| ACL содержит `MASK` без `GROUP_OBJ` | невозможно, ядро отвергнет |

| ID | Требование | Ур. | Проверка |
|---|---|---|---|
| REQ-META-053 | Редактор ACL MUST сохранять порядок записей и MUST NOT «нормализовать» ACL, отбрасывая маску. | MUST | round-trip тест: `parse(encode(x)) == x` на 50 реальных ACL |
| REQ-META-054 | При показе прав MUST различать «обычные права» и «есть ACL» (индикатор `+` в `ls -l`). | MUST | тест: файл с ACL показывает `+` |
| REQ-META-055 | Установка ACL MUST идти через `setxattr` только после валидации в `PosixAcl::encode`; сырые байты из UI запрещены. | MUST | code review |
| REQ-META-056 | Изменение default ACL каталога MUST NOT ретроактивно менять существующих детей (это поведение ядра, мы его не эмулируем). | MUST | тест + текст подсказки в UI |

### 5.5. Sticky bit и setgid-каталоги

| Бит | Где | Поведение ядра | Что показываем |
|---|---|---|---|
| `S_ISVTX` на каталоге | `/tmp`, общие папки | удалять/переименовывать объект может владелец объекта, владелец каталога или root | иконка-замок в заголовке, `t` в строке прав |
| `S_ISGID` на каталоге | рабочие группы | новые файлы получают gid каталога, новые подкаталоги — gid + setgid | бейдж «группа: X (наследуется)» |
| `S_ISGID` на файле без `x` | — | мандатный lock (Linux игнорирует) | показываем `S`, предупреждаем |
| `S_ISUID` на файле | — | выполнение с euid владельца | бейдж, предупреждение в свойствах |

### 5.6. SUID/SGID: опасности и наша политика

| Риск | Проявление | Мера |
|---|---|---|
| SUID-бинарь, принадлежащий пользователю | повышение привилегий до этого пользователя; бесполезно, но выглядит опасно | предупреждение в свойствах, не блокируем |
| SUID + запись владельцу | классический вектор локального root | предупреждение, лог `SEC` |
| Копирование SUID-файла | если ставить режим до `chown`, получаем SUID-root файл, принадлежащий копировавшему | порядок операций в §8.3 |
| Архив с SUID | распаковка «как есть» создаёт SUID | при распаковке SUID/SGID снимаются по умолчанию (настройка) |
| `chown` снимает SUID | неожиданная потеря бита | сообщаем в отчёте операции |

| ID | Требование | Ур. | Проверка |
|---|---|---|---|
| REQ-META-057 | При копировании `S_ISUID`/`S_ISGID` MUST устанавливаться последним шагом, после `chown` и записи данных. | MUST | тест: скопировать SUID-файл, проверить порядок через `strace`/лог |
| REQ-META-058 | Распаковка архивов MUST снимать `S_ISUID`/`S_ISGID` по умолчанию; включение — отдельная настройка `ops.archive.preserve_suid=false`. | MUST | тест с tar, содержащим SUID |
| REQ-META-059 | Если итоговый владелец файла ≠ владелец источника, SUID/SGID MUST быть сняты и это MUST быть отражено в отчёте. | MUST | тест: копия от другого пользователя |
## 6. xattr

### 6.1. Пространства имён

| Пространство | Кто может писать (Linux, без capabilities) | Примеры | Что мы делаем |
|---|---|---|---|
| `user.*` | владелец файла (при наличии прав на запись в inode) | `user.xdg.tags`, `user.hics.color` | читаем и пишем — это наш основной канал |
| `trusted.*` | только `CAP_SYS_ADMIN` | `trusted.overlay.*` | не читаем, не показываем |
| `security.*` | подсистемы LSM / `CAP_SYS_ADMIN` для `security.capability` требует `CAP_SETFCAP` | `security.selinux`, `security.capability`, `security.ima` | читаем (если разрешено), пишем только `security.capability` через явную операцию с правами |
| `system.*` | ядро; `system.posix_acl_*` — владелец; `system.nfs4_acl` — по правилам NFS | `system.posix_acl_access`, `system.posix_acl_default` | ACL — через §5.4; остальное не трогаем |

Правило: **`trusted.*` не читаем вообще**. Причина двойная: бесполезно
(`EPERM`/`ENODATA` для непривилегированного) и дорого (лишний `getxattr` на
каждую запись в списке).

### 6.2. Лимиты

| Ограничение | Значение | Источник |
|---|---|---|
| Длина имени атрибута | ≤ 255 байт (`XATTR_NAME_MAX`) | `limits.h` |
| Длина значения | ≤ 64 КиБ (`XATTR_SIZE_MAX`) = 65536 | `limits.h` |
| ext4: суммарный объём xattr на inode | ограничен местом в inode и одним доп. блоком; практически 3–4 КиБ на 256-байтных inode [ТРЕБУЕТ ЗАМЕРА] | тест `setfattr` |
| XFS: суммарный объём | до 64 КиБ на inode (в «remote»-блоке) | тест |
| btrfs: суммарный объём | ограничен item'ом дерева; практически десятки КиБ [ТРЕБУЕТ ЗАМЕРА] | тест |
| tmpfs | `user.*` поддерживается с Linux 6.6; до этого — `EOPNOTSUPP` | `tmpfs(5)` |
| vfat | xattr нет вообще (`EOPNOTSUPP`) | — |
| exfat | xattr нет | — |
| ntfs3 | `user.*`/`system.*` отображаются на NTFS EAs; `security.*` — ограниченно | — |
| CIFS | `user.*` — через SMB EAs, если сервер поддерживает; иначе `EOPNOTSUPP` | — |
| NFS | `user.*` обычно `EOPNOTSUPP`; `system.nfs4_acl` — отдельный механизм | — |
| overlayfs | xattr нижнего слоя через `trusted.overlay.*`; `user.*` — от нижнего слоя | — |

### 6.3. `listxattr` и гонка размера

`listxattr` возвращает список NUL-терминированных имён. Размер заранее
неизвестен, и между «спросили размер» и «прочитали» список может вырасти.
Классический цикл с `ERANGE`:

```rust
// crates/hics-fm-backend-local/src/xattr.rs
use rustix::fs::{flistxattr, fgetxattr, fsetxattr, XattrFlags};

/// Список имён xattr по открытому fd. Устойчив к гонке размера.
/// Возвращает `Ok(None)`, если ФС не поддерживает xattr.
pub fn list_names(fd: impl std::os::fd::AsFd) -> std::io::Result<Option<Vec<Vec<u8>>>> {
    let mut cap = 1024usize;
    for _ in 0..8 {
        let mut buf = vec![0u8; cap];
        match flistxattr(fd, &mut buf) {
            Ok(n) => {
                buf.truncate(n);
                return Ok(Some(split_nul(&buf)));
            }
            Err(rustix::io::Errno::RANGE) => {
                // Список вырос между вызовами: удваиваем, но не бесконечно.
                cap = (cap * 2).min(1 << 20);
            }
            Err(rustix::io::Errno::NODATA) => return Ok(Some(Vec::new())),
            // ENOTSUP и EOPNOTSUPP в Linux — один и тот же код.
            Err(rustix::io::Errno::NOTSUP) => return Ok(None),
            Err(e) => return Err(e.into()),
        }
    }
    Err(std::io::Error::other("listxattr: unstable after 8 attempts"))
}

fn split_nul(buf: &[u8]) -> Vec<Vec<u8>> {
    buf.split(|b| *b == 0).filter(|s| !s.is_empty()).map(|s| s.to_vec()).collect()
}
```

Почему 8 попыток и потолок 1 МиБ: список xattr, который растёт быстрее, чем мы
удваиваем буфер, — это либо активная атака, либо баг в чужом ПО; в обоих случаях
нам не нужен его полный список. Потолок защищает от `OOM` при 4 млн атрибутов.

| ID | Требование | Ур. | Проверка |
|---|---|---|---|
| REQ-META-060 | `listxattr` MUST выполняться по открытому fd (`flistxattr`), а не по пути. | MUST | code review |
| REQ-META-061 | Цикл `ERANGE` MUST быть ограничен 8 итерациями и потолком 1 МиБ. | MUST | unit-тест с фейковым `flistxattr`, возвращающим `ERANGE` всегда |
| REQ-META-062 | `ENODATA` от `getxattr` MUST трактоваться как «атрибута нет», а не как ошибка. | MUST | unit-тест |
| REQ-META-063 | `EOPNOTSUPP` от `listxattr` MUST кэшироваться на точку монтирования (не пробовать снова на каждом файле). | SHOULD | тест: 1000 файлов на vfat → 1 попытка |

#### Нормативное исключение REQ-META-060 для O_PATH-симлинков

Для обычных файлов и каталогов `list` xattr MUST выполняться через
`flistxattr` по удерживаемому дескриптору; исключение ниже их не касается.

На Linux нет fd-only xattr API для симлинка, закреплённого через
`O_PATH | O_NOFOLLOW`: `flistxattr`/`fgetxattr`/`fsetxattr` возвращают
`EBADF`, а `listxattrat(AT_EMPTY_PATH)` для такого дескриптора также
неприменим. Разрешено единственное исключение:

- оно относится только к симлинку, закреплённому `O_PATH | O_NOFOLLOW`;
  обычный файл, каталог или O_PATH-дескриптор цели не допускаются;
- используется только доверенный `/proc/self/fd/<fd>`, при этом дескриптор
  удерживается на протяжении всей операции и не заменяется;
- запрещён fallback к исходному пользовательскому пути при любом отказе,
  включая исчезновение procfs;
- недоступность доверенного procfs — явная ошибка вызывающему, а не
  повтор операции по имени;
- операции с атрибутами симлинка не должны переходить к целевому объекту;
  подмена пути, удаление симлинка и dangling-симлинк покрыты регрессиями;
- при появлении полноценного fd-only API ядра исключение подлежит пересмотру
  и удалению.

Матрица приёмки: `REQ-META-060.json`; архитектурное описание — §3.8.1
`04-architecture.md`.

### 6.4. `XATTR_CREATE` / `XATTR_REPLACE`

| Флаг | Поведение | Где используем |
|---|---|---|
| `0` | создать или заменить | обычная запись тегов |
| `XATTR_CREATE` | только создать; если есть — `EEXIST` | «первичная» инициализация, чтобы не перетереть чужое |
| `XATTR_REPLACE` | только заменить; если нет — `ENODATA` | обновление существующего, когда потеря атрибута недопустима |

Запись тегов идёт циклом «прочитать → изменить → записать с `XATTR_REPLACE`»,
но это не атомарно: между чтением и записью другой процесс (Dolphin) может
изменить значение. Полностью решить нельзя — POSIX xattr не даёт CAS. Мы:

1. читаем значение перед записью;
2. пишем с `XATTR_REPLACE`;
3. сразу перечитываем и сравниваем с ожидаемым;
4. при расхождении — конфликт: показываем «теги изменены другой программой»,
   предлагаем «моё / чужое / объединить».

| ID | Требование | Ур. | Проверка |
|---|---|---|---|
| REQ-META-064 | Запись собственных xattr MUST использовать `XATTR_REPLACE` (или `XATTR_CREATE` при первой записи), а не «слепой» `setxattr`. | MUST | code review |
| REQ-META-065 | После записи MUST выполняться контрольное перечитывание; расхождение → конфликт, не «успех». | MUST | тест с параллельным писателем |

## 7. Наши собственные метаданные

### 7.1. Формат — единый и фиксированный

Требование совместимости: теги, рейтинг и комментарий должны быть видны в
Dolphin, Baloo и любом другом файловом менеджере, который читает те же xattr.
Поэтому мы **не изобретаем свой формат** для того, что уже стандартизовано
де-факто в KDE-экосистеме.

| Поле | xattr | Формат значения | Лимит | Совместимость |
|---|---|---|---|---|
| Теги | `user.xdg.tags` | список через запятую, UTF-8, без пробелов после запятой | значение ≤ 4 КиБ, ≤ 64 тега, тег ≤ 128 символов | Dolphin, Baloo |
| Рейтинг | `user.xdg.rating` | десятичное целое `0`…`10`, ASCII | 2 байта | Dolphin (0 = нет оценки) |
| Комментарий | `user.xdg.comment` | UTF-8, одна строка, `\n` запрещён | ≤ 4 КиБ | Dolphin |
| Цвет метки | `user.hics.color` | имя из палитры: `red`, `orange`, `yellow`, `green`, `blue`, `purple`, `grey` | ≤ 16 байт | только HICS Files |
| Счётчик открытий | `user.hics.opened` | `u64` в десятичном ASCII | 20 байт | только HICS Files |
| Пользовательские поля | `user.hics.fields` | JSON-объект, UTF-8, ключи `[a-z0-9_.-]{1,64}` | ≤ 8 КиБ | только HICS Files |
| Версия схемы | `user.hics.meta_version` | `1` | 2 байта | только HICS Files |
| Стабильный id файла | `user.hics.fid` | UUIDv4 в нижнем регистре | 36 байт | только HICS Files, **опционально** |

Почему именно так:

- **`user.xdg.tags` — запятые, не JSON.** Это формат, который уже пишет Dolphin;
  JSON там сломал бы совместимость. Экранирование: символы `,` и `\` внутри
  тега экранируются `\`; ведущие и хвостовые пробелы обрезаются; пустые
  элементы отбрасываются; дубликаты (после нормализации Unicode NFC +
  `to_lowercase` для сравнения) схлопываются, но **исходное написание
  сохраняется** первого вхождения.
- **`user.xdg.rating` — целое 0…10 строкой.** Тот же диапазон, что у Dolphin;
  дробные значения не поддерживаем, чтобы не расходиться с чужим парсером.
- **`user.hics.fields` — JSON**, потому что произвольная структура; но он
  в отдельном атрибуте, чтобы не ломать чужие парсеры `user.xdg.tags`.
- **Всё пишется в одном месте** — модуле `hics-fm-meta::own`, и ни один другой
  модуль не имеет права формировать эти строки.

```rust
// crates/hics-fm-meta/src/own.rs
use serde::{Deserialize, Serialize};

pub const XATTR_TAGS: &str = "user.xdg.tags";
pub const XATTR_RATING: &str = "user.xdg.rating";
pub const XATTR_COMMENT: &str = "user.xdg.comment";
pub const XATTR_COLOR: &str = "user.hics.color";
pub const XATTR_OPENED: &str = "user.hics.opened";
pub const XATTR_FIELDS: &str = "user.hics.fields";
pub const XATTR_VERSION: &str = "user.hics.meta_version";
pub const META_VERSION: u8 = 1;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OwnMeta {
    pub tags: Vec<String>,
    pub rating: Option<u8>,        // 0..=10
    pub comment: Option<String>,
    pub color: Option<ColorLabel>,
    pub opened: u64,
    pub fields: std::collections::BTreeMap<String, String>,
}

/// Сериализация тегов в формат `user.xdg.tags` (совместим с Dolphin).
pub fn encode_tags(tags: &[String]) -> String {
    let mut out = String::new();
    for (i, t) in tags.iter().enumerate() {
        if i > 0 { out.push(','); }
        for ch in t.chars() {
            if ch == ',' || ch == '\\' { out.push('\\'); }
            out.push(ch);
        }
    }
    out
}

/// Разбор с устойчивостью к «мусору» от чужих программ: неизвестное
/// экранирование не паникует, а трактуется буквально.
pub fn decode_tags(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut esc = false;
    for ch in raw.chars() {
        if esc { cur.push(ch); esc = false; continue; }
        match ch {
            '\\' => esc = true,
            ',' => { let t = cur.trim(); if !t.is_empty() { out.push(t.to_string()); } cur.clear(); }
            _ => cur.push(ch),
        }
    }
    let t = cur.trim();
    if !t.is_empty() { out.push(t.to_string()); }
    out
}
```

### 7.2. Обязательное дублирование в SQLite

xattr — **первичный** источник (переносится с файлом), SQLite — **индекс-кэш**
(быстрый поиск, работа на ФС без xattr, восстановление после сбоя).

```sql
-- crates/hics-fm-meta/src/store/schema.sql  (миграция v3)
CREATE TABLE IF NOT EXISTS own_meta (
    dev            INTEGER NOT NULL,
    ino            INTEGER NOT NULL,
    /* денормализованный путь — только для отладки, не ключ */
    path_hint      TEXT,
    tags           TEXT NOT NULL DEFAULT '',   -- тот же формат, что в xattr
    rating         INTEGER,                    -- NULL = нет
    comment        TEXT,
    color          TEXT,
    opened         INTEGER NOT NULL DEFAULT 0,
    fields_json    TEXT NOT NULL DEFAULT '{}',
    meta_version   INTEGER NOT NULL DEFAULT 1,
    /* снимок inode на момент записи строки — для разрешения конфликтов */
    file_ctime_sec INTEGER NOT NULL,
    file_ctime_nsec INTEGER NOT NULL,
    file_size      INTEGER NOT NULL,
    xattr_present  INTEGER NOT NULL DEFAULT 0, -- 1 = значение пришло из xattr
    updated_at     INTEGER NOT NULL,
    PRIMARY KEY (dev, ino)
) WITHOUT ROWID;

CREATE INDEX IF NOT EXISTS own_meta_tags ON own_meta(tags);
```

`path_hint` не является ключом и не обновляется при каждом переименовании —
иначе переименование каталога с 100k файлов порождает 100k `UPDATE`. Он
обновляется лениво, при следующем чтении метаданных файла.

### 7.3. Разрешение конфликтов «xattr vs БД»

Правило: **побеждает xattr**, и не по «времени записи в БД», а по признаку
«inode изменился после того, как мы записали строку».

```text
read_own_meta(entry):
  x  = read_xattr(entry)                 # может быть None (нет xattr / нет поддержки)
  db = db.get(dev, ino)                  # может быть None

  if x is Some:
      if db is None or db.file_ctime != entry.ctime:
          # inode менялся после нашей записи → xattr свежее
          db = upsert(db, x, ctime=entry.ctime, xattr_present=1)
      elif db != x:
          # ctime тот же, а значения расходятся → кто-то писал xattr,
          # не меняя ctime? практически невозможно; считаем xattr правдой
          db = upsert(db, x, ctime=entry.ctime, xattr_present=1)
      return x

  # xattr отсутствует
  if db is Some and db.xattr_present == 1:
      # атрибут был в xattr и исчез → файл скопирован с ФС без xattr,
      # либо xattr удалён вручную. НЕ восстанавливаем молча.
      return db with flag "detached"
  if db is Some:
      return db            # источник всегда был БД
  return empty
```

Ключевые решения:

1. **Молчаливое восстановление xattr запрещено.** Если пользователь скопировал
   файл с ext4 на vfat, а потом обратно, «вернуть» теги из БД — значит
   воскресить данные, которых пользователь, возможно, хотел лишиться.
   Восстановление — только по явному действию («Восстановить метаданные из
   базы»), с предпросмотром.
2. **Признак `detached`** показывается в UI как «метаданные только в базе, не
   переносятся с файлом» — честная пометка, требуемая в §1.
3. **`file_ctime` — единственный надёжный признак изменения inode.** `mtime`
   меняется только при записи данных, `ctime` — при `chmod`/`chown`/xattr.
   Поэтому в таблице храним именно `ctime` (с наносекундами).

| ID | Требование | Ур. | Проверка |
|---|---|---|---|
| REQ-META-066 | Формат `user.xdg.tags` MUST быть совместим с Dolphin (запятые, экранирование `\,` и `\\`). | MUST | golden-тест: файл, размеченный Dolphin, читается без потерь; и обратно |
| REQ-META-067 | Рейтинг MUST быть целым `0..=10`; значение вне диапазона от чужой программы MUST обрезаться с записью в лог, а не падать. | MUST | fuzz-тест парсера |
| REQ-META-068 | Все собственные метаданные MUST дублироваться в SQLite-кэш. | MUST | тест: записать тег, удалить БД, перечитать — тег есть (из xattr) |
| REQ-META-069 | При отсутствии поддержки xattr MUST работать только БД, а UI MUST показывать пометку «не переносится с файлом». | MUST | тест на vfat-образе |
| REQ-META-070 | Конфликт «xattr ≠ БД» MUST разрешаться в пользу xattr. | MUST | тест: изменить xattr в обход приложения, перечитать |
| REQ-META-071 | Молчаливое восстановление xattr из БД MUST NOT выполняться. | MUST | тест: удалить xattr, перечитать → `detached`, xattr не создан |
| REQ-META-072 | Запись `user.hics.fields` MUST валидировать JSON-схему (ключи, размер) до записи. | SHOULD | unit-тест на 9 КиБ значения → отказ |
| REQ-META-073 | Счётчик открытий MUST инкрементироваться не чаще одного раза в 60 с на файл (защита SSD от лишних записей). | SHOULD | тест: 10 открытий подряд → +1 |

### 7.4. Поток чтения метаданных

```mermaid
flowchart TD
    A[Листинг каталога<br/>getdents64] --> B{d_type известен?}
    B -- да --> C[EntryMeta: name, type]
    B -- нет --> D[statx TYPE]
    D --> C
    C --> E[Батч statx BASIC_STATS<br/>по 64 записи]
    E --> F[MetaHave::SIZE|MODE|TIMES|INO]
    F --> G{MIME по имени<br/>из mime.cache}
    G --> H[Иконка из кэша темы]
    H --> I[Модель → QML, батчами]
    I --> J{Видимая область<br/>и колонка включена?}
    J -- да --> K[Lazy: btime, nlink, xattr names,<br/>owner через NSS-кэш]
    J -- нет --> L[Стоп]
    K --> M[Обновление строки в модели]
```

## 8. Матрица сохранения при копировании

### 8.1. Легенда

- **copy** — `copy` в другой каталог или в тот же (с переименованием), в т.ч.
  drag&drop с Ctrl.
- **move (та же ФС)** — `rename(2)`, inode не меняется.
- **move (между ФС)** — фактически copy + delete.
- **archive** — упаковка в tar/zip/7z.
- **restore** — распаковка.

Значения: `✓` — сохраняем, `—` — не сохраняем, `≈` — сохраняем, если есть
права, иначе пропускаем с записью в отчёт, `!` — сохраняем только по явной
настройке, `∅` — сохранить невозможно (нет API/формата).

### 8.2. Матрица

| Атрибут | По умолчанию | copy | move (та же ФС) | move (между ФС) | archive | restore | Как |
|---|---|---|---|---|---|---|---|
| `mode` (права) | ✓ | ✓ | ✓ (inode цел) | ✓ | ✓ (tar), ≈ (zip: только через extra) | ✓ | `fchmod` после записи данных |
| `uid`/`gid` | ≈ | ≈ | ✓ | ≈ | ✓ (tar) | ≈ | `fchown`; без `CAP_CHOWN` — `EPERM` игнорируется, в отчёт |
| `atime` | — | — | ✓ | — | ≈ (`tar --atime-preserve`) | ≈ | не сохраняем: обновление atime при чтении источника искажает значение |
| `mtime` | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | `futimens`/`utimensat` в конце, после `fchmod` |
| `btime` | ∅ | ∅ | ✓ (inode цел) | ∅ | ≈ (`SCHILY.birthtime`, поддержка редка) | ∅ | **установить нельзя: в Linux нет API** |
| `ctime` | — | всегда меняется | всегда меняется | всегда меняется | не хранится | — | не пытаемся; UI не показывает «ctime сохранился» |
| xattr `user.*` | ✓ | ✓ | ✓ | ✓ | ✓ (pax: `SCHILY.xattr.*` / `LIBARCHIVE.xattr.*`) | ✓ | `fsetxattr` после создания, до `fchmod` |
| xattr `system.posix_acl_*` | ✓ | ✓ | ✓ | ✓ | ✓ (pax `SCHILY.acl.access`) | ✓ | через ACL-API, не сырым `setxattr` |
| xattr `security.selinux` | — | — | ✓ | — | ! | ! | **не копируем**: метку назначает политика по родительскому каталогу |
| xattr `security.capability` | — | — | ✓ | — | ! | ! | только по настройке и с `CAP_SETFCAP` |
| xattr `trusted.*` | — | — | ✓ | — | — | — | не читаем и не пишем |
| Прочие xattr | ✓ | ✓ | ✓ | ✓ | ! | ! | всё, что не в списке выше, — переносим как есть |
| ACL (как права) | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | см. строку `system.posix_acl_*` |
| Capabilities | — | — | ✓ | — | ! | ! | явная операция, требует прав |
| Sparse/holes | ✓ | ✓ | ✓ | ✓ | ✓ (GNU tar `--sparse`) | ✓ | `SEEK_DATA`/`SEEK_HOLE` + `ftruncate` (§9) |
| Hardlink-структура | ✓ | ✓ | ✓ | ✓ | ✓ (tar link-записи) | ✓ | таблица `(dev,ino) → dest` в пределах одной операции (§11) |
| Reflink-разделение | — | ✓ при поддержке | ✓ | ∅ | ∅ | ∅ | `FICLONE`/`FICLONERANGE` (§10); в архиве разделение теряется |
| File flags (`immutable`, `append`) | ≈ | — | ✓ | — | ! (`SCHILY.fflags`) | ! | `FS_IOC_SETFLAGS` требует прав; `immutable` на приёмнике блокирует саму запись |
| Project quota (`projid`) | — | — | ✓ | — | — | — | требует `CAP_SYS_ADMIN`; не копируем |
| Extended attributes целиком | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | см. строки xattr |

### 8.3. Порядок операций при копировании

Порядок не косметический: неправильный порядок создаёт окно, в котором файл
существует с опасными правами.

```text
1. openat2(src, RESOLVE_BENEATH|RESOLVE_NO_SYMLINKS) → fd_src
2. statx(fd_src)  → mode_src, uid, gid, times, size
3. openat(dst) с O_CREAT|O_EXCL|O_WRONLY, mode = 0o600
4. скопировать данные (reflink → copy_file_range → read/write), holes — по §9
5. fsetxattr: user.*, security.* (по политике)
6. acl_set_fd (system.posix_acl_access)
7. fchown(dst) — до fchmod, чтобы chown не снял suid
8. fchmod(dst, mode_src & 0o777)         ← без suid/sgid
9. fchmod(dst, mode_src & 0o7777)        ← suid/sgid последним
10. futimens(dst, atime_src|UTIME_OMIT, mtime_src)
11. fsync(dst) — только если включена настройка «надёжная запись»
12. close
```

Шаг 7 до шага 8 — принципиально: `chown` снимает `S_ISUID`/`S_ISGID` у
непривилегированного вызывающего, поэтому если поставить suid раньше, он
молча исчезнет.

| ID | Требование | Ур. | Проверка |
|---|---|---|---|
| REQ-META-074 | Копирование MUST создавать целевой файл с `0o600` и выставлять итоговый режим последним шагом. | MUST | `strace`-тест: порядок `open`/`fchown`/`fchmod`/`futimens` |
| REQ-META-075 | `fchown` MUST вызываться до `fchmod`; восстановление suid/sgid — отдельным последним вызовом. | MUST | тест: копия SUID-файла сохраняет бит только при наличии прав |
| REQ-META-076 | `mtime` MUST восстанавливаться после `fchmod` (иначе `fchmod` обновит `ctime`, но не `mtime`; порядок фиксируем для детерминизма). | MUST | тест: `mtime` копии == `mtime` источника с точностью до нс |
| REQ-META-077 | Если `fchown` вернул `EPERM`, операция MUST продолжаться, а факт — попасть в отчёт операции и в лог. | MUST | тест от непривилегированного пользователя |
| REQ-META-078 | `security.selinux` MUST NOT копироваться по умолчанию. | MUST | тест на SELinux-стенде: метка копии соответствует политике каталога |
| REQ-META-079 | В отчёте операции MUST быть перечислены атрибуты, которые не удалось сохранить, с причиной. | MUST | UI-тест: копия на vfat показывает «xattr не сохранены» |
| REQ-META-080 | `btime` MUST NOT отображаться как «сохранён» ни в одном отчёте; в свойствах копии — «Создан» = время создания копии. | MUST | ручная проверка + тест |

### 8.4. Почему `atime` по умолчанию не сохраняется

Три причины:

1. **Само чтение источника меняет `atime`.** К моменту, когда мы дошли до
   `futimens`, значение в `statx` уже устарело (если не `relatime`/`noatime`).
   Копирование «сохранённого» `atime` записало бы время нашей же операции.
2. `relatime` (поведение по умолчанию в большинстве дистрибутивов) и так
   делает `atime` малоосмысленным.
3. `atime` не влияет ни на что, что видит пользователь, кроме колонки в
   свойствах.

Если пользователь явно включил «сохранять время доступа», мы читаем `atime`
**до** открытия файла на чтение и используем это значение.

### 8.5. Перемещение: что происходит на самом деле

| Случай | Механизм | Что с атрибутами |
|---|---|---|
| `rename` в пределах одной ФС | `renameat2` (при необходимости `RENAME_NOREPLACE`/`RENAME_EXCHANGE`) | всё сохраняется, включая `btime`; меняется только `ctime` каталогов и самого inode |
| `rename` каталога | то же | у детей меняется только путь; их `ctime` **не** меняется |
| Между ФС | copy + `unlink` источника | по матрице §8.2, `btime`/`reflink`/`projid` теряются |
| Между ФС, отмена в середине | частично скопированное дерево остаётся | MUST быть журнал для undo (см. [07](07-file-operations.md)) |
| `rename` на NFS | серверный `RENAME` | атрибуты сохраняются; возможен `ESTALE` у клиентов |
| `rename` при `immutable` | `EPERM` | показываем причину, предлагаем снять флаг (если есть права) |

| ID | Требование | Ур. | Проверка |
|---|---|---|---|
| REQ-META-081 | Внутри одной ФС перемещение MUST выполняться через `renameat2`, без copy+delete. | MUST | тест: inode до и после совпадает |
| REQ-META-082 | Перед `rename` с перезаписью MUST проверяться `immutable`/`append` у цели, иначе `EPERM` без объяснения. | SHOULD | тест с `chattr +i` |

## 9. Разреженные файлы

### 9.1. Зачем это вообще нужно

Разреженный файл — обычная практика: образы дисков, файлы виртуальных машин,
логи с «дырами», `docker`-слои. Если копировать такой файл наивно, получим:

- запись нулей вместо дыр → файл занимает на диске в разы больше;
- на 40-гигабайтном образе с 2 ГиБ данных — 40 ГиБ записи и минуты вместо секунд;
- `copy_file_range` **может** материализовать дыры (см. [F-02](../../research/facts.md)),
  поэтому полагаться на него как на «сохраняющий разреженность» нельзя.

### 9.2. `SEEK_DATA` / `SEEK_HOLE`

```c
off_t lseek(int fd, off_t offset, int whence);  /* SEEK_DATA=3, SEEK_HOLE=4 */
```

Семантика (Linux 3.1+):

| Вызов | Возвращает | Ошибка |
|---|---|---|
| `SEEK_DATA` | смещение начала ближайшего диапазона **данных** ≥ `offset` | `ENXIO`, если данных после `offset` нет |
| `SEEK_HOLE` | смещение начала ближайшей **дыры** ≥ `offset` | — (дыра в конце файла всегда есть) |

Алгоритм обхода — «пила»: нашли данные, потом дыру, потом снова данные.

```rust
// crates/hics-fm-ops/src/sparse.rs
use std::io;
use std::os::fd::AsRawFd;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtentKind { Data, Hole }

#[derive(Clone, Copy, Debug)]
pub struct Extent { pub offset: u64, pub len: u64, pub kind: ExtentKind }

/// Разбиение файла на чередующиеся Data/Hole. Гарантирует:
/// - покрытие [0, size) без пропусков и пересечений;
/// - последний экстент всегда Hole, если файл заканчивается дырой.
pub fn map_sparse(fd: impl AsRawFd, size: u64) -> io::Result<Vec<Extent>> {
    let mut out = Vec::new();
    let mut pos = 0u64;
    // Жёсткий предел: 1 млн экстентов. Больше — патология или фрагментация,
    // при которой выгоднее копировать потоком.
    while pos < size && out.len() < 1_000_000 {
        let data = unsafe { libc::lseek(fd.as_raw_fd(), pos as libc::off_t, libc::SEEK_DATA) };
        if data < 0 {
            let e = io::Error::last_os_error();
            if e.raw_os_error() == Some(libc::ENXIO) {
                out.push(Extent { offset: pos, len: size - pos, kind: ExtentKind::Hole });
                return Ok(out);
            }
            return Err(e);
        }
        let data = data as u64;
        if data > pos {
            out.push(Extent { offset: pos, len: data - pos, kind: ExtentKind::Hole });
        }
        let hole = unsafe { libc::lseek(fd.as_raw_fd(), data, libc::SEEK_HOLE) };
        if hole < 0 { return Err(io::Error::last_os_error()); }
        let hole = hole as u64;
        out.push(Extent { offset: data, len: hole - data, kind: ExtentKind::Data });
        pos = hole;
    }
    Ok(out)
}
```

Свойства, на которые опирается остальной код:

1. **ФС без поддержки `SEEK_HOLE`** ведёт себя как «вся файл — данные, дыра только
   в конце»: `SEEK_HOLE(0) == size`. Это корректный, хотя и не оптимальный ответ;
   специальной ветки не нужно.
2. **ФС с поддержкой**, но с «неинформативными» результатами (например, сетевые
   ФС, отдающие `SEEK_HOLE == offset`) дают экстент длиной 0 — такой результат
   надо схлопывать, иначе получим бесконечный цикл. В коде выше `len == 0`
   возможен; перед использованием обязательна проверка прогресса (`pos`
   строго растёт), иначе — fallback на потоковое копирование.
3. `SEEK_DATA`/`SEEK_HOLE` требуют fd, открытого на чтение; `O_PATH`-fd не
   подходит.

### 9.3. `FIEMAP`

`FIEMAP` даёт **физическую** карту: какие блоки на устройстве, с флагами
(unwritten, shared, encoded). Нужен там, где `SEEK_*` недостаточно:

- определить, что экстент разделён с другим файлом (`FIEMAP_EXTENT_SHARED`) —
  это единственный способ «увидеть» reflink со стороны файла;
- отличить «дыру» от «незаписанного экстента» (`FIEMAP_EXTENT_UNWRITTEN`):
  логически это нули, но место выделено;
- собрать отчёт «физическая фрагментация» в свойствах.

```c
struct fiemap {
    __u64 fm_start; __u64 fm_length; __u32 fm_flags;
    __u32 fm_mapped_extents; __u32 fm_extent_count; __u32 fm_reserved;
    struct fiemap_extent fm_extents[];
};
struct fiemap_extent {
    __u64 fe_logical; __u64 fe_physical; __u64 fe_length;
    __u64 fe_reserved64[2];
    __u32 fe_flags; __u32 fe_reserved[3];
};
```

| Флаг | Значение | Как используем |
|---|---|---|
| `FIEMAP_EXTENT_LAST` `0x1` | последний экстент | завершение цикла |
| `FIEMAP_EXTENT_DELALLOC` `0x4` | блоки в отложенном выделении | не считаем «дырой» |
| `FIEMAP_EXTENT_UNWRITTEN` `0x40` | выделено, но не записано | показываем как «нули, место занято» |
| `FIEMAP_EXTENT_SHARED` `0x200` | экстент разделён (reflink) | бейдж «разделяемые блоки» |
| `FIEMAP_EXTENT_ENCODED` `0x8` | сжатый/зашифрованный | «сжатый» |

`FIEMAP` требует `open` и ioctl, стоит дороже `SEEK_*`, и на части ФС
возвращает `EOPNOTSUPP` или неполную карту. Поэтому: `SEEK_*` — основа
копирования, `FIEMAP` — только для отчёта в свойствах.

| ID | Требование | Ур. | Проверка |
|---|---|---|---|
| REQ-META-083 | Копирование файла MUST проверять разреженность через `SEEK_DATA`/`SEEK_HOLE` и MUST NOT материализовать дыры. | MUST | тест: файл 1 ГиБ с 1 МиБ данных копируется за < 100 мс и занимает ≈ 1 МиБ |
| REQ-META-084 | Обход экстентов MUST иметь защиту от отсутствия прогресса (`pos` обязан расти) и предел 1 млн экстентов с fallback на потоковое копирование. | MUST | property-тест с фейковым `lseek`, возвращающим тот же offset |
| REQ-META-085 | Целевой файл MUST быть `ftruncate` до полного логического размера **после** копирования данных. | MUST | тест: `st_size` копии == `st_size` источника, `st_blocks` меньше |

### 9.4. Стратегия копирования разреженного файла

```text
1. extents = map_sparse(fd_src, size)
2. если extents.len() == 1 && kind == Data  → обычный путь (reflink/cfr/read-write)
3. иначе:
     dst = open(..., O_CREAT|O_WRONLY, 0o600)
     для каждого Data-экстента:
         copy_file_range(fd_src, off, dst, off, len)   // или pwrite в цикле
     ftruncate(dst, size)                              // восстановить «хвост»
     fsync(dst)
```

Почему `ftruncate` в конце, а не `fallocate` в начале: `fallocate` без
`FALLOC_FL_KEEP_SIZE` выделяет блоки и убивает разреженность; `fallocate` с
`PUNCH_HOLE` после копирования — лишний проход. `ftruncate` создаёт дыру в
хвосте бесплатно.

### 9.5. Влияние на прогресс и подсчёт байт

Это место, где легко соврать пользователю. Правила:

| Величина | Что берём | Почему |
|---|---|---|
| «Всего» в прогресс-баре | **логический** размер (`st_size`) | иначе при 2 ГиБ данных в 40 ГиБ файле прогресс мгновенно уходит за 100 % |
| «Скопировано» | байты, реально переданные (сумма Data-экстентов) | это работа, которую мы сделали |
| «Занято на диске» | `st_blocks * 512` цели | физическая величина |
| Скорость (МБ/с) | по переданным байтам | иначе скорость «40 ГиБ/с» на дырах |

В отчёте операции по разреженному файлу показываем обе цифры:
«скопировано 1,2 ГиБ данных (файл 40 ГиБ, 38,8 ГиБ — дыры)».

| ID | Требование | Ур. | Проверка |
|---|---|---|---|
| REQ-META-086 | Прогресс MUST считать знаменателем логический размер, а числителем — переданные байты; MUST NOT показывать прогресс > 100 %. | MUST | тест с файлом 90 % дыр |
| REQ-META-087 | Итоговый отчёт MUST разделять «данные» и «дыры». | SHOULD | UI-тест |

## 10. Reflink и COW

### 10.1. Что это

`FICLONE` создаёт в целевом файле ссылки на те же физические экстенты, что у
источника, вместо копирования байтов. Операция почти мгновенная (зависит от
числа экстентов, не от размера), место на диске не удваивается. При записи в
любой из файлов ядро выполняет COW: изменяемый диапазон сначала копируется в
новый экстент, затем изменяется.

```c
ioctl(fd_dst, FICLONE, fd_src);          /* весь файл */
ioctl(fd_dst, FICLONERANGE, &range);     /* диапазон */
struct file_clone_range {
    __s64 src_fd; __u64 src_offset; __u64 src_length; __u64 dest_offset;
};
```

Важно: `FICLONE` **требует, чтобы приёмник был открыт на запись**, а источник —
на чтение; содержимое приёмника заменяется. Дескрипторы MUST принадлежать одной
ФС (одному суперблоку), иначе `EXDEV`.

### 10.2. Где поддерживается

| ФС | reflink | Условие |
|---|---|---|
| btrfs | да | всегда |
| XFS | да | только если ФС создана с `reflink=1` (по умолчанию с xfsprogs 5.x) |
| Bcachefs | да | всегда |
| OCFS2 | да | при `reflink=1` |
| ZFS (через zfs-fuse/модуль) | нет | COW есть, `FICLONE` не реализован |
| ext4 | **нет** | не реализовано в mainline |
| tmpfs | нет | |
| NFS 4.2 | возможно | серверная поддержка `COPY`/`CLONE`; проверять пробой |
| CIFS/SMB3 | возможно | server-side copy, не reflink в строгом смысле |

Определение поддержки — **пробный ioctl**, а не таблица ФС: таблица врёт
(например, XFS без `reflink=1`, или btrfs с `nodatacow`).

```rust
// crates/hics-fm-ops/src/reflink.rs
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ReflinkSupport { Yes, No, Unknown }

/// Кэш «умеет ли это монтирование reflink», ключ — (mnt_id, fs_type).
pub struct ReflinkProbe {
    cache: Mutex<HashMap<(u64, u32), (ReflinkSupport, Instant)>>,
    ttl: Duration,   // 300 s: ФС можно перемонтировать
}

impl ReflinkProbe {
    /// Проба: создать два временных файла в целевом каталоге и склонировать
    /// 4 КиБ. Стоимость — 2 create + 2 write + 1 ioctl + 2 unlink,
    /// выполняется один раз на монтирование.
    pub fn probe(&self, dir: &std::fs::Dir) -> std::io::Result<ReflinkSupport> {
        // ... create .hics-reflink-probe.{a,b} → FICLONE(a→b) ...
        // EXDEV/EOPNOTSUPP/EINVAL → No; успех → Yes.
        Ok(ReflinkSupport::Unknown)
    }
}
```

| ID | Требование | Ур. | Проверка |
|---|---|---|---|
| REQ-META-088 | Поддержка reflink MUST определяться пробным ioctl, результат MUST кэшироваться на `(mnt_id, fs_type)` с TTL 300 с. | MUST | тест: XFS без reflink → `No`, btrfs → `Yes` |
| REQ-META-089 | Пробный файл MUST создаваться в **целевом** каталоге (та же ФС) и MUST удаляться в любом исходе, включая ошибку и отмену. | MUST | тест с SIGINT во время пробы: временных файлов не осталось |
| REQ-META-090 | При `EXDEV`/`EOPNOTSUPP` MUST быть fallback на `copy_file_range`, затем на `read`/`write`, без повторов reflink. | MUST | тест на паре ext4↔btrfs |
| REQ-META-091 | Reflink MUST NOT применяться, если включена настройка «независимая копия» (`ops.copy.reflink=false`). | MUST | тест: два независимых файла, изменение одного не влияет на другой |

### 10.3. Семантика, которую надо понимать и объяснять

| Утверждение | Правда? | Следствие для UI |
|---|---|---|
| «Копия мгновенная» | да, для больших файлов | прогресс для reflink-копии — по числу файлов, не по байтам |
| «Копия занимает 0 места» | почти: расход — метаданные + разделяемые экстенты учитываются один раз физически, но `st_blocks` у обоих файлов одинаковый | `du` на каталоге с двумя reflink-копиями покажет двойной размер |
| «Изменение одной копии не влияет на другую» | да, COW | это и есть смысл |
| «Удаление одной копии освобождает место» | **нет, если экстенты разделены** | в отчёте об удалении нельзя писать «освобождено N» без проверки |
| «Reflink защищает от сбоя диска» | нет | не подаём как «резервную копию» |
| «Reflink работает между разными ФС» | нет | `EXDEV` |

Последний пункт про удаление — источник вранья в файловых менеджерах. Мы
считаем «освобождено» как `st_blocks * 512` **только** если у файла
`st_nlink == 1` и нет признака `FIEMAP_EXTENT_SHARED`. Если признак есть или
проверка невозможна — пишем «освобождено не более N».

| ID | Требование | Ур. | Проверка |
|---|---|---|---|
| REQ-META-092 | Отчёт об удалении MUST NOT утверждать точный объём освобождённого места при `nlink > 1` или при неизвестной доле разделяемых экстентов. | MUST | тест на btrfs с reflink-копией |
| REQ-META-093 | В свойствах файла MUST показываться признак «блоки разделены с другими файлами», если `FIEMAP` его отдал. | MAY | ручная проверка на btrfs |

### 10.4. Взаимодействие с «изменить и сохранить»

| Сценарий | Что происходит | Что делаем |
|---|---|---|
| Приложение пишет **на месте** (`O_WRONLY`, без rename) | COW разветвляет только изменённые блоки; остальное остаётся разделяемым | ничего, это оптимально |
| Приложение пишет «сохранить как» через временный файл + `rename` | старый inode заменяется новым; reflink-связь с прежней копией теряется целиком | предупреждаем только если пользователь явно ждал экономии места |
| Наш «Дубликат» (Ctrl+D) | `FICLONE` — идеальный случай: мгновенно и без места | используем reflink по умолчанию |
| Наш «Копировать в…» на другой том | reflink невозможен | обычное копирование |
| Правка большого файла в нашем встроенном редакторе (если появится) | зависит от способа записи | фиксируем «атомарная замена» как политику |

### 10.5. Когда reflink НЕ нужен

1. Файл меньше одного блока (4 КиБ): ioctl дороже копирования.
2. Копия сразу будет изменена целиком (например, «копия для конвертации») —
   COW разветвит всё, получим худший вариант: и ioctl, и полная запись.
3. Пользователь делает «независимую резервную копию» — reflink делит блоки,
   логическая независимость есть, физическая — нет.
4. Целевая ФС — съёмный носитель (vfat/exfat): reflink там нет, пробный ioctl
   только тратит время (кэшируется, но первый раз — 3–5 мс [ТРЕБУЕТ ЗАМЕРА]).
5. Копирование в сетевую ФС: серверный клон может быть медленнее обычной
   записи и не гарантирован.

## 11. Жёсткие ссылки

### 11.1. Как определить реально занятое место

Файл с `st_nlink > 1` — это один inode с несколькими именами. Если считать
«размер каталога» как сумму `st_size` или `st_blocks` по записям, файл будет
посчитан столько раз, сколько у него имён.

```rust
/// Учёт места: каждый (dev, ino) учитывается ровно один раз.
pub struct SpaceAccum {
    seen: std::collections::HashSet<(u64, u64)>,
    pub bytes_alloc: u64,
    pub bytes_logical: u64,
    pub hardlinked_count: u64,
}

impl SpaceAccum {
    pub fn add(&mut self, dev: u64, ino: u64, nlink: u32, size: u64, blocks: u64) {
        if nlink > 1 && !self.seen.insert((dev, ino)) {
            self.hardlinked_count += 1;
            return;                       // второе имя того же inode
        }
        self.bytes_alloc += blocks * 512;
        self.bytes_logical += size;
    }
}
```

Правило показа: «Занято: 3,1 ГиБ (уникально)»; если в поддереве были
hardlink-дубликаты — в подсказке «12 файлов имеют несколько имён».

Для каталога `st_nlink` **не** равен числу детей: `nlink = 2 + число
подкаталогов`. Это дешёвая оценка «сколько подкаталогов», но не «сколько
файлов». Мы не используем `nlink` для показа числа элементов, кроме случая
«оценка до подсчёта» с явной пометкой `≈`.

### 11.2. Удаление

Удаление имени уменьшает `st_nlink`; данные освобождаются только при
`nlink == 0` и отсутствии открытых fd. UI обязан предупреждать:

```text
Удалить «photo.jpg»?
Файл имеет 3 жёсткие ссылки. Данные останутся доступны по 2 другим именам,
место на диске не освободится.
```

| ID | Требование | Ур. | Проверка |
|---|---|---|---|
| REQ-META-094 | Диалог удаления MUST предупреждать при `nlink > 1` и MUST NOT обещать освобождение места. | MUST | UI-тест |
| REQ-META-095 | Подсчёт размера папки MUST дедуплицировать по `(dev, ino)` при `nlink > 1`. | MUST | тест: папка с 3 именами одного файла 1 МиБ → 1 МиБ |
| REQ-META-096 | Число элементов папки MUST NOT вычисляться из `nlink`; `nlink` допустим только как оценка числа подкаталогов с пометкой. | MUST | unit-тест на каталоге с 5 подкаталогами и 100 файлами |

### 11.3. «Копировать как ссылки» vs «копировать содержимое»

| Режим | Механизм | Когда доступен | Риск |
|---|---|---|---|
| Копировать содержимое (по умолчанию) | новые inode, данные копируются | всегда | место удваивается |
| Копировать как ссылки | `linkat(2)` на каждый файл | только в пределах одной ФС | правка одного файла меняет «все копии»; удаление источника не удаляет данные |
| Сохранять структуру ссылок внутри копии | `linkat` для повторных `(dev, ino)` | в пределах одной операции копирования | требует таблицы inode'ов на всю операцию |

Второй и третий режимы легко перепутать. Мы разделяем явно:

- **«Копировать как ссылки»** (явное действие, `Ctrl+Shift+V` или пункт меню) —
  создаёт hardlink на **каждый** файл; для каталогов неприменимо.
- **«Сохранять жёсткие ссылки»** (настройка `ops.copy.preserve_hardlinks=true`,
  по умолчанию включена) — при рекурсивном копировании повторные имена одного
  inode становятся `linkat` на уже скопированный файл, а не второй копией.

| ID | Требование | Ур. | Проверка |
|---|---|---|---|
| REQ-META-097 | По умолчанию рекурсивное копирование MUST сохранять структуру жёстких ссылок внутри операции. | MUST | тест: два имени одного inode → две ссылки на один новый inode |
| REQ-META-098 | Таблица `(dev, ino) → dst` MUST жить в пределах одной операции и MUST NOT переживать её (иначе `linkat` на удалённый файл). | MUST | тест: две отдельные операции копирования дают независимые файлы |
| REQ-META-099 | «Копировать как ссылки» MUST быть недоступно для каталогов и MUST проверять, что источник и приёмник на одной ФС. | MUST | UI-тест: пункт задизейблен на другом томе |

## 12. Определение MIME

### 12.1. Источник правил

`shared-mime-info` 0.22 (см. [F-04](../../research/facts.md)) — набор XML-
описаний типов, компилируемый в бинарный `mime.cache`. Мы **не парсим XML в
рантайме**: это ~1 с и десятки мегабайт; используем `mime.cache` через `mmap`.

Каталог поиска: `$XDG_DATA_DIRS/mime/mime.cache` (обычно
`/usr/share/mime/mime.cache`), плюс `$XDG_DATA_HOME/mime/mime.cache` для
пользовательских типов. Берём первый найденный по порядку `XDG_DATA_HOME`,
затем `XDG_DATA_DIRS`.

### 12.2. Алгоритм (порядок обязателен)

| Шаг | Что | Результат |
|---|---|---|
| 0 | Объект — каталог (`d_type == DT_DIR`) | `inode/directory`, дальше не идём |
| 1 | Объект — симлинк и мы не разыменовываем | `inode/symlink` (собственный тип, не из magic) |
| 2 | Glob-сопоставление по имени | кандидат с **наибольшим весом**; веса: 1…100, по умолчанию 50 |
| 3 | Magic-сопоставление по первым 8 КиБ | кандидат (первое совпадение по порядку правил и весу) |
| 4 | Согласование glob и magic | если magic-тип является `sub-class-of` glob-типа — побеждает magic (он точнее); если наоборот — побеждает glob |
| 5 | Иначе — glob-кандидат | |
| 6 | Иначе — эвристика текста (валидный UTF-8, нет `\0`) | `text/plain` |
| 7 | Иначе | `application/octet-stream` |

`sub-class-of` — не «наследование реализации», а отношение «A является частным
случаем B». Оно же используется для: (а) выбора иконки, если для точного типа
иконки нет; (б) группировки в фильтрах (`text/*`); (в) решения в шаге 4.

Кэш: `(dev, ino, size, mtime_ns) → MimeType`. Инвалидация — по несовпадению
любого из полей. Кэш в памяти (LRU 50 000 записей) + энергонезависимый не
нужен: определение по имени стоит микросекунды.

### 12.3. Структура `mime.cache`

Формат бинарный, версионированный (major/minor в заголовке). Мы **не**
разбираем его вручную в горячем пути без проверки версии: при несовпадении
major-версии кэш игнорируется и используется fallback «по расширению из
встроенной таблицы» (деградация, а не падение).

Функционально файл состоит из секций (порядок и точные смещения фиксированы
версией формата; проверяются тестом `cache_layout` на эталонном файле):

| Секция | Содержимое | Зачем |
|---|---|---|
| Заголовок | магия, major, minor, смещения секций | валидация и навигация |
| Таблица MIME-типов | массив `u32`-смещений на NUL-терминированные строки | все индексы в остальных секциях — это индексы в этой таблице |
| Алиасы | пары «алиас → канонический тип» | `application/x-javascript` → `text/javascript` |
| Родители (`sub-class-of`) | для каждого типа — список индексов родителей | шаг 4 алгоритма и выбор иконки |
| Literals (magic) | правила: смещение в файле, длина, маска, значение, вес, индекс типа | шаг 3 |
| Globs | шаблон, вес, признак регистрозависимости, индекс типа | шаг 2 |
| Reverse-suffix (ускоренная таблица) | суффиксы, отсортированные по убыванию длины, → индекс типа | быстрый путь для `*.ext`: бинарный поиск вместо перебора всех glob'ов |
| Literal-buckets (ускоренная таблица) | 256 «ведёр» по первому байту magic | не проверять все literals, а только те, у которых первый байт совпал |
| Иконки (в версиях формата ≥ 1.1) | имя иконки → индекс типа | иконка без обращения к XML |

Ключевые ускорения, которые даёт формат:

1. **reverse-suffix**: расширение ищется бинарным поиском по суффиксам,
   отсортированным по длине; это O(log n) вместо O(n) по всем glob'ам.
   Поэтому `.tar.gz` находится раньше `.gz` без специальной логики.
2. **literal-buckets**: magic-правила сгруппированы по первому байту; для
   файла читается 8 КиБ, и проверяются только правила из ведра первого байта.

Стоимость (все числа — [ТРЕБУЕТ ЗАМЕРА]):

| Операция | Ожидаемая стоимость |
|---|---|
| `mmap` `mime.cache` (~1,5 МиБ) | 20–80 µs, один раз на процесс |
| Определение по расширению (reverse-suffix) | 0,3–1 µs |
| Определение по glob (без ускоренной таблицы) | 1–5 µs |
| Magic: `openat` + `pread` 8 КиБ (тёплый кэш) | 15–40 µs |
| Magic: холодный кэш, HDD | мс, недопустимо в листинге |

| ID | Требование | Ур. | Проверка |
|---|---|---|---|
| REQ-META-100 | Определение MIME по имени MUST идти через reverse-suffix/glob из `mime.cache`, без чтения файла. | MUST | бенч: 10 000 имён < 20 мс |
| REQ-META-101 | Magic MUST применяться только lazy: файлы без расширения, «Определить тип» в свойствах, drag&drop-получатель. | MUST | тест: листинг 10 000 файлов не открывает ни одного файла (`strace` без `openat`) |
| REQ-META-102 | Порядок «glob → magic → sub-class-of» MUST соответствовать §12.2 и MUST быть покрыт golden-тестами на эталонном наборе. | MUST | тест на 500 файлов из `shared-mime-info` test suite |
| REQ-META-103 | При несовпадении major-версии `mime.cache` MUST использоваться встроенная таблица расширений, а приложение MUST NOT падать. | MUST | тест с подменённым кэшем |
| REQ-META-104 | `inode/directory` MUST присваиваться каталогам без magic-проверки. | MUST | unit-тест |
| REQ-META-105 | Для симлинка MUST NOT разыменовываться содержимое цели при определении типа в листинге. | MUST | тест: симлинк на `.so` показывает `inode/symlink` |

### 12.4. Особые случаи

| Случай | Как определяем | Что показываем |
|---|---|---|
| Файл без расширения (`Makefile`, `README`) | magic; `README` → `text/plain` по эвристике | тип `text/plain`, иконка текста |
| ELF | magic `\x7fELF`; `e_type` по смещению 16: `ET_EXEC` → `application/x-executable`, `ET_DYN` → `application/x-sharedlib` или `application/x-pie-executable`, `ET_REL` → `application/x-object`, `ET_CORE` → `application/x-coredump` | «исполняемый файл» + иконка |
| PE (`MZ`) | magic `MZ` + проверка `e_lfanew` | `application/x-dosexec` |
| Shebang | `#!` в первых 2 байтах; разбор строки до `\n`, извлечение интерпретатора | `text/x-shellscript` / `text/x-python` / …; при неудаче — `text/plain` |
| `.desktop` | magic `[Desktop Entry]` | `application/x-desktop` + иконка из `Icon=` (после парсинга desktop-entry 1.5) |
| Каталог | `d_type` | `inode/directory` |
| Симлинк | `d_type` | `inode/symlink` + эмблема; тип цели — в подсказке (lazy) |
| Пустой файл | размер 0 | `application/x-zerosize` (тип из `shared-mime-info`), иконка «пустой» |
| Устройство/сокет/fifo | `d_type` | `inode/chardevice`, `inode/blockdevice`, `inode/fifo`, `inode/socket` |

Shebang заслуживает отдельного внимания: `shared-mime-info` содержит literal-
правила для конкретных путей (`#!/bin/sh`, `#!/usr/bin/perl`), но
`#!/usr/bin/env python3` ими не покрывается. Мы добавляем **собственный**
пост-детектор `shebang_env` (помечен как расширение, не как стандарт):
разбираем первую строку, берём последний компонент пути и сопоставляем с
таблицей `interpreter → mime`.

| ID | Требование | Ур. | Проверка |
|---|---|---|---|
| REQ-META-106 | Для ELF MUST различаться `x-executable`, `x-sharedlib`, `x-pie-executable`, `x-object`, `x-coredump` по `e_type`. | SHOULD | golden-тест на 5 бинарях |
| REQ-META-107 | Собственный детектор shebang MUST быть помечен в коде как расширение и MUST NOT переопределять результат `shared-mime-info`, если тот дал не-`text/plain`. | MUST | unit-тест: `#!/bin/sh` остаётся `text/x-shellscript` от стандарта |
| REQ-META-108 | Пустой файл MUST получать `application/x-zerosize`, а не `application/octet-stream`. | SHOULD | unit-тест |

## 13. Отображение

### 13.1. Размер: SI или IEC

Оба стандарта существуют, и оба встречаются в Linux-софте. Решение: **по
умолчанию IEC** (1 КиБ = 1024 Б), потому что:

1. Файловые менеджеры, с которыми нас будут сравнивать (Dolphin, Nautilus),
   показывают IEC.
2. `st_blocks * 512` и любые «занято» естественно выражаются в 1024-кратных.
3. Пользователь, который ждёт SI, видит расхождение 2,4 % на КиБ и 10 % на ГиБ —
   это заметно и вызывает недоверие.

Настройка `view.size_units`:

| Значение | Формат | Пример для 1 536 Б |
|---|---|---|
| `iec` | `КиБ`/`МиБ`/`ГиБ`/`ТиБ`, шаг 1024 | `1,5 КиБ` |
| `si` (по умолчанию) | `кБ`/`МБ`/`ГБ`/`ТБ`, шаг 1000 | `1,54 кБ` |
| `bytes` | целое число байт | `1536 Б` |

Правила форматирования:

1. Точность — **3 значащие цифры**, но не более одного знака после запятой:
   `1,5 КиБ`, `12,4 МиБ`, `934 КиБ`, `1,02 ГиБ`.
2. Разделитель дробной части — из локали (`,` для `ru-RU`).
3. Единица отделяется неразрывным пробелом (`\u{00A0}`).
4. Точные байты — в подсказке (`1 536 байт`), всегда, независимо от настройки.
5. Отрицательные и `> i64::MAX` значения не форматируем: показываем `—`.

```rust
// crates/hics-fm-core/src/format/size.rs
#[derive(Copy, Clone, PartialEq, Eq)]
pub enum SizeUnit { Iec, Si, Bytes }

pub struct SizeFormat { pub unit: SizeUnit, pub decimal_comma: bool }

impl SizeFormat {
    pub fn format(&self, bytes: u64) -> String {
        if bytes == 0 { return self.zero(); }
        let (base, units) = match self.unit {
            SizeUnit::Iec => (1024u64, ["Б", "КиБ", "МиБ", "ГиБ", "ТиБ", "ПиБ"]),
            SizeUnit::Si  => (1000u64, ["Б", "кБ", "МБ", "ГБ", "ТБ", "ПБ"]),
            SizeUnit::Bytes => return format!("{} Б", bytes),
        };
        let mut v = bytes as f64;
        let mut i = 0usize;
        while v >= base as f64 && i + 1 < units.len() { v /= base as f64; i += 1; }
        let s = if v >= 100.0 { format!("{v:.0}") }
                else if v >= 10.0 { format!("{v:.1}") }
                else { format!("{v:.2}") };
        let s = if self.decimal_comma { s.replace('.', ",") } else { s };
        format!("{s}\u{00A0}{}", units[i])
    }
    fn zero(&self) -> String { format!("0\u{00A0}Б") }
}
```

| ID | Требование | Ур. | Проверка |
|---|---|---|---|
| REQ-META-109 | Единицы размера MUST быть настраиваемыми (`iec`/`si`/`bytes`), по умолчанию `si` (1000 байт в кБ). Явный выбор пользователя MUST сохраняться и применяться во всех представлениях. | MUST | UI-тест |
| REQ-META-110 | Точные байты MUST быть доступны в подсказке при любом режиме единиц. | SHOULD | UI-тест |
| REQ-META-111 | Колонка «Занято» MUST показывать `st_blocks * 512` и MUST NOT подписываться как «Размер». | MUST | UI-тест: sparse-файл показывает два разных числа |
| REQ-META-112 | Форматирование размера MUST быть локализовано (разделитель, единицы) и MUST NOT использовать системный `printf("%'")`. | SHOULD | тест на `ru-RU` и `en-US` |

### 13.2. Даты

Правило: **относительная дата только когда она однозначна, иначе абсолютная.**
Относительные формулировки экономят место в колонке, но врут, если файл
старше недели («3 месяца назад» бесполезно при сортировке).

| Возраст | Формат | Пример |
|---|---|---|
| < 60 с | «только что» | `только что` |
| < 1 ч | «N мин назад» | `12 мин назад` |
| сегодня | «сегодня ЧЧ:ММ» | `сегодня 14:32` |
| вчера | «вчера ЧЧ:ММ» | `вчера 09:05` |
| 2–6 дней назад | «ддн ЧЧ:ММ» (день недели) | `пн 14:32` |
| в этом году | «д мес ЧЧ:ММ» | `14 мар 14:32` |
| другой год | «дд.мм.гггг» | `14.03.2024` |
| в будущем (> 60 с) | абсолютная дата + время | `14.03.2027 14:32` |

Дополнительные правила:

1. **Часовой пояс** — локальный, с учётом DST на момент **файла**, а не на
   момент показа. Ошибка «показать летнее время для зимней даты» — дефект.
2. **Локаль** — из i18n-каталога приложения, а не из `LC_TIME` процесса:
   интерфейс не должен менять язык дат при смене `LC_ALL` в терминале.
3. **Нулевое время** (`tv_sec == 0`) — не «01.01.1970», а `—`.
4. **Будущее** обрабатывается явно: часы могли сбиться (см. §14), и «через
   3 дня» для файла, который только что создан, — баг.
5. Секунды не показываем нигде, кроме свойств.

```rust
pub enum DateStyle { Short, Long, Tooltip }

pub fn format_mtime(ts: Timestamp, now: Timestamp, style: DateStyle, loc: &Locale) -> String {
    let dt = loc.to_local(ts);            // DST-корректно на момент ts
    let age = now.secs.saturating_sub(ts.secs);
    if ts.secs == 0 { return "—".into(); }
    if age < 0 { return loc.absolute(dt, style); }        // будущее
    if age < 60 { return loc.tr("time.just_now").into(); }
    if age < 3600 { return loc.trn("time.minutes_ago", age / 60); }
    if loc.is_today(dt) { return loc.trf("time.today_at", dt); }
    if loc.is_yesterday(dt) { return loc.trf("time.yesterday_at", dt); }
    if age < 6 * 86_400 { return loc.weekday_time(dt); }
    if loc.same_year(dt) { return loc.day_month_time(dt); }
    loc.absolute(dt, style)
}
```

| ID | Требование | Ур. | Проверка |
|---|---|---|---|
| REQ-META-113 | Относительные даты MUST использоваться только для возраста < 7 дней; дальше — абсолютные. | MUST | unit-тест на границах 59 с / 60 с / 6 д / 7 д |
| REQ-META-114 | Даты MUST форматироваться в локальном поясе с DST, корректным для форматируемого момента. | MUST | тест: дата в январе и в июле в поясе с DST |
| REQ-META-115 | Язык дат MUST следовать языку интерфейса, а не `LC_TIME` процесса. | SHOULD | тест с `LC_ALL=C` при русском UI |
| REQ-META-116 | Будущие даты MUST показываться абсолютно, без «через N». | MUST | unit-тест |

### 13.3. Права

Основная форма — символьная, как `ls -l`, с корректной обработкой спец-битов:

| Бит | Обычный | Со спец-битом | Пояснение |
|---|---|---|---|
| user exec | `x` | `s` (suid+x) / `S` (suid без x) | `S` — suid есть, но файл не исполняется: почти всегда ошибка |
| group exec | `x` | `s` (sgid+x) / `S` (sgid без x) | |
| other exec | `x` | `t` (sticky+x) / `T` (sticky без x) | `T` на каталоге — нормально |

Восьмеричная форма (`0755`) — в подсказке и в свойствах, с ведущим нулём.
ACL-индикатор `+` добавляется к символьной строке, если ACL не минимален.
Символ `@` (индикатор xattr в некоторых системах) не используем: в Linux это
не стандарт, вместо этого — бейдж
«xattr» в свойствах.

| ID | Требование | Ур. | Проверка |
|---|---|---|---|
| REQ-META-117 | Символьная строка прав MUST различать `s`/`S` и `t`/`T`. | MUST | unit-тест на 8 комбинациях |
| REQ-META-118 | При наличии расширенного ACL MUST добавляться `+`. | MUST | тест: `setfacl -m u:nobody:r` → `-rw-r--r--+` |

### 13.4. Владелец и группа

| Ситуация | Показ |
|---|---|
| NSS вернул имя | `anna` |
| NSS не знает uid (удалённый пользователь) | `1001` (число) |
| NSS таймаут | `1001` + подсказка «служба имён не отвечает» |
| uid 0 | `root`, но не «Администратор»: это техническая роль |
| Группа совпадает с основной группой пользователя | имя группы всё равно показываем (скрытие — источник путаницы при `chgrp`) |

### 13.5. Тип файла

Человекочитаемое имя типа — перевод, не MIME-строка:

| MIME / тип | Строка (ru) | Иконка (icon-naming) |
|---|---|---|
| `inode/directory` | Папка | `folder` |
| `text/plain` | Текстовый документ | `text-x-generic` |
| `application/pdf` | Документ PDF | `application-pdf` |
| `image/png` | Изображение PNG | `image-x-generic` |
| `application/x-executable` | Исполняемый файл | `application-x-executable` |
| `application/x-sharedlib` | Разделяемая библиотека | `application-x-sharedlib` |
| `inode/symlink` | Символическая ссылка | `emblem-symbolic-link` |
| `inode/fifo` | Канал (FIFO) | `inode-fifo` (fallback `text-x-generic`) |
| `inode/socket` | Сокет | `inode-socket` (fallback) |
| `inode/chardevice` | Символьное устройство | `inode-chardevice` (fallback) |

MIME-строка показывается в свойствах как «Тип: `application/pdf`» — она нужна
для диагностики и для `mimeapps.list`.

| ID | Требование | Ур. | Проверка |
|---|---|---|---|
| REQ-META-119 | Тип файла в UI MUST быть переведён; сырой MIME — только в свойствах. | MUST | тест: в `ru` нет строки `inode/directory` в основном виде |
| REQ-META-120 | Для типа без иконки MUST быть fallback-цепочка: точный тип → родитель (`sub-class-of`) → `text-x-generic`/`application-x-generic`. | MUST | тест на 20 редких типах |

### 13.6. Длинные имена

| Ситуация | Правило |
|---|---|
| Имя не влезает в колонку | усечение **в середине**, чтобы был виден и префикс, и расширение: `very-long-docum…final.pdf` |
| Расширение ≤ 8 символов | сохраняется целиком; усекается только базовая часть |
| Расширения нет | усечение в конце: `very-long-document-name…` |
| Имя — невалидный UTF-8 | показываем с replacement-символами; в подсказке — hex-дамп байтов |
| Имя состоит из RTL и LTR | изоляты Unicode (`U+2068`/`U+2069`), чтобы `/` и `.` не «перепрыгивали» (детали — в документе I18N) |
| Имя длиннее 255 байт | невозможно на Linux; при показе архивных имён — обрезаем с пометкой |

Почему в середине, а не в конце: пользователь различает файлы по расширению и
по началу имени; конец без расширения (`Документ 1, Документ 2`) бесполезен.

| ID | Требование | Ур. | Проверка |
|---|---|---|---|
| REQ-META-121 | Усечение длинных имён MUST сохранять расширение и MUST NOT резать многобайтовый UTF-8 символ. | MUST | unit-тест на именах с эмодзи и на границе 255 байт |
| REQ-META-122 | Усечение MUST производиться по пиксельной ширине шрифта, а не по числу символов. | MUST | UI-тест с моноширинным и пропорциональным шрифтом |

## 14. Крайние случаи

| # | Ситуация | Что происходит | Наше поведение | REQ |
|---|---|---|---|---|
| 1 | Файл удалён между `statx` и `getxattr` | `ENOENT` на `open`/`getxattr` | запись помечается «удалён», строка исчезает после обновления каталога; ошибка не показывается | REQ-META-123 |
| 2 | `getxattr` → `ENODATA` | атрибута нет | это **не** ошибка: возвращаем `None`, ничего не логируем | REQ-META-062 |
| 3 | `listxattr` → `ERANGE` | буфер мал | цикл удвоения до 8 раз, потолок 1 МиБ | REQ-META-061 |
| 4 | `listxattr` → `EOPNOTSUPP` | ФС без xattr | кэшируем «нет xattr» на `(mnt_id)`; UI показывает «не поддерживается» | REQ-META-063 |
| 5 | Очень много xattr (10 000 имён) | список 1 МиБ | показываем первые 200 + «ещё N»; полный список — по кнопке «Экспорт» | REQ-META-124 |
| 6 | «Плохие» xattr от чужих программ (битые UTF-8 имена) | имена — байты | показываем с escape (`\xNN`), не падаем, не перезаписываем | REQ-META-125 |
| 7 | xattr-значение больше 64 КиБ (не бывает на Linux, но бывает в архивах) | `E2BIG` при записи | отклоняем с понятной ошибкой, не режем молча | REQ-META-126 |
| 8 | ФС без xattr (vfat, exfat) | `EOPNOTSUPP` | теги только в БД + пометка «не переносится» | REQ-META-069 |
| 9 | root-squash на NFS | `EPERM`/`EACCES` при `setxattr`/`chown` от root | сообщаем «сервер запрещает смену владельца», не повторяем | REQ-META-127 |
| 10 | `chmod` на симлинк | ядро меняет права цели | блокируем в UI, поясняем | REQ-META-047 |
| 11 | `immutable`-файл | `EPERM` на `unlink`/`rename`/`open(O_WRONLY)` | показываем «файл защищён от изменения (`chattr +i`)», предлагаем снять | REQ-META-128 |
| 12 | `append`-файл | `EPERM` на `O_TRUNC` | «файл только для дописывания» | REQ-META-128 |
| 13 | Файл на read-only монтировании | `EROFS` | «том смонтирован только для чтения», без предложения «повторить» | REQ-META-129 |
| 14 | `ESTALE` (NFS) | устаревший file handle | «каталог устарел», перечитываем, не «файл удалён» | REQ-META-045 |
| 15 | Диск отключён во время чтения | `EIO`/`ENODEV` | останавливаем обход, показываем «том отключён», не ретраим бесконечно | REQ-META-130 |
| 16 | Часы ушли назад | `mtime` в будущем | показываем абсолютную дату; сортировка работает; в индексаторе (см. [09](09-search-and-index.md)) — запись «часы сбиты» | REQ-META-116 |
| 17 | Файл изменён во время чтения xattr (размер вырос) | значения могут не соответствовать | читаем `statx` до и после; при расхождении `ctime`/`size` — повтор один раз | REQ-META-131 |
| 18 | Имя не в UTF-8 | байты | показ с replacement, hex в подсказке | REQ-META-001 |
| 19 | Файл исчез во время обхода дерева (размер папки) | `ENOENT` | пропускаем, не прерываем обход | REQ-META-132 |
| 20 | Каталог без прав на чтение внутри обхода | `EACCES` | пропускаем, в отчёте «N каталогов недоступно» | REQ-META-132 |
| 21 | Циклическая структура через bind-mount | бесконечный обход | отслеживаем `(mnt_id, ino)` посещённых каталогов | REQ-META-133 |
| 22 | Файл 0 байт, но `st_blocks > 0` | возможно (preallocation) | показываем оба числа, не «оптимизируем» | REQ-META-111 |
| 23 | Симлинк-петля (`ELOOP`) | `statx` по цели → `ELOOP` | показываем тип «ссылка», при разыменовании — «циклическая ссылка» | REQ-META-134 |

```rust
// Единая политика «ошибка метаданных не должна ломать листинг».
pub enum MetaIssue {
    NotFound,            // запись исчезла — молча убрать
    PermissionDenied,    // показать запись, поля скрыть
    NotSupported(&'static str),
    Stale,
    Io(std::io::Error),
}

pub fn classify(err: &rustix::io::Errno) -> MetaIssue {
    use rustix::io::Errno::*;
    match *err {
        NOENT => MetaIssue::NotFound,
        ACCESS | PERM => MetaIssue::PermissionDenied,
        NOTSUP => MetaIssue::NotSupported("xattr/statx"),   // ENOTSUP == EOPNOTSUPP
        STALE => MetaIssue::Stale,
        _ => MetaIssue::Io(std::io::Error::from_raw_os_error(err.raw_os_error())),
    }
}
```

| ID | Требование | Ур. | Проверка |
|---|---|---|---|
| REQ-META-123 | Ошибка метаданных одной записи MUST NOT прерывать листинг каталога. | MUST | тест: 1 файл с `EACCES` из 100 — список полный |
| REQ-META-124 | Список xattr длиннее 200 имён MUST показываться частично с явным «ещё N». | SHOULD | UI-тест |
| REQ-META-125 | Не-UTF-8 имена xattr MUST отображаться с escape-последовательностями и MUST NOT теряться при записи. | MUST | тест с `user.\xff` атрибутом |
| REQ-META-126 | Значение xattr > 64 КиБ MUST приводить к отказу с объяснением, а не к усечению. | MUST | unit-тест |
| REQ-META-127 | `EPERM` от `chown`/`setxattr` на NFS с root-squash MUST показываться как ограничение сервера. | SHOULD | тест на стенде с `root_squash` |
| REQ-META-128 | `immutable`/`append` MUST обнаруживаться до попытки операции и объясняться в диалоге. | MUST | UI-тест |
| REQ-META-129 | `EROFS` MUST показываться как свойство тома, а не как ошибка операции. | MUST | тест на `mount -o ro` |
| REQ-META-130 | Обход дерева MUST останавливаться при `EIO`/`ENODEV` и MUST NOT ретраить бесконечно. | MUST | тест с отключением образа |
| REQ-META-131 | При чтении `T2`-метаданных MUST сверяться `ctime`/`size` до и после; расхождение — одна повторная попытка. | SHOULD | property-тест |
| REQ-META-132 | Обход дерева MUST пропускать `EACCES`/`ENOENT` и MUST сообщать итог («N каталогов недоступно»). | MUST | тест на дереве с закрытым каталогом |
| REQ-META-133 | Обход MUST отслеживать посещённые `(mnt_id, ino)` для защиты от циклов bind-mount. | MUST | тест с bind-mount каталога в самого себя |
| REQ-META-134 | Циклический симлинк MUST показываться как «циклическая ссылка», а не «ошибка I/O». | SHOULD | unit-тест на маппинг `ELOOP` |

## 15. Метрики и приёмка

### 15.1. Бюджеты

Все числа — для локальной ФС ext4/btrfs на NVMe, тёплый кэш, релизная сборка,
референсное железо из [19](19-performance.md). Связанные бюджеты листинга —
[F-09](../../research/facts.md).

| Метрика | Бюджет | Как измеряем | Статус числа |
|---|---|---|---|
| `statx` с `BASIC_STATS`, один файл, тёплый кэш | ≤ 3 µs (медиана), p99 ≤ 8 µs | `criterion` в `hics-fm-testkit` | [ТРЕБУЕТ ЗАМЕРА] |
| `statx` с `BASIC_STATS`, холодный кэш (после `drop_caches`) | ≤ 20 µs | `criterion` + `echo 3 > /proc/sys/vm/drop_caches` | [ТРЕБУЕТ ЗАМЕРА] |
| `statx` с `BASIC_STATS`+`BTIME`+`MNT_ID` | ≤ 4 µs | `criterion`, сравнение с базовым | [ТРЕБУЕТ ЗАМЕРА] |
| `listxattr` (0 атрибутов), по fd | ≤ 2 µs | `criterion` | [ТРЕБУЕТ ЗАМЕРА] |
| `listxattr` (5 атрибутов) | ≤ 4 µs | `criterion` | [ТРЕБУЕТ ЗАМЕРА] |
| `getxattr` одного значения ≤ 256 Б | ≤ 2 µs | `criterion` | [ТРЕБУЕТ ЗАМЕРА] |
| `FS_IOC_GETFLAGS` | ≤ 3 µs | `criterion` | [ТРЕБУЕТ ЗАМЕРА] |
| Полный листинг 100 000 записей с `T1`-метаданными | ≤ 700 ms суммарно (F-09) | `hics-fm-bench listing` | из F-09 |
| Полный сбор метаданных одного файла, включая `T2` (xattr, ACL, flags, btime) | ≤ 60 µs | `criterion` | [ТРЕБУЕТ ЗАМЕРА] |
| Определение MIME по имени | ≤ 1 µs | `criterion` | [ТРЕБУЕТ ЗАМЕРА] |
| Определение MIME по magic (тёплый кэш) | ≤ 40 µs | `criterion` | [ТРЕБУЕТ ЗАМЕРА] |
| `map_sparse` для файла с 100 экстентами | ≤ 50 µs | `criterion` | [ТРЕБУЕТ ЗАМЕРА] |
| Размер папки, 10 000 файлов | ≤ 300 ms | e2e-тест | [ТРЕБУЕТ ЗАМЕРА] |
| Размер `EntryMeta` | ≤ 192 байт | `size_of` в тесте | — |
| Память метаданных на 100 000 записей | ≤ 30 МиБ | `hics-fm-bench memory` | [ТРЕБУЕТ ЗАМЕРА] |

### 15.2. Как проверять

| Что | Команда/метод |
|---|---|
| Число syscall на листинг | `strace -f -c -e trace=statx,getdents64,openat,listxattr` на каталоге 10 000 файлов |
| Отсутствие `openat` в листинге | `strace -f -e trace=openat` — не должно быть открытий файлов, кроме каталога |
| Отсутствие блокировки UI | профиль `perf` + проверка, что ни один `statx` не выполняется на Qt main thread (маркер в `tracing`) |
| Отсутствие материализации дыр | скопировать sparse-образ, сравнить `st_blocks` |
| Сохранение атрибутов | e2e-тест: дерево с ACL, xattr, hardlink, sparse, SUID → copy → сравнить `getfattr -d -m -`, `getfacl -R`, `stat` |
| Порядок операций | `strace -f -e trace=openat,fchown,fchmod,utimensat,setxattr` на одном файле |
| Совместимость тегов | файл с тегами от Dolphin → открыть у нас → теги совпадают; обратно — то же |
| Конфликт xattr/БД | изменить xattr через `setfattr` при работающем приложении → перечитать → UI взял xattr |

### 15.3. Приёмка документа

Документ считается реализованным, когда:

1. Все `MUST`-требования покрыты тестами (юнит, property или e2e) в
   `hics-fm-testkit`; список требований без теста — блокер релиза.
2. Бенчмарки из §15.1 воспроизводятся на референсном железе и записаны в
   `docs/perf/metadata-baseline.md` (файл создаётся по факту, не сейчас).
3. e2e-тест «копирование дерева с атрибутами» проходит на ext4, btrfs и XFS, а
   также (с ожидаемыми потерями) на vfat.
4. `strace`-тест подтверждает отсутствие `openat` при листинге.

## 16. Открытые вопросы

| # | Вопрос | Почему открыт | Что нужно, чтобы закрыть |
|---|---|---|---|
| 1 | Показывать ли `nlink > 1` бейджем в основной строке или только в свойствах? | Шум в списке против полезности | UX-тест на 5 пользователях |
| 2 | Нужен ли `user.hics.fid` (стабильный UUID) по умолчанию? | Запись xattr на каждый файл — это изменение `ctime` всех файлов | решение по политике «не трогать чужие файлы» + замер стоимости |
| 3 | Кэшировать ли результат `FIEMAP` (дорого) и на какой срок? | нет данных о стоимости на больших файлах | замер на файлах 1/10/100 ГиБ |
| 4 | Как показывать «сжатый размер» на btrfs/ZFS, если ядро его не отдаёт? | нет API; `btrfs filesystem du` требует привилегий | решить: не показывать вообще |
| 5 | Нужна ли поддержка `system.nfs4_acl` (NFSv4 ACL) в редакторе? | отдельный формат, отдельный UI | оценка спроса; вероятно — только чтение |
| 6 | Порог, после которого размер папки считается «слишком дорого» и предлагается отмена? | зависит от ФС и кэша | замер на 100k/1M файлов |
| 7 | Что делать с `security.ima`/`security.evm` (IMA) при копировании? | подпись привязана к содержимому и политике | консультация с SELinux/IMA-документацией, решение — вероятно «не копировать» |
| 8 | Единый ли формат `user.hics.fields` (JSON) или по одному xattr на поле? | JSON проще, но читается только нами | решено в пользу JSON; пересмотреть при появлении второго потребителя |
| 9 | Нужен ли показ `stx_dio_mem_align`/`stx_dio_offset_align` в свойствах? | полезно для диагностики O_DIRECT | решение по объёму панели свойств |
| 10 | Как вести себя, если `mime.cache` новее, чем поддерживает наш парсер (major совпал, minor больше)? | формат расширяется | политика: читать известные секции, игнорировать новые |

## 17. Ссылки

**Ядро и системные вызовы:**

- `statx(2)` — <https://man7.org/linux/man-pages/man2/statx.2.html>
- `statx` структура и маски — <https://man7.org/linux/man-pages/man2/statx.2.html#DESCRIPTION>
- `lseek(2)`, `SEEK_DATA`/`SEEK_HOLE` — <https://man7.org/linux/man-pages/man2/lseek.2.html>
- `ioctl_fiemap(2)` — <https://man7.org/linux/man-pages/man2/ioctl_fiemap.2.html>
- `ioctl_ficlone(2)` — <https://man7.org/linux/man-pages/man2/ioctl_ficlone.2.html>
- `xattr(7)` — <https://man7.org/linux/man-pages/man7/xattr.7.html>
- `acl(5)` — <https://man7.org/linux/man-pages/man5/acl.5.html>
- `chown(2)`, `chmod(2)`, `fchmodat2(2)` — <https://man7.org/linux/man-pages/man2/fchmodat2.2.html>
- `openat2(2)` — <https://man7.org/linux/man-pages/man2/openat2.2.html>
- `renameat2(2)` — <https://man7.org/linux/man-pages/man2/renameat2.2.html>
- `nfs(5)` (actimeo, lookupcache) — <https://man7.org/linux/man-pages/man5/nfs.5.html>
- `mount.cifs(8)` (actimeo, cache) — <https://man7.org/linux/man-pages/man8/mount.cifs.8.html>
- `tmpfs(5)` — <https://man7.org/linux/man-pages/man5/tmpfs.5.html>
- `FS_IOC_GETFLAGS` / file attributes — <https://man7.org/linux/man-pages/man2/ioctl_iflags.2.html>

**Спецификации freedesktop.org:**

- shared-mime-info 0.22 — <https://specifications.freedesktop.org/shared-mime-info-spec/0.22/>
- shared-mime-info (актуальная) — <https://specifications.freedesktop.org/shared-mime-info-spec/latest/>
- basedir 0.8 — <https://specifications.freedesktop.org/basedir-spec/0.8/>
- desktop-entry 1.5 — <https://specifications.freedesktop.org/desktop-entry-spec/1.5/>
- icon-naming 0.8.90 — <https://specifications.freedesktop.org/icon-naming-spec/0.8.90/>
- trash 1.0 — <https://specifications.freedesktop.org/trash-spec/1.0/>

**Источники фактов проекта:**

- [F-02 `copy_file_range(2)`](../../research/facts.md)
- [F-04 спецификации freedesktop.org](../../research/facts.md)
- [F-07 производительность чтения каталогов](../../research/facts.md)
- [F-09 целевые числа](../../research/facts.md)
- [F-10 что запрещено](../../research/facts.md)

**Смежные документы ТЗ:**

- [04. Архитектура](04-architecture.md)
- [07. Файловые операции](07-file-operations.md)
- [09. Поиск и индексация](09-search-and-index.md)
- [19. Производительность](19-performance.md)
