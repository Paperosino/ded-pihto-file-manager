#include <QGuiApplication>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickWindow>
#include <QTest>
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
            visible: true; width: 340; height: 200
            property string trace: ""
            property int owner: -1
            property bool bad: false
            property bool api: false
            property point last
            MotionDriver {
                id: driver
                x: 10; y: 20; width: 300; height: 170
                function record(kind, p, ms, id) {
                    if (kind === "B") win.owner = id
                    if (id !== win.owner || pointerId !== id || position !== p || timestamp !== ms
                        || active !== (kind === "B" || kind === "M")) win.bad = true
                    win.last = p
                    win.trace += kind
                }
                onBegan: (p, ms, id) => record("B", p, ms, id)
                onMoved: (p, ms, id) => record("M", p, ms, id)
                onReleased: (p, ms, id) => record("R", p, ms, id)
                onCancelled: (p, ms, id) => record("C", p, ms, id)
                Component.onCompleted: {
                    const a = Qt.point(2, 4)
                    const b = Qt.point(5, 6)
                    win.api = begin(a, 100, 8) && !begin(b, 101, 9)
                        && !update(b, 99, 8) && !release(a, 102, 9)
                        && update(b, 101, 8) && cancel(b, 102, 8)
                        && !release(a, 103, 8) && begin(a, 104, 0)
                        && release(b, 105, 0) && !active
                }
            }
        }
    )", QUrl("qrc:/driver.qml"));
    std::unique_ptr<QObject> window(example.create());
    auto *win = qobject_cast<QQuickWindow *>(window.get());
    if (!win || !QTest::qWaitForWindowExposed(win)) {
        qWarning() << example.errors();
        return 1;
    }
    auto check = [&](QString trace, QPointF end) {
        qInfo() << win->property("trace") << win->property("last") << win->property("bad");
        return !warned && !win->property("bad").toBool() && win->property("trace") == trace
            && win->property("last").toPointF() == end;
    };
    if (!win->property("api").toBool() || !check("BMCBR", {5,6}))
        return 2;
    auto mouse = [&](Qt::MouseEventSource source) {
        int ms = 200;
        for (auto type : {QEvent::MouseButtonPress, QEvent::MouseMove, QEvent::MouseButtonRelease}) {
            QPointF p(ms-150, 100);
            QMouseEvent event(type, p, p, win->mapToGlobal(p), type == QEvent::MouseMove ? Qt::NoButton
                : Qt::LeftButton, type == QEvent::MouseButtonRelease ? Qt::NoButton : Qt::LeftButton,
                Qt::NoModifier, source);
            event.setTimestamp(ms);
            ms += 20;
            QCoreApplication::sendEvent(win, &event);
        }
    };
    mouse(Qt::MouseEventNotSynthesized);
    if (!check("BMCBRBMR", {80,80}))
        return 3;
    auto *device = QTest::createTouchDevice();
    QTest::touchEvent(win, device).press(7, {50,60}, win);
    QTest::touchEvent(win, device).move(7, {110,90}, win);
    QTest::touchEvent(win, device).release(7, {120,100}, win);
    if (!check("BMCBRBMRBMR", {110,80}))
        return 4;
    mouse(Qt::MouseEventSynthesizedByQt);
    mouse(Qt::MouseEventSynthesizedBySystem);
    if (!check("BMCBRBMRBMR", {110,80}))
        return 5;
    mouse(Qt::MouseEventNotSynthesized);
    return !check("BMCBRBMRBMRBMR", {80,80});
}
