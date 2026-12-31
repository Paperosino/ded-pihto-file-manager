#include <QAccessible>
#include <QGuiApplication>
#include <QFont>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <memory>

int main(int argc, char **argv) {
    QGuiApplication app(argc,argv);
    QAccessible::setActive(true);
    QQmlEngine engine;
    engine.addImportPath(argv[1]);
    bool warned=false;
    QObject::connect(&engine,&QQmlEngine::warnings,&app,[&](const auto &) { warned=true; });
    QQmlComponent example(&engine);
    example.setData(R"(
        import QtQuick
        import QtQuick.Controls.Basic
        import Hics.Motion 1.0
        Window {
            id: win
            visible: true; width: 300; height: 360
            property bool open: true
            property int baseSize: 16
            property int chosen: -1
            readonly property bool dialog: panel.dialogVisible
            readonly property bool scroll: panel.scrollable
            readonly property rect body: panel.bodyRect
            readonly property int edge: panel.actualEdge

            MotionBlob {
                id: panel
                anchors.fill: parent
                anchor: Qt.rect(100, win.height/2 + 4,100,40)
                preferredEdge: Qt.BottomEdge
                expanded: win.open
                minimumBodyHeight: 128
                surfaceColor: "#25232c"
                dialogTitle: "Actions"
                onDismissRequested: win.open = false
                contentItem: Column {
                    Repeater {
                        id: commands
                        model: 10
                        Button {
                            required property int index
                            objectName: "command" + index
                            text: "Action " + (index+1)
                            Accessible.name: text
                            font.pixelSize: 2 * win.baseSize
                            width: 236; height: 64
                            onClicked: win.chosen = index
                        }
                    }
                }
            }
        }
    )",QUrl("qrc:/overflow.qml"));
    std::unique_ptr<QObject> window(example.create());
    auto *win=qobject_cast<QQuickWindow *>(window.get());
    if (!win || !QTest::qWaitForWindowActive(win)) {
        qWarning() << example.errors();
        return 1;
    }
    QPointer<QQuickItem> saved;
    int visits=0;
    for (bool dialog : {false,true,false,true}) {
        win->resize(300,dialog ? 240 : 360);
        if (!QTest::qWaitFor([&]{return win->property("dialog").toBool()==dialog;},1000)) return 2;
        if (!win->property("scroll").toBool() || win->property("edge").toInt()!=Qt::TopEdge) return 3;
        for (int attempts=0;attempts<13;++attempts) {
            if (win->activeFocusItem() && win->activeFocusItem()->objectName()=="command0") break;
            QTest::keyClick(win,Qt::Key_Tab);
        }
        auto *first=win->activeFocusItem();
        if (!first || first->objectName()!="command0") return 4;
        if (win->grabWindow().isNull()) return 16;
        const auto center=first->mapToScene(first->boundingRect().center());
        qInfo() << "wheel" << visits << center << first->isVisible();
        QWheelEvent wheel(center,win->mapToGlobal(center.toPoint()),{},{0,-120},
                          Qt::NoButton,Qt::NoModifier,Qt::NoScrollPhase,false);
        wheel.setTimestamp(1000 + visits * 500);
        QCoreApplication::sendEvent(win,&wheel);
        qInfo() << "accepted" << wheel.isAccepted();
        if (!QTest::qWaitFor([&]{
            return first->mapToScene(first->boundingRect().center()).y()<center.y()-1;
        },750)) return 15;
        for (int i=0;i<10;++i) {
            if (i) QTest::keyClick(win,Qt::Key_Tab);
            auto *item=win->activeFocusItem();
            if (!item || item->objectName()!="command"+QString::number(i)) {
                qWarning() << dialog << i << item;
                return 5;
            }
        }
        auto *last=win->activeFocusItem();
        if (visits++ && saved!=last) return 6;
        if (last->property("font").value<QFont>().pixelSize()!=32) return 14;
        saved=last;
        auto *iface=QAccessible::queryAccessibleInterface(last);
        if (iface) qInfo() << iface->role() << iface->text(QAccessible::Name); else qWarning() << "no interface";
        if (!iface || iface->role()!=QAccessible::Button || iface->text(QAccessible::Name)!="Action 10") return 7;
        bool foundDialog=false;
        for (auto *parent=iface->parent(); parent; parent=parent->parent()) {
            qInfo() << parent->role() << parent->text(QAccessible::Name);
            if (parent->role()==QAccessible::Dialog && parent->text(QAccessible::Name)=="Actions")
                foundDialog=true;
        }
        if (dialog!=foundDialog) return 13;
        QTest::keyClick(win,Qt::Key_Space);
        if (win->property("chosen").toInt()!=9) return 8;
        win->setProperty("chosen",-1);
        const auto frame=win->grabWindow();
        const auto box=last->mapRectToScene(last->boundingRect());
        qInfo() << dialog << box << win->property("body");
        if (argc>2) frame.save(QString::fromLocal8Bit(argv[2])+(dialog ? "-dialog.png" : "-panel.png"));
        if (!QRectF(QPointF(),win->size()).contains(box)
            || (!dialog && !win->property("body").toRectF().contains(box))) return 9;
        QTest::mouseClick(win,Qt::LeftButton,Qt::NoModifier,box.center().toPoint());
        if (win->property("chosen").toInt()!=9) return 10;
        win->setProperty("chosen",-1);
    }
    QTest::keyClick(win,Qt::Key_Escape);
    if (!QTest::qWaitFor([&]{return !win->property("open").toBool();},1000)) return 11;
    return warned ? 12 : 0;
}
