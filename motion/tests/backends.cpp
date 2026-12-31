#include "morphimage.h"
#include <QGuiApplication>
#include <QQuickWindow>
#include <QTest>
#include <atomic>

int main(int argc, char **argv) {
    QGuiApplication app(argc,argv);
    if (argc!=2) return 1;
    using R = QSGRendererInterface;
    const QByteArray expected(argv[1]);
    const auto api = expected=="software" ? R::Software : expected=="vulkan" ? R::Vulkan
                   : expected=="opengl" ? R::OpenGL : R::Unknown;
    if (api==R::Unknown) return 2;
    std::atomic_int frames{};
    QQuickWindow win;
    win.resize(200,160);
    win.setColor(Qt::black);
    MotionMorphImage image(win.contentItem());
    image.setSize({200,160});
    QImage source(200,160,QImage::Format_RGB32);
    source.fill(Qt::cyan);
    image.setProperty("image",source);
    image.setProperty("maskRect",QRectF(.1,.125,.8,.75));
    QObject::connect(&win,&QQuickWindow::frameSwapped,&win,[&]{++frames;},Qt::DirectConnection);
    win.show();
    if (!QTest::qWaitForWindowExposed(&win) || !QTest::qWaitFor([&]{return frames>0;},3000)) return 3;
    const auto actual = win.rendererInterface()->graphicsApi();
    qInfo()<<qVersion()<<app.platformName()<<"requested"<<expected<<"actual"<<actual;
    if (actual!=api) return 4;
    auto check = [&](bool roundedLeft,bool roundedRight) {
        const auto frame = win.grabWindow();
        if (frame.isNull()) return false;
        auto at = [&](int x,int y,bool inside) {
            const QPoint p = (QPointF(x,y)*frame.devicePixelRatio()).toPoint();
            return frame.rect().contains(p) && frame.pixelColor(p)==(inside ? Qt::cyan : Qt::black);
        };
        return at(100,80,true) && at(100,23,true) && at(24,80,true)
            && at(100,16,false) && at(100,144,false) && at(184,80,false) && at(16,80,false)
            && at(23,23,!roundedLeft) && at(176,23,!roundedRight)
            && at(23,136,!roundedRight) && at(176,136,!roundedLeft);
    };
    if (!check(false,false)) return 5;
    image.setProperty("radius",30.);
    if (!check(true,true)) return 6;
    image.setProperty("radii",QVector4D(30,0,30,0));
    if (!check(true,false)) return 7;
    image.setProperty("maskRect",QRectF());
    const auto cleared = win.grabWindow();
    if (cleared.isNull() || cleared.pixelColor(cleared.rect().center())!=Qt::black) return 8;
    qInfo()<<"PASS inset rectangle, uniform, asymmetric, empty";
}
