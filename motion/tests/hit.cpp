#include "host.h"
#include <QGuiApplication>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickImageProvider>
#include <QQuickWindow>
#include <QTest>
#include <memory>

class FrameClock : public MotionHost {
    Q_OBJECT
public:
    Time at{};
    Time readTime() const override { return at; }
};

int main(int argc, char **argv) {
    QGuiApplication app(argc,argv);
    qmlRegisterType<FrameClock>("Test.Clock",1,0,"FrameClock");
    QQmlEngine engine;
    engine.addImportPath(argv[1]);
    bool warned=false;
    QObject::connect(&engine,&QQmlEngine::warnings,&app,[&](const auto &) { warned=true; });
    QQmlComponent example(&engine);
    example.setData(R"(
        import QtQuick
        import QtQuick.Controls.Basic
        import Test.Clock
        import Hics.Motion 1.0
        Window {
            id: win
            visible: true; width: 400; height: 480; color: "white"
            property bool open: false
            property bool reverse: false
            property real fraction: -1
            property int result: -1
            readonly property real length: panel.maskLength
            readonly property rect body: panel.bodyRect
            function start(): void {
                open=true
                rows.itemAt(0).forceActiveFocus()
            }
            MouseArea { anchors.fill: parent; onClicked: win.result=99 }
            FrameClock { id: clock; anchors.fill: parent }
            MotionBlob {
                id: panel; anchors.fill: parent
                anchor: Qt.rect(160,220,80,40)
                preferredEdge: win.reverse ? Qt.TopEdge : Qt.BottomEdge
                host: clock; expanded: win.open
                surfaceColor: "#333333"
                contentItem: Column {
                    Repeater {
                        id: rows
                        model: 4
                        Button {
                            required property int index
                            width: 160; height: 48
                            padding: 0; horizontalPadding: 0; verticalPadding: 0
                            onClicked: win.result=index
                            Keys.onReturnPressed: click()
                            contentItem: Rectangle { color: ["red","lime","blue","orange"][parent.index] }
                            background: Item {}
                        }
                    }
                }
            }
            Binding {
                target: panel; property: "revealProgress"
                when: win.fraction >= 0; value: win.fraction
            }
        }
    )",QUrl("qrc:/hit.qml"));
    std::unique_ptr<QObject> window(example.create());
    auto *win=qobject_cast<QQuickWindow *>(window.get());
    if (!win || !QTest::qWaitForWindowActive(win)) {
        qWarning() << example.errors();
        return 1;
    }
    auto mouse=[&](QPoint point,int expected) {
        win->setProperty("result",-1);
        QTest::mouseClick(win,Qt::LeftButton,Qt::NoModifier,point);
        if (win->property("result").toInt()==expected) return true;
        qWarning() << point << expected << win->property("result");
        return false;
    };
    if (!QMetaObject::invokeMethod(win,"start") || win->property("length").toReal()!=0) return 2;
    QTest::keyClick(win,Qt::Key_Return);
    if (win->property("result").toInt()!=0 || win->property("length").toReal()!=0) return 3;
    if (!mouse({200,282},99)) return 4;
    for (bool reverse : {false,true}) {
        win->setProperty("reverse",reverse);
        const int y=win->property("body").toRectF().top();
        for (int length : {48,72,96,144,192}) {
            win->setProperty("fraction",length/192.);
            if (win->property("length").toReal()!=length) return 5;
            const auto frame=win->grabWindow();
            if (argc>2 && length==48 && !reverse) frame.save(QString::fromLocal8Bit(argv[2]));
            const int start=reverse ? 192-length : 0;
            const int end=start+length;
            const QColor colors[]={"red","lime","blue","orange"};
            for (int dy : {start-1,start,start+1,end-2,end-1,end}) {
                const QPoint point(200,y+dy);
                const bool inside=dy>=start && dy<end;
                if (inside && frame.pixelColor(point)!=colors[dy/48]) return 6;
                if (!mouse(point,inside ? dy/48 : 99)) return 7;
            }
            const int middle=(start+end)/2;
            for (int x : {119,120,121,278,279,280}) {
                const bool inside=x>=120 && x<280;
                if (inside && frame.pixelColor(x,y+middle)!=colors[middle/48]) {
                    qWarning() << "edge" << x << y+middle << frame.pixelColor(x,y+middle) << colors[middle/48];
                    return 12;
                }
                if (!mouse({x,y+middle},inside ? middle/48 : 99)) return 13;
            }
            if (!mouse({200,reverse ? y+198 : y-6},99)
                || !mouse({117,y+(start+end)/2},99)
                || !mouse({280,y+(start+end)/2},99)) return 8;
        }
        const QPoint grab(200,y+(reverse ? 22 : 170));
        win->setProperty("result",-1);
        QTest::mousePress(win,Qt::LeftButton,Qt::NoModifier,grab);
        win->setProperty("fraction",0.25);
        QTest::mouseRelease(win,Qt::LeftButton,Qt::NoModifier,grab);
        if (win->property("result").toInt()!=-1) return 9;
        win->setProperty("fraction",1.);
        if (!mouse(grab,reverse ? 0 : 3)) return 10;
    }
    win->setProperty("open",false);
    if (!mouse({200,100},99)) return 14;
    return warned ? 11 : 0;
}
#include "hit.moc"
