#include <QGuiApplication>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickWindow>
#include <QTimer>
#include <memory>

int main(int argc, char **argv) {
    QGuiApplication app(argc, argv);
    QQmlEngine engine;
    engine.addImportPath(argv[1]);
    QQmlComponent example(&engine);
    example.setData(R"(
        import QtQuick
        import Hics.Motion 1.0
        Window {
            id: win
            width: 140; height: 40; visible: true; color: "black"
            property bool selected: false
            property bool plain: false
            property string order: ""
            property int samples: 0
            property bool valid: false
            readonly property bool moving: spring.active
            readonly property real progress: spring.value
            readonly property string currentId: spring.requestId
            MotionHost {
                id: host
                anchors.fill: parent
                Component.onCompleted: track(spring)
                MotionScalar {
                    id: spring
                    target: win.selected ? 1 : 0
                    onTargetChanged: win.order += target === 1 ? "1" : "0"
                    onSampled: ++win.samples
                }
                Rectangle {
                    width: 20; height: 20; color: "red"
                    transform: MotionOffset { channel: spring; travel: Qt.point(100, 0) }
                }
                Rectangle {
                    width: 20; height: 20; color: "red"; y: 20
                    x: win.plain ? 100 : 0
                }
            }
            function burst(): void {
                const count = samples
                const x = spring.value
                const v = spring.velocity
                for (let i = 0; i < 50; ++i) {
                    plain = !plain
                    selected = !selected
                    if (spring.target !== (plain ? 1 : 0) || spring.requestId !== String(i + 2)
                        || spring.value !== x || spring.velocity !== v || samples !== count)
                        return
                }
                valid = true
            }
            function balanced(): bool {
                if (host.issuedCount() !== "51" || host.completedCount() !== "51"
                    || host.outcome("51") !== "Settled")
                    return false
                for (let i = 1; i <= 50; ++i)
                    if (host.outcome(String(i)) !== "Superseded")
                        return false
                return true
            }
        }
    )", QUrl());
    std::unique_ptr<QObject> root(example.create());
    auto *win = qobject_cast<QQuickWindow *>(root.get());
    if (!win) {
        qCritical().noquote() << example.errorString();
        return 1;
    }
    win->setProperty("plain", true);
    win->setProperty("selected", true);
    QTimer observe;
    QObject::connect(&observe, &QTimer::timeout, win, [&, sent = false, checks = 0]() mutable {
        const double t = win->property("progress").toDouble();
        if (!sent) {
            if (t <= 0.1 || t >= 0.9)
                return;
            if (!QMetaObject::invokeMethod(win, "burst") || !win->property("valid").toBool())
                return app.exit(2);
            sent = true;
        }
        if (win->property("order").toString() != "1" + QString("01").repeated(25)
            || win->property("currentId").toString() != "51" || !win->property("plain").toBool())
            return app.exit(3);
        if (win->property("moving").toBool()) {
            if (checks)
                app.exit(4);
            return;
        }
        bool balanced = false;
        if (t != 1 || !QMetaObject::invokeMethod(win, "balanced", Q_RETURN_ARG(bool, balanced)) || !balanced)
            return app.exit(5);
        const auto image = win->grabWindow();
        const auto pixel = [&](int x, int y) {
            return image.pixelColor(qRound(x * image.devicePixelRatio()), qRound(y * image.devicePixelRatio()));
        };
        if (image.isNull() || pixel(110, 30) != QColor(Qt::red) || pixel(10, 30) != QColor(Qt::black))
            return app.exit(6);
        for (int x = 5; x < 140; x += 10)
            if (pixel(x, 10) != pixel(x, 30))
                return app.exit(7);
        if (++checks == 3) {
            qInfo() << "50 ordered toggles, no intermediate sample, 51 receipts, 3 matching frames";
            app.quit();
        }
    });
    observe.start(10);
    QTimer::singleShot(5000, &app, [&] { app.exit(8); });
    return app.exec();
}
