// REQ-UX-003. The only application actions are Qt key and mouse events.
#include "../cancel-routes/progress_frame.h"
#include <QAbstractItemModel>
#include <QDir>
#include <QFile>
#include <QGuiApplication>
#include <QImage>
#include <QTest>
#include <QTimer>
#include <QUrl>
#include <cerrno>
#include <cstdlib>
#include <fcntl.h>
#include <unistd.h>

static void run(QQuickWindow *w, QAbstractItemModel *folder) {
    const auto route = qgetenv("UX_ROUTE");
    auto item = [w](const char *name) { return w->findChild<QQuickItem *>(name); };
    auto *view = item("folderView");
    auto *popup = w->findChild<QObject *>("quickView");
    auto *model = w->findChild<QObject *>("previewModel");
    auto *cache = w->findChild<QObject *>("quickViewCachedPreview");
    auto *spinner = item("quickViewProgress");
    auto *stop = item("quickViewClose");
    auto *image = item("quickViewImage");
    static ProgressFrame progress;
    QByteArray events;
    auto require = [&](bool ok, const char *reason) {
        if (ok) return;
        fprintf(stderr, "FAIL UX003 QuickView %s %s events=%s ready_ns=%lld frame_ns=%lld\n",
                route.constData(), reason, events.constData(), (long long)progress.ready,
                (long long)progress.swapped.load());
        w->grabWindow().save("/work/failure.png");
        std::exit(1);
    };
    auto wait = [&](auto condition, const char *reason) {
        require(QTest::qWaitFor(condition, 3500), reason);
    };
    const int fd = ::open("/work/tools/events", O_NONBLOCK | O_RDONLY | O_CLOEXEC);
    require(fd >= 0 && popup && model && cache && stop && spinner && view && image, "fixture objects");
    auto writer = [&] {
        char buf[512];
        for (;;) {
            auto n = ::read(fd, buf, sizeof(buf));
            if (!n) return false;
            if (n < 0) {
                if (errno == EINTR) continue;
                require(errno == EAGAIN, "event channel");
                return true;
            }
            events.append(buf, n);
            require(events.size() < 8192, "excessive diagnostics");
        }
    };
    auto busy = [&] { return model->property("busy").toBool() || cache->property("busy").toBool(); };
    auto selected = [&](int row) {
        return view->hasActiveFocus() && view->property("currentIndex").toInt() == row &&
               !popup->property("visible").toBool() && !folder->property("busy").toBool();
    };
    auto target = [&](const char *path) {
        return popup->property("opened").toBool() &&
               popup->property("entryUri").toUrl().toLocalFile() == path &&
               model->property("requestedUri").toUrl().toLocalFile() == path;
    };
    auto painted = [&](bool red, const char *file) {
        if (!target(red ? "/work/home/a.bmp" : "/work/home/b.bmp") || busy() ||
            model->property("kind").toString() != "image" || !image->isVisible() ||
            image->property("status").toInt() != 1 || spinner->isVisible() ||
            image->property("source").toUrl() != model->property("imageSource").toUrl()) return false;
        const auto frame = w->grabWindow();
        const auto center = (image->mapToScene(image->boundingRect().center()) *
                             frame.devicePixelRatio()).toPoint();
        if (!frame.rect().contains(center)) return false;
        const auto c = frame.pixelColor(center);
        if (c.green() > 80 || (red ? c.red() < 190 || c.blue() > 70 :
                                     c.blue() < 190 || c.red() > 70)) return false;
        return frame.save(file);
    };
    wait([&] { return view->hasActiveFocus(); }, "folder focus");
    QTest::keyClick(w, Qt::Key_Home);
    wait([&] { return selected(0) && folder->rowCount() == 2; }, "first row");
    // Match the shared frame clock, also excluding transparent popup ancestors.
    progress.start(w, [item, spinner](const char *name) -> QQuickItem * {
        auto *control = item(name);
        if (!spinner->isVisible() || !spinner->property("pending").toBool()) return nullptr;
        for (auto *p = control; p; p = p->parentItem())
            if (p->opacity() < 0.1) return nullptr;
        return control;
    }, "quickViewBody", "quickViewClose", QStringLiteral("Preparing preview…"));
    QTest::keyClick(w, Qt::Key_Space);
    auto now = [] { return progress.clock.nsecsElapsed(); };
    wait([&] { return writer() && events.contains("UX_HELD\n"); }, "real decoder entered");
    const auto held = now();
    QString process;
    for (const auto &pid : QDir("/proc").entryList(QDir::Dirs)) {
        if (pid.toInt() <= 1) continue;
        QFile comm("/proc/" + pid + "/comm");
        if (comm.open(QIODevice::ReadOnly) && comm.readAll().trimmed() == "ux003-full") {
            require(process.isEmpty(), "multiple gated workers");
            process = "/proc/" + pid;
        }
    }
    require(!process.isEmpty(), "missing gated process");
    wait([&] { return now() - held > 200000000 && target("/work/home/a.bmp"); }, "held request");
    require(progress.ready > 0 && progress.ready <= progress.swapped.load() &&
            progress.swapped.load() <= 200000000, "late or missing frame");
    require(QFile::exists(process) && model->property("busy").toBool() &&
            spinner->isVisible() && stop->isVisible() &&
            stop->isEnabled() && writer() && !events.contains("UX_RELEASE"), "not cancellable");
    require(w->grabWindow().save("/work/progress.png"), "progress capture");
    progress.report("QuickView", route.constData());
    const auto action = now();
    if (route == "control") {
        wait([&] { return !writer() && events.contains("UX_RELEASE\n"); }, "gate released");
    } else {
        if (route == "escape")
            QTest::keyClick(w, Qt::Key_Escape);
        else
            QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier,
                              stop->mapToScene(stop->boundingRect().center()).toPoint());
        require(!busy(), "model still busy after cancel input");
        wait([&] { return !writer(); }, "decoder still owns event channel");
        require(!events.contains("UX_RELEASE"), "decoder finished instead of cancelling");
    }
    const auto eof = now();
    wait([&] { return !QFile::exists(process); }, "decoder PID still present");
    const auto ended = now();
    fprintf(stderr, "REAPED %s elapsed_ns=%lld\n", qPrintable(process), (long long)ended);
    if (route == "control") {
        wait([&] { return painted(true, "/work/result.png"); }, "red control");
    } else {
        require(ended - action < 500000000 && ended - held < 1000000000 && ended < 1500000000,
                "late cancellation");
        wait([&] { return selected(0) && !busy(); }, "focus after cancellation");
        QTest::keyClick(w, Qt::Key_End);
        wait([&] { return selected(1); }, "second row");
        QTest::keyClick(w, Qt::Key_Space);
        wait([&] { return painted(false, "/work/result.png"); }, "blue successor");
        const auto next = now();
        wait([&] { return now() - held > 1350000000; }, "original completion horizon");
        require(painted(false, "/work/final.png") && !writer(), "late replacement");
        fprintf(stderr, "SUCCESSOR blue_ns=%lld final_ns=%lld\n", (long long)next, (long long)now());
    }
    require(events.count("UX_HELD\n") == 1, "unexpected retry");
    ::close(fd);
    fprintf(stderr, "WORKER held_ns=%lld action_ns=%lld eof_ns=%lld released=%d\n",
            (long long)held, (long long)action, (long long)eof, int(events.contains("UX_RELEASE")));
    fprintf(stderr, "PASS QuickView %s\n", route.constData());
    qApp->quit();
}

static void start() {
    auto *timer = new QTimer(qApp);
    QObject::connect(timer, &QTimer::timeout, timer, [timer] {
        for (auto *window : QGuiApplication::allWindows()) {
            auto *w = qobject_cast<QQuickWindow *>(window);
            if (!w || !w->isVisible()) continue;
            auto *folder = w->findChild<QAbstractItemModel *>("folderModel");
            if (!folder || folder->property("busy").toBool() || folder->rowCount() != 2) continue;
            timer->stop();
            run(w, folder);
            return;
        }
    });
    timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(start)
