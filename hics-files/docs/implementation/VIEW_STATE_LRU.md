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

`reload_important_places().await` explicitly reloads user locations on a worker and
updates the protected set under the same store lock. It preserves preferences and
ages. There is no polling. Automatic invalidation on external XDG changes is not
wired in this slice: the snapshot lasts until explicit reload or application restart.
The application currently has no shared user-dirs watcher to reuse. A future watcher
must watch the parent directory to cover atomic replacement and call this same API.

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
