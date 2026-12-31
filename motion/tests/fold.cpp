#include "host.h"
#include <QGuiApplication>
#include <QQmlComponent>
#include <QQmlEngine>
#include <vector>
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
        import Test.Clock
        import Hics.Motion 1.0
        Window {
            id: win
            visible: true; width: 440; height: 240; color: "white"
            property bool open: false
            readonly property real fraction: menu.progress
            readonly property rect box: menu.exposedBody
            readonly property bool moving: menu.running
            readonly property bool shown: menu.visible
            function move(): void {
                button.x = 300
                menu.attach("A",Qt.rect(button.x,20,60,40))
            }
            FrameClock { id: clock; anchors.fill: parent }
            Rectangle {
                id: button
                x: 80; y: 20; width: 60; height: 40
                color: "#882244"
            }
            MotionBlob {
                id: menu; anchors.fill: parent
                anchor: Qt.rect(80,20,60,40)
                host: clock; expanded: win.open
                surfaceColor: button.color
                contentItem: Item { implicitWidth: 160; implicitHeight: 140 }
                Component.onCompleted: attach("A",anchor)
            }
        }
    )",QUrl("qrc:/fold.qml"));
    std::unique_ptr<QObject> window(example.create());
    auto *win=qobject_cast<QQuickWindow *>(window.get());
    if (!win || !QTest::qWaitForWindowExposed(win)) {
        qWarning() << example.errors();
        return 1;
    }
    auto *host=win->findChild<FrameClock *>();
    if (!host) return 2;
    auto fraction=[&]{ return win->property("fraction").toDouble(); };
    auto advance=[&](int us) {
        host->at+=std::chrono::microseconds(us);
        QMetaObject::invokeMethod(win,"afterAnimating");
    };
    auto reverse=[&](bool open) {
        const auto frame=win->grabWindow();
        const auto value=fraction();
        const auto box=win->property("box").toRectF();
        win->setProperty("open",open);
        advance(0);
        return !frame.isNull() && frame==win->grabWindow()
            && value==fraction() && box==win->property("box").toRectF();
    };
    const auto empty=win->grabWindow();
    for (double goal : {0.05,0.10,0.30,0.75,0.95}) {
        win->setProperty("open",true);
        for (int n=0;n<2000 && fraction()<goal;++n) advance(100);
        const auto before=fraction();
        qInfo() << "reverse" << goal << before;
        if (before<goal || before-goal>0.002 || !reverse(false)) return 3;
        for (int n=0;n<300 && fraction()>=before*0.8;++n) advance(1000);
        if (fraction()<=0 || fraction()>=before*0.8 || !reverse(true)) return 4;
        advance(1000000);
        if (fraction()!=1 || win->property("moving").toBool()) return 5;
        if (!reverse(false)) return 6;
        advance(1000000);
        if (win->grabWindow()!=empty || host->activeCount() || win->property("shown").toBool()) return 7;
    }
    win->setProperty("open",true);
    advance(1000000);
    const auto full=win->grabWindow();
    const int fullShadow=255-full.pixelColor(110,17).red();
    if (fullShadow<=0 || !reverse(false)) return 8;
    advance(24000);
    if (!QMetaObject::invokeMethod(win,"move")) return 9;
    bool fading=false;
    for (int i=0;i<100 && win->property("moving").toBool();++i) {
        advance(5000);
        const auto frame=win->grabWindow();
        // Follow the current button without leaving a disconnected panel
        // or a strip at the original position.
        const int width=frame.width();
        std::vector<unsigned char> ink(width*frame.height());
        int count=0;
        for (int y=0;y<frame.height();++y) {
            for (int x=0;x<width;++x) {
                const auto color=frame.pixelColor(x,y);
                if (x<225 && color!=QColor(Qt::white)) return 10;
                if (color.green()<130 && color.red()>color.green()+40) {
                    ink[y*width+x]=1;
                    ++count;
                }
            }
        }
        if (fraction()>0.1 && count<=60*40) return 11;
        std::vector<QPoint> todo{{330,40}};
        while (!todo.empty()) {
            const QPoint point=todo.back();
            todo.pop_back();
            if (!frame.rect().contains(point)) continue;
            auto &pixel=ink[point.y()*width+point.x()];
            if (!pixel) continue;
            pixel=0;
            --count;
            for (auto delta : {QPoint(1,0),QPoint(-1,0),QPoint(0,1),QPoint(0,-1)})
                todo.push_back(point+delta);
        }
        if (count) {
            qWarning() << "detached pixels" << count << fraction();
            return 14;
        }
        if (fraction()>0.02 && fraction()<0.05) {
            if (255-frame.pixelColor(330,17).red()>=fullShadow) return 12;
            fading=true;
            if (argc>2) frame.save(QString::fromLocal8Bit(argv[2]));
        }
    }
    const auto end=win->grabWindow();
    for (int y=0;y<end.height();++y)
        for (int x=0;x<end.width();++x)
            if (end.pixelColor(x,y)!=(QRect(300,20,60,40).contains(x,y)
                ? QColor("#882244") : QColor(Qt::white))) return 13;
    return warned || !fading || host->activeCount() || host->issuedCount()!=host->completedCount();
}
#include "fold.moc"
