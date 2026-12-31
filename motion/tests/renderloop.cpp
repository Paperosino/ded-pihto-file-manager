#include "driver.h"
#include <algorithm>
#include "blob.h"
#include "morphimage.h"
#include "scalar.h"
#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickWindow>
#include <QTest>
#include <atomic>
#include <memory>

namespace {
std::atomic<QThread *> synchronizing{};
std::atomic_bool violation{};
thread_local bool inSync = false;

// Observe the actual Qt callbacks without replacing the production node or painter.
template<class Surface>
class Observed : public Surface {
public:
    using Surface::Surface;
    std::atomic_int created{}, updated{}, painted{};
    void paint(QPainter *painter) override {
        if (QThread::currentThread()!=synchronizing.load()) violation = true;
        Surface::paint(painter);
        ++painted;
    }
protected:
    QSGNode *updatePaintNode(QSGNode *old, QQuickItem::UpdatePaintNodeData *data) override {
        if (!inSync || QThread::currentThread()!=synchronizing.load()) violation = true;
        auto *node = Surface::updatePaintNode(old,data);
        if (!inSync || !node) violation = true;
        if (old) ++updated;
        else ++created;
        return node;
    }
};
}

int main(int argc, char **argv) {
    QGuiApplication app(argc,argv);
    if (argc!=3) return 1;
    auto *gui = app.thread();
    QQmlEngine engine;
    engine.addImportPath(argv[1]);
    QObject::connect(&engine,&QQmlEngine::warnings,&app,[](const auto &) { violation = true; });
    QQmlComponent example(&engine);
    example.setData(R"(
        import QtQuick
        import Hics.Motion 1.0
        Window {
            width: 360; height: 200
            ListModel { id: rows; objectName: "rows" }
            MotionHost {
                id: host
                anchors.fill: parent
                MotionScalar { id: channel; objectName: "channel" }
                Component.onCompleted: track(channel)
                MotionDriver {
                    objectName: "input"
                    anchors.fill: parent
                    onReleased: {
                        rows.append({ caption: "selected" })
                        channel.target = 1
                    }
                }
            }
        }
    )", QUrl("qrc:/renderloop.qml"));
    std::unique_ptr<QObject> window(example.create());
    auto *win = qobject_cast<QQuickWindow *>(window.get());
    if (!win) { qWarning()<<example.errors(); return 2; }
    auto *model = win->findChild<QAbstractItemModel *>("rows");
    auto *channel = win->findChild<MotionScalar *>("channel");
    auto *input = win->findChild<MotionDriver *>("input");
    if (!model || !channel || !input) return 3;
    Observed<MotionBlobSurface> blob(win->contentItem());
    Observed<MotionMorphImage> image(win->contentItem());
    blob.setSize({180,180});
    blob.setProperty("placement",blob.place({40,8,50,24},{0,0,180,180},Qt::BottomEdge,6,12,8,120,90));
    if (!blob.property("placement").toMap().value("edge").toInt()) return 4;
    blob.setProperty("color",QColor(Qt::cyan));
    image.setSize({120,100});
    image.setX(200);
    QImage pixels(80,60,QImage::Format_RGB32);
    pixels.fill(Qt::red);
    image.setProperty("image",pixels);
    image.setProperty("drawImage",true);
    std::atomic_int inputs{}, inserts{}, samples{};
    static std::atomic_int frames{};
    auto onGui = [&] {
        if (QThread::currentThread()!=gui || inSync) { violation = true; return false; }
        return true;
    };
    QObject observer;
    QObject::connect(input,&MotionDriver::released,&observer,[&] { if (onGui()) ++inputs; },Qt::DirectConnection);
    QObject::connect(model,&QAbstractItemModel::rowsInserted,&observer,[&] {
        if (onGui()) ++inserts;
    },Qt::DirectConnection);
    QObject::connect(channel,&MotionScalar::sampled,&observer,[&] {
        if (!onGui()) return;
        ++samples;
        image.setProperty("radius",channel->value()*24);
        blob.setProperty("color",QColor::fromRgbF(std::clamp(channel->value(),0.,1.),0.5,0.2));
    },Qt::DirectConnection);
    QObject::connect(win,&QQuickWindow::beforeSynchronizing,&observer,[] {
        auto *thread = QThread::currentThread();
        auto *previous = synchronizing.exchange(thread);
        if (inSync || (previous && previous!=thread)) violation = true;
        inSync = true;
    },Qt::DirectConnection);
    QObject::connect(win,&QQuickWindow::afterSynchronizing,&observer,[] {
        if (!inSync || synchronizing!=QThread::currentThread()) violation = true;
        inSync = false;
    },Qt::DirectConnection);
    QObject::connect(win,&QQuickWindow::frameSwapped,&observer,[] { ++frames; },Qt::DirectConnection);
    win->show();
    if (!QTest::qWaitForWindowExposed(win) || !QTest::qWaitFor([&] { return frames>0; },3000)) return 5;
    QTest::mouseClick(win,Qt::LeftButton,{},QPoint(320,180));
    const bool settled = QTest::qWaitFor([&] {
        return samples>1 && channel->value()==1 && !channel->active()
            && blob.updated>0 && image.updated>0 && frames>1;
    },4000);
    const auto api = win->rendererInterface()->graphicsApi();
    if (qgetenv("QSG_RHI_BACKEND")=="opengl" && api!=QSGRendererInterface::OpenGL) return 6;
    const QByteArray mode = synchronizing==gui ? "basic" : "threaded";
    qInfo()<<qVersion()<<app.platformName()<<api
           <<"loop"<<mode<<"gui"<<gui<<"sync"<<synchronizing.load()
           <<"input/model/samples/frames"<<inputs.load()<<inserts.load()<<samples.load()<<frames.load()
           <<"blob/image paints"<<blob.painted.load()<<image.painted.load()<<"violation"<<violation.load();
    win->hide();
    return !settled || violation || !synchronizing || mode!=argv[2] || inserts!=1 || inputs!=1
        || !blob.created || !image.created || blob.painted<2 || image.painted<2;
}
