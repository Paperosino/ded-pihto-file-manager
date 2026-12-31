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
            visible: true
            width: 300; height: 200
            property int result: 0
            property bool recycled: false
            Item {
                id: viewport
                x: 10; y: 20; width: 100; height: 60; clip: true
                Item { id: tile; x: -10; y: 10; width: 40; height: 80 }
            }
            MotionAnchor { id: a; item: tile; motionKey: "host/grid/A/rect"; generation: "7" }
            ListView {
                id: list
                x: 130; width: 100; height: 60
                cacheBuffer: 0; reuseItems: true; model: Array.from({length: 200}, (_, i) => "asset-" + (199 - i))
                delegate: Item {
                    id: row
                    required property string modelData
                    width: 100; height: 30
                    property var before
                    MotionAnchor {
                        id: anchor
                        item: row
                        motionKey: "host/list/" + row.modelData + "/rect"
                        generation: "1"
                    }
                    ListView.onReused: {
                        if (before && before.available && before.motionKey !== anchor.motionKey
                            && before.token !== anchor.resolve().token && !anchor.isCurrent(before))
                            win.recycled = true
                    }
                    function remember() { before = anchor.resolve() }
                }
            }
            Component { id: factory; Item { width: 30; height: 30 } }
            Timer {
                interval: 16; running: true; repeat: true
                property int stage: 0
                property var last
                onTriggered: {
                    if (stage === 0) {
                        let s = a.resolve()
                        if (!s.available || s.window !== win || s.generation !== "7"
                            || s.rect !== Qt.rect(0,30,40,80) || s.visibleRect !== Qt.rect(10,30,30,50)
                            || !a.isCurrent(s)) return
                        a.motionKey = "host/grid/B/rect"
                        a.motionKey = s.motionKey
                        if (a.isCurrent(s)) return
                        s = a.resolve()
                        a.generation = "8"
                        a.generation = "7"
                        if (a.isCurrent(s)) return
                        viewport.opacity = 0
                        if (a.resolve().available) return
                        viewport.opacity = 1
                        tile.x = 150
                        if (a.resolve().available) return
                        let obj = factory.createObject(win.contentItem)
                        a.item = obj
                        last = a.resolve()
                        if (!a.isCurrent(last)) return
                        obj.destroy()
                        for (let i=0; i<2; ++i) list.itemAtIndex(i).remember()
                        stage++
                    } else {
                        if (a.item || a.resolve().available || a.isCurrent(last)) return
                        list.positionViewAtIndex(stage++ * 5, ListView.Beginning)
                        if (win.recycled) {
                            win.result = 1
                            stop()
                            Qt.quit()
                        }
                    }
                }
            }
        }
    )", QUrl("qrc:/anchor.qml"));
    std::unique_ptr<QObject> window(example.create());
    if (!window) {
        qWarning() << example.errors();
        return 1;
    }
    QObject::connect(&engine, &QQmlEngine::quit, &app, &QCoreApplication::quit);
    QTimer::singleShot(3000, &app, &QCoreApplication::quit);
    app.exec();
    return warned || window->property("result").toInt() != 1;
}
