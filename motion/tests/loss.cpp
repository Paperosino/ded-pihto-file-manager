#include "host.h"
#include <QGuiApplication>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickWindow>
#include <QTest>
#include <memory>

class LossClock : public MotionHost {
    Q_OBJECT
public:
    Time at{};
    Time readTime() const override { return at; }
};

int main(int argc, char **argv) {
    QGuiApplication app(argc, argv);
    qmlRegisterType<LossClock>("Test.Clock",1,0,"LossClock");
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
            visible: true; width: 500; height: 320; color: "#101010"
            property bool showing: true
            readonly property bool fading: morph.fading
            readonly property bool moving: morph.running
            readonly property rect box: morph.windowRect
            readonly property real scroll: view.contentY
            Window {
                id: other
                visible: true; width: 240; height: 200
                Item { id: foreign; width: 120; height: 60 }
            }
            LossClock {
                id: host
                anchors.fill: parent
                Flickable {
                    id: view
                    width: 120; height: 120; clip: true
                    contentHeight: 800
                    Loader {
                        id: row
                        width: 120; height: 60
                        sourceComponent: Rectangle {
                            color: locator.motionKey === "A" ? "blue" : "red"
                        }
                    }
                }
                MotionAnchor {
                    id: locator
                    item: row.item; motionKey: "A"; generation: "7"
                }
                MotionMorph {
                    id: morph
                    host: host; motionKey: "A"
                    sourceGeneration: "7"; sourceAnchors: [locator]
                    targetRect: Qt.rect(220,100,240,160)
                    expanded: win.showing
                    surfaceColor: "lime"
                }
            }
            function lose(n: int): void {
                switch(n) {
                case 0: row.active = false; break
                case 1: view.contentY = 250; break
                case 2: locator.motionKey = "B"; break
                case 3: locator.item = foreign; break
                case 4: row.visible = false; break
                case 5: locator.generation = "8"; locator.generation = "7"; break
                case 6: morph.sourceAnchors = []; break
                case 7: locator.invalidate(); break
                }
            }
        }
    )",QUrl("qrc:/loss.qml"));
    for (int n=0;n<8;++n) {
        std::unique_ptr<QObject> window(example.create());
        auto *win = qobject_cast<QQuickWindow *>(window.get());
        if (!win || !QTest::qWaitForWindowExposed(win)) {
            qWarning() << example.errors();
            return 1;
        }
        auto *host = win->findChild<LossClock *>();
        if (!host)
            return 2;
        auto advance = [&](int ms) {
            host->at += std::chrono::milliseconds(ms);
            QMetaObject::invokeMethod(win,"afterAnimating");
            return win->grabWindow();
        };
        win->setProperty("showing",false);
        advance(48);
        auto box = [&] { return win->property("box").toRectF(); };
        const auto frozen = box();
        qInfo() << n << frozen;
        if (frozen.x()<=0 || frozen.x()>=220 || win->property("fading").toBool()
            || !QMetaObject::invokeMethod(win,"lose",Q_ARG(int,n)))
            return 3;
        const auto frame = advance(16);
        const auto sample = frozen.center().toPoint();
        const int green = frame.pixelColor(sample).green();
        qInfo() << "loss" << box() << green << win->property("fading");
        if (!win->property("fading").toBool() || box()!=frozen || green<200)
            return 4;
        if (n==2 && frame.pixelColor(30,30)!=QColor(Qt::red))
            return 5;
        const auto mid = advance(64).pixelColor(sample).green();
        if (box()!=frozen || mid>=green || mid<=16)
            return 6;
        if (advance(900).pixelColor(sample)!=QColor("#101010") || box()!=frozen
            || win->property("moving").toBool() || host->activeCount()
            || win->property("scroll").toDouble()!=(n==1 ? 250 : 0))
            return 7;
    }
    return warned;
}

#include "loss.moc"
