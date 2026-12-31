#include <QGuiApplication>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QTimer>
#include <memory>

int main(int argc, char **argv) {
    QGuiApplication app(argc, argv);
    QQmlEngine engine;
    bool warned = false;
    QObject::connect(&engine, &QQmlEngine::warnings, &app, [&](const auto &) { warned = true; });
    engine.addImportPath(argv[1]);
    QQmlComponent example(&engine);
    example.setData(R"(
        import QtQuick
        import Hics.Motion 1.0
        Window {
            id: root
            width: 240; height: 100; visible: true
            property bool opened: false
            property bool off: false
            property int receipts: 0
            property bool invalid: false
            readonly property real progress: spring.value
            readonly property real grouped: group.snapshot.geometry
            MotionHost {
                id: host
                policy: root.off ? MotionPolicy.Off : MotionPolicy.Full
                anchors.fill: parent
                Component.onCompleted: {
                    track(spring)
                    trackGroup(group)
                }
                onRequestFinished: function(id, result) {
                    root.receipts++
                    if (result !== "Skipped" || spring.active || group.running)
                        root.invalid = true
                }
                MotionScalar { id: spring; target: root.opened ? 1 : 0 }
                MotionGroup { id: group }
                Rectangle { width: spring.value * 200; height: 50 }
                Text { text: group.snapshot.caption; opacity: group.snapshot.text }
            }
            function toggle(): void {
                opened = !opened
                const v = opened ? 1 : 0
                group.retarget({geometry:v, mask:v, background:v, text:v, actions:v}, "open", 250)
            }
            function exact(count: int): bool {
                const f = group.snapshot
                const v = opened ? 1 : 0
                return !invalid && receipts === count && !group.running && !spring.active
                    && spring.value === v && spring.velocity === 0 && f.geometry === v
                    && f.background === v && f.mask === v && f.actions === v && f.text === v
                    && f.caption === (opened ? "open" : "") && host.issuedCount() === String(count)
                    && host.completedCount() === String(count)
            }
        }
    )", QUrl());
    std::unique_ptr<QObject> win(example.create());
    if (!win) {
        qCritical().noquote() << example.errorString();
        return 1;
    }
    auto toggle = [&] { return QMetaObject::invokeMethod(win.get(), "toggle"); };
    auto exact = [&](int count) {
        bool ok = false;
        return !warned && QMetaObject::invokeMethod(win.get(), "exact", Q_RETURN_ARG(bool, ok),
                                                   Q_ARG(int, count)) && ok;
    };
    if (!toggle())
        return 2;
    int phase = 0;
    QTimer observe;
    QObject::connect(&observe, &QTimer::timeout, &app, [&] {
        if (phase == 2) {
            if (!exact(8))
                app.exit(3);
            return;
        }
        const double x = win->property("progress").toDouble();
        const double y = win->property("grouped").toDouble();
        if (x < 0.15 || x > 0.85 || y < 0.15 || y > 0.85)
            return;
        qInfo() << "switch" << phase << x << y;
        win->setProperty("off", true);
        if (!exact(phase == 0 ? 2 : 4))
            return app.exit(4);
        if (phase == 0) {
            ++phase;
            win->setProperty("off", false);
            if (!exact(2) || !toggle())
                app.exit(5);
            return;
        }
        if (!toggle() || !exact(6) || !toggle() || !exact(8))
            return app.exit(6);
        ++phase;
        win->setProperty("off", false);
        QTimer::singleShot(500, &app, [&] { app.exit(exact(8) ? 0 : 7); });
    });
    observe.start(10);
    QTimer::singleShot(5000, &app, [&] { app.exit(8); });
    return app.exec();
}
