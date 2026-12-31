#include <QGuiApplication>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QTimer>
#include <memory>

int main(int argc, char **argv) {
    QGuiApplication app(argc, argv);
    QQmlEngine engine;
    engine.addImportPath(argv[1]);
    bool warned = false;
    QObject::connect(&engine, &QQmlEngine::warnings, &app, [&](const auto &) { warned = true; });
    QQmlComponent example(&engine);
    example.setData(R"(
        import QtQuick
        import Hics.Motion 1.0
        Window {
            id: win
            visible: true; width: 400; height: 240
            property bool passed: false
            property bool failed: false
            property bool expectClear: true
            function row(name, x, y, width, gen = "1") {
                return {motionKey: name, generation: gen, rect: Qt.rect(x,y,width,40)}
            }
            readonly property rect area: Qt.rect(0,0,400,240)
            readonly property var first: [row("A",0,0,300), row("B",0,80,300), row("C",0,500,300)]
            readonly property var sorted: [row("B",0,0,300), row("A",0,80,300), row("C",0,600,300)]
            readonly property var grid: [row("B",0,0,100),row("A",160,0,100),row("C",280,0,100)]
            property var rows: first
            MotionHost {
                id: host
                anchors.fill: parent
                MotionReflow { id: flow; host: host }
                Repeater {
                    id: items
                    model: win.rows
                    delegate: Rectangle {
                        required property var modelData
                        readonly property rect box: flow.geometry(modelData.motionKey,
                            modelData.generation, modelData.rect)
                        x: box.x; y: box.y; width: box.width; height: box.height
                        color: modelData.motionKey === "A" ? "red" : "blue"
                    }
                }
            }
            function check(ok, where) {
                if (!ok) {
                    win.failed = true
                    console.error(where, flow.count, items.itemAt(0).box, items.itemAt(1).box)
                    Qt.quit()
                }
            }
            Timer {
                property int step: 0
                running: true; repeat: true; interval: 16
                onTriggered: {
                    if (step === 0) {
                        win.rows = win.sorted
                        win.check(flow.apply(win.first,win.sorted,win.area) && flow.count === 2
                            && items.itemAt(0).y === 80 && items.itemAt(1).y === 0, "sort")
                        win.check(!flow.apply(win.sorted,[win.sorted[0],win.sorted[0]],win.area)
                            && flow.count === 2, "duplicate")
                        step++
                    } else if (step === 1) {
                        let y = items.itemAt(1).y
                        if (y <= 1) return
                        win.check(y < 80 && items.itemAt(0).y < 80, "moving")
                        win.rows = win.grid
                        win.check(flow.apply(win.sorted,win.grid,win.area) && flow.count === 2
                            && items.itemAt(1).y >= y && items.itemAt(1).y < 80
                            && items.itemAt(1).width === 300 && items.itemAt(2).x === 280, "retarget")
                        step++
                    } else if (step === 2) {
                        const a = items.itemAt(1)
                        if (a.x <= 0) return
                        win.check(a.x < 160 && a.width < 300 && a.width > 100, "grid")
                        win.check(flow.geometry("A","2",win.area) === win.area, "recycled")
                        step++
                    } else if (host.activeCount === 0) {
                        win.check(items.itemAt(0).box === win.grid[0].rect
                            && items.itemAt(1).box === win.grid[1].rect, "settled")
                        win.check(flow.apply(win.grid,win.first,win.area) && host.activeCount === 2
                            && flow.apply(win.first,[],win.area) && flow.count === 0 && win.expectClear
                            && host.activeCount === 0 && host.issuedCount() === host.completedCount(), "clear")
                        win.passed = true
                        Qt.quit()
                    }
                }
            }
        }
    )", QUrl("qrc:/reflow.qml"));
    std::unique_ptr<QObject> window(example.create());
    if (window && argc > 2) window->setProperty("expectClear", false);
    if (!window) {
        qWarning() << example.errors();
        return 1;
    }
    QObject::connect(&engine, &QQmlEngine::quit, &app, &QCoreApplication::quit);
    QTimer::singleShot(3000, &app, &QCoreApplication::quit);
    app.exec();
    return warned || window->property("failed").toBool() || !window->property("passed").toBool();
}
