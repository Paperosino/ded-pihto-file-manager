#!/usr/bin/env python3
"""Exercise the actual split-session QML write gate in Qt, with recording models."""
import argparse
import os
from pathlib import Path
import re
import subprocess as sp
import tempfile

ROOT = Path(__file__).resolve().parents[1]
parser = argparse.ArgumentParser()
parser.add_argument("--source", type=Path, default=ROOT / "qml/Hics/Files/HicsFileManager.qml")
a = parser.parse_args()
source = a.source.read_text()
qml = Path(os.environ.get("QT_BIN_DIR", "/usr/lib/qt6/bin")) / "qml"
scratch = Path(os.environ.get("TMPDIR", "/var/tmp/dpfm/tmp")).resolve(strict=True)
if not qml.is_file() or not scratch.is_dir() or any(p in scratch.parents or p == scratch for p in (Path("/tmp"), Path("/dev/shm"))):
    parser.error("Qt qml and private disk-backed TMPDIR required")
mount = sp.check_output(["findmnt", "-n", "-o", "FSTYPE", "-T", scratch], text=True).split()
if not mount or any(kind in ("tmpfs", "ramfs") for kind in mount):
    parser.error("disk-backed TMPDIR required")

save = re.search(r"^    function saveSplit\(\) \{\n.*?^    \}", source, re.M | re.S)
view = re.search(r"id: secondaryView\n.*?paneActive: window.secondaryActive", source, re.S)
connection = re.search(r"target: secondaryView.activeDirectoryModel\n\s*property string cursorIdentity:.*?function onSortAboutToApply", source, re.S)
if not (save and view and connection):
    raise ValueError('Missing QML contract: save and view and connection')
handlers = "\n".join(line.strip() for line in view.group().splitlines() if re.match(r"\s*onActive(Location|DirectoryModel)Changed:", line))
busy = re.search(r"function onBusyChanged\(\) \{[^\n]*\}", connection.group())

fixture = r'''import QtQuick
QtObject {
    id: window
    property bool splitOpen: true
    property bool restoringSplit: false
    property string remembered: "file:///old"
    property var writes: []
    property QtObject folder: QtObject {
        function rememberSplit(uri) { window.remembered = uri; window.writes = window.writes.concat([uri]) }
    }
    component RecordingModel: QtObject {
        property bool busy: false
        property string error: ""
        property string location: ""
        function canonicalLocation(uri) { return uri }
    }
    property RecordingModel first: RecordingModel { location: "file:///old" }
    property RecordingModel column: RecordingModel { busy: true }
    property QtObject secondaryComponent: QtObject {
        id: secondaryView
        property string activeLocation: "file:///old"
        property var activeDirectoryModel: window.first
        VIEW_HANDLERS
    }
    property QtObject secondaryLoader: QtObject {
        property QtObject item: QtObject { property var fileView: secondaryView }
    }
    property Connections listener: Connections {
        target: secondaryView.activeDirectoryModel
        BUSY_HANDLER
    }
    SAVE_METHOD
    function navigate(model, uri) {
        // Native listing publishes busy=true before the new location and clears error.
        model.busy = true
        model.location = uri
        model.error = ""
        secondaryView.activeLocation = uri
    }
    function expect(uri, label) {
        if (remembered !== uri) throw Error(label + ": expected " + uri + ", got " + remembered)
    }
    property int step: 0
    property Timer runner: Timer {
        interval: 15; repeat: true; running: true
        onTriggered: {
            try {
                switch (window.step++) {
                case 0: window.navigate(first, "file:///missing"); break
                case 1:
                    window.expect("file:///old", "pending listing cannot replace last good split");
                    first.error = "not found"; first.busy = false; break
                case 2:
                    window.expect("file:///old", "failed listing cannot replace last good split");
                    window.navigate(first, "file:///good"); break
                case 3:
                    window.expect("file:///old", "successful listing still pending"); first.busy = false; break
                case 4:
                    window.expect("file:///good", "successful listing saved after completion");
                    secondaryView.activeDirectoryModel = column;
                    secondaryView.activeLocation = "file:///column"; break
                case 5:
                    window.expect("file:///good", "pending column cannot replace last good split");
                    column.location = "file:///column"; column.busy = false; break
                case 6:
                    window.expect("file:///column", "completed active column saved");
                    column.busy = true; column.location = "file:///stale";
                    secondaryView.activeLocation = "file:///stale";
                    secondaryView.activeDirectoryModel = first;
                    secondaryView.activeLocation = "file:///good";
                    column.busy = false; break
                case 7:
                    window.expect("file:///good", "late inactive column cannot restore stale scope");
                    window.navigate(first, "file:///late"); break
                case 8:
                    window.splitOpen = false; window.saveSplit(); first.busy = false; break
                case 9:
                    window.expect("", "closed split cannot be reopened by late completion");
                    window.splitOpen = true; window.restoringSplit = true; window.saveSplit(); break
                case 10:
                    window.expect("", "restoring split must not publish incomplete state");
                    window.restoringSplit = false; window.saveSplit(); break
                case 11:
                    window.expect("file:///late", "completed restore published");
                    if (writes.includes("file:///missing") || writes.includes("file:///stale"))
                        throw Error("unsafe transient write observed: " + JSON.stringify(writes));
                    console.log("PASS split-session successful, failed, pending, columns, late and close transitions");
                    Qt.exit(0); break
                }
            } catch (error) {
                console.error("FAIL split-session", error.toString()); Qt.exit(1)
            }
        }
    }
}
'''.replace("SAVE_METHOD", save.group()).replace("VIEW_HANDLERS", handlers).replace("BUSY_HANDLER", busy.group() if busy else "")

with tempfile.TemporaryDirectory(prefix="split-session-", dir=scratch) as directory:
    path = Path(directory) / "SplitSession.qml"
    path.write_text(fixture)
    env = dict(os.environ, QT_FORCE_STDERR_LOGGING="1", XDG_RUNTIME_DIR=directory, QT_QPA_PLATFORM="offscreen", QT_QUICK_BACKEND="software")
    result = sp.run([qml, path], env=env, capture_output=True, text=True, timeout=30)
    print(result.stdout + result.stderr, end="")
    if result.returncode or "PASS split-session" not in result.stderr:
        raise SystemExit(result.returncode or 1)
