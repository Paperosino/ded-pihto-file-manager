#!/usr/bin/env python3
"""Check actual internal QML reference declarations with real Qt type/lifetime behavior."""
import argparse
import os
from pathlib import Path
import re
import subprocess as sp
import tempfile

ROOT = Path(__file__).resolve().parents[1]
parser = argparse.ArgumentParser()
parser.add_argument("--source", type=Path, default=ROOT / "qml/Hics/Files")
a = parser.parse_args()
manager = (a.source / "HicsFileManager.qml").read_text()
columns = (a.source / "ColumnsView.qml").read_text()
view = (a.source / "FileView.qml").read_text()
runner = Path(os.environ.get("QT_BIN_DIR", "/usr/lib/qt6/bin")) / "qmltestrunner"
scratch = Path(os.environ.get("TMPDIR", "/var/tmp/dpfm/tmp")).resolve(strict=True)
if not runner.is_file() or not scratch.is_dir() or any(p in scratch.parents or p == scratch for p in (Path("/tmp"), Path("/dev/shm"))):
    parser.error("Qt qmltestrunner and private disk-backed TMPDIR required")
mount = sp.check_output(["findmnt", "-n", "-o", "FSTYPE", "-T", scratch], text=True).split()
if not mount or any(kind in ("tmpfs", "ramfs") for kind in mount):
    parser.error("disk-backed TMPDIR required")


def declaration(source, identifier, prop):
    start = source.index("id: " + identifier)
    match = re.search(rf"^\s*property (?:var|FileView|FolderModel) {prop}(?:\s*:\s*null)?\s*$", source[start:], re.M)
    if match is None:
        raise ValueError(f"missing {identifier}.{prop}")
    return match.group().strip()


# Assignment provenance in the actual components. These properties are private
# component state, not public root/API members or arbitrary JSON values.
if not ("cursorSpeech.owner = activeFileView" in manager):
    raise ValueError('Missing QML contract: "cursorSpeech.owner = activeFileView" in manager')
if not ("chosenModeView = window.activeFileView" in manager):
    raise ValueError('Missing QML contract: "chosenModeView = window.activeFileView" in manager')
if not ("source = window.activeFileView.activeDirectoryModel" in manager):
    raise ValueError('Missing QML contract: "source = window.activeFileView.activeDirectoryModel" in manager')
if not ("readonly property FileView fileView: secondaryView" in manager):
    raise ValueError('Missing QML contract: "readonly property FileView fileView: secondaryView" in manager')
if not ("? secondaryLoader.item.fileView : view" in manager):
    raise ValueError('Missing QML contract: "? secondaryLoader.item.fileView : view" in manager')
if not ("entryCompletion.owner = owner" in columns):
    raise ValueError('Missing QML contract: "entryCompletion.owner = owner" in columns')
if not ("owner !== activeDirectoryModel" in columns):
    raise ValueError('Missing QML contract: "owner !== activeDirectoryModel" in columns')
if not ("positionedModel = folderModel" in columns):
    raise ValueError('Missing QML contract: "positionedModel = folderModel" in columns')
if not ("Component { id: directoryFactory; FolderModel {} }" in columns):
    raise ValueError('Missing QML contract: "Component { id: directoryFactory; FolderModel {} }" in columns')
if not ("directoryFactory.createObject(columns)" in columns):
    raise ValueError('Missing QML contract: "directoryFactory.createObject(columns)" in columns')
if not ("folderModel: directory" in columns):
    raise ValueError('Missing QML contract: "folderModel: directory" in columns')
if not ("(loader.item.activeDirectoryModel || directoryModel)" in view):
    raise ValueError('Missing QML contract: "(loader.item.activeDirectoryModel || directoryModel)" in view')
active = re.search(r"^    readonly property var activeFileView:.*\n.*$", manager, re.M).group()

fixture = r'''import QtQuick
import QtTest
Item {
    id: root
    width: 400; height: 200
    // Substitute the two declared product types only. Actual QML declared
    // reference types and Qt assignment/destruction behavior are exercised.
    component FolderModel: QtObject { property int identity: 0 }
    component FileView: Item { property FolderModel activeDirectoryModel }
    Component { id: modelFactory; FolderModel {} }
    Component { id: viewFactory; FileView {} }
    property bool secondaryActive: false
    property FileView view: null
    property QtObject secondaryLoader: QtObject {
        property QtObject item: QtObject { property FileView fileView: null }
    }
    ACTIVE_VIEW
    QtObject { id: cursorSpeech; CURSOR_OWNER }
    QtObject { id: viewMenu; MODE_OWNER }
    QtObject { id: patternDialog; PATTERN_SOURCE }
    QtObject { id: entryCompletion; ENTRY_OWNER }
    QtObject { id: card; POSITIONED_MODEL }
    TestCase {
        name: "ViewReferenceTypes"
        when: windowShown
        function rejects(object, propertyName, wrong, valid) {
            try { object[propertyName] = wrong } catch (error) { }
            compare(object[propertyName], valid, "reference must reject unrelated QObject")
        }
        function test_view_references() {
            const first = viewFactory.createObject(root)
            const second = viewFactory.createObject(root)
            const model = modelFactory.createObject(root)
            root.view = first
            root.secondaryLoader.item.fileView = second
            root.secondaryActive = false
            cursorSpeech.owner = root.activeFileView
            compare(cursorSpeech.owner, first)
            root.secondaryActive = true
            viewMenu.chosenModeView = root.activeFileView
            compare(viewMenu.chosenModeView, second)
            cursorSpeech.owner = root.activeFileView
            compare(cursorSpeech.owner, second)
            root.secondaryActive = false
            cursorSpeech.owner = root.activeFileView
            rejects(cursorSpeech, "owner", model, first)
            rejects(viewMenu, "chosenModeView", model, second)
            first.destroy(); second.destroy()
            tryCompare(cursorSpeech, "owner", null)
            tryCompare(viewMenu, "chosenModeView", null)
            model.destroy()
        }
        function test_model_references() {
            const primary = modelFactory.createObject(root)
            const column = modelFactory.createObject(root)
            const unrelated = viewFactory.createObject(root)
            const first = viewFactory.createObject(root)
            const second = viewFactory.createObject(root)
            first.activeDirectoryModel = primary
            second.activeDirectoryModel = column
            root.view = first
            root.secondaryLoader.item.fileView = second
            root.secondaryActive = false
            patternDialog.source = root.activeFileView.activeDirectoryModel
            compare(patternDialog.source, primary)
            root.secondaryActive = true
            patternDialog.source = root.activeFileView.activeDirectoryModel
            compare(patternDialog.source, column)
            root.secondaryActive = false
            patternDialog.source = root.activeFileView.activeDirectoryModel
            entryCompletion.owner = column
            card.positionedModel = column
            compare(patternDialog.source, primary)
            compare(entryCompletion.owner, column)
            compare(card.positionedModel, column)
            rejects(patternDialog, "source", unrelated, primary)
            rejects(entryCompletion, "owner", unrelated, column)
            rejects(card, "positionedModel", unrelated, column)
            card.positionedModel = null
            compare(card.positionedModel, null)
            card.positionedModel = column
            primary.destroy(); column.destroy()
            tryCompare(patternDialog, "source", null)
            tryCompare(entryCompletion, "owner", null)
            tryCompare(card, "positionedModel", null)
            unrelated.destroy()
            first.destroy(); second.destroy()
        }
    }
}
'''
for marker, value in {
    "ACTIVE_VIEW": active,
    "CURSOR_OWNER": declaration(manager, "cursorSpeech", "owner"),
    "MODE_OWNER": declaration(manager, "viewMenu", "chosenModeView"),
    "PATTERN_SOURCE": declaration(manager, "patternDialog", "source"),
    "ENTRY_OWNER": declaration(columns, "entryCompletion", "owner"),
    "POSITIONED_MODEL": declaration(columns, "card", "positionedModel"),
}.items():
    fixture = fixture.replace(marker, value)
with tempfile.TemporaryDirectory(prefix="view-reference-types-", dir=scratch) as directory:
    path = Path(directory) / "tst_view_reference_types.qml"
    path.write_text(fixture)
    env = dict(os.environ, XDG_RUNTIME_DIR=directory, QT_QPA_PLATFORM="offscreen", QT_QUICK_BACKEND="software")
    result = sp.run([runner, "-input", path], env=env, capture_output=True, text=True, timeout=30)
    print(result.stdout + result.stderr, end="\n")
    if result.returncode or "ViewReferenceTypes::test_view_references()" not in result.stdout or "ViewReferenceTypes::test_model_references()" not in result.stdout:
        raise SystemExit(result.returncode or 1)
