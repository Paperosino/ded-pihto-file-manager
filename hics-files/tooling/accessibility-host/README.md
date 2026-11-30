# Native cursor/scroll synchronization check

`probe.qml` loads the production AccessibilityHost and exercises real Qt ListView
notifications, model insert/remove, imperative host/native writes, viewport replacement,
null and reattachment. It is a component check, not a mouse/keyboard acceptance test.

Run Qt 6 `qml` against this file under the project's exclusive QA lease, with private
disk-backed HOME/XDG directories, offscreen/software rendering and TMPDIR below
`/var/tmp/dpfm`. Set `QT_FORCE_STDERR_LOGGING=1` and
`QT_LOGGING_RULES='*.debug=false;qml.debug=true'` to retain its result marker.
Require process exit 0 and `ACCESSIBILITY_HOST_PROBE PASS`.

For a differential baseline, freeze old/new host bytes into two private fixture
directories, put identical probe bytes in both, and change only the common default
resolved host URL to `AccessibilityHost.qml`. Pass no extra `.qml` command-line
argument: the installed Qt 6.12 qml launcher attempts to load even a `--host=…qml`
argument as an additional file. That produces exit 1 despite a passing component;
this is an invalid invocation, not a regression result. The optional `--host=`
argument in QML remains usable by a dedicated QQmlEngine runner.

Root evidence for this change is archived below
`/var/tmp/dpfm/evidence-entry-paste-places-20261130/artifacts/accessibility-host-native-acceptance/`.
`baseline-final.log`: exit 1, native cursor/scroll mismatch after host writes.
`green-final.log`: exit 0, all component checks passed. Intermediate explicit/debug
invocations with an extra-file load error are not acceptance evidence.

The fixture also tests a pending remove/insert at cursor row zero. Default execution
calls the public host/viewport `forceLayout()` before publishing the checked row.
`-- --skip-publication-layout` omits only that barrier: the unchanged assertion must
fail because native layout replaces the already-written cursor. Unlike a `.qml` URL
argument, this flag is accepted by the installed launcher. Root observed default
exit 0 and this negative control exit 1 (`publication-green.log`/`publication-red.log`).
This matches the [public ListView forceLayout contract](https://doc.qt.io/qt-6/qml-qtquick-listview.html#forceLayout-method).
