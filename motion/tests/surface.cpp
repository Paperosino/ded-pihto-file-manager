#include "blob.h"
#include "morphimage.h"
#include <QGuiApplication>
#include <QPainter>
#include <QPixmap>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickWindow>
#include <QTest>
#include <memory>

template<class Surface>
class Meter : public Surface {
public:
    using Surface::Surface;
    qsizetype peak = 0;
    QSize pixels;
    int depth = 0;
    void paint(QPainter *painter) override {
        auto device = painter->device();
        pixels = {device->width(), device->height()};
        depth = device->depth();
        if (device->devType() == QInternal::Image)
            peak = qMax(peak, static_cast<QImage *>(device)->sizeInBytes());
        if (device->devType() == QInternal::Pixmap) {
            const auto buffer = static_cast<QPixmap *>(device)->toImage();
            peak = qMax(peak, buffer.sizeInBytes());
        }
        Surface::paint(painter);
    }
};

#define CHECK(expr) do { if (!(expr)) { qCritical() << __LINE__ << #expr; return 1; } } while (false)

int main(int argc, char **argv) {
    QGuiApplication app(argc, argv);
    const double scale = argc == 3 ? QByteArray(argv[2]).toDouble() : 1.;
    QQuickWindow window;
    window.resize(320, 240);
    window.show();
    CHECK(QTest::qWaitForWindowExposed(&window));
    CHECK(window.effectiveDevicePixelRatio() == scale);
    MotionEffects effects;
    Meter<MotionMorphImage> image(window.contentItem());
    image.setEffects(&effects);
    image.setSize({1920 / scale, 1080 / scale});
    CHECK(!window.grabWindow().isNull());
    qInfo() << "DPR" << scale << image.pixels << image.depth << image.peak;
    CHECK(image.pixels == QSize(1920, 1080) && image.depth == 32);
    CHECK(image.peak == 1920 * 1080 * 4 && image.peak * 4 <= 32 * 1024 * 1024);
    effects.setBudget(1024LL * 1024 * 1024);
    image.setSize({3840 / scale, 2160 / scale});
    CHECK(!window.grabWindow().isNull());
    CHECK(QTest::qWaitFor([&] { return effects.level() >= MotionEffects::SimpleMask; }, 2000));
    CHECK(image.peak == 1920 * 1080 * 4);
    if (scale > 1) {
        effects.retry();
        image.setSize({1920, 1080});
        CHECK(!window.grabWindow().isNull());
        CHECK(QTest::qWaitFor([&] { return effects.level() >= MotionEffects::SimpleMask; }, 2000));
        CHECK(image.peak == 1920 * 1080 * 4);
    }
    effects.retry();
    image.setSize({1920 / scale, 1080 / scale});
    image.setMipmap(true);
    image.update();
    CHECK(!window.grabWindow().isNull());
    CHECK(QTest::qWaitFor([&] { return effects.level() >= MotionEffects::SimpleMask; }, 2000));
    image.setVisible(false);

    MotionEffects shared;
    Meter<MotionBlobSurface> incoming(window.contentItem()), outgoing(window.contentItem());
    for (auto item : {&incoming, &outgoing}) {
        item->setEffects(&shared);
        item->setSize({1024 / scale, 960 / scale});
    }
    CHECK(!window.grabWindow().isNull());
    qInfo() << "blob bytes" << incoming.peak << outgoing.peak;
    CHECK(incoming.peak > 0 && outgoing.peak > 0);
    CHECK((incoming.peak + outgoing.peak) * 4 <= 32 * 1024 * 1024);
    incoming.setTextureSize({4096, 4096});
    incoming.update();
    CHECK(!window.grabWindow().isNull());
    CHECK(QTest::qWaitFor([&] { return shared.level() >= MotionEffects::SimpleMask; }, 2000));
    CHECK(incoming.peak <= 4 * 1024 * 1024);

    QQmlEngine engine;
    engine.addImportPath(argv[1]);
    QQmlComponent example(&engine);
    example.setData(R"(
        import QtQuick
        import Hics.Motion 1.0
        Window {
            width: 320; height: 240; visible: true
            property alias opened: flight.expanded
            readonly property bool safe: flight.simpleSurface && flight.targetVisible && !flight.running
            MotionHost {
                id: stage
                anchors.fill: parent
                MotionMorph {
                    id: flight
                    host: stage
                    motionKey: "large"
                    sourceRect: Qt.rect(0,0,240,135)
                    targetRect: Qt.rect(0,0,3840,2160)
                    sourceMask: Qt.rect(0,0,0.9,1)
                    targetMask: sourceMask
                }
            }
        }
    )", QUrl());
    std::unique_ptr<QQuickWindow> scene(qobject_cast<QQuickWindow *>(example.create()));
    CHECK(scene && QTest::qWaitForWindowExposed(scene.get()));
    scene->setProperty("opened", true);
    CHECK(QTest::qWaitFor([&] { return scene->property("safe").toBool(); }, 3000));
    return 0;
}
