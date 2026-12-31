#include <QDrag>
#include <QGuiApplication>
#include <QMimeData>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickWindow>
#include <QQuickItem>
#include <QStyleHints>
#include <QTest>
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
            id: root
            visible: true; width: 420; height: 320
            property string trace: ""
            property alias offset: scroll.contentY
            function handoff(): bool { return driver.takeSystemDrag() }
            Flickable {
                id: scroll
                anchors.fill: parent
                contentHeight: 900
                flickableDirection: Flickable.VerticalFlick
                MotionDriver {
                    id: driver
                    objectName: "driver"
                    width: 420; height: 900
                    routing: MotionDriver.Horizontal
                    onBegan: root.trace += "B"
                    onReleased: root.trace += dragging ? "D" : "T"
                    onCancelled: root.trace += "C"
                }
            }
        }
    )", QUrl("qrc:/gestures.qml"));
    std::unique_ptr<QObject> window(example.create());
    auto *win = qobject_cast<QQuickWindow *>(window.get());
    if (!win || !QTest::qWaitForWindowExposed(win)) return 1;
    auto *driver = win->findChild<QQuickItem *>("driver");
    if (!driver) return 2;
    auto check = [&](QString expected) {
        qInfo() << win->property("trace") << win->property("offset");
        return !warned && !driver->property("active").toBool() && !driver->property("dragging").toBool()
            && win->property("trace").toString() == expected;
    };
    const int threshold = app.styleHints()->startDragDistance();
    const QPoint start(60,200), end = start + QPoint(threshold+24,0);
    auto press = [&] { QTest::mousePress(win, Qt::LeftButton, {}, start); };
    auto drag = [&] { press(); QTest::mouseMove(win,end); };
    auto release = [&](QPoint p) { QTest::mouseRelease(win, Qt::LeftButton, {}, p); };
    press();
    release(start+QPoint(threshold/2,0));
    drag();
    release(end);
    if (!check("BTBD")) return 3;
    drag();
    driver->ungrabMouse();
    if (!check("BTBDBC")) return 14;
    release(end);
    if (!check("BTBDBC")) return 4;
    drag();
    QTest::keyClick(win,Qt::Key_Escape);
    if (!check("BTBDBCBC")) return 15;
    release(end);
    if (!check("BTBDBCBC")) return 5;
    drag();
    release({460,120});
    if (!check("BTBDBCBCBC")) return 6;
    auto *device = QTest::createTouchDevice();
    QTest::touchEvent(win,device).press(0,start,win);
    QTest::touchEvent(win,device).move(0,end,win);
    QTest::touchEvent(win,device).stationary(0).press(1,{180,160},win);
    if (!check("BTBDBCBCBCBC")) return 16;
    QTest::touchEvent(win,device).release(0,end,win).release(1,{180,160},win);
    if (!check("BTBDBCBCBCBC")) return 7;
    drag();
    bool taken = false;
    if (!QMetaObject::invokeMethod(win,"handoff",Q_RETURN_ARG(bool,taken)) || !taken) return 8;
    if (!QMetaObject::invokeMethod(win,"handoff",Q_RETURN_ARG(bool,taken)) || taken) return 9;
    auto *native = new QDrag(win);
    auto *mime = new QMimeData;
    mime->setText("test");
    native->setMimeData(mime);
    const bool nativeLoop = app.arguments().contains("--xcb-cancel");
    if (nativeLoop && app.platformName() != "xcb") return 18;
    bool escapeDelivered = false;
    QTimer::singleShot(0,win,[&] {
        escapeDelivered = true;
        QTest::keyClick(win,Qt::Key_Escape);
    });
    if (native->exec(Qt::CopyAction)!=Qt::IgnoreAction) return 10;
    if (nativeLoop && !escapeDelivered) return 19;
    qInfo() << app.platformName() << "IgnoreAction, Escape in event loop" << escapeDelivered;
    // Offscreen can refuse immediately. Drain the pending key before a new press.
    QCoreApplication::processEvents();
    if (!escapeDelivered) return 20;
    release(end);
    if (!check("BTBDBCBCBCBCBC")) return 11;
    press();
    release(start);
    if (!check("BTBDBCBCBCBCBCBT")) return 12;
    press();
    for (int y : {170,140,110,80,50})
        QTest::mouseMove(win,{60,y},10);
    release({60,50});
    if (!check("BTBDBCBCBCBCBCBTBC") || win->property("offset").toReal()<=0) return 13;
    // With no new press, the native completion must never claim another handoff.
    if (!QMetaObject::invokeMethod(win,"handoff",Q_RETURN_ARG(bool,taken)) || taken) return 17;
    return 0;
}
