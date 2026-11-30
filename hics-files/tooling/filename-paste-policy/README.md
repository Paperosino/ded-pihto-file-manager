# Filename paste SDK probe

The root integrator owns compilation and runtime checks. This slice has **not**
been compiled or run by its author. Run on the application's exact SDK/runtime:

```sh
./tooling/filename-paste-policy/run-probe.sh /var/tmp/dpfm/filename-paste-probe-build --native-only
./tooling/filename-paste-policy/run-probe.sh /var/tmp/dpfm/filename-paste-probe-build
```

The default offscreen platform cannot prove PRIMARY support. Repeat in an owned
Wayland fixture session with `QT_QPA_PLATFORM=wayland`, testing external
Wayland and XWayland peers through its compositor; clipboard writes must stay
inside that fixture. Physical middle press/release, dragging afterwards,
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
there is no extra full clipboard UTF-8 copy. Acquisition now uses a bounded
worker prefix from Qt's exact selected offer or a trusted immutable publication. A malformed escape encountered within that prefix is refused; data
beyond the retained prefix is neither inserted nor validated. Valid multi-token UTF-8 escapes and combining/ZWJ sequences
are grouped before clipping. A cutoff must also be a full source-token endpoint,
so `\xHH`, `\\`, `\n`, `\r`, `\t`, `\u{...}` cannot be split. Retained prefix
and suffix are never trimmed. A truncated nonempty insertion is selected.

The unversioned QML import permits the declared Qt >=6.9 project range; this
slice has not been runtime-tested on Qt 6.9. Private headers must always match
the actual SDK/runtime.

## Asynchronous clipboard and lifetime contract

`FilenamePastePolicy` keeps `paste(bool primary=false)`, `inputRevision`, target,
escaped, blocked and invalidateScope. It adds read-only `busy`, `busyChanged`,
`readFailed(QString errorCode)`, and `copy()/cut()`. Fetching does not make the
field read-only: input, cursor/selection changes, scope changes and a newer paste
cancel the older request. Copy works on a read-only enabled field. Cut refuses
while blocked, busy, read-only or composing, and publishes before mutating.
Copy/Cut keys use this API; QML menu actions must call it too.

FilenameClipboardReader freezes Qt's exact mode/MIME QPointer at command
admission. A selection change cancels the request even before its Wayland sync
barrier completes; the barrier cannot replace the frozen offer with a newer
owner. The native v2 runtime function queues Clipboard or PRIMARY transfer into
an owned pipe through the device Qt already selected. Its v1 Clipboard wrapper
preserves file-clipboard callers. No foreign `data()/text()/retrieveData()` runs
on the GUI thread and workers never access a QObject.

One worker drains at most 16 KiB plus one overflow sentinel, then retains the
prefix and marks truncation rather than rejecting large text. This exceeds the
maximum filename decoder lookahead including escaped spelling. Reads have one
five-second deadline including barrier, queue and worker time. Cancellation wakes
poll using eventfd; no sleep or fixed polling tick is used. A new request waits
for the previous canceled worker instead of queuing additional workers. Workers
own their FDs and capture only plain shared state, so destruction never leaves a
callback with a destroyed QObject or blocks the GUI waiting for the producer.
UTF-8 is decoded only from the bounded prefix; malformed complete input fails.

`FilenameClipboardReader::publishText(QString,bool primary=false)` creates a
private final OwnedTextMimeData with an immutable bounded snapshot. The reader
recognizes that exact implementation and never retrieves its payload. Existing
ClipboardIntentTracker publication receipts also supply immutable snapshots.
Arbitrary concrete QMimeData and ownsClipboard()/ownsSelection() alone are not
trusted: their text conversions or lazy providers could block the GUI. Native
left-release cleanup is preserved while selection publication gains provenance.

The policy snapshots itself/target QPointers, scope/edit epochs, inputRevision,
text, cursor, selection and escaped mode. All are revalidated before mutation,
including after PRIMARY deselection and undo boundaries. Busy/error signal
handlers may themselves edit, restart or destroy the editor. Text/target/mode/
revision ABA changes invalidate old work even if final values match the snapshot.

The standalone probe uses real owned clipboard publications and waits for async
completion. Its untouched Qt baseline still proves native text storage behavior.
Controlled pending-read cases cover mutations, ABA, owner replacement, newer
paste, typing, readonly Copy, blocked Cut and object destruction. An independent
lazy provider must never run retrieval. These fixtures do not prove foreign
Wayland/PRIMARY, compositor timing, physical pointer or XWayland-peer interoperability.
The historical harmless lazy-red target detects the new busy API: old policies
still exercise retrieval/lifetime RED; the new policy must never invoke it.
Root owns every compilation/run under the shared QA lease; no PASS is asserted
by the implementation author.

Build the independent `filename-paste-stream` target to check bounded bytes,
delayed input, timeout, wakeup cancellation and closed/invalid channels without
GUI or a Rust bridge. Policy tooling links the shared barrier and intent tracker
directly with the matching Qt SDK.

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
Qt's v6.12.0 qkeysequence.cpp documents platform Paste bindings; actual
Wayland behavior still requires root's SDK run.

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

Required platform scope is **Wayland-only**: spec00 REQ-UX-023 explicitly
forbids supporting native X11; REQ-UX-025 and spec18 §4.7 require XWayland peers
through compositor interoperability. No native QPA xcb clipboard hook is needed
or planned. `clipboard-native-unavailable` on an unsupported native platform is
an explicit platform error, not a missing native-X11 feature. Offscreen is only
an owned-provider fixture; it does not establish production clipboard delivery.

HICS Wayland with the v2 runtime still requires root's isolated-compositor
positive Clipboard/PRIMARY matrix for external Wayland **and XWayland peers**.
In particular test first input after focus, owner replacement before the sync
barrier, late transfer, timeout, cancellation and window/editor destruction.
If focus has not yet delivered Qt's offer, an intervening offer change fails
safely rather than silently changing source. These platform tests remain needed
before accepting the clipboard slice or raising REQ-SEL-943/944 status.

The readonly Copy fixture records untouched native and policy text/cursor/range
before and after setReadOnly. It then establishes the actual selected range
**after** that mode transition, checks exact `ta` bytes, observes both native and
policy clipboard payloads, and pastes the trusted publication through the real
async policy. It does not assume that Qt retains a prior selection across a
read-only transition or remove the native parity requirement.

## Private compositor foreign-text component fixture

`filename-paste-native-peer` links the actual reader/policy and a real mapped
QQuickTextInput. The independent `scripts/native-clipboard-peer.cpp` remains a
stock Qt producer: `publishText` accepts at most 256 KiB UTF-8, with explicit
`mode: "clipboard" | "primary"`; existing MIME commands default to Clipboard.
It never calls the hics publication helper. `published/owns` is only local Qt
ownership, so the gate also requires successful exact text in the other process.

The root-owned QA lease must cover compilation and execution. No compilation or
native run was performed by the author. Example driver (paths supplied by root):

```sh
TMPDIR=/var/tmp/dpfm/tmp python3 scripts/native-filename-clipboard-smoke.py \
  --probe /var/tmp/dpfm/BUILD/filename-paste-native-peer \
  --peer /var/tmp/dpfm/BUILD/native-clipboard-peer \
  --module /var/tmp/dpfm/BUILD/native-input-weston-module.so \
  --weston-prefix /var/tmp/dpfm/native-clipboard-v2-deps/weston/usr \
  --qt-wayland-runtime /var/tmp/dpfm/VERIFIED-V2-RUNTIME \
  --stock-platform-plugins /usr/lib/qt6/plugins/platforms \
  --output /var/tmp/dpfm/FRESH-short-native-filename
```

The driver reuses the existing Weston15 input module's `move PID x y` and
`button 1/0` API. It waits for actual mapped frames, pointer enter and activation;
no client serial is invented. The probe pointer click lands below its editor,
so it cannot change the prepared insertion range or publish a replacement
PRIMARY selection. Processes use private HOME/XDG/socket paths and absent D-Bus
addresses. Stock peer readiness must report no v1 hics extension; receiver must
report v2. Exact Unicode line normalization, retained extension, 20,000-byte
foreign offer clipping, and single Undo are asserted for Clipboard and PRIMARY.
Per-process hashes, JSON events and terminal statuses go to result.json.

This is public `policy.paste(mode)` component transport acceptance, not real
Ctrl+V/menu/middle-button GUI reachability. It does not prove XWayland peers,
owner replacement, a stalled foreign provider, timeout or editor destruction.
Those remain separate required native acceptance cases; stock QMimeData does not
provide a safe asynchronous delayed writer and this fixture does not fake one.
The command endpoint exposes `invalidate` for future controlled cancellation.

`--mode all` is the default and still requires PRIMARY support from both Qt peers.
Weston15 kiosk without a PRIMARY global fails this full gate at readiness.
`--mode clipboard` explicitly scopes the run to Clipboard; `--mode primary`
requires PRIMARY alone. result.json records requestedMode/testedModes and every
case records its mode. A Clipboard-only PASS never proves PRIMARY.

The stock peer now also links `wayland-client` (add its pkg-config cflags/libs
when compiling the existing peer source). Both endpoints expose fixture-only
`sync`: standard `wl_display_roundtrip` on the display obtained from public
`QNativeInterface::QWaylandApplication`. After a fresh frame and after hiding the
other client, the driver requires that sync acknowledgement before module input.
This blocking operation belongs only to fixture control, never clipboard
acquisition or production. The driver's bounded event wait and owned process
cleanup bound a stalled sync. `inputCommands` preserves raw module replies.

### Native checkpoint, 2026-11-30

`/var/tmp/dpfm/nf-v2-clipboard-prepared-focus/result.json` passes foreign stock-Qt
Clipboard UTF-8/newline normalization and a 20,000-character offer, exact filename
byte cap and one Undo. The producer has no HICS receive extension; the consumer
loads the verified private v2 runtime. This proves component Clipboard transport,
not native application GUI reachability, PRIMARY, delayed writer/timeout or XWayland.

The Weston fixture's `frame` command waits for actual pixman repaint: client paint
and wl_display.sync precede global scene-list rebuilding. Native field preparation
occurs after consumer focus, with deselect before reselect and explicit admission
range checks. Earlier setup lost selection after focus/Undo and is retained as
failed evidence, not treated as a policy data-corruption reproduction.

### Stopped foreign owner matrix

Add `--adversarial` to `scripts/native-filename-clipboard-smoke.py` with the
private no-Xwayland labwc backend and `--mode all`. The root-owned gate confirms
SIGSTOP of its stock-Qt producer via SIGCHLD/waitpid, then observes the consumer
while busy. Cases cover resume, the real reader deadline, scope invalidation and
replacement by a local immutable owner without refocusing. Failed/cancelled reads
retain literal text/cursor/selection/Undo; distinct local and renewed foreign
publications recover with exact text and Undo. Cleanup resumes owned stopped
children before termination. No sleep or RAM fixture is used.

`/var/tmp/dpfm/evidence-native-anchor-20261130/native-delayed-first/result.json`: 12 cases pass (four existing
positive cases plus eight pending-read cases across Clipboard/PRIMARY). This
proves pending foreign acquisition and consumer command responsiveness. Admission
and observe do not establish that the stream had already reached receiveOffer.
It does not prove actual-app gestures, IME/AT, foreign-to-foreign replacement, or
XWayland peers. The native fixture publishText command is control only, not GUI.
