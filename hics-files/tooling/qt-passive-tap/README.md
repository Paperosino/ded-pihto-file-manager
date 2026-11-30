# PassiveTapObserver acceptance

Standalone Qt probe, compiling the **actual** `cpp/passive_tap_observer.cpp`
used by the application. No QtTest or additional runtime frameworks. Requires
Qt >= 6.9, Qt Quick Controls QML modules, and the matching private development
headers for Core, Gui, Qml, QmlModels and Quick. CMake and pkg-config must resolve
the same complete Qt version; private SDK compatibility is not promised across
Qt releases. Inherited QML revisions match the application's registration.

Each CTest case is a separate process:

- `control`: without an observer, the lower TextInput receives press/focus.
- `observer`: LEFT DragThreshold emits exactly one tap and preserves lower focus.
- `drag`: movement beyond Qt's drag distance cancels observation; the lower
  TextInput still receives its own press/focus.
- `consume`: a higher accepting MouseArea gets exactly one press and prevents
  click-through to the lower input.
- `context`: a TextField's ContextMenu attachment opens a `Popup.Item` menu on
  right click; the LEFT-only observer emits no tap.

The probe waits for an active window and frame barriers, verifies initial focus,
then dispatches QMouseEvents to its own window. A five-second deadline fails
readiness or missing frames. These are controlled Qt input checks, **not** proof
of physical Wayland input or application rename behavior. No private method
invocations, test actions or user applications are involved. A compositor must
activate the probe window and render frames; offscreen plugins may not satisfy
that contract.

Run inside an isolated compositor fixture, preserving only its display/graphics
variables. First verify the scratch parent is disk-backed (reject tmpfs/ramfs):

```sh
findmnt -T /var/tmp/dpfm -no TARGET,FSTYPE
export PROBE_RUN=/var/tmp/dpfm/passive-tap-run
mkdir -p "$PROBE_RUN/home" "$PROBE_RUN/runtime" "$PROBE_RUN/tmp" "$PROBE_RUN/config" "$PROBE_RUN/cache" "$PROBE_RUN/data"
chmod 700 "$PROBE_RUN/home" "$PROBE_RUN/runtime"
export HOME="$PROBE_RUN/home" XDG_RUNTIME_DIR="$PROBE_RUN/runtime"
export XDG_CONFIG_HOME="$PROBE_RUN/config" XDG_CACHE_HOME="$PROBE_RUN/cache" XDG_DATA_HOME="$PROBE_RUN/data"
export TMPDIR="$PROBE_RUN/tmp" DBUS_SESSION_BUS_ADDRESS=unix:path="$PROBE_RUN/no-session-bus"
# Start the fixture compositor with this private XDG_RUNTIME_DIR; set its display.
cmake -S hics-files/tooling/qt-passive-tap -B "$PROBE_RUN/build"
cmake --build "$PROBE_RUN/build" --parallel 2
ctest --test-dir "$PROBE_RUN/build" --output-on-failure
```

Point `CMAKE_PREFIX_PATH` and `PKG_CONFIG_PATH` at one SDK when necessary.
No host D-Bus session is used; the nonexistent address above prevents fallback.
Do not replace the runtime directory of an existing host compositor and expect
its relative Wayland socket to remain reachable. This is a fixture setup.

For diagnosis only, `passive_tap_probe observer --baseline` uses the original
Qt TapHandler with identical input. Qt 6.12.0 is known to block lower focus in
this overlay arrangement. The diagnostic exits nonzero when that invariant
fails; it is deliberately not registered as a CTest expected failure, since a
future Qt version may fix the behavior. The adapter is intentionally LEFT-only
here: observing AllButtons can suppress Qt's native context-menu path through
passive grabs. This probe makes no claim of universal AllButtons transparency.
