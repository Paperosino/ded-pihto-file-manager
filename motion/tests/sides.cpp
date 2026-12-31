#include <QGuiApplication>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickWindow>
#include <QTest>
#include <memory>

int main(int argc, char **argv) {
    QGuiApplication app(argc,argv);
    QQmlEngine engine;
    engine.addImportPath(argv[1]);
    bool warned=false;
    QObject::connect(&engine,&QQmlEngine::warnings,&app,[&](const auto &) { warned=true; });
    QQmlComponent example(&engine);
    example.setData(R"(
        import QtQuick
        import Hics.Motion 1.0
        Window {
            id: win
            visible: true; width: 640; height: 480; color: "white"
            property bool rtl: false
            property bool useDefault: true
            property int side: 0
            property alias anchor: panel.anchor
            property alias available: panel.availableRect
            readonly property rect area: panel.workArea
            readonly property rect body: panel.bodyRect
            readonly property rect neck: panel.attachmentRect
            readonly property int edge: panel.actualEdge
            MotionBlob {
                id: panel; anchors.fill: parent
                Binding on layoutDirection { when: !win.useDefault; value: win.rtl ? Qt.RightToLeft : Qt.LeftToRight }
                preferredEdge: [Qt.TopEdge,Qt.BottomEdge,MotionBlob.Start,MotionBlob.End,
                                Qt.LeftEdge,Qt.RightEdge][win.side]
                availableRect: Qt.rect(-5,24,660,426)
                leftInset: 12; rightInset: 20; topInset: 8; bottomInset: 10
                anchor: Qt.rect(300,216,32,32)
                expanded: true
                surfaceColor: "#505050"
                contentItem: Item { implicitWidth: 140; implicitHeight: 100 }
            }
        }
    )",QUrl("qrc:/sides.qml"));
    std::unique_ptr<QObject> window(example.create());
    auto *win=qobject_cast<QQuickWindow *>(window.get());
    if (!win || !QTest::qWaitForWindowExposed(win)) {
        qWarning() << example.errors();
        return 1;
    }
    const QRectF area(12,32,608,408);
    if (win->property("area").toRectF()!=area) return 2;
    auto edge=[&] { return win->property("edge").toInt(); };
    win->setProperty("side",2);
    app.setLayoutDirection(Qt::RightToLeft);
    if (edge()!=Qt::RightEdge) return 7;
    app.setLayoutDirection(Qt::LeftToRight);
    if (edge()!=Qt::LeftEdge) return 8;
    win->setProperty("useDefault",false);
    int cases=0;
    for (bool rtl : {false,true}) {
        win->setProperty("rtl",rtl);
        const Qt::Edge wanted[]={Qt::TopEdge,Qt::BottomEdge,
            rtl ? Qt::RightEdge : Qt::LeftEdge,rtl ? Qt::LeftEdge : Qt::RightEdge,
            Qt::LeftEdge,Qt::RightEdge};
        for (int side=0;side<6;++side) {
            win->setProperty("side",side);
            for (auto pos : {QPoint(300,216),QPoint(12,32),QPoint(588,32),QPoint(588,408),QPoint(12,408)}) {
                const QRectF anchor(pos,QSize(32,32));
                win->setProperty("anchor",anchor);
                const auto body=win->property("body").toRectF();
                const auto neck=win->property("neck").toRectF();
                auto expected=wanted[side];
                if (pos.x()==12 && expected==Qt::LeftEdge) expected=Qt::RightEdge;
                if (pos.x()==588 && expected==Qt::RightEdge) expected=Qt::LeftEdge;
                if (pos.y()==32 && expected==Qt::TopEdge) expected=Qt::BottomEdge;
                if (pos.y()==408 && expected==Qt::BottomEdge) expected=Qt::TopEdge;
                if (edge()!=expected || !area.contains(body) || !area.contains(neck)
                    || body.size()!=QSizeF(140,100)) return 3;
                const auto frame=win->grabWindow();
                if (frame.isNull() || frame.pixelColor(body.center().toPoint())!=QColor("#505050")) return 4;
                for (int y=0;y<frame.height();++y) for (int x=0;x<frame.width();++x)
                    if (!area.contains(QPointF(x+.5,y+.5)) && frame.pixelColor(x,y)!=QColor(Qt::white))
                        return 5;
                ++cases;
            }
        }
    }
    // Exactly 112 dp below. The opposite side has ample space.
    win->setProperty("side",1);
    win->setProperty("anchor",QRectF(300,296,32,32));
    for (int delta : {0,-1,0,-1,-2,-1,-2,0}) {
        win->setProperty("available",QRectF(-5,24,660,426+delta));
        qInfo() << cases << delta << edge();
        const int expected=cases>=64 && cases<=66 ? Qt::TopEdge : Qt::BottomEdge;
        if (edge()!=expected || !win->property("area").toRectF().contains(win->property("body").toRectF()))
            return 6;
        ++cases;
    }
    win->setProperty("available",QRectF(0,0,640,8));
    return warned || edge()!=0 || !win->property("body").toRectF().isEmpty();
}
