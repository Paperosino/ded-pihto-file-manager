# Filename paste SDK probe

The root integrator owns compilation and runtime checks. This slice has **not**
been compiled or run by its author. Run on the application's exact SDK/runtime:

```sh
./tooling/filename-paste-policy/run-probe.sh /var/tmp/dpfm/filename-paste-probe-build --native-only
./tooling/filename-paste-policy/run-probe.sh /var/tmp/dpfm/filename-paste-probe-build
```

The default offscreen platform cannot prove PRIMARY support. Repeat in an owned
Wayland/X11 fixture session with `QT_QPA_PLATFORM=wayland`/`xcb`; clipboard writes
must stay inside that fixture. Physical middle press/release, dragging afterwards,
menu click, focus/readOnly/pending races, IME integration and translated inline
error still require the application fixture. The standalone synthetic release
checks the adapter's release branch only, not hardware delivery or pointer grabs.

Baseline primary source: Qt `qtdeclarative` tag `v6.12.0`,
`src/quick/items/qquicktextinput.cpp`, functions
`QQuickTextInputPrivate::paste`, `internalInsert`, `updateDisplayText`,
`QQuickTextInput::mousePressEvent`, `mouseReleaseEvent`:
https://code.qt.io/cgit/qt/qtdeclarative.git/tree/src/quick/items/qquicktextinput.cpp?h=v6.12.0
Installed headers and pkg-config report Qt Quick 6.12.0. Baseline assertions
separately show that native paste stores line breaks and accepts >255 ASCII bytes;
rendered text must not be mistaken for storage normalization.

## Integration contract (root-owned shared files)

* Compile `cpp/filename_paste_policy.cpp`, moc `cpp/filename_paste_policy.h` with
  the same matching Quick private include roots already used by
  `passive_tap_observer.h`; track both with Cargo rerun-if-changed.
* Link ICU `icu-i18n` (and `icu-uc`); the existing unicode crate only links uc.
* Include `filename_paste_policy.h` in `application.cpp`; register
  `qmlRegisterType<hics::FilenamePastePolicy>("Hics.Native", QT_VERSION_MAJOR,
  QT_VERSION_MINOR, "FilenamePastePolicy")` before creating QML.
* `NewFolderEditor.qml` imports unversioned `Hics.Native`; policy target is the existing
  TextField, `escaped` follows renameEscaped and `blocked` follows pending work.
  Its text-menu Paste calls `filenamePaste.paste()`; native event filter handles
  StandardKey.Paste, including Ctrl+V and Shift+Insert, plus PRIMARY release.
* New translatable NewFolderEditor text: `Paste needs complete byte escapes.
  Select the complete escape sequence or correct the byte name first.`

Qt's matching private SDK exposes C++ public `get` and `insert` methods.
Its `separate` method is C++ private and must never be called by the adapter.
Undo boundaries use public `setCursorPosition` to a neighboring scalar and back,
restoring directed selection under QSignalBlocker; an empty field uses public
`clear()` (source-confirmed to set the separator without text/history commands).
The adapter uses no custom history or clipboard mutation. No private fields,
manual ABI declarations or private-public macro are used. This is an explicit
matching-private-SDK dependency, with no direct call to its inaccessible undo separator.

## Byte contract

Spec13 caps the resulting filename at 255 **decoded bytes**, accounting for both
unselected fragments (including a retained extension). Backend validation still
owns filesystem errors; this does not discover a different filesystem NAME_MAX.
Ordinary typing and IME text are never silently truncated. Actual CRLF is one
line break; CR, LF, NEL and Unicode line/paragraph separators become spaces.
Printable escapes remain explicit: `\n` in the labelled byte editor still means
one newline byte. The ordinary editor treats backslashes literally.

Raw-mode paste first validates the complete proposed spelling. Valid byte edits
inside existing escapes work (`\xFF` with `FF` selected and `01` pasted becomes
`\x01`; a single hex nibble can also be edited). This can repair an invalid draft.
Only oversize pastes require a valid current draft, complete escape boundaries at
both selection edges, and a valid inserted prefix: safely clipping across a token
that straddles the selection is ambiguous and is explicitly refused. Invalid
proposals are refused with an inline error; they are never silently repaired or
half-inserted. The parser matches
EntryName::from_escaped_text's escape grammar. It deliberately leaves slash/NUL
and other name validity to existing backend validation. ICU UText segments the
decoded UTF-8 bytes; this reuses mature segmentation and directly yields byte
offsets for the existing raw-byte/source-token map. Qt QTextBoundaryFinder
would require a second UTF-16/scalar-to-byte mapping and explicit handling of
invalid bytes; no custom grapheme algorithm or new Cargo dependency is added.
Retained prefix and suffix are included in ICU segmentation, so a leading ZWJ
cannot be separated from an existing emoji and regional-indicator parity includes
preceding text. The standalone negative/positive cases cover both directions.
When truncation is possible, retained decoded context is at most 255 bytes and
its combination with bounded payload is at most 266 bytes (the final complete
four-byte scalar can overshoot the byte lookahead by three).
Only a bounded clipboard prefix is normalized/decoded: at most
`(remainingBudget + 8) * 10 + 2` UTF-16 units (remainingBudget is clamped to zero),
with decoding stopped after `remainingBudget + 8` bytes and a complete token.
Eight-byte lookahead covers full UTF-8 scalar context past every eligible cutoff;
there is no extra full clipboard UTF-8 copy. Qt's clipboard read itself remains
Qt-owned. A malformed escape encountered within that prefix is refused; data
beyond the retained prefix is neither inserted nor validated. Valid multi-token UTF-8 escapes and combining/ZWJ sequences
are grouped before clipping. A cutoff must also be a full source-token endpoint,
so `\xHH`, `\\`, `\n`, `\r`, `\t`, `\u{...}` cannot be split. Retained prefix
and suffix are never trimmed. A truncated nonempty insertion is selected.

The unversioned QML import permits the declared Qt >=6.9 project range; this
slice has not been runtime-tested on Qt 6.9. Private headers must always match
the actual SDK/runtime.

## Clipboard callback lifetime contract

`FilenamePastePolicy` also exposes `double inputRevision` (read/write) and
`Q_INVOKABLE void invalidateScope()`. `NewFolderEditor` exposes
`property real inputRevision: 0` and forwards it. Root must bind this editor
property to the owning FileView's `externalInputRevision`; the shared FileView
binding is intentionally outside this slice's ownership.

The editor calls invalidateScope on visibility, directoryModel, targetUri and
renameMode transitions. Native target/mode/pending/revision changes increment a
scope epoch; public text/cursor/selectedText signals increment an edit epoch.
Text/target/pending/revision ABA changes invalidate an outstanding paste even if
their final values equal the old snapshot. Every new paste request also
supersedes an older reentrant request.

Before reading clipboard text, the policy captures QPointers to itself and its
target, scope and edit epochs, input revision, text, cursor, selection and mode.
A lazy QMimeData provider can synchronously run arbitrary application callbacks.
The snapshot is therefore revalidated immediately after retrieval and before
insertion. PRIMARY's intentional deselect is followed by another check, allowing
exactly its native selectedTextChanged notification and no other input changes.
No stale retrieval can insert text or append undo history. Reentrancy that
happens during native deselection may have intentionally changed selection; it
is not rolled back over the newer owner's changes.

The standalone probe includes armed LazyMimeData::retrieveData hooks for target
and policy destruction, target ABA, pending/readOnly transitions, pending ABA,
text ABA, scope invalidation, inputRevision ABA and PRIMARY deselection scope
changes. It asserts that each lazy hook actually ran. These are deterministic
SDK callback tests, not evidence of physical clipboard delivery, platform
clipboard-manager behavior or real pointer interaction. No author-side build or
runtime checks have been run; root owns that verification in a private fixture.

The independent harmless RED-first target is `filename-paste-lazy-red`.
Commit `3bbfa4478c6372151ce01d486b8678427c28b328` contains that test and matching
SDK CMake fixes with the old policy. Its lazy readOnly callback is expected to
produce exit 1 (`FAIL ... stale paste`) before the lifetime fix; the same target
must produce exit 0 after integration. The destructive lazy cases only live in
the subsequent full probe and should follow this harmless baseline. Root must
record actual results; these expectations are not author-observed PASS/RED.

## Legal undo boundary compatibility

The initial implementation incorrectly called C++ private `separate()` and did
not compile on the actual SDK. It has been replaced with supported public
cursor methods plus the C++ public SDK `insert`. `undoBoundary` guards composition,
restores text/cursor/directed selection synchronously, checks QPointers after
every call, and dismisses QSignalBlocker if its target was destroyed. It never
writes private fields or injects access declarations. Scope/revision checks
surround the boundary and insertion. Root must verify native undo/redo, reversed
selection, empty-field cut/paste history and IME on the installed SDK.

QObject signals from the net-zero boundary excursion are blocked. **Qt sends
accessibility cursor events and input-method updates directly**, so this adapter
cannot claim those transient notifications are suppressed. The full SDK probe
records accessibility caret notifications explicitly (or SKIP if the platform
cannot deliver them). No event-loop/frame delay or text mutation is introduced.
This is a compatibility limitation for root acceptance, not a screen-reader
invisibility claim. Active IME composition refuses paste before any excursion.

The independent `filename-paste-native` CMake target builds only native_probe.cpp,
without compiling/linking policy code, so native storage baseline can be checked
even while policy compilation is under repair.

## Shift+Insert fixture precondition

The initial runtime probe invoked raw selectAll immediately after Undo. AGENTS.md
already records that Qt 6.12 can make that repeated call a no-op while selectedText
remains stale. The fixture now records those raw getters, then uses the product's
public deselect → selectAll helper and asserts the full `old` selection before
sending the actual Shift+Insert key. The exact expected pasted result is unchanged.
It also prints QKeyEvent::matches(Paste) and platform Paste key bindings, so a
platform binding failure is distinguishable from a malformed selection fixture.
Qt's v6.12.0 primary qkeysequence.cpp documentation lists Shift+Ins among X11 Paste
bindings; actual platform behavior still requires root's SDK run.

`run-probe.sh ... --native-only` now builds and executes only the independent
`filename-paste-native` target. It does not compile the policy or full probe.

## Backward-selection Undo contract

The earlier fixture incorrectly required a specific restored backward-selection
range and active edge without first proving that untouched Qt guarantees them.
The independent native-only target now records text, cursor, selectionStart,
selectionEnd, selectedText, undo and redo getters before paste and after native
paste/undo/redo. It asserts exact text restoration, and reports selection data
without promising an unsupported edge invariant.

The full policy probe runs an untouched native input first for the same fixture,
then compares policy Undo getters (including selectedText) directly against that
native result, while still requiring exact restored text. A difference remains
a failure with both snapshots, rather than being hidden by dropping selection
checks. Root owns the SDK execution and diagnosis of any parity failure.

## Actual application integration fixture

Root integration must include `smoke_filename_paste.inc` beside the existing
smoke includes inside SmokeCapture::check(), and add
`HICS_FM_SMOKE_FILENAME_PASTE` to the existing smoke startup/allowance condition.
The include owns its bounded deadline, frame barriers and QTimer wakeups. Build
tracking for the new .inc must follow the existing automatic .inc tracking.
No common application.cpp/build.rs edits are part of this slice.

Run under the existing root-owned shared lease, with an actual rebuilt app:

```sh
flock -n /var/tmp/dpfm/qa.lock python3 scripts/filename-paste-smoke.py \
  --binary /var/tmp/dpfm/ACTUAL-BUILD/hics-files \
  --output /var/tmp/dpfm/FRESH-filename-paste-application
```

Three Details-view cases cover real F2, Ctrl+V, Shift+Insert, actual text-menu
Paste, byte clipping with combining marks, retained extension, malformed raw
escape inline error, explicit raw bytes/newline/backslash, real Undo/Redo and
confirmation by Enter. Before Enter, Python independently checks the complete
no-follow byte namespace and empty journal, then releases an external .confirm
gate. Afterward it checks the exact rename, identity, unchanged unrelated/hidden/
hardlink/dangling-symlink entries and one committed rename journal transaction.
These are controlled app input tests, not physical compositor/PRIMARY coverage.
Author has not built or run the app fixture; root owns compilation and runtime.

Remaining limitation: QClipboard::text() is synchronous GUI-thread access to an
external/lazy provider and Qt's original returned QString is not size-bounded.
Bounding subsequent decoding does **not** make acquisition asynchronous, bounded
or cancellable. REQ-SEL-943/944 must not be declared fully complete on the strength
of this policy/fixture alone. A later slice can reuse existing ClipboardReader /
ClipboardBarrier transport for size/time/cancel limits without a competing
Wayland data device; that transport change is outside the current integration.
