// REQ-UX-003. Hold the real directory sync after the second private member link.
#include "cancel-routes/progress_frame.h"
#include <fcntl.h>
#include <QGuiApplication>
#include <QImage>
#include <QTest>
#include <QTimer>
#include <cerrno>
#include <cstdlib>
#include <dlfcn.h>
#include <sys/inotify.h>
#include <sys/stat.h>
#include <unistd.h>

namespace {
enum Phase { Idle, Armed, Synced, Released, Returned };
std::atomic<Phase> phase{Idle};
bool member(int fd, const char* name, off_t size) {
    struct stat s{};
    return fstatat(fd, name, &s, AT_SYMLINK_NOFOLLOW) == 0 &&
           S_ISREG(s.st_mode) && s.st_size == size;
}
} // namespace

// The worker must still have a third member to extract after this successful sync.
extern "C" int fsync(int fd) {
    static auto real = reinterpret_cast<int (*)(int)>(dlsym(RTLD_NEXT, "fsync"));
    if (!real)
        std::abort();
    const int result = real(fd);
    if (!result && phase == Armed) {
        const int saved = errno;
        struct stat actual{};
        Phase expected = Armed;
        if (!fstat(fd, &actual) && S_ISDIR(actual.st_mode) &&
            member(fd, "member-1", 32769) && member(fd, "member-2", 32770) &&
            phase.compare_exchange_strong(expected, Synced)) {
            phase.wait(Synced);
            phase = Returned;
        }
        errno = saved;
    }
    return result;
}

static QQuickItem *visible(QQuickItem *root, const QString &name) {
    if (!root->isVisible() || root->opacity() <= 0)
        return nullptr;
    if (root->objectName() == name)
        return root;
    for (auto *child : root->childItems())
        if (auto *hit = visible(child, name))
            return hit;
    return nullptr;
}

// A final directory listing alone would miss a transient rename or replacement.
static void checkEvents(int fd) {
    alignas(inotify_event) char buffer[8192];
    int created = 0, moved = 0;
    QByteArray stage;
    for (;;) {
        const auto size = read(fd, buffer, sizeof buffer);
        if (size < 0 && errno == EINTR)
            continue;
        if (size < 0 && errno == EAGAIN)
            break;
        if (size <= 0)
            qFatal("archive watch read failed");
        for (ssize_t offset = 0; offset < size;) {
            const auto *event = reinterpret_cast<const inotify_event *>(buffer + offset);
            if (!event->len || !(event->mask & IN_ISDIR))
                qFatal("unexpected extraction publication event mask=%x", event->mask);
            const QByteArray name(event->name);
            if (!name.startsWith(".hics-extract-") || !name.endsWith(".partial"))
                qFatal("unexpected directory in home: %s", name.constData());
            if (event->mask & IN_CREATE) {
                ++created;
                stage = name;
            } else if ((event->mask & IN_MOVED_FROM) && name == stage) {
                ++moved;
            } else {
                qFatal("unexpected extraction mutation mask=%x", event->mask);
            }
            offset += sizeof(inotify_event) + event->len;
        }
    }
    close(fd);
    if (created != 1 || moved != 1)
        qFatal("staging lifecycle %d/%d", created, moved);
}

static void run(QQuickWindow *w, QObject *model) {
    const bool reduced = qEnvironmentVariableIntValue("HICS_FM_REDUCED_MOTION") == 1;
    auto item = [w](const char *name) { return visible(w->contentItem(), name); };
    auto expect = [&](auto condition, const char *what) {
        if (!QTest::qWaitFor(condition, 5000))
            qFatal("extract %s phase=%d", what, int(phase.load()));
    };
    auto point = [&](const char *name) {
        expect(
            [&] {
                auto *hit = item(name);
                return hit && hit->isEnabled() && !hit->boundingRect().isEmpty() &&
                       w->contentItem()->boundingRect().contains(
                           hit->mapRectToScene(hit->boundingRect()));
            },
            name);
        auto *hit = item(name);
        return hit->mapToScene(hit->boundingRect().center()).toPoint();
    };
    auto click = [&](const char *name) {
        QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier, point(name));
    };
    QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
    expect([&] { return model->property("selectedCount").toInt() == 1; }, "selection");
    click("selectionButton");
    expect([&] {
        auto *menu = w->findChild<QObject *>("selectionMenu");
        return menu && menu->property("opened").toBool();
    }, "selection menu");
    const auto action = point("extractHereAction");
    const int watch = inotify_init1(IN_NONBLOCK | IN_CLOEXEC);
    if (watch < 0 || inotify_add_watch(watch, "/work/home", IN_CREATE | IN_MOVED_FROM |
            IN_MOVED_TO | IN_DELETE | IN_DELETE_SELF | IN_MOVE_SELF) < 0)
        qFatal("extract watch setup failed");
    static ProgressFrame frame;
    auto progress = [item](const char *name) -> QQuickItem * {
        auto *panel = item("extractionPanel");
        auto *label = item("extractStatus");
        auto *stop = item("extractStop");
        if (!panel || !panel->property("running").toBool() || !label || !stop ||
            stop->property("text").toString() != "Cancel")
            return nullptr;
        const auto text = label->property("text").toString();
        if (text != "Preparing extraction…" && text != "Extracting 1 of 3")
            return nullptr;
        return item(name);
    };
    phase = Armed;
    // The first presented status may already include the first successful member.
    frame.start(w, progress, "extractStatus", "extractStop", QStringLiteral("true"), "visible");
    QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier, action);
    expect([] { return phase == Synced; }, "real sync after second link");
    QElapsedTimer held;
    held.start();
    expect([&] { return held.nsecsElapsed() > 200000000 && frame.heldPastDeadline(); }, "held");
    expect([&] {
        auto *label = progress("extractStatus");
        return label && label->property("text").toString() == "Extracting 1 of 3" &&
               !item("extractHereAction");
    }, "measurable progress");
    const auto stop = point("extractStop");
    const auto image = w->grabWindow();
    if (image.size() != w->size() || !image.save("/work/running.png"))
        qFatal("extract frame");
    for (auto name : {"extractStatus", "extractStop"}) {
        auto *control = progress(name);
        if (!control)
            qFatal("missing %s", name);
        const auto rect = control->mapRectToScene(control->boundingRect()).toAlignedRect();
        if (!image.rect().contains(rect) || !image.copy(rect).save(QString("/work/%1.png").arg(name)))
            qFatal("clipped %s", name);
    }
    QTest::mouseMove(w, stop);
    QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier, stop);
    if (phase != Synced || item("extractUndo"))
        qFatal("premature extraction result");
    const auto heldNs = held.nsecsElapsed();
    phase = Released;
    phase.notify_all();
    expect([&] {
        auto *label = item("extractStatus");
        return phase == Returned && !item("extractStop") && item("extractUndo") && label &&
               label->property("text").toString() == "Extraction cancelled.";
    }, "confirmed cancellation");
    if (!w->grabWindow().save("/work/cancelled.png"))
        qFatal("cancelled frame");
    click("extractUndo");
    expect([&] {
        auto *label = item("extractStatus");
        return label && label->property("text").toString() == "Partial results moved to Trash." &&
               !item("extractStop") && !item("extractUndo");
    }, "undo");
    checkEvents(watch);
    frame.report("archive", "extract");
    std::fprintf(stderr, "HOLD archive extract after_sync_ns=%lld reduced=%d\n",
                 static_cast<long long>(heldNs), int(reduced));
    std::fprintf(stderr, "PASS archive extract sync-held UI-stop unpublished undo-bytes\n");
    qApp->quit();
}

static void start() {
    auto *timer = new QTimer(qApp);
    QObject::connect(timer, &QTimer::timeout, timer, [timer] {
        for (auto *window : QGuiApplication::allWindows()) {
            auto *w = qobject_cast<QQuickWindow *>(window);
            if (!w || !w->isVisible())
                continue;
            auto *model = w->findChild<QObject *>("folderModel");
            auto *view = w->findChild<QQuickItem *>("folderView");
            if (!model || !view || !view->hasActiveFocus() || model->property("busy").toBool() ||
                model->property("refreshing").toBool() || model->property("sorting").toBool() ||
                !model->property("totalCount").toInt())
                continue;
            timer->stop();
            run(w, model);
            return;
        }
    });
    timer->start(40);
}
Q_COREAPP_STARTUP_FUNCTION(start)
