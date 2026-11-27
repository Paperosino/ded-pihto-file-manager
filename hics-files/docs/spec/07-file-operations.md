# 07. Движок файловых операций

> Часть ТЗ «HICS Files». См. [README](README.md).
> Область: копирование, перемещение, переименование, удаление, корзина,
> воссоздание, отмена, конфликты, прогресс, атомарность, восстановление.
> Зависит от: [05](05-async-runtime.md), [06](06-vfs.md), [08](08-metadata.md).
> Влияет на: [13](13-interaction.md), [19](19-performance.md), [20](20-security.md).

## 1. Назначение и границы

Это ядро продукта. Ошибки здесь стоят пользователю данных. Поэтому документ
описывает не «намерение скопировать», а полную последовательность решений:
какую стратегию выбрать на этой паре ФС, что делать при конфликте, где
чекпоинт, что останется на диске после `kill -9` в середине, и как отменить
операцию, которая уже наполовину выполнилась.

Границы: движок **не знает** про Qt, QML и диалоги. Он отдаёт события и
принимает решения через `ConflictResolver`, `ProgressSink`, `CancellationToken`.

## 2. Термины

| Термин | Значение |
|---|---|
| **Операция (Operation)** | Пользовательское намерение: `Copy`, `Move`, `Rename`, `Delete`, `Trash`, `Restore`, `CreateLink`, `Archive`, `Extract`. |
| **Задание (Job)** | Единица работы планировщика. Одна операция → дерево заданий. |
| **Шаг (Step)** | Атомарное действие над одной записью: `mkdir`, `copy_file`, `set_meta`, `rename`, `unlink`. |
| **План (Plan)** | Упорядоченный список шагов, построенный до начала выполнения. |
| **Транзакция** | Группа шагов, которая должна завершиться целиком или быть откачена (для rename/move в пределах одной пары). |
| **Чекпоинт** | Запись в журнал, после которой повторный запуск может продолжить, а не начинать заново. |
| **Быстрый путь (fast path)** | Батч-копирование локальный→локальный без диалогов и без поштучных round-trip. |
| **Медленный путь** | Пошаговое выполнение с полной обработкой ошибок, конфликтов и метаданных. |

## 3. Модель

### 3.1. Дерево сущностей

```mermaid
graph TD
  OP[Operation<br/>op_id, kind, sources, target, policy] --> P[Plan]
  P --> J1[Job: directory tree A]
  P --> J2[Job: directory tree B]
  P --> J3[Job: single large file]
  J1 --> S1[Step: mkdir]
  J1 --> S2[Step: copy_file]
  J1 --> S3[Step: set_meta]
  J1 --> S4[Step: verify]
  OP --> PR[ProgressSink]
  OP --> CR[ConflictResolver]
  OP --> JR[UndoJournal]
```

### 3.2. Типы

```rust
pub struct OpId(pub Ulid);

pub enum OpKind {
    Copy   { mode: CopyMode },
    Move   { mode: CopyMode },
    Rename { batch: bool },
    Trash,
    Delete { secure: bool },
    Restore,
    Link   { kind: LinkKind },   // hard, soft
    Extract { archive: Uri, dest: Uri },
    Archive { format: ArchiveFormat, dest: Uri },
}

pub struct Operation {
    pub id: OpId,
    pub kind: OpKind,
    pub sources: Vec<Uri>,
    pub target: Option<Uri>,
    pub policy: OpPolicy,
}

pub struct OpPolicy {
    pub conflict: ConflictPolicy,
    pub preserve: PreserveFlags,   // bitflags: MODE|TIMES|XATTR|ACL|OWNER|SPARSE|HARDLINKS|CAPS
    pub follow_symlinks: bool,
    pub same_fs_preference: TransferPreference,  // Auto|Rename|CopyDelete
    pub verify: VerifyMode,        // None|Size|SizeMtime|Checksum
    pub io_priority: IoPriority,   // Interactive|Normal|Background
    pub resume: bool,
    pub dry_run: bool,
}
```

### 3.3. Состояния задания

```mermaid
stateDiagram-v2
  [*] --> Queued
  Queued --> Planning: слот получен
  Planning --> Running: план построен
  Planning --> Failed: план не построен
  Running --> Paused: запрос паузы
  Paused --> Running: продолжение
  Running --> Conflict: обнаружен конфликт
  Conflict --> Running: решение получено
  Conflict --> Failed: решение = отмена
  Running --> Verifying: все шаги выполнены
  Verifying --> Done: проверка пройдена
  Verifying --> Failed: проверка не пройдена
  Running --> Cancelling: запрос отмены
  Cancelling --> RolledBack: откат выполнен
  Cancelling --> PartiallyDone: откат невозможен
  Done --> [*]
  Failed --> [*]
  RolledBack --> [*]
  PartiallyDone --> [*]
```

Состояния `RolledBack` и `PartiallyDone` **обязаны** быть видимы пользователю:
молчаливый частичный результат — худший из возможных исходов.

### 3.4. Конвейер выполнения

```mermaid
sequenceDiagram
  participant UI
  participant ENG as OperationEngine
  participant SCH as Scheduler
  participant PL as Planner
  participant EX as Executor
  participant VFS
  participant JR as UndoJournal

  UI->>ENG: submit(Operation)
  ENG->>SCH: enqueue(priority)
  SCH->>PL: plan(op) [на слоте]
  PL->>VFS: probe(src,dst) — ФС, возможности, свободное место
  PL-->>SCH: Plan{ jobs, est_bytes, est_time }
  SCH->>EX: run(Plan)
  loop по шагам, батчами
    EX->>VFS: step
    VFS-->>EX: результат
    EX->>JR: append(checkpoint)
    EX-->>UI: Progress (коалесинг 100 мс)
  end
  EX-->>ENG: JobOutcome
  ENG-->>UI: OperationFinished
```

## 4. Требования

### 4.1. Общие

| ID | Требование | Ур. |
|---|---|---|
| REQ-OPS-001 | Ни один шаг MUST NOT оставлять в целевом каталоге файл с меньшим содержимым, чем ожидалось, под финальным именем. | MUST |
| REQ-OPS-002 | Копирование файла MUST быть атомарным по появлению (temp + `rename`), кроме случая, когда целевая ФС не поддерживает атомарный rename. | MUST |
| REQ-OPS-003 | Каждая операция MUST иметь `op_id` (ULID) и MUST логировать начало, конец, ошибки и чекпоинты с этим id. | MUST |
| REQ-OPS-004 | Отмена MUST быть доступна на любой стадии и MUST завершаться за ≤ 1 с для локальных ФС. | MUST |
| REQ-OPS-005 | По завершении (успех/отмена/ошибка) MUST быть известно и показано точное число обработанных, пропущенных и неудачных элементов. | MUST |
| REQ-OPS-006 | Операция MUST NOT блокировать UI и MUST NOT блокировать другие операции. | MUST |
| REQ-OPS-007 | Все операции MUST быть идемпотентны при повторном запуске с тем же `op_id` и `resume=true`. | MUST |
| REQ-OPS-008 | Никакая операция MUST NOT следовать по симлинку наружу целевого дерева без явного разрешения. | MUST |

### 4.2. Копирование

| ID | Требование | Ур. |
|---|---|---|
| REQ-OPS-020 | Копирование MUST выбирать стратегию по матрице §5.2, а не всегда `read`/`write`. | MUST |
| REQ-OPS-021 | Для локальный→локальный копирования MUST использоваться батч-путь (§5.4), если он применим. | MUST |
| REQ-OPS-022 | Разреженность MUST сохраняться (`SEEK_DATA`/`SEEK_HOLE`), если `PreserveFlags::SPARSE`. | MUST |
| REQ-OPS-023 | Reflink MUST использоваться, когда доступен и включён, с fallback на копирование байт. | SHOULD |
| REQ-OPS-024 | Права, mtime, xattr, ACL MUST сохраняться согласно `PreserveFlags` (дефолт — как `cp -a`, кроме владельца). | MUST |
| REQ-OPS-025 | Копирование MUST NOT разворачивать hardlink-структуру, если `PreserveFlags::HARDLINKS`: файлы с одинаковыми `(st_dev, st_ino)` MUST стать одной hardlink-группой в цели. | MUST |
| REQ-OPS-026 | Копирование каталога в самого себя или в своего потомка MUST быть отвергнуто до начала выполнения с понятной ошибкой. | MUST |
| REQ-OPS-027 | Свободное место MUST проверяться до начала; при недостатке — предупреждение с числами, а не падение в середине. | MUST |

### 4.3. Перемещение

| ID | Требование | Ур. |
|---|---|---|
| REQ-OPS-040 | Перемещение в пределах одной ФС MUST выполняться как `rename(2)`, если цель не существует. | MUST |
| REQ-OPS-041 | Перемещение между ФС MUST выполняться как «копирование → проверка → удаление источника», с удалением источника только после успешной проверки. | MUST |
| REQ-OPS-042 | Перемещение MUST сохранять hardlink-группы, если это возможно; при невозможности — предупреждать. | SHOULD |
| REQ-OPS-043 | Перемещение открытого/занятого файла MUST NOT удалять источник при `ETXTBSY`/`EBUSY`; операция помечается частичной. | MUST |

### 4.4. Удаление и корзина

| ID | Требование | Ур. |
|---|---|---|
| REQ-OPS-060 | `Delete` MUST по умолчанию означать «в корзину», а не безвозвратное удаление. | MUST |
| REQ-OPS-061 | Корзина MUST соответствовать trash-spec 1.0 (см. [08](08-metadata.md), §Trash). | MUST |
| REQ-OPS-062 | Безвозвратное удаление MUST требовать явного подтверждения с перечислением объектов и MUST NOT быть доступно по умолчанию на клавише `Delete`. | MUST |
| REQ-OPS-063 | Удаление MUST обрабатывать `EACCES`, `EBUSY`, `EROFS`, immutable-файлы (`EPERM` + `FS_IMMUTABLE_FL`) с отдельными понятными сообщениями. | MUST |
| REQ-OPS-064 | «Очистить корзину» MUST быть отдельным действием, визуально отделённым от безопасных. | MUST |
| REQ-OPS-065 | Восстановление из корзины MUST восстанавливать исходный путь, а при занятости — предлагать альтернативу, а не молча переименовывать. | MUST |

### 4.5. Отмена (undo)

| ID | Требование | Ур. |
|---|---|---|
| REQ-OPS-080 | Любая операция, изменившая ФС, MUST оставлять запись в undo-журнале. | MUST |
| REQ-OPS-081 | Undo MUST быть доступен после перезапуска приложения (журнал персистентный), в пределах лимита. | SHOULD |
| REQ-OPS-082 | Undo копирования MUST удалять скопированное (с подтверждением при большом объёме). | MUST |
| REQ-OPS-083 | Undo перемещения MUST перемещать обратно; если путь занят — конфликт-диалог. | MUST |
| REQ-OPS-084 | Undo MUST NOT восстанавливать данные, удалённые безвозвратно; такая запись помечается необратимой. | MUST |
| REQ-OPS-085 | Undo MUST выполняться как обычная операция (с прогрессом и отменой), а не мгновенно и молча. | MUST |
| REQ-OPS-086 | Журнал undo MUST ограничиваться 500 записями или 30 днями, что наступит раньше. | MUST |

## 5. Детали реализации

### 5.1. Планировщик

Один `OperationEngine` на процесс. Внутри — приоритетная очередь и пул
исполнителей.

```rust
pub struct OperationEngine {
    tx: mpsc::Sender<ScheduleMsg>,
    state: Arc<EngineState>,
}

struct EngineState {
    queue: Mutex<BinaryHeap<ScheduledJob>>,   // ключ: (priority, seq)
    running: Mutex<HashMap<JobId, RunningJob>>,
    limits: Limits,
    journal: Arc<UndoJournal>,
    progress: Arc<ProgressHub>,
}

struct Limits {
    max_concurrent_jobs: usize,      // 4 по умолчанию
    max_concurrent_io: usize,        // clamp(ncpu, 2, 8)
    max_bytes_in_flight: u64,        // 64 МиБ
    per_backend_concurrency: HashMap<&'static str, usize>,
}
```

Правила планирования:

| Правило | Значение |
|---|---|
| Приоритеты | `Interactive` (пользователь ждёт: открыть, переименовать) > `Normal` (копирование по кнопке) > `Background` (индексация, миниатюры) |
| Голодание | Background не может ждать дольше 30 с при отсутствии Interactive |
| Ограничение на бэкенд | сетевые бэкенды — не более 2 одновременных заданий на точку монтирования |
| Кредит байт | крупные задания decrement'ят счётчик `max_bytes_in_flight`, чтобы одно копирование 100 ГиБ не занимало всю очередь |
| Отмена | `CancellationToken` на операцию, на задание и на шаг (иерархия) |

### 5.2. Матрица выбора стратегии копирования

Вход: `(fs_src, fs_dst, same_device, size, sparse, is_dir, dst_exists,
backend_kind)`. Выход: `Strategy`.

| Условие | Стратегия | Обоснование |
|---|---|---|
| `same_device && rename_allowed && !dst_exists` | `rename(2)` | O(1), атомарно. |
| `same_fs && reflink_supported && !preserve_owner` | `FICLONE` | O(1), разделяемые экстенты; `F-02`. |
| `src=local, dst=local, both regular files, batch eligible` | `copy_file_range` в батче | `F-01`: главный выигрыш. |
| `same type fs, kernel ≥ 5.19, cross-fs copy supported` | `copy_file_range` в цикле | Может делегировать ФС. |
| `cross-fs, no reflink, no cfr` | `sendfile(2)` в цикле | Zero-copy kernel→kernel, без user-space буфера. |
| `dst на другой стороне (сеть), но локальный fd` | `splice` через pipe или `sendfile` на socket | Меньше копий. |
| `ФС не поддерживает ничего` | `read`/`write` с буфером 256 КиБ | Универсальный fallback. |
| `sparse && preserve_sparse` | `SEEK_DATA`/`SEEK_HOLE` + `copy_file_range` по экстентам + `ftruncate` | `F-02`: иначе дыры материализуются. |
| `archive backend` | поток из VFS в VFS, батч 1 МиБ | Нет локального fd. |

Псевдокод выбора:

```rust
fn choose_strategy(ctx: &CopyCtx) -> Strategy {
    if ctx.same_device && ctx.can_rename && !ctx.dst_exists {
        return Strategy::Rename;
    }
    if ctx.same_fs && ctx.reflink_ok && ctx.preserve.subset_of(NOT_OWNER) {
        return Strategy::Reflink;
    }
    match (ctx.src_backend, ctx.dst_backend) {
        (Local, Local) if ctx.batch_ok   => Strategy::BatchCfr,
        (Local, Local)                   => Strategy::CfrSingle,
        (Local, _)                       => Strategy::Sendfile,
        (_, Local)                       => Strategy::StreamWrite,
        (_, _)                           => Strategy::StreamPiped,
    }
}
```

### 5.3. Порядок шагов для копирования файла

Жёсткий порядок, каждое нарушение — дефект:

1. `openat(src, O_RDONLY|O_NOFOLLOW?|O_CLOEXEC)` — `O_NOFOLLOW`, если
   симлинки не разыменовываются. Получаем `src_fd`.
2. `statx(src_fd, BASIC_STATS|BTIME)` — фиксируем атрибуты **до** чтения
   (иначе гонка с изменением файла).
3. `openat(dst_dir, name.tmp, O_WRONLY|O_CREAT|O_EXCL|O_CLOEXEC, mode)`,
   где `name.tmp = .hics-tmp-<op_id>-<n>`. `O_EXCL` защищает от гонки.
   Альтернатива при поддержке: `O_TMPFILE` + `linkat(AT_EMPTY_PATH)`.
4. Копирование данных выбранной стратегией.
5. `ftruncate(dst_fd, size)` — обязательно при sparse-копировании.
6. `fchmod(dst_fd, mode)` — до `fchown`, потому что `chown` сбрасывает
   setuid/setgid биты.
7. `fchown(dst_fd, uid, gid)` — только если есть право; иначе пропуск.
8. `fsetxattr` для каждого xattr из источника (кроме `security.selinux`
   при отсутствии прав; `system.posix_acl_*` — через ACL API).
9. `futimens(dst_fd, atime, mtime)` — **последним**, потому что запись
   меняет mtime.
10. `fsync(dst_fd)` — только если `durability=strict` (по умолчанию off
    ради скорости; см. §5.7).
11. `close(dst_fd)`.
12. `renameat(tmp, final)` — атомарное появление под финальным именем.
13. `fsync(dst_dir_fd)` — только в strict-режиме.

Порядок «chmod → chown → xattr → futimens» не произволен: `chown` сбрасывает
SUID/SGID; `futimens` меняет ctime; xattr в `security.*` может требовать
прав, которых нет.

### 5.4. Батч-быстрый путь

Цель: устранить три источника накладных расходов, найденных в профиле KIO
(`F-01`): round-trip на файл, `statx` на файл, чтение mountinfo на файл.

```rust
pub struct BatchCopyPlan {
    pub dst_dir_fd: OwnedFd,          // открыт ОДИН раз
    pub fs_kind: FsKind,              // определено ОДИН раз
    pub items: Vec<BatchItem>,        // до 1024
}

pub struct BatchItem {
    pub src: DirFdRelative,           // (dir_fd, name), без полного пути
    pub name: EntryName,
    pub stx: statx,                   // получен батчем через io_uring
}
```

Условия применимости (все обязательны, иначе — медленный путь):

| Условие | Почему |
|---|---|
| `src` и `dst` — локальные бэкенды | нет смысла батчить сеть |
| `dst_dir_fd` уже открыт и не менялся | избегаем повторного `openat` каталога |
| `fs_kind(dst)` поддерживает `copy_file_range` | иначе батч нечего ускорять |
| нет конфликтов имён с существующими файлами | конфликт требует диалога |
| все источники — regular files | каталоги требуют рекурсии, директории — отдельный батч |
| все источники читаемы (`faccessat`) | иначе частичный отказ |
| суммарный размер ≤ 256 МиБ | ограничение на «пакет» ради отзывчивости |
| ФС отвечает на `statfs` быстрее 5 мс | «a hung mount can never freeze the batch» — прямое следствие урока KIO |

Внутри батча:

1. `io_uring` submission: `IORING_OP_STATX` для всех элементов (до 256
   in-flight), либо `statx` в потоке, если io_uring недоступен.
2. Для каждого элемента — `IORING_OP_OPENAT` (src) и `IORING_OP_OPENAT` (dst
   temp), `IORING_OP_COPY_FILE_RANGE` (если доступен в целевом ядре;
   иначе `read`/`write` в батче через `IORING_OP_READV`/`WRITEV`).
3. Прогресс генерируется **раз на батч**, а не на файл, но точное число
   байт сохраняется (сумма).
4. Undo-запись — одна на батч со списком созданных файлов.
5. Любая ошибка по элементу убирает его из батча и передаёт в медленный
   путь; остальные продолжаются.

Замеряемая цель: ≤ 120 мс на 5 000 × 4 КиБ (`F-09`), то есть ≤ 1.5× `cp`
(81 мс в `F-01`).

### 5.5. Рекурсивное копирование каталога

Порядок обхода: **pre-order для каталогов, post-order для метаданных.**

1. `mkdirat(dst_parent, name, mode)` — создать каталог сразу (нужен для
   вложенных).
2. Рекурсивный обход: сначала все файлы (батчами), затем подкаталоги.
3. Метаданные каталога (mode, xattr, times) — **после** наполнения, потому
   что запись в каталог меняет его mtime.
4. Глубина: обход итеративный (явный стек), а не рекурсивный — защита от
   стека на глубине 10 000.
5. Циклы: отслеживание посещённых `(dev, ino)` для каталогов — защита от
   bind-mount петель и симлинк-циклов.

### 5.6. Перемещение между ФС

```mermaid
sequenceDiagram
  participant EX as Executor
  participant SRC
  participant DST
  participant JR as Journal
  EX->>JR: checkpoint(move.begin, src, dst)
  EX->>SRC: statx + открыть
  EX->>DST: скопировать (стратегия §5.2)
  EX->>DST: проверить (VerifyMode)
  alt проверка успешна
    EX->>JR: checkpoint(move.copied)
    EX->>SRC: unlink/rmdir
    EX->>JR: checkpoint(move.committed)
  else проверка не пройдена
    EX->>DST: удалить частичный результат
    EX->>JR: checkpoint(move.aborted)
  end
```

Правило: **источник не удаляется, пока цель не проверена.** `VerifyMode`
по умолчанию `SizeMtime` для локальных ФС и `Size` для сетевых (mtime
на сервере может отличаться точностью).

### 5.7. Долговечность и `fsync`

Три режима, настраиваемые:

| Режим | Что делает | Цена | Дефолт |
|---|---|---|---|
| `relaxed` | без `fsync` вообще | быстро | нет |
| `normal` | `fsync` на файл только после `rename`, и только для «важных» расширений | средне | **да** |
| `strict` | `fsync` файла + `fsync` каталога | медленно (×3-10 на HDD) | нет |

Обоснование: `fsync` каждого из 5 000 мелких файлов убивает всю выгоду
батчинга. `normal` даёт разумный компромисс: данные в page cache, метаданные
консистентны с точки зрения ФС, риск — потеря при отключении питания, но
не «полуфайл под финальным именем» (это гарантируется temp+rename).

Опция `strict` — для пользователей, которые копируют единственную копию
важных данных; показывается в настройках с честным предупреждением о скорости.

### 5.8. Разрешение конфликтов

```rust
pub enum ConflictPolicy {
    Ask,
    OverwriteAll,
    SkipAll,
    RenameAll { scheme: RenameScheme },
    MergeAll,     // для каталогов
    ResumePartial, // «дописать» для больших файлов
}

pub struct Conflict {
    pub src: Uri,
    pub dst: Uri,
    pub kind: ConflictKind,   // NameExists|DirExists|TypeMismatch|CaseOnly|SymlinkVsFile
    pub src_meta: EntryMeta,
    pub dst_meta: EntryMeta,
    pub suggestion: Option<Resolution>,
}
```

Правила:

| ID | Требование | Ур. |
|---|---|---|
| REQ-OPS-100 | Диалог конфликта MUST показывать размер, дату и тип обоих файлов; при изображениях — миниатюры. | MUST |
| REQ-OPS-101 | Диалог MUST предлагать «применить ко всем» и MUST показывать, сколько конфликтов осталось. | MUST |
| REQ-OPS-102 | Переименование при конфликте MUST использовать схему «имя (2).расширение», а не «имя.копия». | MUST |
| REQ-OPS-103 | Конфликт типа «файл против каталога» MUST NOT разрешаться перезаписью по умолчанию. | MUST |
| REQ-OPS-104 | Разрешение конфликта MUST быть отменяемым до применения (превью результата). | SHOULD |
| REQ-OPS-105 | При `Move` в пределах ФС и существующей цели MUST использоваться `RENAME_NOREPLACE` для обнаружения гонки, а не TOCTOU-проверка «существует?» перед `rename`. | MUST |

`RENAME_NOREPLACE` важен: проверка `dst.exists()` перед `rename` — классическая
гонка. Если `renameat2(..., RENAME_NOREPLACE)` вернул `EEXIST`, конфликт
реален; иначе — атомарно.

### 5.9. Прогресс

```rust
pub struct Progress {
    pub op_id: OpId,
    pub job_id: JobId,
    pub phase: Phase,             // Scanning|Transferring|Verifying|Finalizing
    pub items_done: u64,
    pub items_total: Option<u64>, // None во время сканирования
    pub bytes_done: u64,
    pub bytes_total: Option<u64>,
    pub current: Option<Uri>,
    pub rate_bps: u64,            // EMA
    pub eta: Option<Duration>,
    pub errors: u32,
    pub skipped: u32,
}
```

Требования к прогрессу:

| ID | Требование | Ур. |
|---|---|---|
| REQ-OPS-120 | Прогресс MUST обновляться не чаще 10 раз в секунду (коалесинг), чтобы не грузить UI. | MUST |
| REQ-OPS-121 | `bytes_total` MUST быть известен до начала передачи, если это возможно; иначе — индикатор «неопределённый» и счётчик обработанного. | MUST |
| REQ-OPS-122 | Скорость MUST считаться как EMA по окну 3 с, а не мгновенная (иначе цифры скачут). | MUST |
| REQ-OPS-123 | ETA MUST NOT показываться, пока обработано < 5 % **или** прошло < 2 с. | MUST |
| REQ-OPS-124 | Прогресс MUST быть виден при свёрнутом окне (панель задач/уведомление, см. [18](18-system-integration.md)). | SHOULD |
| REQ-OPS-125 | Пауза MUST останавливать новые шаги, но MUST NOT прерывать текущий `copy_file_range` (нет способа); пауза применяется на границе шага. | MUST |

### 5.10. Журнал undo и восстановление после краха

Формат: append-only JSONL, одна строка — одно событие.

```jsonl
{"v":1,"op":"0192f3a1","ts":"2026-11-27T00:59:12.221Z","k":"op.begin","kind":"copy","sources":3,"target":"file:///home/u/Docs"}
{"v":1,"op":"0192f3a1","ts":"...","k":"step.done","step":7,"created":"file:///home/u/Docs/a.pdf","tmp":null}
{"v":1,"op":"0192f3a1","ts":"...","k":"op.commit","items":3,"bytes":1048576}
```

Правила восстановления:

1. При старте читаем журнал, ищем незакрытые `op.begin` без `op.commit`
   или `op.abort`.
2. Для каждой находим `*.hics-tmp-*` в целевых каталогах (по префиксу с
   `op_id`) и удаляем их — это **незавершённые** копии, они не под финальным
   именем, данные не потеряны.
3. Если операция была `move` и есть `move.copied` без `move.committed` —
   предлагаем пользователю довершить удаление источника или откатить копию.
4. Записи с `sec=1` (безвозвратное удаление) помечаются необратимыми.

Требования:

| ID | Требование | Ур. |
|---|---|---|
| REQ-OPS-940 | Журнал MUST быть append-only и MUST fsync'аться на границах операций, а не на каждом шаге. | MUST |
| REQ-OPS-941 | При старте MUST выполняться очистка «сиротских» temp-файлов старше 24 ч, принадлежащих нашим `op_id`. | MUST |
| REQ-OPS-942 | Восстановление MUST NOT удалять файлы, которые оно не создавало (только с нашим префиксом `op_id`). | MUST |
| REQ-OPS-943 | Журнал MUST быть читаем человеком (JSONL), чтобы поддержка могла разобрать инцидент. | SHOULD |

### 5.11. Специальные объекты

| Объект | Обработка |
|---|---|
| **Симлинк** | По умолчанию копируется как ссылка (`readlink` + `symlinkat`), не разыменовывается. Опция «следовать» — `follow_symlinks`. При перемещении между ФС — пересоздаётся, цель не проверяется. |
| **FIFO/сокет/устройство** | Не копируются по умолчанию; предупреждение в списке. С `PreserveFlags::SPECIAL` — `mknod` (только root). |
| **Hardlink-группа** | Карта `(dev,ino) → первый созданный dst`; последующие — `linkat`. |
| **Sparse-файл** | `SEEK_DATA`/`SEEK_HOLE`, копирование только данных, `ftruncate` до полного размера. |
| **Файл > памяти** | Потоковое копирование; никаких `mmap` на весь файл. |
| **Файл, изменяемый во время копирования** | Фиксируем размер на старте; если файл вырос — копируем до исходного размера и помечаем «источник изменялся». |
| **Файл с дырами и xattr** | xattr копируются целиком; `security.capability` — только при наличии прав, иначе предупреждение. |
| **Файл на read-only ФС (dst)** | Ошибка `ReadOnly` до начала, а не в середине. |
| **Файл с именем > 255 байт** | Ошибка `NameTooLong` с указанием лимита ФС. |
| **Имя с не-UTF-8 байтами** | Копируется как есть (мы работаем с байтами), в UI — с заменой и индикатором. |

### 5.12. Взаимодействие с наблюдателями

После каждого шага, изменившего каталог, движок **сам** инвалидирует
соответствующие записи в кэше VFS и уведомляет открытые модели. Это
устраняет задержку «файл скопирован, а в окне его нет до следующего
inotify-события» и делает UI мгновенным даже если inotify опоздал
или потерял событие (`IN_Q_OVERFLOW`).

Правило: `OpsEngine` вызывает `CacheInvalidator::invalidate(dir, entries)`
синхронно после успешного `rename`/`unlink`/`mkdir`, до отправки прогресса.

## 6. Крайние случаи и отказы

| Ситуация | Поведение |
|---|---|
| `ENOSPC` в середине | Удаляем temp-файл текущего элемента, помечаем шаг failed, продолжаем остальные (или останавливаем, если включено «останавливаться при ошибке»), показываем «не хватило места: нужно ещё X». |
| `EACCES` на одном файле | Пропускаем, считаем в `skipped`, продолжаем. |
| `EINTR` | Повторяем шаг (обёртка `retry_eintr!`). |
| `EIO` | Не повторяем автоматически (может быть признаком сбоя диска), помечаем failed, предлагаем «повторить» вручную. |
| `ETXTBSY` при move | Не удаляем источник, помечаем частичным, объясняем «файл выполняется». |
| `EBUSY` на точке монтирования | Объясняем, кто держит (если можем узнать), предлагаем «размонтировать». |
| `kill -9` в середине | Temp-файлы остаются, под финальным именем — ничего лишнего; при старте — очистка по журналу. |
| Отключение питания | То же (при `normal`/`strict`); при `relaxed` возможна потеря последних данных, но не «полуфайл». |
| Файл удалён источником во время операции | `ENOENT`, шаг skipped, операция продолжается. |
| Файл заменён источником (новый inode) | Определяем по `(dev,ino)`, фиксируем как «источник изменён», не считаем ошибкой. |
| Сеть пропала | Бэкенд возвращает `Timeout`/`BackendUnavailable`; задание уходит в `Paused (awaiting network)` с возможностью возобновления. |
| Нет прав на `chown` | Пропускаем `chown`, копируем остальное, пишем в лог, не считаем ошибкой. |
| Целевая ФС не поддерживает xattr | Пропускаем xattr, предупреждаем один раз на операцию. |
| Копирование в самого себя | Отказ до начала (проверка по `(dev,ino)` и по каноническому пути). |
| Копирование корня ФС | Разрешено, но с предупреждением о размере и с оценкой свободного места. |
| Одновременные операции на один каталог | Разрешены; конфликты разрешаются через `RENAME_NOREPLACE` и очередь на каталог (один писатель на каталог). |

## 7. Метрики и приёмка

### 7.1. Бюджеты

| Сценарий | Бюджет | Источник |
|---|---|---|
| 5 000 × 4 КиБ, батч | ≤ 120 мс | `F-09`, из `F-01` (cp = 81 мс) |
| 5 000 × 4 КиБ через полный пайплайн с прогрессом | ≤ 250 мс | `F-09` |
| 1 000 × 5 МиБ | ≤ 1.5× `cp` | `F-09` |
| Отмена | ≤ 1 с до остановки | REQ-OPS-004 |
| Undo rename | ≤ 100 мс | `F-09` |
| Открытие диалога конфликта | ≤ 50 мс | `F-09` |
| Накладные расходы на файл (не-батч) | ≤ 40 мкс | `[ТРЕБУЕТ ЗАМЕРА]` |
| Память на операцию | ≤ 4 МиБ + 256 КиБ на in-flight файл | `[ТРЕБУЕТ ЗАМЕРА]` |

### 7.2. Обязательные тесты

| Тест | Что проверяет |
|---|---|
| `copy_5k_small` | бюджет из `F-09`, сравнение с `cp` на той же ФС |
| `copy_large_sparse` | размер на диске после копирования ≈ исходному, не раздут |
| `copy_hardlinks` | nlink и `(dev,ino)`-группы сохранены |
| `copy_xattr_acl` | все xattr и ACL совпадают |
| `copy_symlink` | ссылка осталась ссылкой, цель не скопирована |
| `copy_into_self` | отказ с понятной ошибкой |
| `copy_enospc` | частичный результат, temp удалён, числа верны |
| `move_cross_fs` | источник удалён только после проверки |
| `move_rename_atomic` | `RENAME_NOREPLACE` используется, гонка не теряет данные |
| `kill_mid_copy` | после `kill -9` нет файлов под финальными именами с неполным содержимым |
| `resume_after_crash` | повторный запуск доводит операцию |
| `undo_copy` | скопированное удалено, исходное на месте |
| `trash_roundtrip` | файл в корзине по спеке, восстановление возвращает путь |
| `conflict_race` | два процесса создают одно имя — один выигрывает, второй получает `EEXIST` |
| `cancel_at_10_50_90` | состояние цели корректно на каждой стадии |
| `fuzz_paths` | не-UTF-8, 255 байт, переводы строк, `..`, `/` в имени |

### 7.3. Как измерять

- `criterion` для микробенчмарков.
- `hyperfine` для сравнения с `cp`/`rsync` на сгенерированных деревьях.
- Деревья: 5 000×4 КиБ, 1 000×5 МиБ, 1×10 ГиБ, 100 000×1 КиБ, дерево
  глубины 100 с 10 файлами на уровень.
- ФС: ext4, btrfs (reflink), xfs (reflink), tmpfs, vfat, exfat, ntfs3,
  NFS-loopback, CIFS-loopback.
- Профилирование: `perf record -g`, off-CPU flame graph по
  `sched:sched_switch` (как в `F-01`), `bpftrace` для syscall-латентностей.

## 8. Открытые вопросы

1. Режим `strict` по умолчанию — нет, но нужен ли авто-`strict` для
   «важных» расширений (`.docx`, `.kdbx`)? Предложение: да, по списку.
2. Нужна ли поддержка `copy_file_range` для кросс-ФС на ядрах 5.19+?
   Может дать выигрыш, но поведение ФС различается — нужен матричный тест.
3. Стоит ли делать «пакетный» undo (одна запись на 1 000 файлов) или
   пофайловый? Пакетный дешевле, но грубее при частичном откате.
4. Кто владеет разрешением конфликтов в CLI-режиме (нет UI) — политика
   по умолчанию `Ask` невозможна; нужен явный `--conflict=`.

## 9. Ссылки

- `F-01`, `F-02`, `F-03`, `F-08` в `research/facts.md`.
- `copy_file_range(2)`: <https://man7.org/linux/man-pages/man2/copy_file_range.2.html>
- `renameat2(2)`: <https://man7.org/linux/man-pages/man2/renameat2.2.html>
- `openat2(2)`: <https://man7.org/linux/man-pages/man2/openat2.2.html>
- `io_uring`: <https://man7.org/linux/man-pages/man7/io_uring.7.html>
- Linux `fallocate(2)` / `FICLONE`: <https://man7.org/linux/man-pages/man2/fallocate.2.html>
- freedesktop Trash spec: <https://specifications.freedesktop.org/trash-spec/1.0/>
- KIO perf, 2026: <https://blogs.kde.org/2026/07/28/making-kio-copy-many-files-fast/>