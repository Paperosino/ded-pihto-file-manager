#include <QGuiApplication>
#include <QQmlApplicationEngine>
#include <QQuickWindow>
#include <QScreen>
#include <QTimer>
#include <chrono>
#include <cstdio>

static qint64 stamp() {
    using namespace std::chrono;
    return duration_cast<nanoseconds>(steady_clock::now().time_since_epoch()).count();
}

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
    QQmlApplicationEngine engine;
    engine.addImportPath(MOTION_IMPORTS);
    engine.setInitialProperties({{"off", app.arguments()[1] == "Off"}});
    engine.load(QUrl::fromLocalFile(app.applicationDirPath() + "/Scene.qml"));
    if (engine.rootObjects().isEmpty())
        return 3;
    auto w = qobject_cast<QQuickWindow *>(engine.rootObjects().first());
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
    auto screen = w->screen();
    auto size = screen->size() * w->devicePixelRatio();
    printf("width,height,hz,dpr,start,input,model,tick,settled,extent,submitted\n");
    for (const auto &f : frames)
        printf("%d,%d,%.3f,%.3f,%lld,%lld,%lld,%d,%d,%.6f,%lld\n",
               size.width(), size.height(), screen->refreshRate(), w->devicePixelRatio(),
               start, input, model, f.tick, f.settled, f.width, f.submitted);
    return result;
}
