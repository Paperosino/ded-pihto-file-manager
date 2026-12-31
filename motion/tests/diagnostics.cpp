#include <QGuiApplication>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <memory>

class TimerProbe : public QObject {
public:
    QObject *overlay = nullptr;
    int ticks = 0;
    bool eventFilter(QObject *target, QEvent *event) override {
        if (event->type() == QEvent::Timer)
            for (auto *p = target; p; p = p->parent())
                if (p == overlay)
                    ++ticks;
        return false;
    }
};

static QString caption(QQuickItem *item) {
    if (item->property("text").isValid())
        return item->property("text").toString();
    for (auto *child : item->childItems()) {
        auto label = caption(child);
        if (!label.isEmpty())
            return label;
    }
    return {};
}

int main(int argc, char **argv) {
    QGuiApplication app(argc, argv);
    TimerProbe probe;
    app.installEventFilter(&probe);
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
            visible: true; width: 600; height: 300; color: "#222835"
            MotionHost {
                id: host
                anchors.fill: parent
                Component.onCompleted: trackGroup(path)
                MotionGroup { id: path }
                MotionDiagnostics {
                    objectName: "diagnostics"
                    anchors.fill: parent
                    host: host; group: path
                    owner: "preview"; generation: "17"
                }
            }
            function run(): void {
                path.morphPath(Qt.rect(40,100,100,60), Qt.rect(250,160,150,90), 8)
            }
            function stop(): void { path.cancel() }
            readonly property bool moving: path.running
        }
    )", QUrl("qrc:/diagnostics.qml"));
    std::unique_ptr<QObject> window(example.create());
    auto *win = qobject_cast<QQuickWindow *>(window.get());
    if (!win || !QTest::qWaitForWindowExposed(win)) {
        qWarning() << example.errors();
        return 1;
    }
    auto *overlay = win->findChild<QQuickItem *>("diagnostics");
    if (!overlay || overlay->property("active").toBool() || !overlay->childItems().isEmpty())
        return 2;
    probe.overlay = overlay;
    if (!QMetaObject::invokeMethod(win, "run") || !QTest::qWaitFor([&] {
            return !win->property("moving").toBool();
        }, 2500) || probe.ticks || !overlay->childItems().isEmpty())
        return 3;
    if (!overlay->setProperty("active", true) || !caption(overlay).contains("preview · g17 · #1 · Settled"))
        return 4;
    QMetaObject::invokeMethod(win, "run");
    if (!QTest::qWaitFor([&] {
            return caption(overlay).contains("#2 · Running")
                && overlay->childItems().first()->property("velocity").toPointF().x() >= 400;
        }, 800))
        return 5;
    const auto frame = win->grabWindow();
    if (argc > 2)
        frame.save(argv[2]);
    int cyan = 0, amber = 0;
    for (int y = 0; y < frame.height(); ++y)
        for (int x = 0; x < frame.width(); ++x) {
            const auto rgb = frame.pixel(x,y);
            cyan += rgb == 0xff50e4ff;
            amber += rgb == 0xffffbf45;
        }
    qInfo() << caption(overlay) << cyan << amber;
    if (cyan < 200 || amber < 5)
        return 6;
    QMetaObject::invokeMethod(win, "stop");
    if (!caption(overlay).contains("preview · g17 · #2 · Cancelled · (0, 0)"))
        return 7;
    overlay->setProperty("active", false);
    QCoreApplication::sendPostedEvents(nullptr, QEvent::DeferredDelete);
    return warned || probe.ticks || !overlay->childItems().isEmpty();
}
