// REQ-UX-003. Hold a completed staging sync before the last publication check.
#include "../cancel-routes/progress_frame.h"
#include <QGuiApplication>
#include <QImage>
#include <QSignalSpy>
#include <QTest>
#include <QTimer>
#include <cerrno>
#include <cstdlib>
#include <cstring>
#include <dlfcn.h>
#include <sys/inotify.h>
#include <sys/stat.h>
#include <unistd.h>

namespace {
enum Phase { Idle, Armed, Synced, Released, Returned };
std::atomic<Phase> phase{Idle};
const char *part;
} // namespace

// Restrict the barrier to the actual nonempty .part inode. Keep the kernel result.
extern "C" int fsync(int fd) {
    static auto real = reinterpret_cast<int (*)(int)>(dlsym(RTLD_NEXT, "fsync"));
    if (!real)
        std::abort();
    const int result = real(fd);
    if (!result && phase == Armed) {
        const int saved = errno;
        struct stat staged{}, actual{};
        Phase expected = Armed;
        if (!lstat(part, &staged) && !fstat(fd, &actual) && S_ISREG(actual.st_mode) &&
            actual.st_size > 0 && staged.st_dev == actual.st_dev &&
            staged.st_ino == actual.st_ino && phase.compare_exchange_strong(expected, Synced)) {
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
    int created = 0, removed = 0;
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
            if (!event->len || std::strcmp(event->name, part) ||
                (event->mask & ~(IN_CREATE | IN_MODIFY | IN_DELETE)))
                qFatal("unexpected archive publication or mutation mask=%x", event->mask);
            if (event->mask & IN_CREATE)
                ++created;
            if (event->mask & IN_DELETE)
                ++removed;
            offset += sizeof(inotify_event) + event->len;
        }
    }
    close(fd);
    if (created != 1 || removed != 1)
        qFatal("staging lifecycle %d/%d", created, removed);
}

static void run(QQuickWindow *w, QObject *model) {
    const auto mode = qgetenv("MODE");
    const bool aes = mode == "aes", add = mode.startsWith("add-");
    const bool reduced = qEnvironmentVariableIntValue("HICS_FM_REDUCED_MOTION") == 1;
    part = add ? (mode == "add-zip" ? "existing.zip.part" : "existing.tar.part")
               : (aes ? "a.txt.zip.part" : "a.txt.tar.part");
    const auto action = add ? "addToArchiveAction" : aes ? "createAesZipAction" : "createTarAction";
    const auto status = add   ? QStringLiteral("Adding one file…")
                        : aes ? QStringLiteral("Creating encrypted ZIP…")
                              : QStringLiteral("Creating TAR…");
    auto item = [w](const char *name) { return visible(w->contentItem(), name); };
    auto expect = [&](auto condition, const char *what) {
        if (!QTest::qWaitFor(condition, 5000))
            qFatal("archive %s %s phase=%d", mode.constData(), what, int(phase.load()));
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
    expect([&] { return model->property("selectedCount").toInt() == (add ? 2 : 1); }, "selection");
    click("selectionButton");
    expect([&] {
        auto *menu = w->findChild<QObject *>("selectionMenu");
        return menu && menu->property("opened").toBool();
    }, "selection menu");
    click(action);
    auto *dialog = w->findChild<QObject *>("tarDialog");
    expect([&] { return dialog && dialog->property("opened").toBool(); }, "confirmation");
    if (aes) {
        expect([&] { return dialog->property("encrypted").toBool(); }, "encrypted dialog");
        auto *menu = w->findChild<QObject *>("selectionMenu");
        expect([&] { return menu && !menu->property("visible").toBool(); }, "menu dismissal");
        const QByteArray input("syntheticfixture");
        for (auto name : {"aesPassword", "aesConfirmPassword"}) {
            QSignalSpy rendered(w, &QQuickWindow::frameSwapped);
            w->update();
            expect([&] { return !rendered.isEmpty(); }, "field layout frame");
            // An empty TextInput's painted text bounds are not its clickable field.
            // Hit-test the entire laid-out TextField, including its padding.
            QRectF rect;
            expect([&] {
                auto *field = item(name);
                if (!field || !field->isEnabled() || field->window() != w)
                    return false;
                const QRectF box(0, 0, field->width(), field->height());
                rect = field->mapRectToScene(box);
                return !rect.isEmpty() && field->contains(box.center()) &&
                       w->contentItem()->boundingRect().contains(rect);
            }, name);
            auto *field = item(name);
            const auto center = rect.center().toPoint();
            QTest::mouseMove(w, center);
            QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier, center);
            if (!QTest::qWaitFor([&] { return w->activeFocusItem() == field && field->hasActiveFocus(); }, 1500)) {
                const auto *focus = w->activeFocusItem();
                w->grabWindow().save("/work/field-failure.png");
                qFatal("archive %s at (%d,%d) focus=%s", name, center.x(), center.y(),
                       focus ? qPrintable(focus->objectName()) : "none");
            }
            for (char key : input) {
                if (w->activeFocusItem() != field)
                    qFatal("archive %s lost focus during input", name);
                QTest::keyClick(w, key);
            }
            const auto mask = field->property("passwordCharacter").toString();
            if (mask.size() != 1 || field->property("text").toByteArray() != input ||
                field->property("displayText").toString() != QString(input.size(), mask.at(0)))
                qFatal("archive %s masked input mismatch", name);
        }
    }
    QMetaMethod finished;
    const auto *meta = model->metaObject();
    for (int i = 0; i < meta->methodCount(); ++i)
        if (meta->method(i).name() == "tarFinished")
            finished = meta->method(i);
    QSignalSpy result(model, finished);
    if (!result.isValid())
        qFatal("archive result signal missing");
    const auto confirm = point("tarConfirm");
    const int watch = inotify_init1(IN_NONBLOCK | IN_CLOEXEC);
    if (watch < 0 || inotify_add_watch(watch, ".",
                                       IN_CREATE | IN_MODIFY | IN_DELETE | IN_MOVED_FROM |
                                           IN_MOVED_TO | IN_DELETE_SELF | IN_MOVE_SELF) < 0)
        qFatal("archive watch setup failed");
    static ProgressFrame frame;
    phase = Armed;
    auto progress = [item, dialog, reduced](const char *name) -> QQuickItem * {
        auto *stop = item("tarNoticeClose");
        auto *activity = item("tarActivity");
        if (dialog->property("visible").toBool() || !dialog->property("running").toBool() ||
            !stop || stop->property("text").toString() != "Cancel" ||
            (reduced ? activity != nullptr : !activity || !activity->property("running").toBool()))
            return nullptr;
        return item(name);
    };
    frame.start(w, progress, "tarNotice", "tarNoticeClose", status);
    QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier, confirm);
    expect([] { return phase == Synced; }, "real staging sync");
    QElapsedTimer held;
    held.start();
    expect([&] { return held.nsecsElapsed() > 200000000 && frame.heldPastDeadline(); }, "held");
    if (!result.isEmpty() || !progress("tarNotice") ||
        item("tarNotice")->property("text").toString() != status)
        qFatal("archive progress vanished before cancellation");
    const auto stop = point("tarNoticeClose");
    const auto image = w->grabWindow();
    if (image.size() != w->size() || !image.save("/work/running.png"))
        qFatal("archive frame");
    for (auto name : {"tarNotice", "tarNoticeClose"}) {
        auto *control = item(name);
        if (!control)
            qFatal("archive missing %s", name);
        const auto rect = control->mapRectToScene(control->boundingRect()).toAlignedRect();
        if (!image.rect().contains(rect) ||
            !image.copy(rect).save(QString("/work/%1.png").arg(name)))
            qFatal("archive clipped %s", name);
    }
    QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier, stop);
    expect(
        [&] {
            return dialog->property("stopping").toBool() && dialog->property("running").toBool() &&
                   item("tarNoticeClose") && !item("tarNoticeClose")->isEnabled() &&
                   item("tarNotice") &&
                   item("tarNotice")->property("text").toString() == "Cancelling…";
        },
        "UI stop pending");
    if (phase != Synced || !result.isEmpty() || !w->grabWindow().save("/work/stopping.png"))
        qFatal("premature archive completion");
    const auto heldNs = held.nsecsElapsed();
    phase = Released;
    phase.notify_all();
    expect(
        [&] {
            return phase == Returned && !result.isEmpty() &&
                   !dialog->property("running").toBool() &&
                   !dialog->property("stopping").toBool() && !item("tarActivity") &&
                   item("tarNotice") &&
                   item("tarNotice")->property("text").toString() ==
                       (add ? "Adding the file was cancelled." : "Archive creation cancelled.") &&
                   item("tarNoticeClose") && item("tarNoticeClose")->isEnabled() &&
                   item("tarNoticeClose")->property("text").toString() == "Close";
        },
        "worker-confirmed cancellation");
    if (result.size() != 1 || result.first().size() != 2 || result.first()[0].toInt() != 3 ||
        !result.first()[1].isValid() || !result.first()[1].toString().isEmpty() ||
        !w->grabWindow().save("/work/cancelled.png"))
        qFatal("wrong archive completion or published folder");
    checkEvents(watch);
    click("tarNoticeClose");
    expect([&] { return !item("tarNotice") && !item("tarNoticeClose"); }, "dismiss");
    frame.report("archive", mode.constData());
    std::fprintf(stderr, "HOLD archive %s after_sync_ns=%lld reduced=%d\n", mode.constData(),
                 static_cast<long long>(heldNs), int(reduced));
    std::fprintf(stderr, "PASS archive %s sync-held UI-stop status=3 unpublished part-removed\n",
                 mode.constData());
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
