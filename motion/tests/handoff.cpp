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

class Fixture : public QQuickImageProvider {
public:
    Fixture() : QQuickImageProvider(Image), pixels(120,80,QImage::Format_RGB32) {
        pixels.fill(0xffffcc22);
        for (int y=0;y<80;++y)
            for (int x=45;x<75;++x)
                pixels.setPixel(x,y,0xffff3366);
    }
    QImage requestImage(const QString &, QSize *size, const QSize &) override {
        *size = pixels.size();
        return pixels;
    }
    QImage pixels;
};

// Every scanline through the image must contain the marker. No image
// pixels may survive outside the expected surface, even on a reversal.
static bool singleImage(const QImage &frame, QRectF box, double dpr) {
    if (frame.isNull() || box.isEmpty())
        return false;
    const auto physical = QRectF(box.topLeft()*dpr,box.size()*dpr);
    const int left = qRound(physical.left()), right = qRound(physical.right());
    const int top = qRound(physical.top()), bottom = qRound(physical.bottom());
    if (left<0 || top<0 || right>frame.width() || bottom>frame.height())
        return false;
    for (int y=0;y<frame.height();++y) {
        const auto *line = reinterpret_cast<const QRgb *>(frame.constScanLine(y));
        for (int x=0;x<frame.width();++x) {
            if (x<left-1 || y<top-1 || x>=right+1 || y>=bottom+1) {
                if (qRed(line[x]) >= 128)
                    return false;
            } else if (x>left+1 && x<right-2 && y>top+1 && y<bottom-2) {
                if (qRed(line[x]) < 128)
                    return false;
                const double dx = std::abs(x+.5-physical.center().x())/physical.width();
                if ((dx < .10 && qGreen(line[x]) > 120) || (dx > .16 && qGreen(line[x]) < 120))
                    return false;
            }
        }
    }
    return true;
}

int main(int argc, char **argv) {
    QGuiApplication app(argc, argv);
    qmlRegisterType<FrameClock>("Test.Clock",1,0,"FrameClock");
    QQmlEngine engine;
    engine.addImportPath(argv[1]);
    auto *fixture = new Fixture;
    engine.addImageProvider("fixture",fixture);
    bool warned = false;
    QObject::connect(&engine,&QQmlEngine::warnings,&app,[&](const auto &) { warned = true; });
    QQmlComponent example(&engine);
    example.setData(R"(
        import QtQuick
        import Test.Clock
        import Hics.Motion 1.0
        Window {
            id: win
            visible: true; width: 400; height: 240; color: "#001333"
            property bool showing: false
            property alias image: morph.image
            readonly property bool moving: morph.running
            readonly property rect box: morph.windowRect
            readonly property int actors: Number(tile.visible) + 2 * Number(host.visualLayer.children[0]?.visible ?? false)
                + 4 * Number(preview.visible)
            FrameClock {
                id: host
                anchors.fill: parent
                Image {
                    id: tile
                    x: 8; y: 8; width: 96; height: 64
                    source: "image://fixture/pattern"
                    visible: morph.sourceVisible
                }
                Image {
                    id: preview
                    x: 140; y: 72; width: 240; height: 160
                    source: "image://fixture/pattern"
                    visible: morph.targetVisible
                }
                MotionMorph {
                    id: morph
                    host: host; motionKey: "fixture/1"
                    sourceItem: tile; targetItem: preview
                    expanded: win.showing
                    cornerProfile: Qt.point(0,0)
                    contentMode: MotionMorph.Cover
                }
            }
        }
    )",QUrl("qrc:/handoff.qml"));
    std::unique_ptr<QObject> window(example.create());
    auto *win = qobject_cast<QQuickWindow *>(window.get());
    if (!win || !QTest::qWaitForWindowExposed(win)) {
        qWarning() << example.errors();
        return 1;
    }
    auto *host = win->findChild<FrameClock *>();
    const double dpr = QString::fromLatin1(argv[2]).toDouble();
    if (!host || win->devicePixelRatio()!=dpr || !win->setProperty("image",fixture->pixels))
        return 2;
    const QRectF small(8,8,96,64), large(140,72,240,160);
    int frames = 0;
    auto check = [&](int expected) {
        QMetaObject::invokeMethod(win,"afterAnimating");
        const auto frame = win->grabWindow().convertToFormat(QImage::Format_RGB32);
        const auto rect = expected==2 ? win->property("box").toRectF() : expected==1 ? small : large;
        ++frames;
        if (win->property("actors").toInt()!=expected || !singleImage(frame,rect,dpr)) {
            qWarning() << frames << expected << win->property("actors") << rect;
            return false;
        }
        return true;
    };
    if (!check(1))
        return 3;
    auto run = [&](bool opening, int reverseAfter) {
        const bool reversing = win->property("moving").toBool();
        const auto previous = win->property("box").toRectF();
        win->setProperty("showing",opening);
        if (!check(2) || (reversing && previous != win->property("box").toRectF()))
            return false;
        for (int step=1;step<=100;++step) {
            host->at += std::chrono::milliseconds(16);
            QMetaObject::invokeMethod(win,"afterAnimating");
            const bool moving = win->property("moving").toBool();
            if (!check(moving ? 2 : opening ? 4 : 1))
                return false;
            if (step==reverseAfter)
                return moving;
            if (!moving)
                return !reverseAfter;
        }
        return false;
    };
    if (!run(true,0) || !run(false,0) || !run(true,6) || !run(false,0)
        || !run(true,0) || !run(false,8) || !run(true,0))
        return 4;
    host->setPolicy(MotionPolicy::Off);
    win->setProperty("showing",false);
    if (!check(1))
        return 5;
    qInfo() << "single image frames" << frames << "DPR" << dpr;
    return warned;
}

#include "handoff.moc"
