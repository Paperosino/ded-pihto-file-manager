#include "host.h"
#include <QGuiApplication>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickWindow>
#include <QTest>
#include <memory>

class ResolutionClock : public MotionHost {
    Q_OBJECT
public:
    Time at{};
    Time readTime() const override { return at; }
};

static QImage sample(QSize size, Qt::GlobalColor color) {
    QImage result(size,QImage::Format_RGB32);
    result.fill(color);
    return result;
}

int main(int argc, char **argv) {
    static bool leaked = false;
    qInstallMessageHandler([](QtMsgType, const QMessageLogContext &, const QString &message) {
        leaked |= message.contains("sensitive-name") || message.contains("QImage(");
    });
    QGuiApplication app(argc, argv);
    qmlRegisterType<ResolutionClock>("Test.Clock",1,0,"ResolutionClock");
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
            visible: true; width: 400; height: 240
            property bool showing: false
            property string key: "preview/A"
            property alias base: morph.image
            property var pixels
            property string receipt
            readonly property rect box: morph.windowRect
            readonly property var displayed: morph.displayedImage
            function start(): string { return morph.beginImage(pixels) }
            function upgrade(): bool { return morph.acceptImage(receipt, pixels) }
            function clear(): void { morph.discardImage() }
            ResolutionClock {
                id: host
                anchors.fill: parent
                MotionMorph {
                    id: morph
                    host: host; motionKey: win.key
                    sourceRect: Qt.rect(8,8,96,64)
                    targetRect: Qt.rect(140,72,240,160)
                    expanded: win.showing
                    contentMode: MotionMorph.Cover
                }
            }
        }
    )",QUrl("qrc:/resolution.qml"));
    std::unique_ptr<QObject> window(example.create());
    auto *win = qobject_cast<QQuickWindow *>(window.get());
    if (!win || !QTest::qWaitForWindowExposed(win)) {
        qWarning() << example.errors();
        return 1;
    }
    auto *host = win->findChild<ResolutionClock *>();
    if (!host)
        return 2;
    const auto thumbA = sample({24,16},Qt::red), thumbB = sample({24,16},Qt::green);
    const auto fullA = sample({960,640},Qt::magenta), fullB = sample({960,640},Qt::blue);
    auto start = [&](const QImage &pixels) {
        win->setProperty("pixels",pixels);
        QString ticket;
        QMetaObject::invokeMethod(win,"start",Q_RETURN_ARG(QString,ticket));
        return ticket;
    };
    auto upgrade = [&](const QString &ticket,const QImage &pixels,bool expected) {
        win->setProperty("pixels",pixels);
        win->setProperty("receipt",ticket);
        bool applied = !expected;
        return QMetaObject::invokeMethod(win,"upgrade",Q_RETURN_ARG(bool,applied)) && applied == expected;
    };
    auto box = [&] { return win->property("box").toRectF(); };
    auto shows = [&](const QImage &pixels) {
        const auto frame = win->grabWindow();
        const auto point = (box().center()*win->devicePixelRatio()).toPoint();
        return frame.rect().contains(point) && frame.pixel(point)==pixels.pixel(0,0)
            && win->property("displayed").value<QImage>().size()==pixels.size();
    };
    const auto emptyFrame = win->grabWindow();
    if (emptyFrame.isNull()) return 10;
    const auto a = start(thumbA);
    win->setProperty("showing",true);
    if (a.isEmpty() || !shows(thumbA))
        return 3;
    host->at += std::chrono::milliseconds(48);
    QMetaObject::invokeMethod(win,"afterAnimating");
    const auto movingBox = box();
    const auto issued = host->issuedCount();
    const auto b = start(thumbB);
    if (movingBox.width()<=96 || movingBox.width()>=240 || b.isEmpty() || a==b
        || !shows(thumbB) || !upgrade(a,fullA,false) || !upgrade(b,{},false)
        || !shows(thumbB) || !upgrade(b,fullB,true) || !shows(fullB))
        return 4;
    if (!upgrade(a,fullA,false) || !upgrade(b,fullA,false) || !shows(fullB)
        || box()!=movingBox || host->issuedCount()!=issued)
        return 5;
    host->at += std::chrono::milliseconds(16);
    QMetaObject::invokeMethod(win,"afterAnimating");
    if (box().width()<=movingBox.width() || host->issuedCount()!=issued || !shows(fullB))
        return 6;
    const auto old = start(thumbA);
    win->setProperty("key","preview/B");
    if (old.isEmpty() || !win->property("displayed").value<QImage>().isNull()
        || !upgrade(old,fullA,false))
        return 7;
    const auto fresh = start(thumbB);
    win->setProperty("showing",false);
    if (!shows(thumbB) || !upgrade(fresh,fullB,true) || !upgrade(old,fullA,false) || !shows(fullB))
        return 8;
    const auto revoked = start(thumbB);
    if (revoked.isEmpty() || !QMetaObject::invokeMethod(win,"clear") || !upgrade(revoked,fullB,false)
        || !win->property("displayed").value<QImage>().isNull())
        return 9;
    win->setProperty("key","sensitive-name.pdf");
    win->setProperty("base",fullA);
    win->setProperty("showing",true);
    if (!shows(fullA)) return 11;
    const auto pending = start(thumbB);
    if (pending.isEmpty() || !shows(thumbB)) return 12;
    host->setSnapshotsAllowed(false);
    auto cleared = [&] {
        return win->property("base").value<QImage>().isNull()
            && win->property("displayed").value<QImage>().isNull()
            && win->grabWindow()==emptyFrame;
    };
    if (host->visualLayer()->isVisible() || !cleared()) return 13;
    win->setProperty("base",fullB);
    win->setProperty("showing",false);
    if (!start(thumbA).isEmpty() || !upgrade(pending,fullB,false) || !cleared()) return 14;
    host->setSnapshotsAllowed(true);
    if (!host->visualLayer()->isVisible() || !upgrade(pending,fullB,false) || !cleared()) return 15;
    const auto next = start(thumbA);
    win->setProperty("showing",true);
    if (next.isEmpty() || !shows(thumbA) || !upgrade(pending,fullB,false)
        || !upgrade(next,fullA,true) || !shows(fullA)) return 16;
    host->setSnapshotsAllowed(false);
    host->setSnapshotsAllowed(true);
    if (!cleared() || leaked) return 17;
    qInstallMessageHandler(nullptr);
    qInfo() << "resolution stable" << movingBox << issued << "stale and duplicate replies rejected";
    return warned;
}

#include "resolution.moc"
