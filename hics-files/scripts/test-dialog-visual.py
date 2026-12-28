"""Offscreen component regression. Real QML, fonts and input, synthetic ACL data."""
import argparse
import sys
import time
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import xml.etree.ElementTree as ET

os.environ.update(QT_QPA_PLATFORM="offscreen", QT_QUICK_BACKEND="software",
                  QT_QUICK_CONTROLS_STYLE="Basic")
from PySide6.QtCore import QLibraryInfo, QResource, QTranslator, Qt, QUrl, QRectF, QPointF
from PySide6.QtGui import QGuiApplication
from PySide6.QtQml import QQmlApplicationEngine
from PySide6.QtQuick import QQuickItem
from PySide6.QtTest import QTest

ROOT = Path(os.environ.get("HICS_VISUAL_SOURCE", Path(__file__).resolve().parents[1]))
HARNESS = b"""
import QtQuick
import QtQuick.Controls
import Hics.Files 1.0
ApplicationWindow {
    visible: true
    width: testWidth
    height: testHeight
    color: Theme.surfaceContainer
    property string fieldToken: String(Theme.surfaceContainer)
    property string textToken: String(Theme.mOnSurface)
    property string hintToken: String(Theme.mOnSurfaceVariant)
    // Earlier revisions use a Label directly. The progress-enabled header
    // wraps it in a Column alongside a Loader. Inspect the painted title.
    readonly property var headings: [dialog.header].concat(Array.from(dialog.header.children))
        .filter(item => item instanceof Label && item.visible && item.text === dialog.title)
    readonly property var heading: headings.length === 1 ? headings[0] : null
    property bool designOk: dialog.background.radius === Theme.radiusDialog
        && dialog.background.color === Theme.surfaceContainerHigh
        && dialog.padding === Theme.spaceL
        && !!heading && heading.width > 0 && heading.height > 0
        && heading.font.pixelSize === Theme.fontHeadline
        && heading.font.pixelSize > Theme.fontNormal
        && heading.color === Theme.mOnSurface
        && heading.padding === Theme.spaceL
    property string tab: dialog.kind
    property string draft: JSON.stringify(dialog.entries)
    property bool opened: dialog.opened
    AclEditorDialog {
        id: dialog
        metadata: QtObject {
            property int kind: 1
            property bool aclAvailable: true
            property bool aclSaving: false
            property string aclError: ""
            property int mode: 493
            property string aclAccess: fixture
            property string aclDefault: fixture
        }
    }
    Component.onCompleted: dialog.open()
}
"""


def children(item: QQuickItem):
    if item.isVisible() and item.opacity() > 0:
        yield item
        for child in item.childItems():
            yield from children(child)


def bounds(item):
    return item.mapRectToScene(QRectF(0, 0, item.width(), item.height()))


def inspect_dialog(surface, window):
    errors = set()
    limit = bounds(surface).adjusted(-1, -1, 1, 1)
    if not QRectF(-1, -1, window.width()+2, window.height()+2).contains(limit):
        errors.add(f"surface outside window {limit}")
    for obj in children(surface):
        box = bounds(obj)
        if box.isEmpty():
            continue
        name = obj.objectName() or obj.metaObject().className()
        parent = obj.parentItem()
        while parent and parent != surface:
            if parent.clip():
                box = box.intersected(bounds(parent))
            parent = parent.parentItem()
        if box.isEmpty():
            continue
        if not limit.contains(box):
            errors.add(f"{name} outside dialog {box}")
        if obj.property("truncated") and obj.property("text"):
            errors.add(f"{name} truncated {str(obj.property('text'))[:60]}")
        if obj.property("contentHeight") and obj.property("text") and not obj.property("readOnly"):
            if obj.property("contentHeight") > obj.height()+1:
                errors.add(f"{name} vertical text overflow")
    return errors


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("output", type=Path)
    parser.add_argument("--locale", choices=["ru", "qps-ploc", "en"], default="ru")
    parser.add_argument("--width", type=int, default=1100)
    parser.add_argument("--height", type=int, default=760)
    parser.add_argument("--theme", choices=["dark", "light"], default="dark")
    parser.add_argument("--explore", action="store_true")
    args = parser.parse_args()
    palette = {} if args.theme == "dark" else {
        "primary_paletteKeyColor": "#6750a4",
        "secondary_paletteKeyColor": "#625b71",
        "tertiary_paletteKeyColor": "#7d5260",
        "neutral_paletteKeyColor": "#79747e",
        "neutral_variant_paletteKeyColor": "#49454f",
        "background": "#fef7ff",
        "onBackground": "#1d1b20",
        "surface": "#fef7ff",
        "surfaceDim": "#ded8e1",
        "surfaceBright": "#fef7ff",
        "surfaceContainerLowest": "#ffffff",
        "surfaceContainerLow": "#f7f2fa",
        "surfaceContainer": "#f3edf7",
        "surfaceContainerHigh": "#ece6f0",
        "surfaceContainerHighest": "#e6e0e9",
        "onSurface": "#1d1b20",
        "surfaceVariant": "#e7e0ec",
        "onSurfaceVariant": "#49454f",
        "inverseSurface": "#322f35",
        "inverseOnSurface": "#f5eff7",
        "outline": "#79747e",
        "outlineVariant": "#7a747e",
        "shadow": "#000000",
        "scrim": "#000000",
        "surfaceTint": "#6750a4",
        "primary": "#6750a4",
        "onPrimary": "#ffffff",
        "primaryContainer": "#eadcff",
        "onPrimaryContainer": "#21005d",
        "inversePrimary": "#d0bcff",
        "secondary": "#625b71",
        "onSecondary": "#ffffff",
        "secondaryContainer": "#e8def8",
        "onSecondaryContainer": "#1d192b",
        "tertiary": "#7d5260",
        "onTertiary": "#ffffff",
        "tertiaryContainer": "#ffd8e4",
        "onTertiaryContainer": "#31111d",
        "error": "#b3261e",
        "onError": "#ffffff",
        "errorContainer": "#f9dedc",
        "onErrorContainer": "#410e0b",
        "success": "#2e6b46",
        "onSuccess": "#ffffff",
        "successContainer": "#c8efd4",
        "onSuccessContainer": "#0b2f1b",
        "primaryFixed": "#eadcff",
        "primaryFixedDim": "#d0bcff",
        "onPrimaryFixed": "#21005d",
        "onPrimaryFixedVariant": "#4f378b",
        "secondaryFixed": "#e8def8",
        "secondaryFixedDim": "#ccc2dc",
        "onSecondaryFixed": "#1d192b",
        "onSecondaryFixedVariant": "#4a4458",
        "tertiaryFixed": "#ffd8e4",
        "tertiaryFixedDim": "#efb8c8",
        "onTertiaryFixed": "#31111d",
        "onTertiaryFixedVariant": "#633b48",
        "term0": "#353434",
        "term1": "#ff4c8a",
        "term2": "#ffbbb7",
        "term3": "#ffdedf",
        "term4": "#b3a2d5",
        "term5": "#e98fb0",
        "term6": "#ffba93",
        "term7": "#eed1d2",
        "term8": "#b39e9e",
        "term9": "#ff80a3",
        "term10": "#ffd3d0",
        "term11": "#fff1f0",
        "term12": "#dcbc93",
        "term13": "#f9a8c2",
        "term14": "#ffd1c0",
        "term15": "#ffffff",
    }
    args.output.mkdir(parents=True, exist_ok=True)
    app = QGuiApplication([])
    translator = QTranslator()
    if not translator.load(str(ROOT / f"i18n/hics-files_{args.locale}.qm")):
        raise RuntimeError("translation unavailable")
    app.installTranslator(translator)
    with tempfile.TemporaryDirectory(dir=args.output) as tmp:
        binary = str(Path(tmp) / "ui.rcc")
        # Only fonts need qrc URLs. Avoid a dependency on generated shaders.
        manifest = Path(tmp) / "fonts.qrc"
        resources = ET.Element("RCC")
        fonts = ET.SubElement(resources, "qresource", prefix="/hics/files")
        for name in ("GoogleSansFlex.ttf", "MaterialSymbolsRounded.ttf"):
            ET.SubElement(fonts, "file", alias="fonts/" + name).text = str(ROOT / "data/fonts" / name)
        ET.ElementTree(resources).write(manifest)
        rcc = Path(QLibraryInfo.path(QLibraryInfo.LibraryExecutablesPath)) / "rcc"
        subprocess.run([str(rcc) if rcc.exists() else shutil.which("rcc") or "rcc",
                        "--binary", "--no-compress", str(manifest), "-o", binary], check=True)
        if not QResource.registerResource(binary):
            raise RuntimeError("cannot register resources")
        engine = QQmlApplicationEngine()
        # The product registers Hics.Native and Hics.Blobs from C++ in the real
        # application. This isolated PySide6 dialog-geometry probe has no Rust/Qt
        # plugin, so provide minimal QML stand-ins for the native types pulled in by
        # the shared paste components; the real components are exercised by the
        # full product visual cases and the native script:wayland acceptance.
        stub = Path(tmp) / "qml"
        (stub / "Hics/Native").mkdir(parents=True)
        (stub / "Hics/Blobs").mkdir(parents=True)
        (stub / "Hics/Native/qmldir").write_text(
            "module Hics.Native\n"
            "MenuControl 1.0 MenuControl.qml\n"
            "FilenamePastePolicy 1.0 FilenamePastePolicy.qml\n")
        (stub / "Hics/Native/MenuControl.qml").write_text(
            "import QtQuick\n"
            "import QtQuick.Controls\n"
            "Menu {\n"
            "    readonly property string searchText: \"\"\n"
            "    property Item exitFocusTarget: null\n"
            "}\n")
        (stub / "Hics/Native/FilenamePastePolicy.qml").write_text(
            "import QtQuick\n"
            "QtObject {\n"
            "    property var target: null\n"
            "    property bool plainText: false\n"
            "    property bool blocked: false\n"
            "    property bool busy: false\n"
            "    property string readError: \"\"\n"
            "    property bool pasteRejected: false\n"
            "    function invalidateScope() {}\n"
            "    function copy() {}\n"
            "    function cut() {}\n"
            "    function paste() {}\n"
            "}\n")
        (stub / "Hics/Blobs/qmldir").write_text(
            "module Hics.Blobs\n"
            "BlobGroup 1.0 BlobGroup.qml\n"
            "BlobShape 1.0 BlobShape.qml\n"
            "BlobInvertedRect 1.0 BlobInvertedRect.qml\n")
        (stub / "Hics/Blobs/BlobGroup.qml").write_text(
            "import QtQuick\n"
            "Item {\n"
            "    property real smoothing: 0\n"
            "    property color color: \"transparent\"\n"
            "    property bool cornerFill: false\n"
            "    property color shadowColor: \"transparent\"\n"
            "    property real shadowSize: 0\n"
            "    property real shadowOffset: 0\n"
            "    readonly property int activeShapeCount: 0\n"
            "}\n")
        (stub / "Hics/Blobs/BlobShape.qml").write_text(
            "import QtQuick\n"
            "Item {\n"
            "    property var group: null\n"
            "    property real radius: 0\n"
            "}\n")
        (stub / "Hics/Blobs/BlobInvertedRect.qml").write_text(
            "import QtQuick\n"
            "Item {\n"
            "    property var group: null\n"
            "    property real radius: 0\n"
            "}\n")
        engine.addImportPath(str(stub))
        engine.addImportPath(str(ROOT / "qml"))
        fixture = [dict(tag=t, id=65534 if t == 2 else None,
                        name="nobody" if t == 2 else "", permissions=4)
                   for t in (1, 2, 4, 16, 32)]
        for key, value in dict(hicsReducedMotion=True, hicsPalette={"colours": palette},
                               testWidth=args.width, testHeight=args.height,
                               fixture=json.dumps(fixture)).items():
            engine.rootContext().setContextProperty(key, value)
        engine.loadData(HARNESS, QUrl("file:///component-test.qml"))
        window, = engine.rootObjects()
        root = window.contentItem()
        errors = set()

        def find(name):
            return next(i for i in children(root) if i.objectName() == name)

        def until(predicate):
            deadline = time.monotonic() + 3
            while not predicate():
                if time.monotonic() >= deadline:
                    return False
                QTest.qWait(10)
            return True

        def wait(predicate, label):
            if not until(predicate):
                raise RuntimeError(label)
            window.requestUpdate()
            if not until(lambda: not window.grabWindow().isNull()):
                raise RuntimeError("no frame")

        def click(name):
            pos = bounds(find(name)).center().toPoint()
            QTest.mouseMove(window, pos)
            QTest.mouseClick(window, Qt.LeftButton, Qt.NoModifier, pos)

        wait(lambda: window.isExposed() and window.property("opened"), "dialog not opened")
        for tab in ("access", "default"):
            if tab == "default":
                click("aclDefaultTab")
                wait(lambda: window.property("tab") == tab, "tab click failed")
            if window.property("designOk") is not True:
                errors.add(f"{tab}: M3 dialog header, surface or spacing violates Theme")
            field = find("aclNewId")
            surface = field
            while not surface.inherits("QQuickPopupItem"):
                surface = surface.parentItem()
                if not surface:
                    raise RuntimeError("popup surface not found")
            QTest.mouseMove(window, QRectF(1,1,2,2).center().toPoint())
            app.processEvents()
            image = window.grabWindow()
            dest = args.output / f"{args.locale}-{args.width}x{args.height}-{tab}.png"
            if not image.save(str(dest)):
                raise RuntimeError("frame save failed")
            errors.update(f"{tab}: {error}" for error in inspect_dialog(surface, window))
            if not any(i.objectName() == "aclBit0-4" for i in children(surface)):
                errors.add(f"{tab}: ACL table missing")
            for prop, token in [("color", "textToken"), ("placeholderTextColor", "hintToken")]:
                if field.property(prop).name() != window.property(token):
                    errors.add(f"UID/GID {prop} differs from Theme")
            bg = field.property("background")
            if (not bg or not bg.property("color")
                    or bg.property("color").name() != window.property("fieldToken")):
                errors.add("UID/GID background differs from Theme")
            if args.explore:
                import re
                # Only toggle reversible permission bits in this synthetic model.
                names = sorted({i.objectName() for i in children(surface)
                                if re.fullmatch(r"aclBit[0-9]+-[124]", i.objectName())})
                if len(names) != 3 * len(fixture):
                    raise RuntimeError(f"incomplete bit inventory: {names}")
                exercised = []
                for name in names:
                    row, bit = map(int, name[6:].split("-"))
                    for fx,fy in ((.5,.5),(.17,.5),(.83,.5),(.5,.17),(.5,.83)):
                        obj = find(name)
                        box = bounds(obj)
                        point = box.topLeft() + QPointF(box.width()*fx, box.height()*fy)
                        parent = obj.parentItem()
                        while parent:
                            if parent.clip() and not bounds(parent).contains(point):
                                break
                            parent = parent.parentItem()
                        if parent or not bounds(surface).contains(point):
                            errors.add(f"{tab} {name} inaccessible at {point}")
                            continue
                        for _ in range(2):
                            expected = json.loads(window.property("draft"))
                            expected[row]["permissions"] ^= bit
                            QTest.mouseMove(window, point.toPoint())
                            QTest.mouseClick(window, Qt.LeftButton, Qt.NoModifier, point.toPoint())
                            app.processEvents()
                            window.grabWindow()
                            if json.loads(window.property("draft")) != expected:
                                raise RuntimeError(f"{tab}: wrong hit {name} {point} new={bounds(find(name))} old={box} state={window.property('draft')}")
                        exercised.append([name, point.x(), point.y()])
                (args.output / f"{tab}-mouse.json").write_text(json.dumps(exercised))
        if errors:
            print("\n".join(sorted(errors)), file=sys.stderr)
        before = json.loads(window.property("draft"))
        before[0]["permissions"] ^= 4
        click("aclBit0-4")
        wait(lambda: json.loads(window.property("draft")) == before, "permission click failed")
        click("aclCancelButton")
        wait(lambda: not window.property("opened"), "cancel click failed")
        if errors:
            raise SystemExit("\n".join(sorted(errors)))
        print("PASS", args.locale, args.width, args.height)


if __name__ == "__main__":
    main()
