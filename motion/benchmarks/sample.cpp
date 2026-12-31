#include <QGuiApplication>
#include <QQmlApplicationEngine>
#include <QQuickWindow>
#include <QScreen>
#include <QTimer>
#include <QQuickItem>
#include <QThread>
#include <time.h>
#include <chrono>
#include <cstdio>

static qint64 stamp() {
    using namespace std::chrono;
    return duration_cast<nanoseconds>(steady_clock::now().time_since_epoch()).count();
}

static qint64 cpuStamp() {
    timespec t{};
    if (clock_gettime(CLOCK_THREAD_CPUTIME_ID, &t) != 0)
        qFatal("thread CPU clock unavailable");
    return t.tv_sec * 1000000000LL + t.tv_nsec;
}

// Connect before the scene creates MotionHost, then after its window driver.
// The static grid has no animations or other afterAnimating subscribers.
class MeasuredWindow : public QQuickWindow {
    Q_OBJECT
public:
    MeasuredWindow() {
        connect(this, &QQuickWindow::afterAnimating, this, [this] {
            if (startCpu || QThread::currentThread() != thread())
                qFatal("invalid GUI sample boundary");
            startCpu = cpuStamp();
        }, Qt::DirectConnection);
    }

    void observe(QObject *stage) {
        records.reserve(128);
        connect(this, &QQuickWindow::afterAnimating, this, [this, stage] {
            const auto end = cpuStamp();
            if (!startCpu || end < startCpu || QThread::currentThread() != thread())
                qFatal("invalid CPU interval");
            const auto count = stage->property("frameStats").toMap().value("frames").toLongLong();
            if (count < previous || count > previous + 1)
                qFatal("missing MotionHost sample");
            records.append({count, end - startCpu});
            startCpu = 0;
            previous = count;
        }, Qt::DirectConnection);
    }
    void report() const {
        for (auto r : records)
            fprintf(stderr, "cpu_ns=%lld,%lld\n", r.first, r.second);
        fprintf(stderr, "cpu_end=%lld,%lld\n", qint64(records.size()), previous);
    }
private:
    qint64 startCpu = 0;
    qint64 previous = 0;
    QList<QPair<qint64, qint64>> records;
};

// GUI commands are queued only after the previous submission. The render
// thread reads GUI properties exclusively during the synchronization barrier.
struct Frame {
    int tick;
    bool settled;
    double width;
    qint64 submitted;
};

int main(int argc, char **argv) {
    const auto start = stamp();
    QGuiApplication app(argc, argv);
    fprintf(stderr, "platform=%s\n", qPrintable(app.platformName()));
    if (argc != 2 || (app.arguments()[1] != "Full" && app.arguments()[1] != "Off"))
        return 2;
    QList<Frame> frames;
    frames.reserve(100);
    Frame current{};
    qint64 input = 0, model = 0;
    qmlRegisterType<MeasuredWindow>("Motion.Bench", 1, 0, "MeasuredWindow");
    QQmlApplicationEngine engine;
    engine.addImportPath(MOTION_IMPORTS);
    engine.setInitialProperties({{"off", app.arguments()[1] == "Off"}});
    engine.load(QUrl::fromLocalFile(app.applicationDirPath() + "/Scene.qml"));
    if (engine.rootObjects().isEmpty())
        return 3;
    auto w = qobject_cast<MeasuredWindow *>(engine.rootObjects().first());
    if (!w) return 6;
    auto *stage = w->findChild<QObject *>("stage");
    auto *tiles = w->findChild<QQuickItem *>("tiles");
    if (!stage || !tiles || !stage->property("frameStats").isValid()) return 6;
    int visible = 0;
    for (auto *tile : tiles->childItems())
        if (tile->objectName() == "tile" && tile->isVisible()
            && tiles->boundingRect().contains(tile->mapRectToItem(tiles, tile->boundingRect())))
            ++visible;
    if (visible != 32) return 7;
    fprintf(stderr, "cpu_scope=gui-afterAnimating-v1 tiles=%d qt=%s\n", visible, qVersion());
    w->observe(stage);
    QObject::connect(w, &QQuickWindow::beforeSynchronizing, w, [&] {
        current = {w->property("tick").toInt(), w->property("settled").toBool(),
                   w->property("extent").toDouble(), 0};
    }, Qt::DirectConnection);
    QObject::connect(w, &QQuickWindow::frameSwapped, w, [&] {
        Frame sample = current;
        sample.submitted = stamp();
        QMetaObject::invokeMethod(w, [&, sample] {
            frames.append(sample);
            if (sample.tick >= 80) {
                app.exit(sample.settled ? 0 : 4);
                return;
            }
            if (sample.tick != w->property("tick").toInt())
                return;
            if (!sample.tick)
                input = stamp();
            w->setProperty("tick", sample.tick + 1);
            if (!sample.tick)
                model = stamp();
        }, Qt::QueuedConnection);
    }, Qt::DirectConnection);
    QTimer::singleShot(15000, w, [&] { app.exit(5); });
    w->update();
    const int result = app.exec();
    w->report();
    auto screen = w->screen();
    auto size = screen->size() * w->devicePixelRatio();
    printf("width,height,hz,dpr,start,input,model,tick,settled,extent,submitted\n");
    for (const auto &f : frames)
        printf("%d,%d,%.3f,%.3f,%lld,%lld,%lld,%d,%d,%.6f,%lld\n",
               size.width(), size.height(), screen->refreshRate(), w->devicePixelRatio(),
               start, input, model, f.tick, f.settled, f.width, f.submitted);
    return result;
}

#include "sample.moc"
