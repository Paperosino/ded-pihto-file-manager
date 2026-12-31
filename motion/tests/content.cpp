#include "host.h"
#include <QGuiApplication>
#include <QPainter>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickWindow>
#include <QTest>
#include <cmath>
#include <memory>

class ContentClock : public MotionHost {
    Q_OBJECT
public:
    Time at{};
    Time readTime() const override { return at; }
};

static QRect redBounds(const QImage &frame) {
    int l = frame.width(), t = frame.height(), r = -1, b = -1;
    for (int y=0; y<frame.height(); ++y) {
        for (int x=0; x<frame.width(); ++x) {
            if (frame.pixelColor(x,y).red() < 128)
                continue;
            l = std::min(l,x);
            t = std::min(t,y);
            r = std::max(r,x);
            b = std::max(b,y);
        }
    }
    return {QPoint(l,t), QPoint(r,b)};
}

static bool roundEnough(int width, int height, double expected) {
    return std::min(width,height) >= 200
        && std::abs(width-height) <= .01*std::min(width,height)
        && std::abs(width-expected) <= .01*expected && std::abs(height-expected) <= .01*expected;
}

int main(int argc, char **argv) {
    QGuiApplication app(argc, argv);
    qmlRegisterType<ContentClock>("Test.Clock",1,0,"ContentClock");
    QQmlEngine engine;
    engine.addImportPath(argv[1]);
    bool warned = false;
    QObject::connect(&engine, &QQmlEngine::warnings, &app, [&](const auto &) { warned = true; });
    QQmlComponent example(&engine);
    example.setData(R"(
        import QtQuick
        import Test.Clock
        import Hics.Motion 1.0
        Window {
            id: win
            visible: true; width: 680; height: 560; color: "#000020"
            property bool showing: false
            property bool cover: true
            property bool masked: false
            property point focusPoint: Qt.point(0.65,0.45)
            property alias image: morph.image
            readonly property rect box: morph.windowRect
            ContentClock {
                id: host
                anchors.fill: parent
                MotionMorph {
                    id: morph
                    host: host; motionKey: "content/A/1"
                    sourceRect: Qt.rect(40,40,480,480)
                    targetRect: Qt.rect(40,40,600,360)
                    focalPoint: win.focusPoint
                    sourceMask: win.masked ? Qt.rect(0,0.04,1,0.96) : Qt.rect(0,0,1,1)
                    targetMask: sourceMask
                    surfaceColor: "#008040"
                    contentMode: win.cover ? MotionMorph.Cover : MotionMorph.Contain
                    expanded: win.showing
                }
            }
        }
    )", QUrl("qrc:/content.qml"));
    std::unique_ptr<QObject> window(example.create());
    auto *win = qobject_cast<QQuickWindow *>(window.get());
    if (!win || !QTest::qWaitForWindowExposed(win)) {
        qWarning() << example.errors();
        return 1;
    }
    auto *host = win->findChild<ContentClock *>();
    const double dpr = QString::fromLatin1(argv[2]).toDouble();
    if (!host || win->devicePixelRatio() != dpr || roundEnough(200,203,200) || !roundEnough(200,202,200))
        return 2;
    QImage pattern(600,400,QImage::Format_RGB32);
    pattern.fill(0xff004080);
    QPainter painter(&pattern);
    painter.setRenderHint(QPainter::Antialiasing);
    painter.setPen(Qt::NoPen);
    painter.setBrush(Qt::red);
    painter.drawEllipse(QPointF(390,180),130,130);
    painter.end();
    if (!win->setProperty("image",pattern))
        return 3;
    bool ok = true;
    for (bool cover : {true,false}) {
        win->setProperty("cover",cover);
        for (bool opening : {true,false}) {
            win->setProperty("showing",opening);
            for (int i=0; i<4; ++i) {
                if (i)
                    host->at += std::chrono::milliseconds(60);
                QMetaObject::invokeMethod(win,"afterAnimating");
                const auto box = win->property("box").toRectF();
                const auto frame = win->grabWindow();
                const auto red = redBounds(frame);
                const double sx = box.width()/600, sy = box.height()/400;
                const double scale = cover ? std::max(sx,sy) : std::min(sx,sy);
                // The fixture's focus lies 90 px right and 20 px above image centre.
                const auto x = std::max(0.,90*scale-std::abs(box.width()-600*scale)/2);
                const auto y = std::max(0.,20*scale-std::abs(box.height()-400*scale)/2);
                const auto expected = (box.center()+QPointF(x,-y))*dpr;
                const auto centre = QRectF(red).center();
                const double diameter = 260*scale*dpr;
                qInfo() << cover << opening << i << red << expected << diameter;
                if (!roundEnough(red.width(),red.height(),diameter)
                    || QLineF(centre,expected).length() > 2)
                    ok = false;
                if (i == 0) {
                    win->setProperty("masked",true);
                    const auto clipped = win->grabWindow();
                    const auto sample = ((box.topLeft()+QPointF(120,4))*dpr).toPoint();
                    if (redBounds(clipped) != red || frame.pixel(sample) == clipped.pixel(sample)
                        || clipped.pixel(sample) != 0xff000020)
                        ok = false;
                    win->setProperty("masked",false);
                    if (cover && opening) {
                        win->setProperty("focusPoint",QPointF(.5,.5));
                        const auto centered = redBounds(win->grabWindow());
                        if (std::abs(centered.x() - red.x() - 108*dpr) > 1)
                            ok = false;
                        win->setProperty("focusPoint",QPointF(.65,.45));
                    }
                }
            }
            host->at += std::chrono::seconds(1);
            QMetaObject::invokeMethod(win,"afterAnimating");
        }
    }
    return !ok || warned;
}

#include "content.moc"
