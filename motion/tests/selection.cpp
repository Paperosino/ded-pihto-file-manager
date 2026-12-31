#include "host.h"
#include <QGuiApplication>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickWindow>
#include <QTest>
#include <memory>

class SelectionClock : public MotionHost {
    Q_OBJECT
public:
    Time at{};
    Time readTime() const override { return at; }
};

int main(int argc, char **argv) {
    QGuiApplication app(argc, argv);
    qmlRegisterType<SelectionClock>("Test.Clock",1,0,"SelectionClock");
    QQmlEngine engine;
    engine.addImportPath(argv[1]);
    bool warned = false;
    QObject::connect(&engine,&QQmlEngine::warnings,&app,[&](const auto &) { warned = true; });
    QQmlComponent example(&engine);
    example.setData(R"(
        import QtQuick
        import Test.Clock
        import Hics.Motion 1.0
        Window {
            id: win
            visible: true; width: 520; height: 300; color: "#121212"
            property bool showing: false
            property string selectedKey: "A"
            readonly property rect box: morph.windowRect
            readonly property bool moving: morph.running
            readonly property bool fading: morph.fading
            property rect originalB
            property rect sortedB
            ListModel {
                id: files
                ListElement { uid: "A"; tint: "red" }
                ListElement { uid: "B"; tint: "lime" }
                ListElement { uid: "C"; tint: "blue" }
            }
            SelectionClock {
                id: host
                anchors.fill: parent
                ListView {
                    id: rows
                    x: 16; y: 12; width: 112; height: 240; clip: true
                    model: files
                    delegate: Item {
                        id: slot
                        required property string uid
                        required property color tint
                        width: 112; height: 80
                        readonly property MotionAnchor locator: MotionAnchor {
                            item: slot; motionKey: slot.uid; generation: "7"
                        }
                        Rectangle {
                            anchors.fill: parent; color: slot.tint
                            visible: slot.uid !== win.selectedKey || morph.sourceVisible
                        }
                    }
                }
                Rectangle {
                    id: preview
                    x: 184; y: 48; width: 308; height: 220
                    visible: morph.targetVisible
                    color: morph.surfaceColor
                }
                MotionAnchor { id: stale; motionKey: "B"; generation: "6" }
                MotionMorph {
                    id: morph
                    host: host; targetItem: preview
                    sourceRect: Qt.rect(16,12,112,80)
                    sourceGeneration: "7"
                    motionKey: win.selectedKey
                    expanded: win.showing
                    cornerProfile: Qt.point(0,0)
                    surfaceColor: win.selectedKey === "A" ? "red" : "lime"
                }
            }
            function prepare(): void {
                rows.forceLayout()
                const a = rows.itemAtIndex(0)
                const b = rows.itemAtIndex(1)
                const c = rows.itemAtIndex(2)
                stale.item = a
                morph.sourceAnchors = [stale, a.locator, b.locator, c.locator]
                win.originalB = b.locator.resolve().rect
            }
            function sortRows(): void {
                files.move(1,2,1)
                rows.forceLayout()
                win.sortedB = rows.itemAtIndex(2).locator.resolve().rect
            }
        }
    )",QUrl("qrc:/selection.qml"));
    std::unique_ptr<QObject> window(example.create());
    auto *win = qobject_cast<QQuickWindow *>(window.get());
    if (!win || !QTest::qWaitForWindowExposed(win)) {
        qWarning() << example.errors();
        return 1;
    }
    auto *host = win->findChild<SelectionClock *>();
    if (!host || !QMetaObject::invokeMethod(win,"prepare"))
        return 2;
    auto box = [&] { return win->property("box").toRectF(); };
    auto advance = [&](int ms) {
        host->at += std::chrono::milliseconds(ms);
        QMetaObject::invokeMethod(win,"afterAnimating");
        return win->grabWindow();
    };
    const QRectF a(16,12,112,80), oldB(16,92,112,80), newB(16,172,112,80), target(184,48,308,220);
    win->setProperty("showing",true);
    if (box()!=a || win->property("originalB").toRectF()!=oldB)
        return 3;
    if (advance(1000).pixelColor(320,130)!=QColor(Qt::red) || box()!=target)
        return 4;
    win->setProperty("selectedKey","B");
    if (advance(0).pixelColor(320,130)!=QColor(Qt::green)
        || !QMetaObject::invokeMethod(win,"sortRows") || win->property("sortedB").toRectF()!=newB)
        return 5;
    win->setProperty("showing",false);
    if (box()!=target || win->property("fading").toBool() || !win->property("moving").toBool())
        return 6;
    auto previous = target;
    for (int step=0; step<80; ++step) {
        auto frame = advance(16);
        const auto current = box();
        if (current.x()>previous.x() || current.y()<previous.y()
            || frame.pixelColor(current.center().toPoint())!=QColor(Qt::green))
            return 7;
        previous = current;
        if (!win->property("moving").toBool()) {
            qInfo() << "A to B, sorted" << oldB << "to" << current << "frames" << step+1;
            return warned || current!=newB || frame.pixelColor(a.center().toPoint())!=QColor(Qt::red)
                || frame.pixelColor(oldB.center().toPoint())!=QColor(Qt::blue);
        }
    }
    return 8;
}

#include "selection.moc"
