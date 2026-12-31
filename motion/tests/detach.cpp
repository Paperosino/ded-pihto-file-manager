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
        import QtQuick.Controls.Basic
        import Hics.Motion 1.0
        Window {
            id: win
            visible: true; width: 460; height: 320
            property bool opened: false
            property bool device: false
            property int dismissals: 0
            property string history: ""
            property var ticket
            readonly property string current: menu.targetKey
            ListModel {
                id: rows
                onCountChanged: {
                    const old = menu.targetKey
                    if (!old.length) return
                    for (let i=0; i<count; ++i)
                        if (get(i).uid === old) return
                    if (win.device && count)
                        menu.replaceLostTarget(old, get(0).uid, menu.anchor)
                    else
                        menu.detach(old)
                }
            }
            function openFile(): void {
                rows.append({uid:"report#1"})
                opened = menu.attach(rows.get(0).uid, menu.anchor)
            }
            function recreate(): void {
                rows.append({uid:"report#2"})
                opened = menu.attach(rows.get(0).uid, menu.anchor)
                menu.detach("report#1")
            }
            function devices(): void {
                device = true
                rows.append({uid:"usb#1"})
                rows.append({uid:"speakers#1"})
                opened = menu.attach(rows.get(0).uid, menu.anchor)
            }
            function late(): void {
                menu.replaceLostTarget("usb#1","unknown",menu.anchor)
            }
            function lose(): void { rows.remove(0) }
            function hold(): void { ticket = menu.beginCommand() }
            function send(): void { menu.invoke(ticket,"choose") }
            function cycle(): void { opened=false; opened=true }
            function invalid(): void {
                menu.replaceLostTarget(menu.targetKey,menu.targetKey,menu.anchor)
            }
            MotionBlob {
                id: menu; anchors.fill: parent
                anchor: Qt.rect(175,48,110,40)
                expanded: win.opened
                onDismissRequested: { win.dismissals++; win.opened=false }
                onCommandRequested: (key,cmd) => win.history += key + "/"
                contentItem: Column {
                    padding: 14
                    Button {
                        id: action; objectName: "action"
                        width: 170; height: 48
                        text: menu.targetKey
                        property var pressedTicket
                        onPressed: pressedTicket = menu.beginCommand()
                        onClicked: menu.invoke(pressedTicket,"choose")
                    }
                }
            }
        }
    )",QUrl("qrc:/detach.qml"));
    std::unique_ptr<QObject> window(example.create());
    auto *win=qobject_cast<QQuickWindow *>(window.get());
    if (!win || !QTest::qWaitForWindowExposed(win)) {
        qWarning() << example.errors();
        return 1;
    }
    auto call=[&](const char *name) {
        if (!QMetaObject::invokeMethod(win,name)) return false;
        QCoreApplication::processEvents();
        return true;
    };
    auto state=[&](QString key,int count,QString log) {
        qInfo() << win->property("current") << win->property("dismissals") << win->property("history");
        return win->property("current").toString()==key && win->property("dismissals").toInt()==count
            && win->property("history").toString()==log && win->property("opened").toBool()==!key.isEmpty();
    };
    if (!call("openFile") || !state("report#1",0,"") || !call("hold") || !call("lose")
        || !state("",1,"") || !call("recreate") || !call("send") || !state("report#2",1,"")) return 2;
    if (!call("hold") || !call("cycle") || !call("send") || !state("report#2",1,"")
        || !call("lose") || !state("",2,"")) return 3;
    if (!call("devices") || !state("usb#1",2,"") || !call("hold")) return 4;
    win->grabWindow();
    auto *button=win->findChild<QQuickItem *>("action");
    if (!button) return 10;
    const auto hit=button->mapToScene(button->boundingRect().center()).toPoint();
    QTest::mousePress(win,Qt::LeftButton,Qt::NoModifier,hit);
    if (!button->property("pressed").toBool() || !button->property("pressedTicket").isValid()) return 11;
    if (!call("lose") || !call("send") || !call("late")) return 5;
    QTest::mouseRelease(win,Qt::LeftButton,Qt::NoModifier,hit);
    if (!state("speakers#1",2,"")) return 6;
    auto frame=win->grabWindow();
    if (argc>2) frame.save(QString::fromLocal8Bit(argv[2]));
    QTest::mouseClick(win,Qt::LeftButton,Qt::NoModifier,hit);
    if (!state("speakers#1",2,"speakers#1/") || !call("lose") || !state("",3,"speakers#1/")) return 7;
    if (!call("devices") || !call("invalid") || !state("",4,"speakers#1/")) return 8;
    return warned || frame.isNull() ? 9 : 0;
}
