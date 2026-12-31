#include <QGuiApplication>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickWindow>
#include <QPointer>
#include <QTimer>
#include <memory>

static std::unique_ptr<QQuickWindow> scene(QQmlEngine &engine) {
    QQmlComponent component(&engine);
    component.setData(R"(
        import QtQuick
        import Hics.Motion
        Window {
            width: 120; height: 80; visible: true
            property bool start: false
            property bool duplicate: false
            property bool ready: host.attached && tracked
            property bool tracked: false
            property real position: channel.value
            property bool moving: channel.active || offset.active
            MotionCoordinate { id: offset; target: start ? -125 : 0 }
            property real pixels: offset.value
            property bool rejected: other.active && other.item !== null && !other.item.attached
            function tryOther(w: QtObject): bool { return host.track(w.foreign) }
            property MotionScalar foreign: MotionScalar {}
            MotionScalar { id: channel; target: start ? 1 : 0 }
            MotionHost {
                id: host
                anchors.fill: parent
                Component.onCompleted: tracked = track(offset) && track(channel) && track(channel)
            }
            Loader {
                id: other
                active: duplicate
                sourceComponent: MotionHost {}
            }
        }
    )", QUrl());
    auto *root = component.create();
    if (!root)
        qCritical().noquote() << component.errorString();
    return std::unique_ptr<QQuickWindow>(qobject_cast<QQuickWindow *>(root));
}

int main(int argc, char **argv) {
    QGuiApplication app(argc, argv);
    QQmlEngine first, second;
    first.addImportPath(argv[1]);
    second.addImportPath(argv[1]);
    auto a = scene(first), b = scene(first), c = scene(second);
    for (auto *w : {a.get(), b.get(), c.get()})
        if (!w || !w->property("ready").toBool())
            return 1;
    a->setProperty("duplicate", true);
    if (!a->property("rejected").toBool())
        return 2;
    bool accepted = true;
    if (!QMetaObject::invokeMethod(a.get(), "tryOther", Q_RETURN_ARG(bool, accepted),
                                   Q_ARG(QObject*, c.get())) || accepted)
        return 3;
    auto position = [](auto &w) { return w->property("position").toDouble(); };
    double beforeB = 0, beforeC = 0;
    QTimer observe;
    QObject::connect(&observe, &QTimer::timeout, &app, [&] {
        if (a) {
            if (position(a) < 0.1 || position(b) <= 0 || position(c) <= 0)
                return;
            beforeB = position(b);
            beforeC = position(c);
            if (!a->property("moving").toBool() || !a->close())
                return app.exit(4);
            QPointer<QObject> old = a.get();
            a.reset();
            if (old)
                app.exit(5);
        } else if (!b->property("moving").toBool() && !c->property("moving").toBool()) {
            if (b->property("pixels").toDouble() != -125 || c->property("pixels").toDouble() != -125)
                return app.exit(8);
            qInfo() << "survivors" << beforeB << beforeC << "->" << position(b) << position(c);
            app.exit(beforeB < 1 && beforeC < 1 && position(b) == 1 && position(c) == 1 ? 0 : 6);
        }
    });
    for (auto *w : {a.get(), b.get(), c.get()})
        w->setProperty("start", true);
    observe.start(10);
    QTimer::singleShot(5000, &app, [&] { app.exit(7); });
    return app.exec();
}
