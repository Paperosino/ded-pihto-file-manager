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
            visible: true; width: 600; height: 240; color: "#ffffff"
            property int clicks: 0
            property int misses: 0
            property bool right: false
            function row(r: bool): var {
                return {motionKey:"action", generation:"1",
                        rect:r ? Qt.rect(450,144,122,56) : Qt.rect(24,28,92,44)}
            }
            function reverse(): bool {
                if (!flow.apply([row(right)], [row(!right)], Qt.rect(0,0,width,height)))
                    return false
                right = !right
                return true
            }
            MouseArea { anchors.fill: parent; onClicked: win.misses++ }
            FrameClock {
                id: clock; anchors.fill: parent
                MotionReflow { id: flow; host: clock }
                Button {
                    readonly property rect box: flow.geometry("action","1",win.row(win.right).rect)
                    x: box.x; y: box.y; width: box.width; height: box.height
                    scale: 0.8
                    background: Rectangle { color: "#286ab4" }
                    contentItem: Text {
                        text: "Open"; color: "white"
                        horizontalAlignment: Text.AlignHCenter
                        verticalAlignment: Text.AlignVCenter
                    }
                    onClicked: win.clicks++
                }
            }
        }
    )",QUrl("qrc:/movinghit.qml"));
    std::unique_ptr<QObject> window(example.create());
    auto *win=qobject_cast<QQuickWindow *>(window.get());
    if (!win || !QTest::qWaitForWindowExposed(win)) {
        qWarning() << example.errors();
        return 1;
    }
    auto *host=win->findChild<FrameClock *>();
    if (!host) return 2;
    if (qEnvironmentVariableIsSet("QT_SCALE_FACTOR")
        && !qFuzzyCompare(win->devicePixelRatio(),qEnvironmentVariable("QT_SCALE_FACTOR").toDouble())) return 11;
    // Obtain every click position from the rendered pixels, not flow.geometry.
    auto bounds=[&](const QImage &frame) {
        QRect r;
        for (int y=0;y<frame.height();++y)
            for (int x=0;x<frame.width();++x)
                if (frame.pixelColor(x,y)==QColor("#286ab4"))
                    r |= QRect(x,y,1,1);
        const qreal dpr=win->devicePixelRatio();
        return QRectF(r.x()/dpr,r.y()/dpr,r.width()/dpr,r.height()/dpr);
    };
    auto advance=[&](int elapsed) {
        host->at+=std::chrono::milliseconds(elapsed);
        QMetaObject::invokeMethod(win,"afterAnimating");
        return win->grabWindow();
    };
    auto click=[&](QPointF p,int clicks,int misses) {
        QTest::mouseClick(win,Qt::LeftButton,Qt::NoModifier,p.toPoint());
        return win->property("clicks").toInt()==clicks && win->property("misses").toInt()==misses;
    };
    const auto left=bounds(advance(0));
    if (left.width()<70 || left.center().x()>100 || !click(left.center(),1,0)) return 3;
    auto reverse=[&] {
        bool ok=false;
        return QMetaObject::invokeMethod(win,"reverse",Q_RETURN_ARG(bool,ok)) && ok;
    };
    if (!reverse()) return 4;
    const auto right=bounds(advance(1000));
    if (right.width()<94 || right.center().x()<500 || !click(right.center(),2,0)) return 5;
    for (int i=0;i<2;++i) {
        if (!reverse()) return 6;
        QImage frame;
        QRectF box;
        for (int j=0;j<24 && host->activeCount();++j) {
            frame=advance(10);
            box=bounds(frame);
            if (box.center().x()>230 && box.center().x()<350) break;
        }
        qInfo() << win->devicePixelRatio() << left << box << right;
        if (!host->activeCount() || box.width()<70 || box.center().x()<=230 || box.center().x()>=350)
            return 7;
        if (argc>2 && !i) frame.save(QString::fromLocal8Bit(argv[2]));
        const int c=2+2*i, m=3*i;
        if (!click(left.center(),c,m+1) || !click(right.center(),c,m+2)
            || !click({box.left()-5,box.center().y()},c,m+3)
            || !click(box.center(),c+1,m+3)
            || !click({box.right()-4,box.center().y()},c+2,m+3)) return 8;
        if (!host->activeCount() || bounds(advance(1000))!=(i ? right : left)) return 9;
    }
    return warned ? 10 : 0;
}
#include "movinghit.moc"
