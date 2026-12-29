"""Frame-level checks for the real HICS press transition on paired controls."""
import argparse
import json
import os
from pathlib import Path
import time

os.environ.update(QT_QPA_PLATFORM="offscreen", QT_QUICK_BACKEND="software",
                  QT_QUICK_CONTROLS_STYLE="Basic", QT_QUICK_CONTROLS_HOVER_ENABLED="1")
from PySide6.QtCore import QPoint, Qt, QUrl
from PySide6.QtGui import QGuiApplication
from PySide6.QtQml import QQmlApplicationEngine
from PySide6.QtQuick import QQuickWindow
from PySide6.QtTest import QTest

SCENE = b"""
import QtQuick
import QtQuick.Controls
import Hics.Files 1.0
ApplicationWindow {
    visible: true
    width: 360; height: 100; color: Theme.surfaceContainer
    readonly property Item plate: action.background.item
    readonly property bool painted: plate !== null && plate.visible &&
        plate.width > 0 && plate.height > 0 && plate.children.length > 0
    readonly property bool actionHovered: action.hovered
    readonly property bool canHover: action.hoverEnabled
    property real radius: painted ? plate.radius : -1
    property real layer: painted ? plate.children[0].opacity : -1
    property real currentX: action.x
    property int duration: Motion.pressDuration
    property real peerX: peer.x
    property int peerHeight: peer.height
    property int count: 0
    ToolbarButton {
        id: action
        x: Theme.spaceL; y: 30; width: 150
        text: "Sample"; checked: true
        onClicked: count++
    }
    ToolbarButton {
        id: peer
        x: 182; y: 30; width: 150
        text: "Neighbour"
        onClicked: count += 100
    }
}
"""


def violations(frames, start, end, reduced):
    if not frames:
        return ["no frames"]
    errors = set()
    radii = [r["radius"] for r in frames]
    if abs(radii[-1]-end) > .05:
        errors.add("wrong final shape")
    if any(abs(r.get("peerX",182)-182) > .5 or r.get("peerHeight",44) != 44 for r in frames):
        errors.add("neighbour displaced")
    # A one-frame excursion beyond both neighbours cannot come from the
    # monotonic 8–10% state layer. Allow 32 levels for rasterization noise.
    for a, b, c in zip(frames, frames[1:], frames[2:]):
        if not min(a["light"], c["light"]) - 32 <= b["light"] <= max(a["light"], c["light"]) + 32:
            errors.add("single-frame brightness flash")
    if reduced:
        if any(abs(x-end) > .05 for x in radii):
            errors.add("motion in reduced mode")
        return sorted(errors)
    if len(set(round(x, 2) for x in radii)) < 3:
        errors.add("no intermediate frames")
    direction = 1 if end > start else -1
    for a,b in zip(frames, frames[1:]):
        step = direction*(b["radius"]-a["radius"])
        if step < -.05 or step > abs(end-start)*.85:
            errors.add("shape jump or reversal")
        if abs(b["x"]-a["x"]) > .5:
            errors.add("layout shift")
    for a,b,c in zip(frames,frames[1:],frames[2:]):
        if abs(a["layer"]-c["layer"]) < .005 and abs(a["layer"]-b["layer"]) > .05:
            errors.add("state-layer desynchronisation")
    return sorted(errors)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("output", type=Path)
    parser.add_argument("--reduced", action="store_true")
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=False)
    app = QGuiApplication([])
    engine = QQmlApplicationEngine()
    engine.addImportPath(str(Path(__file__).resolve().parents[2]/"qml"))
    engine.rootContext().setContextProperty("hicsReducedMotion", args.reduced)
    engine.rootContext().setContextProperty("hicsPalette", {"colours": {}})
    engine.loadData(SCENE, QUrl("file:///motion-test.qml"))
    window, = engine.rootObjects()
    if not isinstance(window,QQuickWindow) or not QTest.qWaitForWindowExposed(window, 2500):
        raise RuntimeError("no exposed test window")
    if not window.property("painted"):
        raise RuntimeError("no visible toolbar background or state layer")
    point = QPoint(85,50)
    # A synthetic press alone need not generate a hover enter on Qt offscreen.
    # Measure M02 only once the real hover transition has settled.
    if not window.property("canHover"):
        raise RuntimeError("Qt controls hover disabled for pointer scenario")
    QTest.mouseMove(window, QPoint(5, 5))
    QTest.mouseMove(window, point)
    limit = time.monotonic() + 1
    while not (window.property("actionHovered") and abs(window.property("layer") - .08) < .001):
        if time.monotonic() >= limit:
            raise RuntimeError("toolbar hover failed to settle before press")
        QTest.qWait(8)
    report = {}
    errors = []
    duration = window.property("duration")
    if duration != (0 if args.reduced else 200):
        errors.append("unexpected M02 duration")
    for name,start,end,action in (("press",12,8,QTest.mousePress),("release",8,12,QTest.mouseRelease)):
        frames = report[name] = []
        if abs(window.property("radius")-start)>.05:
            errors.append(name+" incorrect initial radius")
        action(window,Qt.LeftButton,Qt.NoModifier,point)
        origin = time.monotonic()
        while True:
            app.processEvents()
            elapsed = (time.monotonic()-origin)*1000
            # Sample inside the filled control, away from rounded corners and text.
            image = window.grabWindow()
            if image.isNull():
                raise RuntimeError("no motion frame")
            scale = image.devicePixelRatio()
            pixel = image.pixelColor(round((window.property("currentX") + 20) * scale),
                                     round(52 * scale))
            light = (.2126 * pixel.red() + .7152 * pixel.green() + .0722 * pixel.blue())
            row = dict(hovered=window.property("actionHovered"), light=round(light, 2), peerX=window.property("peerX"), peerHeight=window.property("peerHeight"),
                       ms=round(elapsed,2),radius=window.property("radius"),
                       layer=window.property("layer"),x=window.property("currentX"))
            frames.append(row)
            if elapsed >= duration+60:
                break
            QTest.qWait(8)
        # Independently check the two channels converge before their M02 deadline.
        expected = .1 if name == "press" else .08
        if name == "release" and not frames[-1]["hovered"]:
            errors.append("release lost hover inside toolbar button")
        if abs(frames[-1]["layer"]-expected) > .005:
            errors.append(name+" incorrect state-layer endpoint")
        if not args.reduced:
            arrivals = [next((f["ms"] for f in frames if abs(f[key]-goal) < eps), None)
                        for key, goal, eps in (("radius", end, .04), ("layer",expected,.001))]
            if None in arrivals or max(arrivals) > duration+45 or abs(arrivals[0]-arrivals[1]) > 85:
                errors.append(name+" transition deadline or channel skew")
        errors.extend(name+": "+e for e in violations(frames,start,end,args.reduced))
    if window.property("count") != 1:
        errors.append("wrong target or click count")
    report["errors"] = errors
    (args.output/"motion.json").write_text(json.dumps(report,indent=2))
    if errors:
        raise SystemExit(str(errors))
    print("PASS M02",len(report["press"]),len(report["release"]),"property samples")


if __name__ == "__main__":
    main()
