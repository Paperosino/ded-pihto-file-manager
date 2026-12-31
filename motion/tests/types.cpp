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
    QGuiApplication app(argc, argv);
    qmlRegisterType<FrameClock>("Test.Clock",1,0,"FrameClock");
    QQmlEngine engine;
    engine.addImportPath(argv[1]);
    bool warned = false;
    QObject::connect(&engine,&QQmlEngine::warnings,&app,[&](const auto &) { warned = true; });
    QQmlComponent example(&engine);
    example.setData(R"(
        import QtQuick
        import Test.Clock
        import Hics.Motion 1.0
        Window {
            id: win
            visible: true; width: 400; height: 240; color: "black"
            property bool showing: false
            property string kind: "folder"
            property alias image: morph.image
            readonly property rect box: morph.windowRect
            readonly property bool moving: morph.running
            Component { id: symbol; Rectangle { color: "lime"; radius: 5 } }
            Component {
                id: supplied
                Rectangle {
                    width: 120; height: 80; color: "red"
                    Text { text: win.kind; anchors.centerIn: parent }
                }
            }
            FrameClock {
                id: host
                anchors.fill: parent
                Loader {
                    id: tile
                    x: 8; y: 8; width: 48; height: 48
                    sourceComponent: symbol
                    visible: morph.sourceVisible
                }
                Rectangle {
                    id: preview
                    x: 140; y: 60; width: 240; height: 160
                    visible: morph.targetVisible
                    color: "black"
                    MotionTypePlaceholder {
                        anchors.fill: parent
                        visible: morph.showingPlaceholder
                        typeName: morph.placeholderType
                        icon: symbol
                    }
                    Loader { anchors.fill: parent; active: !morph.showingPlaceholder; sourceComponent: supplied }
                }
                MotionMorph {
                    id: morph
                    host: host; motionKey: win.kind
                    sourceItem: tile; targetItem: preview
                    expanded: win.showing
                    surfaceColor: "black"
                    contentMode: MotionMorph.Contain
                    content: supplied
                    placeholderType: win.kind === "unknown" ? "Формат <XYZ>" : ""
                    placeholderIcon: symbol
                }
            }
        }
    )",QUrl("qrc:/types.qml"));
    QRectF reference;
    for (const auto kind : {"folder","file","text","video","PDF","unknown"}) {
        std::unique_ptr<QObject> window(example.createWithInitialProperties({{"kind",QString::fromLatin1(kind)}}));
        auto *win = qobject_cast<QQuickWindow *>(window.get());
        if (!win || !QTest::qWaitForWindowExposed(win)) {
            qWarning() << example.errors();
            return 1;
        }
        auto *host = win->findChild<FrameClock *>();
        if (!host) return 2;
        const bool unknown = win->property("kind").toString()=="unknown";
        if (unknown) {
            QImage stale(64,64,QImage::Format_RGB32);
            stale.fill(Qt::red);
            if (!win->setProperty("image",stale)) return 3;
        }
        auto check = [&](int elapsed, bool moving, bool label) {
            host->at += std::chrono::milliseconds(elapsed);
            QMetaObject::invokeMethod(win,"afterAnimating");
            const auto frame = win->grabWindow().convertToFormat(QImage::Format_RGB32);
            int green=0, red=0, white=0;
            for (int y=0;y<frame.height();++y) {
                auto pixels = reinterpret_cast<const QRgb *>(frame.constScanLine(y));
                for (int x=0;x<frame.width();++x) {
                    const auto p=pixels[x];
                    green += p==qRgb(0,255,0);
                    red += p==qRgb(255,0,0);
                    white += qRed(p)>90 && qGreen(p)>90 && qBlue(p)>90;
                }
            }
            qInfo() << kind << elapsed << green << red << white << win->property("box");
            if (unknown && moving && argc>2 && win->property("showing").toBool())
                frame.save(QString::fromLocal8Bit(argv[2]));
            if (win->property("moving").toBool()!=moving) return false;
            return unknown ? green>100 && !red && (label ? white>10 : !white) : red>100;
        };
        if (unknown && !check(0,false,false)) return 4;
        win->setProperty("showing",true);
        if (!check(120,true,true)) return 5;
        const QRectF box=win->property("box").toRectF();
        if (reference.isNull()) reference=box;
        if (box!=reference || box.width()<=48 || box.width()>=240) return 6;
        if (!check(1200,false,true)) return 7;
        win->setProperty("showing",false);
        if (!check(50,true,true)) return 8;
        if (unknown && !check(1200,false,false)) return 9;
    }
    return warned ? 10 : 0;
}

#include "types.moc"
