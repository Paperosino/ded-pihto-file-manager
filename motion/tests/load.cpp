#include <QElapsedTimer>
#include <QTimer>
#include <QGuiApplication>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickItem>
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
            visible: true; width: 420; height: 320
            property string request
            property string old
            property bool rejected: false
            property int starts: 0
            onMovingChanged: if (moving) starts++
            readonly property string label: caption.text
            readonly property bool moving: menu.running
            readonly property bool open: menu.expanded && menu.progress === 1
            readonly property bool pending: loader.pending
            MotionHost { id: host; anchors.fill: parent }
            MotionLoad { id: loader }
            MotionBlob {
                id: menu; anchors.fill: parent
                anchor: Qt.rect(180, 36, 60, 36)
                host: host
                contentItem: Item {
                    implicitWidth: 220; implicitHeight: 100
                    Text {
                        id: caption
                        anchors.centerIn: parent
                        color: "white"
                        text: {
                            switch (loader.phase) {
                            case MotionLoad.Loading: return "Loading"
                            case MotionLoad.Slow: return "Still loading"
                            case MotionLoad.Empty: return "No results"
                            case MotionLoad.Failed: return "Load failed"
                            case MotionLoad.Cancelled: return "Cancelled"
                            case MotionLoad.Ready: return "Ready"
                            default: return "Idle"
                            }
                        }
                    }
                }
            }
            Item { id: recipient }
            function begin(): void {
                menu.expanded = true
                request = loader.begin(recipient, 250)
            }
            function cancel(): void { old = request; loader.cancel() }
            function hide(): void { recipient.visible = false }
            function stale(): void {
                rejected = !loader.finish(old,false) && !loader.fail(old)
            }
            function empty(): bool { return loader.finish(request,true) }
            function error(): bool { return loader.fail(request) }
            function success(): bool { return loader.finish(request,false) }
        }
    )",QUrl("qrc:/load.qml"));
    std::unique_ptr<QObject> window(example.create());
    auto *win=qobject_cast<QQuickWindow *>(window.get());
    if (!win || !QTest::qWaitForWindowExposed(win)) {
        qWarning() << example.errors();
        return 1;
    }
    auto call=[&](const char *name) { return QMetaObject::invokeMethod(win,name); };
    auto deliver=[&](const char *name) {
        bool accepted=false;
        return QMetaObject::invokeMethod(win,name,Q_RETURN_ARG(bool,accepted)) && accepted;
    };
    auto state=[&](const char *text,bool pending=false) {
        return win->property("label").toString()==text && win->property("pending").toBool()==pending;
    };
    auto settled=[&] { return win->property("open").toBool() && !win->property("moving").toBool(); };
    QElapsedTimer clock;
    clock.start();
    if (!state("Idle") || !call("begin") || !state("Loading",true) || !win->property("moving").toBool()) return 2;
    bool arrived=false;
    QTimer::singleShot(5000,Qt::PreciseTimer,win,[&] { arrived=deliver("success"); });
    if (!QTest::qWaitFor([&]{return settled() && state("Still loading",true);},2000)) return 3;
    qInfo()<<"settled while waiting" <<clock.elapsed();
    const auto frame=win->grabWindow();
    if (frame.isNull() || (argc>2 && !frame.save(QString::fromLocal8Bit(argv[2])))) return 4;
    if (!QTest::qWaitFor([&]{return arrived;},6500) || clock.elapsed()<5000 || !state("Ready") || !settled()) return 5;
    qInfo()<<"response" <<clock.elapsed();
    if (!call("begin") || !deliver("empty") || !state("No results") || deliver("success")) return 6;
    if (!call("begin") || !deliver("error") || !state("Load failed") || !settled()) return 7;
    if (!call("begin") || !call("cancel") || !state("Cancelled") || !call("begin")
        || !call("stale") || !win->property("rejected").toBool() || !state("Loading",true)
        || !deliver("success") || !state("Ready") || !settled()) return 8;
    if (!call("begin") || !call("hide") || !state("Cancelled") || deliver("success")) return 9;
    return warned || win->property("starts").toInt()!=1 ? 10 : 0;
}
