#!/usr/bin/env python3
"""Exercise the shipped button, typography and padding with expanded Qt strings."""
from fixture_checks import fixture_check
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import xml.etree.ElementTree as ET

os.environ["QT_QPA_PLATFORM"] = "offscreen"
os.environ["QT_QUICK_BACKEND"] = "software"
os.environ["QML_DISABLE_DISK_CACHE"] = "1"

from PySide6.QtCore import QLibraryInfo, QResource, QUrl
from PySide6.QtGui import QGuiApplication
from PySide6.QtQml import QQmlApplicationEngine
from PySide6.QtQuick import QQuickWindow

root = Path(__file__).resolve().parents[1]
qml = root / "qml/Hics/Files"
app = QGuiApplication([])
with tempfile.TemporaryDirectory() as work:
    base = Path(work)
    pseudo = base / "probe.ts"
    subprocess.run(["python3", "-B", root / "scripts/make-pseudolocale.py",
                    root / "i18n/hics-files_ru.ts", pseudo], check=True)
    results = ET.parse(pseudo)
    labels = []
    for context in results.iter("context"):
        name = context.findtext("name")
        source = qml / f"{name}.qml"
        if not source.is_file():
            continue
        captions = set(re.findall(r'ToolbarButton\s*\{[^{}]*?\btext:\s*qsTr\("([^"]+)"(?:,\s*"[^"]*")?\)',
                                  source.read_text()))
        for msg in context.findall("message"):
            text = msg.findtext("source")
            if text in captions and "%" not in text:
                labels.append((name, text, msg.findtext("translation")))
    assert len(labels) >= 20, f"Only {len(labels)} toolbar labels available"
    module = base / "Hics/Files"
    module.mkdir(parents=True)
    components = ["Theme", "Motion", "ToolbarButton", "MaterialIcon"]
    for component in components:
        shutil.copyfile(qml / f"{component}.qml", module / f"{component}.qml")
    (module / "qmldir").write_text("module Hics.Files\n" + "".join(
        ("singleton " if c in ("Motion", "Theme") else "") + f"{c} 1.0 {c}.qml\n"
        for c in components))
    qrc = base / "fonts.qrc"
    shutil.copytree(root / "data/fonts", base / "fonts")
    qrc.write_text('<RCC><qresource prefix="/hics/files"><file>fonts/GoogleSansFlex.ttf</file>'
                   '<file>fonts/MaterialSymbolsRounded.ttf</file></qresource></RCC>')
    rcc = Path(QLibraryInfo.path(QLibraryInfo.LibraryExecutablesPath)) / "rcc"
    asset = base / "fonts.rcc"
    subprocess.run([rcc, "--binary", qrc, "-o", asset], check=True)
    fixture_check(QResource.registerResource(str(asset)), invariant="cannot load the product fonts")
    engine = QQmlApplicationEngine()
    issues = []
    engine.warnings.connect(lambda warnings: issues.extend(w.toString() for w in warnings))
    engine.addImportPath(str(base))
    engine.rootContext().setContextProperty("hicsReducedMotion", True)
    engine.rootContext().setContextProperty("hicsPalette", {"colours": {}})
    engine.loadData(b"""
import QtQuick
import Hics.Files 1.0
Window {
    width: 440
    height: 320
    visible: true
    property alias caption: control.text
    property alias available: control.width
    property alias size: control.font.pixelSize
    property bool clipped: label.truncated || label.contentHeight > label.height + 1
        || label.contentWidth > label.width + 1 || control.height > height
    property bool rendered: label.text === caption && label.contentWidth > 0 && label.height > 0
    property Item label: control.contentItem.children[1]
    ToolbarButton {
        id: control
        width: 184
        font.family: Theme.fontFamily
        font.pixelSize: 14
        wrapText: true
        text: "Test"
    }
}
""", QUrl.fromLocalFile(str(base / "Probe.qml")))
    assert engine.rootObjects(), issues
    window = engine.rootObjects()[0]
    fixture_check(isinstance(window, QQuickWindow))
    for width, size in [(184, 14), (240, 20)]:
        window.setProperty("available", width)
        window.setProperty("size", size)
        for context, source, expanded in labels:
            assert expanded and expanded != source, (context, source)
            window.setProperty("caption", expanded)
            app.processEvents()
            fixture_check(not window.grabWindow().isNull(), invariant="no rendered frame")
            assert window.property("rendered"), (context, source, "label missing or not laid out")
            assert not window.property("clipped"), (context, source, expanded, width, size)
    # Negative control: a clipped wrapped button must not produce a false pass.
    window.setHeight(1)
    app.processEvents()
    fixture_check(window.property("clipped"), invariant="one-pixel viewport incorrectly accepted")
    assert not issues, issues
    print("PASS", len(labels), "pseudolocalized button captions at two font sizes")
