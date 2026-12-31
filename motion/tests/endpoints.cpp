#include "host.h"
#include <QGuiApplication>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickWindow>
#include <QTest>
#include <cmath>
#include <memory>

class FrozenHost : public MotionHost {
    Q_OBJECT
public:
    Time at{};
    Time readTime() const override { return at; }
};

// Independent pixel-centre oracle. The source is 240x160 with crossed
// colour bands. Only pixels within one physical pixel of an edge may differ.
static bool matches(const QImage &frame, double scale, bool target, bool cover, int fault = 0) {
    QRectF box = target ? QRectF(128, 104, 320, 120) : QRectF(24, 20, 80, 80);
    if (fault == 1)
        box.translate(2 / scale, 0);
    const double radius = (target ? 32 : 12) + (fault == 3 ? 8 / scale : 0);
    const double sx = box.width()/240, sy = box.height()/160;
    const double zoom = cover ? std::max(sx,sy) : std::min(sx,sy);
    int differences = 0;
    for (int y = 0; y < frame.height(); ++y) {
        for (int x = 0; x < frame.width(); ++x) {
            const auto offset = QPointF((x+.5)/scale, (y+.5)/scale) - box.center();
            double u = std::abs(offset.x()), v = std::abs(offset.y());
            const double dx = u - box.width()/2 + radius, dy = v - box.height()/2 + radius;
            const double distance = std::hypot(std::max(dx,0.),std::max(dy,0.))
                + std::min(0.,std::max(dx,dy)) - radius;
            if (std::abs(distance) * scale <= 1)
                continue;
            if (fault == 2)
                u = std::abs(offset.x() - 3 / scale);
            QRgb expected = 0xff101020;
            if (distance < 0) {
                if (std::min({std::abs(u-120*zoom),std::abs(v-80*zoom),
                              std::abs(u-32*zoom),std::abs(v-16*zoom)}) * scale <= 1)
                    continue;
                expected = u > 120*zoom || v > 80*zoom ? 0xff428064
                    : u < 32*zoom ? 0xfff0a030 : v < 16*zoom ? 0xff30b0f0 : 0xff9050a0;
            }
            const auto actual = frame.pixel(x,y);
            if (actual == expected)
                continue;
            // A magnified texel can span several physical pixels. Locate
            // interior colour boundaries at the halfway point of the blend.
            // Keep exact comparisons everywhere outside the filter footprint.
            const double band = std::min(std::abs(u-32*zoom), std::abs(v-16*zoom));
            if (cover && distance < 0 && band * scale <= 1 + zoom*scale/2) {
                auto error = [actual](QRgb color) {
                    const int r = qRed(color)-qRed(actual), g = qGreen(color)-qGreen(actual);
                    const int b = qBlue(color)-qBlue(actual);
                    return r*r + g*g + b*b;
                };
                if (error(expected) < error(0xff101020) && error(expected) ==
                    std::min({error(0xfff0a030), error(0xff30b0f0), error(0xff9050a0)}))
                    continue;
            }
            if (fault)
                return false;
            if (++differences == 1)
                qWarning() << "first mismatch" << x << y << Qt::hex << actual << expected;
        }
    }
    qInfo() << scale << target << cover << "outside tolerance" << differences;
    return differences == 0;
}

// A separate geometric oracle samples the silhouette during the spring.
// Ignore only the antialias fringe and rounding of the backing texture.
static bool silhouette(const QImage &frame, double scale, double u, QRectF measured) {
    const QRectF box(24+104*u,20+84*u,80+240*u,80+40*u);
    if (std::abs(box.width()-measured.width()) > .01 || std::abs(box.height()-measured.height()) > .01
        || QLineF(box.center(),measured.center()).length() > .01)
        return false;
    const auto mask = box.adjusted(.1*u*box.width(), 0, 0, 0);
    const double corners[] = {32*u, 8+16*u, 16-8*u, 24-24*u};
    int bad = 0;
    for (int y=0;y<frame.height();++y) {
        for (int x=0;x<frame.width();++x) {
            const auto v = QPointF((x+.5)/scale,(y+.5)/scale) - mask.center();
            const auto radius = corners[v.y()<0 ? (v.x()<0 ? 0 : 1) : (v.x()<0 ? 3 : 2)];
            const auto dx = std::abs(v.x()) - mask.width()/2 + radius;
            const auto dy = std::abs(v.y()) - mask.height()/2 + radius;
            const auto distance = std::hypot(std::max(dx,0.),std::max(dy,0.))
                + std::min(0.,std::max(dx,dy)) - radius;
            if (std::abs(distance)*scale > 1.5 && (distance > 0) != (frame.pixel(x,y) == 0xff101020))
                ++bad;
        }
    }
    qInfo() << "silhouette" << scale << u << measured << "mismatch" << bad;
    return bad == 0;
}

int main(int argc, char **argv) {
    QGuiApplication app(argc, argv);
    qmlRegisterType<FrozenHost>("Test.Clock",1,0,"FrozenHost");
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
            visible: true; width: 480; height: 260; color: "#101020"
            property bool showing: false
            property bool cover: true
            property bool asymmetric: false
            readonly property rect currentBox: morph.windowRect
            property alias image: morph.image
            readonly property bool moving: morph.running
            FrozenHost {
                id: host
                anchors.fill: parent
                Item { id: tile; x: 24; y: 20; width: 80; height: 80 }
                Item { id: preview; x: 128; y: 104; width: 320; height: 120 }
                MotionMorph {
                    id: morph
                    host: host; sourceItem: tile; targetItem: preview
                    motionKey: "test/preview/A/1"
                    cornerProfile: Qt.point(12,32)
                    sourceRadii: win.asymmetric ? Qt.vector4d(0,8,16,24) : uniformRadii(cornerProfile.x)
                    targetRadii: win.asymmetric ? Qt.vector4d(32,24,8,0) : uniformRadii(cornerProfile.y)
                    targetMask: win.asymmetric ? Qt.rect(0.1,0,0.9,1) : Qt.rect(0,0,1,1)
                    surfaceColor: "#428064"
                    contentMode: win.cover ? MotionMorph.Cover : MotionMorph.Contain
                    expanded: win.showing
                }
            }
        }
    )", QUrl("qrc:/endpoints.qml"));
    std::unique_ptr<QObject> window(example.create());
    auto *win = qobject_cast<QQuickWindow *>(window.get());
    if (!win || !QTest::qWaitForWindowExposed(win)) {
        qWarning() << example.errors();
        return 1;
    }
    auto *host = win->findChild<FrozenHost *>();
    const double dpr = QString::fromLatin1(argv[2]).toDouble();
    if (!host || win->devicePixelRatio() != dpr)
        return 2;
    QImage pattern(240,160,QImage::Format_RGB32);
    for (int y=0;y<160;++y)
        for (int x=0;x<240;++x)
            pattern.setPixel(x,y, x>=88 && x<152 ? 0xfff0a030
                             : y>=64 && y<96 ? 0xff30b0f0 : 0xff9050a0);
    if (!win->setProperty("image",pattern))
        return 3;
    bool ok = true;
    int index = 0;
    for (bool cover : {true,false}) {
        win->setProperty("cover",cover);
        for (bool opening : {true,false}) {
            win->setProperty("showing",opening);
            for (bool end : {false,true}) {
                if (end)
                    host->at += std::chrono::milliseconds(380);
                QMetaObject::invokeMethod(win,"afterAnimating");
                const auto frame = win->grabWindow();
                if (argc > 3)
                    frame.save(QString::fromLocal8Bit(argv[3]) + QString::number(index++) + ".png");
                if (!win->property("moving").toBool() || frame.size() != win->size()*dpr
                    || !matches(frame,dpr,opening == end,cover))
                    ok = false;
                for (int fault : {1,2,3}) {
                    if (matches(frame,dpr,opening == end,cover,fault)) {
                        qWarning() << "missed fault" << fault;
                        return 5;
                    }
                }
            }
            host->at += std::chrono::seconds(1);
            QMetaObject::invokeMethod(win,"afterAnimating");
            if (win->property("moving").toBool())
                return 4;
        }
    }
    win->setProperty("asymmetric", true);
    for (bool opening : {true,false}) {
        win->setProperty("showing",opening);
        double previous = opening ? 1 : 320./120.;
        for (int step=1;step<=3;++step) {
            host->at += std::chrono::milliseconds(40);
            QMetaObject::invokeMethod(win,"afterAnimating");
            const auto frame = win->grabWindow();
            if (argc > 3)
                frame.save(QString::fromLocal8Bit(argv[3]) + QString::number(index++) + ".png");
            const auto box = win->property("currentBox").toRectF();
            const double ratio = box.width()/box.height();
            const double residual = (1+step)*std::exp(-double(step));
            if (!(ratio > 1 && ratio < 320./120.) || (opening ? ratio <= previous : ratio >= previous)
                || !silhouette(frame,dpr,opening ? 1-residual : residual,box))
                ok = false;
            previous = ratio;
        }
        host->at += std::chrono::seconds(1);
        QMetaObject::invokeMethod(win,"afterAnimating");
    }
    return !ok || warned;
}

#include "endpoints.moc"
