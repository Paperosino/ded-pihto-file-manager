[Текущая политика и проверки](THUMBNAIL_PREFERENCES_ACCEPTANCE.md)

# Изолированный слой XDG thumbnail cache

Срез 28.11.2026: `hics-fm-core/src/thumbnails.rs` и `thumbnail_io.rs`.
Начальный срез был библиотечным API. Runtime-интеграция `inspectThumbnail`
описана ниже; её наличие не закрывает всю главу 10, LRU/SQLite, настройки или SLA.

Все компоненты пути открываются последовательно относительно дескриптора с
`O_DIRECTORY|O_NOFOLLOW`; `..` отклоняется. После открытия родитель закреплён:
подмена пути не перенаправляет операцию в новый каталог. База и class/fail/app
каталоги проверяются по UID, при создании/записи получают 0700. Существующие
предки вне выбранной базы не chmod'ятся. Пути, содержащие симлинк даже в предке,
не поддерживаются; это явное ограничение, без небезопасного fallback.

Лист открывается `O_NOFOLLOW|O_NONBLOCK`, проверяется как regular file текущего
UID без group/world write. До и после ограниченного чтения сравниваются
inode/dev/size/mode/nlink/mtime/ctime. Размер PNG ограничен 8 MiB, одного fail —
64 KiB, обход fail — 1024 application entries и суммарно 8 MiB. Превышение
возвращает явную ошибку, а не притворяется отсутствием fail-записи. FIFO не ждёт
писателя; application symlink не обходится. Чтение отсутствующего кэша не создаёт
каталоги. Это синхронный API: будущий UI-потребитель обязан вызывать его в worker.

Временное имя использует kernel getrandom; файл создаётся EXCL/NOFOLLOW с 0600,
данные и файл синхронизируются, затем `renameat2(RENAME_NOREPLACE)` и fsync
каталога. Коллизия не вызывает truncate/replace. `store` различает Stored,
AlreadyExists и NoSpace; `write`/`record_failure` возвращают ошибку AlreadyExists.
Устаревший существующий PNG также не заменяется. До rename проверяется identity
временного inode, но stat→rename не является атомарной защитой от злонамеренного
процесса того же UID. Такую гарантию этот API не даёт. Ошибка fsync каталога после
rename также не доказывает отсутствие уже опубликованной записи.

PNG проходит ограниченный структурный разбор: границы chunk, CRC, IHDR,
допустимые dimensions/bit-depth/color, IDAT и завершающий IEND, порядок IDAT,
критические chunks, UTF-8 и уникальные tEXt keys, максимум 128 text fields.
URI/MTime/Size обязательны; числа имеют канонический неотрицательный десятичный
формат. Read/write проверяют размер относительно класса. Fail encoder пишет
настоящий прозрачный RGBA PNG 1×1 с IDAT и CRC. Разбор не декодирует raster и не
доказывает корректность compressed IDAT: это задача существующего sandbox helper.
API не знает dimensions исходника; запрет апскейла пока остаётся политикой
вызывающего кода и требует проверки будущего runtime-конвейера.

TTL удаляет только запись в fail/hics-fm, success clear также ограничен этим
namespace. unlinkat не следует симлинку; чужие application entries не удаляются.
Условного atomic unlink «только ранее прочитанный inode» нет: процесс того же UID
может заменить entry перед unlink. Это ограничение явно сохраняется.

Добавлены детерминированные adversarial проверки закреплённого родителя,
leaf swap с барьером, замены temp перед publish, двух одновременно готовых
NOREPLACE publishers, FIFO, symlink, неизменности victim bytes, лимитов fail,
CRC/UTF-8/дубликатов/усечённого PNG и class dimensions. Это синтетические
воспроизведения границ API, не доказательство естественного бага пользователя.
Основной агент выполнил проверку этого среза: core Clippy — PASS без отключения
правил (`/tmp/hics-cache-core-clippy.log`); core — 258 tests и 4 doc-tests PASS
(`/tmp/hics-cache-core-tests.log`). Это проверка библиотечного API и перечисленных
синтетических сценариев; она не является приёмкой GUI/runtime cache, растрового
декодирования кэша или всей главы 10. Недоступные внешние fixtures/full-filesystem
сценарии сохраняют имеющуюся явную skip-отчётность; PASS счётчик harness сам по себе
не доказывает выполнение таких сценариев. Cargo.lock обновляет основной агент.

## Runtime integration (28.11.2026, verification pending)

`PreviewModel.inspectThumbnail()` now calls the disk-cache worker. The worker pins
an O_NOFOLLOW regular source fd, records device/inode/size and mtime/ctime including
nanoseconds, and checks both that fd and the current pathname before storing and
returning pixels. Model generation/cancellation still rejects a late UI reply.
The canonical raw-byte-preserving URI remains the MD5 key; source identity is PNG
metadata, never an alternate filename. Zero nanoseconds in either source timestamp
conservatively disables disk reuse/storage: this does not claim reliable same-stamp
edit detection on every coarse-clock filesystem. Unchanged full stat identity also
cannot prove that a malicious same-UID writer did not change and restore contents.

Disk hits are **untrusted bytes**, not image paths. After core's descriptor-relative
bounded read they are copied into a sealed memfd and raster-decoded by the existing
sandbox helper. The helper returns a fresh RGBA PNG with a known sRGB colour space
and no source textual metadata. Existing valid source colour spaces are converted
to sRGB before pixel copying; untagged/invalid spaces use the existing sRGB fallback.
Only that output becomes a data URI. A structurally valid but undecodable cached
PNG is a miss and is regenerated from the pinned source within the same deadline.
Thus a disk hit still launches one helper, with zero source generations; no 2 ms
SLA or zero-helper disk-hit claim follows from this design.

The helper's separate `--thumbnail-source` mode adds bounded `D:width:height` source
size data before its PNG payload. The older `--thumbnail` protocol remains available
for cache decoding. Runtime validates class 256 and no-upscale dimensions before
annotation/storage. The trusted annotation routine validates PNG structure/CRCs,
removes prior text chunks, and records standard source metadata plus the stronger
Hics source identity/dimensions. It does not raster-decode data in the host process.
Shared entries without the stronger identity are conservatively regenerated.

`$XDG_CACHE_HOME` (fallback `$HOME/.cache`) is fixed on first runtime use. Shared
`thumbnails/large` publication uses NOREPLACE and bounded admission, never shared
entry deletion. Stale shared entries remain untouched. The application-private
`hics-fm/thumbs` fallback keeps the same URI-MD5 filenames and can
refresh its own stale entries. A nonblocking descriptor lock serializes admission
across cooperating processes. Busy in another process falls back to decoding.
Within the application a worker mutex serializes only cache access and publication.
Both locks are released before waiting for a sandbox decoder. This prevents a second
thumbnail worker from silently skipping a refresh while a sibling updates SQLite.
Pinned owner-0700 directories admit up to 1024 success/failure files together.
The default private raster budget is 512 MiB. Set `thumbs.cache_limit_mib`
in version 1 TOML (64 through 8192) or use the quoted fully qualified
`"org.hics.files.thumbs.cache_limit_mib"` spelling. Duplicate settings are invalid.
Scans charge allocated 512-byte sectors. Admission estimates incoming PNG length
before publication, so allocation rounding is visible on the next scan.
SQLite index and ownership markers are outside the raster budget.
The advisory index stores only hashed names and nanosecond recency, WAL/NORMAL.
Pending recency participates immediately in eviction, flushing on 256 distinct
names or the next access after five seconds. The final short batch can be lost on exit.
Without an index the worker uses modification time. A corrupt standalone index
is rebuilt under private admission. With ambiguous sidecars the worker leaves
the database alone. Old cache directories are left untouched.
On projected overflow, the worker chooses oldest managed entries in groups
of at most 512, targeting 90% of both limits including the incoming raster.
The pinned admission lock carries a nanosecond xattr across processes. Within
30 seconds of the previous sweep, or when xattrs are unavailable, an overflowing
write is skipped and the in-memory result remains usable. A backward clock jump
allows a new pass. Recency keys alone never authorize deletion. The advisory
index is bounded independently and can contain stale hashes until compaction.
Shared export independently stops admitting entries at its scan,
entry, or byte limit; other applications' shared writes are outside this budget.
Failures persist only for unsupported/decode failure, use full source identity and
a configurable lifetime (30 days by default), and share the private budget. Cancellation, timeouts and cache I/O
errors do not become persistent failure records. Read-only/full/unavailable cache
continues with in-memory source generation. Private unlink retains the documented
same-UID entry-substitution limitation; it never follows a symlink to write a target.

Added acceptance tests cover helper generation versus cache decode counts, persisted
raster equality, a CRC-valid hostile IDAT, same-size/exact-mtime source editing,
pathname replacement, cancellation, sealed input, annotation, admission, refresh,
eviction and failure TTL. Their presence is not a recorded successful execution;
the root agent performs Cargo and GUI verification and records actual results.

Integrator verification, 2026-11-28: the integrated workspace completed 619 libtest
passes (nested child output excluded), and strict workspace Clippy passed. These
counts describe the whole workspace, not 619 cache-specific checks. Real Gallery
offscreen probes at normal and 640×480 Russian/reduced-motion sizes passed the
red→blue→green source-edit/pixel checks for both main preview and thumbnails.
The cache/helper tests include persisted reuse and hostile compressed data rejection;
the Gallery checks prove the UI path, not cache-hit latency or native GPU performance.

## Обновление видимой миниатюры и AVIF

При явном обновлении той же строки модель сохраняет показанную текстуру
и её резерв памяти до публикации замены. Новый кадр имеет отдельный
резерв. Отказ квоты сохраняет прежний кадр, а смена объекта, отмена
или ответ устаревшего поколения не могут опубликовать его заново.
Лента галереи откладывает запрос до допуска делегата и готовности
основного просмотра.

Для закрытого L2 WebP остаётся потоковым. Мультиплексор AVIF в FFmpeg
перематывает выход для записи заголовка. При выборе AVIF stdout указывает
на временный файл без постоянного имени, протокол FFmpeg — fd:.
Команда /usr/bin/prlimit из util-linux устанавливает RLIMIT_FSIZE
512 КиБ до запуска кодировщика. После успешного завершения читаем
с начала не более лимита плюс один байт и отвергаем переполнение.
Общий срок, проверка записи всего входа и отмена группы процессов
сохраняются. Требуются FFmpeg с fd: и кодировщиком AV1 и prlimit.
Если кодирование не удалось, запись L2 пропускается. Общий PNG-кэш
не переводится на AVIF.

Воспроизведение из hics-files под общей блокировкой проверок

    cargo test --locked --offline -p hics-fm-qt --lib preview:: -- --test-threads=1

Проверки l2_codec_selection_produces_real_avif_containers и
seekable_output_rewinds_and_rejects_overflow охватывают оба режима
кодирования, сигнатуру контейнера и границу размера. До исправления
первый тест завершался с AVIF encoder returned no bytes, lossless=true.
Проверка контейнера сама по себе не доказывает попиксельное совпадение.
