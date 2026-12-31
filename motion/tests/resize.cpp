#include "host.h"
#include <QGuiApplication>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickWindow>
#include <QTest>
#include <memory>

class ResizeClock : public MotionHost {
    Q_OBJECT
public:
    Time at{};
    Time readTime() const override { return at; }
};

int main(int argc, char **argv) {
    QGuiApplication app(argc, argv);
    qmlRegisterType<ResizeClock>("Test.Clock",1,0,"ResizeClock");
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
            visible: true; width: 640; height: 360
            property bool showing: false
            property int sidebar: 0
            property real density: 1
            readonly property bool portrait: width < height
            readonly property rect box: morph.windowRect
            readonly property bool moving: morph.running
            readonly property bool fading: morph.fading
            ResizeClock {
                id: host
                anchors.fill: parent
                Item {
                    x: win.sidebar
                    Item {
                        id: tile
                        x: win.width / 8
                        y: win.height - height - 20
                        width: (win.portrait ? 64 : 96) * win.density
                        height: 64 * win.density
                    }
                }
                MotionAnchor { id: origin; item: tile; motionKey: "A"; generation: "1" }
                Item {
                    id: preview
                    x: win.sidebar + 24; y: 20 * win.density
                    width: win.width - x - 24; height: win.height - 2*y
                }
                MotionMorph {
                    id: morph
                    host: host; motionKey: "A"
                    sourceGeneration: "1"; sourceAnchors: [origin]
                    targetItem: preview
                    expanded: win.showing
                }
            }
        }
    )",QUrl("qrc:/resize.qml"));
    std::unique_ptr<QObject> window(example.create());
    auto *win = qobject_cast<QQuickWindow *>(window.get());
    if (!win || !QTest::qWaitForWindowExposed(win)) {
        qWarning() << example.errors();
        return 1;
    }
    auto *host = win->findChild<ResizeClock *>();
    if (!host || win->devicePixelRatio()!=QString::fromLatin1(argv[2]).toDouble())
        return 2;
    auto sample = [&](int ms) {
        host->at += std::chrono::milliseconds(ms);
        QMetaObject::invokeMethod(win,"afterAnimating");
        return win->property("box").toRectF();
    };
    auto relayout = [&](auto change) {
        const auto before = sample(32);
        const auto issued = host->issuedCount().toInt();
        change();
        QCoreApplication::processEvents();
        const auto after = sample(0);
        sample(0);
        qInfo() << win->size() << before << after << issued << host->issuedCount();
        return before==after && host->issuedCount().toInt()==issued+1
            && win->property("moving").toBool() && !win->property("fading").toBool();
    };
    win->setProperty("showing",true);
    sample(96);
    win->setProperty("showing",false);
    if (!relayout([&] { win->resize(400,640); })
        || !relayout([&] { win->setProperty("sidebar",72); })
        || !relayout([&] { win->setProperty("density",1.25); })
        || !relayout([&] { win->resize(800,480); }))
        return 3;
    if (sample(1000)!=QRectF(172,380,120,80) || host->activeCount())
        return 4;
    win->setProperty("showing",true);
    sample(1000);
    win->setProperty("showing",false);
    sample(96);
    win->setProperty("showing",true);
    if (!relayout([&] { win->resize(480,720); })
        || !relayout([&] { win->setProperty("sidebar",40); })
        || !relayout([&] { win->setProperty("density",1.5); })
        || !relayout([&] { win->resize(720,440); }))
        return 5;
    const auto final = sample(1000);
    qInfo() << "final preview" << final;
    return warned || final!=QRectF(64,30,632,380) || host->activeCount()
        || host->issuedCount()!=host->completedCount();
}

#include "resize.moc"
