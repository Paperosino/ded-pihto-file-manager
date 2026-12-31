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
        import QtQuick.Controls.Basic
        import Hics.Motion 1.0
        ApplicationWindow {
            id: win
            visible: true
            width: 540; height: 360
            property bool showing: false
            property bool missing: false
            property int step: 0
            property int result: 0
            property bool touched: false
            MotionHost {
                id: host
                anchors.fill: parent
                Button {
                    id: source
                    x: 16; y: 30; width: 110; height: 40
                    text: "Preview"
                    enabled: false
                    onEnabledChanged: if (win.step && enabled) win.touched = true
                    onVisibleChanged: if (win.step && !visible) win.touched = true
                }
                Rectangle {
                    id: target
                    x: 130; y: 80; width: 320; height: 240
                    visible: win.showing
                    onVisibleChanged: if (win.step && visible !== win.showing) win.touched = true
                    onEnabledChanged: if (win.step && !enabled) win.touched = true
                }
                MotionMorph {
                    id: transition
                    host: host
                    motionKey: "demo/preview/1"
                    sourceItem: win.missing ? null : source
                    targetItem: target
                    expanded: win.showing
                    profile: MotionProfile.Spatial
                    cornerProfile: Qt.point(5, 20)
                    contentMode: MotionMorph.Contain
                    content: Component { Rectangle { width: 32; height: 16 } }
                }
            }
            Timer {
                interval: 8; repeat: true; running: win.result === 0
                onTriggered: {
                    if (win.touched || source.enabled || !source.visible || !target.enabled
                        || target.visible !== win.showing) { win.result = 2; return }
                    switch (win.step) {
                    case 0:
                        win.step++
                        win.showing = true
                        break
                    case 1:
                        const r = transition.windowRect
                        if (!transition.running || r.width <= 112) return
                        if (transition.fading || r.width >= 320 || r.x <= 16
                            || transition.radius <= 5 || transition.radius >= 20
                            || host.visualLayer.children.length !== 1
                            || !host.visualLayer.children[0].visible) { win.result = 3; return }
                        win.step++
                        break
                    case 2:
                        if (transition.running) return
                        win.missing = true
                        win.showing = false
                        if (!transition.fading || transition.windowRect.width !== 320) win.result = 4
                        win.step++
                        break
                    case 3:
                        if (transition.running) return
                        if (host.activeCount || host.visualLayer.children[0].visible) { win.result = 5; return }
                        transition.sourceRect = Qt.rect(12, 14, 80, 60)
                        transition.targetRect = Qt.rect(100, 120, 210, 140)
                        win.showing = true
                        if (transition.fading || transition.windowRect.width !== 80) win.result = 6
                        win.step++
                        break
                    case 4:
                        if (transition.windowRect.width <= 85) return
                        const before = transition.windowRect
                        transition.sourceRect = Qt.rect(0,0,0,0)
                        win.showing = false
                        if (!transition.fading || transition.windowRect !== before) win.result = 7
                        win.step++
                        break
                    case 5:
                        if (transition.running) return
                        transition.fallback = MotionMorph.Instant
                        win.showing = true
                        win.showing = false
                        if (transition.running || host.activeCount || win.touched
                            || host.completedCount() !== host.issuedCount()) win.result = 8
                        else win.result = 1
                        break
                    }
                }
            }
        }
    )", QUrl());
    std::unique_ptr<QObject> window(example.create());
    if (!window) {
        qCritical().noquote() << example.errorString();
        return 1;
    }
    QTimer observe;
    QObject::connect(&observe, &QTimer::timeout, &app, [&] {
        const int result = window->property("result").toInt();
        if (result || warned) {
            qInfo() << "morph step" << window->property("step").toInt() << "result" << result;
            app.exit(warned ? 9 : result == 1 ? 0 : result);
        }
    });
    observe.start(10);
    QTimer::singleShot(5000, &app, [&] {
        qWarning() << "morph stalled" << window->property("step");
        app.exit(10);
    });
    return app.exec();
}
