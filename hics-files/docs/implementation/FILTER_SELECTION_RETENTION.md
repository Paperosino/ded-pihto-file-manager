# Retained selection under a directory filter

Spec13 §4.4 retains hidden-by-filter items while selectedCount reports visible items.
The current FolderModel now retains existing EntryIds on filter/hidden changes;
refresh reconciles against all confirmed entries, not only the visible projection.
It reapplies the active filter after refresh. Rebuilt C++ rows receive their actual
SelectedRole values, independently of whether the Rust selected identity set changed.

Operation snapshots keep the established visible-only contract. Move, trash,
permanent delete and rename explicitly intersect with the published row map;
selectedSourcesJson remains visible-only. Retained hidden items do not silently
become targets. SelectAll/Invert semantics are unchanged. This is a connected
FolderModel fix, not the final shared Rust owner across Tree/Columns/tab contexts.
View handoff still serializes the visible subset, so full SEL028 remains partial.

Root acceptance uses actual row pointer selection A+B, Ctrl+K and typed filter B,
visible count1 + immutable snapshot onlyB, actual Rename/cancel for B, Escape to
clear and restore both selected delegates, then fixture deletion of hidden A and F5.
The filter must remain active through refresh; clearing again shows only surviving B
selected. A helper unit test checks retained IDs and confirmed-removal reconciliation;
the GUI observes public counts/snapshots/delegates, not private orphan-ID storage.

Trials are not silently counted as passes:
- filter-retention-before.log failed at the remaining B delegate's SelectedRole.
- filter-retention-after/diagnostic stalled because root initially forgot the shared
  .private fixture. totalCount correctly changed4→3 after deleting A, not3→2.
  F5 and refreshApplied had actually completed. Oracle now derives the initial total
  independently from the full owned filesystem namespace, including hidden entries.
- filter-retention-ru initially failed an aggregate delegate assertion despite correct
  Rust count2. The probe now resolves the live ListView.itemAtIndex rather than DFS
  across possibly pooled delegates; final evidence must establish whether this was
  fixture lookup or a real cache/role defect. No product role assertion is removed.

Final source-specific results and remaining boundaries belong in IMPLEMENTATION_STATUS.

Final live-row probe passes ru640/reduced (filter-retention-live-ru.log). The first
aggregate ru failure did not log which operand failed, so it cannot establish that
pool reuse alone caused it. Looking up the current itemAtIndex and waiting for its
appearance repairs the oracle contract; the selected-role assertion remains strict.
The final en/ru evidence proves these current live delegates, not all reuse races.
