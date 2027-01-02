# Per-folder state: bounded LRU and protected places

Implements the policy of REQ-VIEW-004 without changing its 5000-entry limit.
Runtime acceptance is owned by the root orchestrator; adding these tests is not a
claim that the complete views specification is accepted.

## Protected set

Protection is exact canonical URI equality, never a Home prefix. The finite set
contains Home and Desktop/Documents/Downloads/Music/Pictures/Videos/Public/Templates.
The eight user locations come from `user-dirs.dirs` under the absolute XDG config
home (or `$HOME/.config`), including configured paths outside Home. Standard child
names are defaults when a key is absent. A location explicitly set to `$HOME`
deduplicates with Home; it does not pin every Home descendant. No existence check,
symlink resolution or stat is performed. URI keys preserve raw Linux path bytes;
a trailing slash does not create another folder record.

The configuration decoder accepts quoted absolute paths and a leading `$HOME`.
It handles double-quote/backslash/dollar escapes without invoking a shell. Other
variables, substitutions and malformed/relative paths are not evaluated and do not
replace the safe default. At most nine keys are admitted. The core rejects policy
sets larger than nine or larger than its configured capacity. Production capacity
is 5000, including protected entries. Changing policy unpins former locations and
pins new ones without changing stored state or LRU ages.

## I/O and lifetime

`view_store::initialize().await` reads configuration on a blocking worker **before
QML construction**. `store()`, `folder_key()` and `is_important_uri()` are memory-only.
The app startup wrapper must report initialization errors and continue using memory
defaults; it must not propagate the error as a fatal startup failure. After a read
error the initialization marker remains unset and asynchronous saves are blocked:
invalid, unreadable or oversized source files are preserved, not silently replaced.
Repair the file and restart (or retry initialization before preferences are edited).
The reader limits `user-dirs.dirs` to 64 KiB and `views.json` to 64 MiB.

The session supervisor uses `ImportantPlacesWatch::shutdown_checked`. A lost
worker propagates its join error even if the outer observer task completed normally.
Closing the stop channel is only a wakeup. The session still checks the join result
within the shared deadline. Existing callers of `shutdown()` keep their unit return
type and receive a diagnostic on worker failure. Interrupting either wait drops the
guard and aborts the pending task.

`start_important_places_watch().await` installs one application-owned Linux inotify
observer after initialization and before Qt construction. Its guard is cancelled and
joined at shutdown. The raw absolute HOME/config location is snapshotted at startup;
changing the process environment is not a live configuration API. There is no polling,
helper process, disk I/O in Qt, or page/model refresh. Only the store protection set
changes, preserving view fields, overrides and LRU ages.

The observer watches each existing ancestor, filtering for the next component of the
config path. This covers a missing config parent, atomic file/parent replacement,
delete and recreation. Registration proceeds root-first before reading; queued events
invalidate that read before publication. One serial blocking worker and a dirty bit
coalesce bursts; an older read cannot overtake a newer one. Each watch path is bounded
to 4096 raw bytes/128 components and each event drain to 1 MiB. Inotify overflow forces
re-registration and reread. The syscall boundary is isolated under `src/sys`.

A missing user-dirs file restores standard defaults. Existing parser semantics for
invalid individual values remain unchanged. Oversized/unreadable files retain the
last known protection set and are reported to stderr; later filesystem events retry.
Inotify registration/read failure reports that observation stopped, preserving the
last policy until restart; there is deliberately no polling fallback. Corrupt view
preferences remain untouched and saves remain initialization-gated. Cancellation
prevents subsequent publication and shutdown awaits already-started owned work;
no QObject is captured. A kernel-stalled filesystem operation cannot be promised a
hard completion deadline, so the application supplies its finite shutdown budget.

## LRU and migration

Every stored record now carries `used`. User resolve/remember calls advance a
monotonic rank. Export for persistence is read-only and takes states, override bits
and global settings under one lock. It does not call `resolve()` and does not turn
lexical serialization order into recency. At counter exhaustion, ranks are rebased
in deterministic age/path order before the next touch.

Loading applies the protected policy before importing any entries. Import preserves
saved ages and explicit override bits. A canonical URI record wins over an equivalent
legacy UTF-8 path record, regardless of age/JSON ordering. Raw `%FF` and the UTF-8
replacement character stay distinct. Legacy records without `used` receive age zero;
their original recency cannot be recovered, so canonical path order breaks ties.
Overflow evicts nonprotected least-recently-used records until the total fits 5000.
Migration is written only on the next accepted debounced atomic save; it does not
rewrite a broken source during startup.

## Added verification

Core tests cover 6000 Home descendants with protected external Documents, hard
capacity, read-only export/restart recency, protection before import, changed XDG
policy and counter exhaustion. Adapter tests cover raw-byte Home/user directories,
external/disabled locations, rejected command substitution, canonical URI priority,
exact persisted ages/legacy zero age, corruption preservation and bounded reads.
The root orchestrator runs Cargo and GUI checks; this implementation agent did not.

Live-observer tests use actual inotify events and bounded watch-channel/event barriers,
without synchronization sleeps: external XDG locations, initially absent parents,
atomic replace, file/parent delete/recreate, preserved state/ages, shutdown, overflow,
raw names, oversized reads and corrupt preference bytes.

Integrator verification, 2026-11-28: these tests are included in the 619-pass
workspace run and strict Clippy run. The application starts the watcher after
initializing view preferences, retains its lifetime guard and shuts it down within
the combined bounded shutdown budget. Normal and narrow GUI processes exited
successfully with this startup/shutdown wiring. This is not a measurement of event
latency on network or unusually deep filesystems.

## Normal-exit flush (2026-11-29)

The application stops QML producers, shuts down the important-places watcher and
**drains data operations first**, then awaits `flush_view_state` with the remaining
part of the existing two-second shutdown budget. Preferences never receive a new
budget at the expense of operation draining. A failed flush is an exit error,
not a claim of a successful save or an in-window notification after the UI closes.

Debounce and final flush share a write lock. The blocking worker owns the lock,
so cancellation/timeout of its async waiter does not permit an overlapping writer.
The final generation supersedes sleeping debounce requests. Failed initialization
still prevents publication; no final write repairs a corrupt source silently.
Publication uses a random exclusive NamedTempFile beside the destination rather
than predictable `views.tmp.<pid>` that could follow an existing symlink.

Root acceptance: `scripts/view-state-smoke.py`, private disk fixture, actual header
drag from90 to137 and immediate normal Qt quit (0ms observed after input). Python
reads `views.json` independently; a new process restores137 in the actual header.
A corrupt source remains byte-identical after the same edit/exit. Evidence:
`/var/tmp/dpfm/view-flush2/result.json` and its four phase logs. This proves the
column-width path at normal exit, not every stored field, a deadline on a blocked
filesystem, SIGKILL recovery, power-loss durability, multi-process merging or parent
fsync. The timeout cannot cancel a blocking filesystem syscall already in flight.

## Document integrity follow-up (2026-11-29)

The worker validates the whole document before enabling publication: object root,
supported version1 (missing version remains legacy), object global/views/records,
canonicalizable local folder keys and exact types/ranges of every present known
field. Sparse legacy fields retain defaults. Core storage ranges remain intact;
GUI zoom/drag limits are not imposed on persistence. Unknown override bits are
explicitly incompatible, rather than silently masked and lost.

Known fields are decoded from direct raw object members, not substring matches
inside nested unknown objects. Unknown values remain opaque RawValue JSON: large
integers, decimal spellings and private-looking object keys are not coerced. The writer re-reads and validates the current source,
merges unknown root/global/per-folder JSON values with the live store snapshot,
checks the encoded64MiB limit, then publishes atomically. Evicted records are not
kept in a shadow map or resurrected. Canonical spelling wins known state over legacy
aliases; disjoint unknown alias fields merge, conflicting unknown values reject the
document rather than silently choose one. Unsupported or invalid source stays
byte-identical; saves remain disabled after failed initialization. Missing version
migrates to version1 on a successful write. This is not full backup/migration/repair
UX; errors currently reach startup/exit diagnostics rather than a dedicated page.

`scripts/view-state-smoke.py` now checks wrong schema, mixed record types,
unsupported version, wrong known field type, nested-field shadowing and unknown
value preservation after a real width edit137→184 plus independent new-process
readback. `view-integrity-before.log` fails at wrong-schema acceptance on old code;
`view-integrity-after1/result.json` passes on the schema-fixed build before the
separate filter-retention integration. Final-source evidence belongs in status.
No interprocess lock or external-editor compare-and-swap is claimed by this merge.


Precision follow-up: the initial Value-based merge rounded an unknown2^100+1.
`view-integrity-precision-before.log` reproduces loss after an ordinary edit. The
final design uses serde_json/raw_value and a standard serde map visitor for schema
objects. Duplicate direct keys fail closed; unknown nested objects remain opaque,
including repeated names. Alias extras merge only if disjoint or raw-byte-identical;
even whitespace differences are conservatively incompatible. No equivalence is
decided by lossy numeric conversion. A disk test preserves huge integers, a long
decimal,1e9999 and private-looking Number/RawValue object keys exactly across edit.
Enabling raw_value also affects Value decoding elsewhere; the source snapshot codec
uses raw typed fields to retain its strict accepted wire shape. The owner-private
report renderer still uses its existing Value + format/size/ownership validation;
review found no new privilege bypass, not universal JSON-format equivalence.

## Сохранение при завершении приложения

Двухсекундная отложенная запись и завершение приложения используют один
номер изменения. Под блокировкой хранится последняя успешно опубликованная
версия. Если фоновая запись уже выполняется, завершение ждёт её результата.
Успех исключает повторную запись той же версии. После ошибки новую попытку
можно выполнить для той же версии. Устаревший запрос пропускается.

Тест `shutdown_joins_a_published_generation_and_retries_only_failures`
проверяет конкурирующие запросы, пропуск устаревшего поколения, отказ
в доступе и успешную повторную попытку. Он моделирует результат записи.

Бюджет выхода всего приложения остаётся равным двум секундам. В стрессовом
запуске с одновременной сборкой и несколькими графическими процессами
встречался тайм-аут даже для первой версии. Устранение повторной записи
не гарантирует, что первая завершится до дедлайна. Синхронизация файла
перед атомарной заменой сохранена. Диагностика сообщает номер версии
и бюджет, с которым началось сохранение.
