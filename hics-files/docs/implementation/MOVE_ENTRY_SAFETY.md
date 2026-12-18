# Single-entry cross-filesystem move safety

`LocalBackend::move_entry` keeps same-filesystem atomic no-replace rename.
After EXDEV it copies a regular file with the existing verified copy engine, or
creates an empty directory, and returns `MoveKind::SourceRetained`. This is a typed
partial outcome, never a completed move. No cross-filesystem source is unlinked,
rmdir'ed, renamed, or purged by this API. A separate explicit recovery route
(`purge_source`) removes only an identity-checked retained payload after user
review; it is never automatic and never runs as part of this move API. This removes the former check→unlinkat
race: Linux unlinkat has no expected-inode argument, and an O_PATH descriptor does
not make a subsequent pathname mutation conditional.

The receipt source/target are requested locations. `captured_identity` and
`captured_kind` are pre-copy evidence only, not observations of the current source
namespace. For files the copy engine gates on this identity and performs its own
integrity checks. Empty-directory output is not a claim that the current source is
still empty. Existing open writers and namespace replacements remain possible.
Nothing in this receipt authorizes deferred deletion, including after a new stat.

Caller integration: match `Rename` as completed; match `SourceRetained` as partial,
show the retained original source and destination, refresh both locations, stop the
batch, and do not increment completed-move counters or show success. There is no
quarantine or confirmed current source path in this result. Durable operation
intent and owned supervision must be established before calling this method if a
GUI uses it; the backend does not itself own the ops journal. A full claim/review
flow must use the operation engine's retained-source protocol, not a cleanup task.

The GUI now uses `operations::move_entry` rather than calling this backend fallback
directly. A selected-identity checked Rename is executed by the journaled engine.
On EXDEV, both empty and nonempty directories enter the existing tree-retirement
path. A regular file is space-preflighted and copied by an owned, journaled CopyFile
operation with the selected identity and strict durability. Its durable copy receipt
is reported as a partial move with the source kept; the batch stops without counting
a completed move. A file's original location is a requested path, not a newly proven
source observation or a quarantine capability. No implicit deletion follows.
The existing same-filesystem `NoReplaceChecked` source check is still a precondition,
not an atomic expected-inode rename: Linux renameat2 has no such argument. A final
source substitution remains a separate namespace-consistency issue. NOREPLACE
protects the destination from overwrite, but does not prove that the moved inode
was the original selection. This section does not claim to close that race.

Integrator tests exercise a swapped selected source (no mutation), a same-filesystem
journaled rename and an actual distinct `/dev/shm` copy with unchanged source bytes
and a committed CopyFile journal record. The cross-filesystem fixture reports a
conditional skip if those distinct mounts are unavailable; it ran successfully in
the current integration environment. This is an adapter/backend check, not a GUI
pointer-driven cross-filesystem acceptance test.

REQ-OPS-041 is not complete: permanent conditional deletion and explicit safe
restore remain separate work. Returning partial after making the verified copy is
intentional functional progress, not a pre-copy unsupported refusal.

Tests added/updated: deterministic direct EXDEV-branch file/data and directory
retention, post-return replacement and open-writer integrity, cancellation before
copy, and real two-filesystem retained outcomes when distinct mounts are available.
These tests were not run by the author; root owns Cargo validation. Post-return
mutations are synthetic adversarial boundaries, not reproduction of a natural race.
