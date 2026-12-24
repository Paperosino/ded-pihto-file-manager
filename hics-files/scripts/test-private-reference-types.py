#!/usr/bin/env python3
"""Check concrete private QML type contracts including dynamic ListModel roles."""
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
runner = Path(os.environ.get("QT_BIN_DIR", "/usr/lib/qt6/bin")) / "qmltestrunner"
scratch = Path(os.environ.get("TMPDIR", "/var/tmp/dpfm/tmp")).resolve(strict=True)
if not runner.is_file() or not scratch.is_dir() or any(p in scratch.parents or p == scratch for p in (Path("/tmp"), Path("/dev/shm"))):
    parser.error("Qt qmltestrunner and private disk-backed TMPDIR required")
mount = sp.check_output(["findmnt", "-n", "-o", "FSTYPE", "-T", scratch], text=True).split()
if not mount or any(kind in ("tmpfs", "ramfs") for kind in mount):
    parser.error("disk-backed TMPDIR required")

def match(source, pattern):
    m = re.search(pattern, source, re.M)
    if m is None:
        raise ValueError(pattern)
    return m.group()

# Actual assignment provenance. A list role may be null after cache release.
if not ('folderModel: directory' in columns and 'Component { id: directoryFactory; FolderModel {} }' in columns):
    raise ValueError("Missing QML contract: 'folderModel: directory' in columns and 'Component { id: directoryFactory; FolderModel {} }' in columns")
if not ('chain.setProperty(index, "folderModel", model)' in columns and 'chain.setProperty(index, "folderModel", null)' in columns):
    raise ValueError('Missing QML contract: \'chain.setProperty(index, "folderModel", model)\' in columns and \'chain.setProperty(index, "folderModel", null)\' in columns')
if not ('readonly property FileView fileView: secondaryView' in manager):
    raise ValueError("Missing QML contract: 'readonly property FileView fileView: secondaryView' in manager")
for name in ('narrowPlacesSidebar', 'widePlaces'):
    if not (re.search(r'PlacesSidebar\s*\{\s*id: '+name+r'\b', manager)):
        raise ValueError("Missing QML contract: re.search(r'PlacesSidebar\\s*\\{\\s*id: '+name+r'\\b', manager)")
folder = match(columns, r'^                required property (?:var|FolderModel) folderModel$')
secondary = match(manager, r'^            readonly property (?:var|FolderModel) secondary:.*\n.*$')
place = match(manager, r'^        readonly property (?:var|PlacesSidebar) placePane:.*$')

fixture = r'''import QtQuick
import QtTest
Item {
    id: window
    width: 440; height: 240
    property bool splitOpen: true
    property bool narrowPlaces: false
    component FolderModel: QtObject { property int identity: -1 }
    component PlacesSidebar: Item { property string bookmark: "" }
    Component { id: directoryFactory; FolderModel {} }
    property var holder: QtObject { property var directoryModel: null }
    property QtObject secondaryLoader: QtObject { property QtObject item: QtObject { property QtObject fileView: window.holder } }
    PlacesSidebar { id: narrowPlacesSidebar; bookmark: "narrow" }
    PlacesSidebar { id: widePlaces; bookmark: "wide" }
    QtObject { id: registry; PLACE }
    QtObject { id: restored; SECONDARY }
    QtObject { id: unrelated }
    ListModel { id: chain; dynamicRoles: true }
    ListView {
        id: viewport; width: 200; height: 180
        model: chain
        delegate: Item { width: 200; height: 60; FOLDER }
    }
    TestCase {
        name: "PrivateReferenceTypes"
        when: windowShown
        function test_column_role() {
            const first = directoryFactory.createObject(window, {identity: 1})
            const second = directoryFactory.createObject(window, {identity: 2})
            chain.append({folderModel:first})
            tryVerify(() => viewport.itemAtIndex(0) !== null)
            const card = viewport.itemAtIndex(0)
            compare(card.folderModel, first)
            chain.setProperty(0, "folderModel", null)
            tryCompare(card, "folderModel", null)
            chain.setProperty(0, "folderModel", second)
            tryCompare(card, "folderModel", second)
            try { card.folderModel = unrelated } catch (error) {}
            compare(card.folderModel, second)
            chain.clear(); first.destroy(); second.destroy()
        }
        function test_restored() {
            const directory = directoryFactory.createObject(window, {identity: 3})
            window.holder.directoryModel = directory
            tryCompare(restored, "secondary", directory)
            window.splitOpen = false
            tryCompare(restored, "secondary", null)
            window.splitOpen = true
            tryCompare(restored, "secondary", directory)
            window.holder.directoryModel = unrelated
            // Type assignment failure preserves the latest valid reference.
            compare(restored.secondary, directory)
            window.holder.directoryModel = directory
            directory.destroy()
            tryCompare(restored, "secondary", null)
            window.holder.directoryModel = null
        }
        function test_places() {
            compare(registry.placePane, widePlaces)
            window.narrowPlaces = true
            compare(registry.placePane, narrowPlacesSidebar)
            window.narrowPlaces = false
            compare(registry.placePane, widePlaces)
        }
    }
}
'''
for marker, value in {'FOLDER':folder,'SECONDARY':secondary,'PLACE':place}.items():
    fixture = re.sub(r'\b'+marker+r'\b', lambda _: value, fixture)
with tempfile.TemporaryDirectory(prefix="private-reference-types-", dir=scratch) as directory:
    path = Path(directory) / "tst_private_reference_types.qml"
    path.write_text(fixture)
    env = dict(os.environ, XDG_RUNTIME_DIR=directory, QT_QPA_PLATFORM="offscreen", QT_QUICK_BACKEND="software")
    result = sp.run([runner, "-input", path], env=env, capture_output=True, text=True, timeout=30)
    print(result.stdout + result.stderr, end="\n")
    if result.returncode or "PrivateReferenceTypes::test_column_role()" not in result.stdout:
        raise SystemExit(result.returncode or 1)
