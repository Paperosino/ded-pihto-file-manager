#include "blob.h"
#include "morphimage.h"
#include <QGuiApplication>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <atomic>
#include <memory>

template<class Item>
class Traced : public Item {
public:
    inline static std::atomic_int created{};
    QSGNode *updatePaintNode(QSGNode *old, QQuickItem::UpdatePaintNodeData *data) override {
        auto *node = Item::updatePaintNode(old,data);
        if (!old && node) ++created;
        return node;
    }
};
using Blob = Traced<MotionBlobSurface>;
using Image = Traced<MotionMorphImage>;

int main(int argc, char **argv) {
    QGuiApplication app(argc,argv);
    app.setQuitOnLastWindowClosed(false);
    qmlRegisterType<Blob>("Test.Nodes",1,0,"TracedBlob");
    qmlRegisterType<Image>("Test.Nodes",1,0,"TracedImage");
    QQmlEngine engine;
    engine.addImportPath(argv[1]);
    bool warned = false;
    QObject::connect(&engine,&QQmlEngine::warnings,&app,[&](const auto &) { warned = true; });
    QQmlComponent example(&engine);
    example.setData(R"(
        import QtQuick
        import Test.Nodes
        import Hics.Motion 1.0
        Item {
            id: root
            width: 360; height: 200
            property alias goal: scalar.target
            readonly property bool moving: scalar.active
            readonly property real progress: scalar.value
            MotionHost {
                anchors.fill: parent
                MotionScalar { id: scalar }
                Component.onCompleted: track(scalar)
                TracedBlob {
                    objectName: "blob"
                    width: 180; height: 180
                    color: "cyan"
                    placement: place(Qt.rect(40,8,50,24), Qt.rect(0,0,180,180),
                                     Qt.BottomEdge,6,12,8,120,90)
                    shadowRadius: scalar.value * 4
                }
                TracedImage {
                    objectName: "image"
                    x: 200; width: 120; height: 100
                    radius: scalar.value * 20
                }
            }
        }
    )",QUrl("qrc:/invalidation.qml"));
    QObject observer;
    std::atomic_int initialized{}, invalidated{}, frames{};
    std::unique_ptr<QQuickItem> tree(qobject_cast<QQuickItem *>(example.create()));
    std::unique_ptr<QQuickWindow> win;
    if (!tree) { qWarning()<<example.errors(); return 1; }
    QPointer<QQuickItem> blob = tree->findChild<QQuickItem *>("blob");
    QPointer<QQuickItem> image = tree->findChild<QQuickItem *>("image");
    if (!blob || !image) return 2;
    auto attach = [&] {
        win = std::make_unique<QQuickWindow>();
        win->resize(360,200);
        tree->setParentItem(win->contentItem());
        win->setPersistentGraphics(false);
        win->setPersistentSceneGraph(false);
        QObject::connect(win.get(),&QQuickWindow::sceneGraphInitialized,&observer,
                         [&]{ ++initialized; },Qt::DirectConnection);
        QObject::connect(win.get(),&QQuickWindow::sceneGraphInvalidated,&observer,
                         [&]{ ++invalidated; },Qt::DirectConnection);
        QObject::connect(win.get(),&QQuickWindow::frameSwapped,&observer,
                         [&]{ ++frames; },Qt::DirectConnection);
    };
    attach();
    auto set = [&](Qt::GlobalColor fill, Qt::GlobalColor ink) {
        QImage pixels(120,100,QImage::Format_RGB32);
        pixels.fill(fill);
        return image->setProperty("image",pixels) && blob->setProperty("color",QColor(ink));
    };
    auto shows = [&](Qt::GlobalColor fill, Qt::GlobalColor ink) {
        const auto frame = win->grabWindow();
        const auto rect = blob->property("placement").toMap()["body"].toRectF();
        const auto center = (rect.center()*frame.devicePixelRatio()).toPoint();
        const auto sample = (QPointF(260,50)*frame.devicePixelRatio()).toPoint();
        qInfo()<<"samples"<<frame.size()<<center<<sample;
        if (frame.rect().contains(center) && frame.rect().contains(sample))
            qInfo()<<frame.pixelColor(center)<<frame.pixelColor(sample);
        return frame.rect().contains(center) && frame.rect().contains(sample)
            && frame.pixelColor(center)==ink && frame.pixelColor(sample)==fill;
    };
    auto show = [&] {
        const int before = frames;
        win->showNormal();
        win->update();
        return QTest::qWaitFor([&]{return win->isExposed() && frames>before
            && win->visibility()==QWindow::Windowed;},3000);
    };
    auto animate = [&](int goal) {
        return tree->setProperty("goal",goal) && tree->property("moving").toBool();
    };
    if (!set(Qt::red,Qt::cyan) || !show() || !shows(Qt::red,Qt::cyan)) return 3;
    const auto api = win->rendererInterface()->graphicsApi();
    if (qgetenv("QSG_RHI_BACKEND")=="opengl" && api!=QSGRendererInterface::OpenGL) return 4;
    if (!animate(1)) return 5;
    win->showMinimized();
    if (!QTest::qWaitFor([&]{return win->visibility()==QWindow::Minimized;},2000)) return 6;
    if (!set(Qt::yellow,Qt::magenta) || !show() || !shows(Qt::yellow,Qt::magenta)) return 7;
    const int oldBlob = Blob::created, oldImage = Image::created, oldLoss = invalidated;
    if (!oldBlob || !oldImage) return 13;
    if (!QTest::qWaitFor([&]{return tree->property("progress").toDouble()>0.1;},2000)
        || !animate(0)) return 8;
    win->hide();
    if (!QTest::qWaitFor([&]{return !win->isExposed();},2000)) return 14;
    win->releaseResources();
    win->destroy(); // destroy the native surface only, keeping the QML tree alive
    qInfo()<<app.platformName()<<api<<"hide"<<initialized.load()<<invalidated.load();
    if (win->isVisible()) return 9;
    if (!blob || !image || !set(Qt::green,Qt::blue) || !show()
        || !shows(Qt::green,Qt::blue)) return 10;
    qInfo()<<"loss and new nodes"<<invalidated-oldLoss<<Blob::created-oldBlob<<Image::created-oldImage;
    // A basic loop may retain both nodes even after releaseResources.
    // Replace the window while preserving the live QML tree to force a new scene.
    const int beforeBlob = Blob::created, beforeImage = Image::created;
    const int beforeLoss = invalidated;
    tree->setParentItem(nullptr);
    win.reset();
    qInfo()<<"window loss"<<invalidated.load();
    if (invalidated<=beforeLoss || !blob || !image || !set(Qt::red,Qt::yellow)) return 15;
    attach();
    if (!show() || !shows(Qt::red,Qt::yellow)) return 16;
    qInfo()<<"replacement nodes"<<Blob::created-beforeBlob<<Image::created-beforeImage;
    if (Blob::created<=beforeBlob || Image::created<=beforeImage) return 17;
    if (!QTest::qWaitFor([&]{return tree->property("progress").toDouble()<0.9;},2000)
        || !animate(1)) return 11;
    const int beforeDestroy = invalidated;
    tree.release()->setParent(win->contentItem());
    win.reset();
    if (blob || image) return 12;
    qInfo()<<"initialized/invalidated"<<initialized.load()<<invalidated.load();
    return warned || invalidated<=beforeDestroy;
}
