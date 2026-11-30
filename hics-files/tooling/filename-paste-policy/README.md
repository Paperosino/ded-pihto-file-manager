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

Qt's matching private `get`, `insert`, `separate` methods reproduce its paste
transaction without custom history or clipboard mutation. No private fields,
manual ABI declarations or private-public macro are used. This is an explicit
matching-private-SDK dependency, including Qt's inline undo separator.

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
its combination with bounded payload is at most 521 bytes (the final complete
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
