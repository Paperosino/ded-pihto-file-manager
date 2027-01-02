#include "../cancel-routes/progress_frame.h"
#include <QAbstractItemModel>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <cstdlib>

static QQuickItem *visible(QQuickItem *root, const QString &name) {
    if (!root->isVisible()) return nullptr;
    if (root->objectName() == name) return root;
    for (auto *child : root->childItems())
        if (auto *hit = visible(child, name)) return hit;
    return nullptr;
}

#include <QGuiApplication>
#include <QTimer>
#include <sys/stat.h>
#include <dlfcn.h>
#include <unistd.h>

// Delay only the first worker read before requesting bytes of this fixture's inode.
enum Phase { Idle, Armed, Held, Release, Returned };
static std::atomic<Phase> phase{Idle};
static struct stat archive{};

extern "C" ssize_t read(int fd, void *data, size_t count) {
    static auto real = reinterpret_cast<decltype(&read)>(dlsym(RTLD_NEXT, "read"));
    if (!real) _exit(80);
    bool held = false;
    int saved = errno;
    if (count && phase.load() == Armed) {
        struct stat st{};
        Phase expected = Armed;
        if (!fstat(fd, &st) && st.st_dev == archive.st_dev && st.st_ino == archive.st_ino
            && phase.compare_exchange_strong(expected, Held)) {
            if (gettid() == getpid()) _exit(81);
            phase.wait(Held);
            held = true;
        }
    }
    errno = saved;
    auto n = real(fd, data, count);
    if (held) {
        if (n <= 0) _exit(82);
        phase.store(Returned);
    }
    return n;
}

static void exercise(QQuickWindow *w, QAbstractItemModel *folder) {
    auto location = [&] { return folder->property("location").toString(); };
    auto failure = [&] { return folder->property("listingFailure").toString(); };
    auto busy = [&] { return folder->property("busy").toBool(); };
    auto uri = [&] { return folder->index(0, 0).data(folder->roleNames().key("entryUri", -1)).toString(); };
    auto wait = [&](auto condition, const char *name) {
        if (!QTest::qWaitFor(condition, 5000))
            qFatal("%s phase=%d location=%s failure=%s uri=%s", name, int(phase.load()),
                   qPrintable(location()), qPrintable(failure()), qPrintable(uri()));
    };
    wait([&] { return !busy() && folder->rowCount() == 1 && uri() == "file:///work/home/bundle.zip"; }, "home");
    QTest::keyClick(w, Qt::Key_Home);
    QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
    if (stat("/work/home/bundle.zip", &archive)) qFatal("fixture");
    static ProgressFrame frame;
    auto find = [w](const char *name) { return visible(w->contentItem(), name); };
    frame.start(w, find, "listingProgressText", "cancelListingButton", QStringLiteral("Loading folder · 0"));
    bool motion = false;
    QObject observer;
    QObject::connect(w, &QQuickWindow::afterAnimating, &observer, [&] {
        auto *status = find("listingProgressText");
        if (status && busy() && !folder->rowCount() && phase.load() == Held &&
            status->mapToItem(status->parentItem(), QPointF()).y() > status->y())
            motion = true;
    });
    phase.store(Armed);
    QTest::keyClick(w, Qt::Key_Return);
    const QString root = "archive:///work/home/bundle.zip!/";
    wait([&] { return phase.load() == Held && busy() && location() == root
                      && frame.heldPastDeadline(); }, "held archive");
    if (!motion || !find("loadingPlaceholder")) qFatal("no archive shell before read");
    if (!w->grabWindow().save("/work/loading.png")) qFatal("capture");
    QTest::keyClick(w, Qt::Key_Escape);
    wait([&] { return !busy() && failure() == "cancelled" && !folder->rowCount()
                      && !find("cancelListingButton"); }, "cancel");
    QTest::keyClick(w, Qt::Key_Left, Qt::AltModifier);
    wait([&] { return !busy() && failure().isEmpty() && folder->rowCount() == 1
                      && uri() == "file:///work/home/bundle.zip"; }, "back");
    QTest::keyClick(w, Qt::Key_T, Qt::ControlModifier);
    wait([&] { return w->property("activeTab").toInt() == 1 && !busy() &&
                      uri() == "file:///work/home/bundle.zip"; }, "switch before release");
    phase.store(Release);
    phase.notify_all();
    wait([] { return phase.load() == Returned; }, "release");
    QTest::keyClick(w, Qt::Key_1, Qt::AltModifier);
    wait([&] { return w->property("activeTab").toInt() == 0 && !busy() &&
                      !folder->property("refreshing").toBool(); }, "original tab");
    if (location() != "/work/home" || uri() != "file:///work/home/bundle.zip")
        qFatal("late listing replaced local view");
    QTest::keyClick(w, Qt::Key_Home);
    QTest::keyClick(w, Qt::Key_Return);
    wait([&] { return !busy() && failure().isEmpty() && location() == root && folder->rowCount() == 1
                      && uri() == root + "inside.txt"; }, "retry");
    frame.report("archive-open", "escape");
    std::fprintf(stderr, "PASS archive open held cancelled back retry inside.txt\n");
    qApp->quit();
}
static void start() {
    qunsetenv("LD_PRELOAD");
    auto *timer = new QTimer(qApp);
    QObject::connect(timer, &QTimer::timeout, timer, [timer] {
        for (auto *win : QGuiApplication::allWindows()) {
            auto *w = qobject_cast<QQuickWindow *>(win);
            if (!w || !w->isVisible()) continue;
            auto *view = w->findChild<QQuickItem *>("folderView");
            auto *folder = w->findChild<QAbstractItemModel *>("folderModel");
            if (view && view->hasActiveFocus() && folder) {
                timer->stop();
                exercise(w, folder);
                return;
            }
        }
    });
    timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(start)
