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
        import Test.Clock
        import Hics.Motion 1.0
        Window {
            id: win
            visible: true; width: 520; height: 440; color: "black"
            property bool showing: false
            property bool perspective: false
            property bool anchored: false
            readonly property bool fading: morph.fading
            readonly property rect box: morph.windowRect
            FrameClock {
                id: host
                anchors.fill: parent
                Item {
                    objectName: "outer"
                    x: 90; y: 80; width: 300; height: 260
                    clip: true
                    Flickable {
                        objectName: "view"
                        x: 40; y: 48; width: 240; height: 160
                        scale: 1.25; rotation: 23; clip: true
                        contentWidth: 420; contentHeight: 600
                        contentX: 60; contentY: 120
                        Item {
                            id: tile; objectName: "tile"
                            x: 40; y: 100; width: 160; height: 110
                            transform: Rotation {
                                axis.y: 1; axis.z: 0
                                angle: win.perspective ? 40 : 0
                            }
                        }
                        Item {
                            id: preview
                            x: 50; y: 110; width: 300; height: 220
                        }
                    }
                }
                MotionAnchor { id: origin; item: tile; motionKey: "clip"; generation: "1" }
                MotionMorph {
                    id: morph
                    host: host; motionKey: "clip"
                    sourceGeneration: win.anchored ? "1" : ""
                    sourceAnchors: win.anchored ? [origin] : []
                    sourceItem: tile; targetItem: preview
                    expanded: win.showing
                    cornerProfile: Qt.point(0,0)
                    surfaceColor: "red"
                }
            }
        }
    )",QUrl("qrc:/coordinates.qml"));
    std::unique_ptr<QObject> window(example.create());
    auto *win=qobject_cast<QQuickWindow *>(window.get());
    if (!win || !QTest::qWaitForWindowExposed(win)) {
        qWarning() << example.errors();
        return 1;
    }
    auto *host=win->findChild<FrameClock *>();
    auto *view=win->findChild<QQuickItem *>("view");
    auto *outer=win->findChild<QQuickItem *>("outer");
    if (!host || !view || !outer) return 2;
    auto advance=[&](int ms) {
        host->at+=std::chrono::milliseconds(ms);
        QMetaObject::invokeMethod(win,"afterAnimating");
    };
    auto *tile=win->findChild<QQuickItem *>("tile");
    if (!tile) return 7;
    auto visibleTile=[&] {
        auto polygon=[](QQuickItem *item) {
            QPolygonF result;
            for (const QPointF &corner : QPolygonF(item->boundingRect()))
                result << item->mapToScene(corner);
            return result;
        };
        return polygon(tile).intersected(polygon(view)).intersected(polygon(outer)).boundingRect();
    };
    for (bool anchored : {false,true}) {
        win->setProperty("anchored",anchored);
        win->setProperty("perspective",false);
        view->setProperty("contentY",120);
        win->setProperty("showing",true);
        const auto initial=win->property("box").toRectF();
        qInfo() << "initial" << initial;
        if (win->property("fading").toBool() || initial.isEmpty() || initial!=visibleTile()) return 3;
        for (int step=0;step<7;++step) {
            if (step==3) view->setProperty("contentY",150);
            if (step==4) win->setProperty("showing",false);
            advance(24);
            const auto frame=win->grabWindow();
            if (argc>2 && step==2) frame.save(QString::fromLocal8Bit(argv[2]));
            int red=0, leaks=0, absent=0;
            const auto box=win->property("box").toRectF();
            for (int y=0;y<frame.height();++y) {
                for (int x=0;x<frame.width();++x) {
                    const QPointF point=(QPointF(x,y)+QPointF(.5,.5))/win->devicePixelRatio();
                    const auto inside=[&](double margin) {
                        for (auto *item : {view,outer})
                            if (!item->boundingRect().adjusted(margin,margin,-margin,-margin)
                                    .contains(item->mapFromScene(point))) return false;
                        return box.adjusted(margin,margin,-margin,-margin).contains(point);
                    };
                    if (frame.pixelColor(x,y).red()>128) {
                        ++red;
                        if (!inside(-1)) ++leaks;
                    } else if (inside(1)) ++absent;
                }
            }
            qInfo() << anchored << step << box << red << leaks << absent;
            if (red<500 || leaks || absent || win->property("fading").toBool()) return 4;
        }
        advance(1200);
        if (initial==win->property("box").toRectF() || win->property("box").toRectF()!=visibleTile()) return 5;
        win->setProperty("perspective",true);
        win->setProperty("showing",true);
        if (!win->property("fading").toBool()) return 6;
        advance(1200);
        win->setProperty("showing",false);
        advance(1200);
    }
    return warned || host->activeCount();
}

#include "coordinates.moc"
