#include "../cancel-routes/progress_frame.h"
#include <QGuiApplication>
#include <QKeyEvent>
#include <QMouseEvent>
#include <atomic>
#include <cerrno>
#include <dlfcn.h>
#include <sys/stat.h>
#include <unistd.h>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <cstdio>

enum Phase { Idle, Armed, Reading, Released, Returned };
static std::atomic<Phase> phase{Idle};
static struct stat fixture{};

// Keep the worker inside the first successful metadata read after Restore.
extern "C" ssize_t read(int fd, void *buffer, size_t count) {
    static auto real = reinterpret_cast<decltype(&read)>(dlsym(RTLD_NEXT, "read"));
    const auto result = real(fd, buffer, count);
    if (result > 0 && phase == Armed) {
        const int saved = errno;
        struct stat actual{};
        Phase expected = Armed;
        if (!fstat(fd, &actual) && actual.st_dev == fixture.st_dev && actual.st_ino == fixture.st_ino
            && phase.compare_exchange_strong(expected, Reading)) {
            phase.wait(Reading);
            phase = Returned;
        }
        errno = saved;
    }
    return result;
}

static QQuickItem *visible(QQuickItem *root, const QString &name) {
    if (!root->isVisible()) return nullptr;
    if (root->objectName() == name) return root;
    for (auto *child : root->childItems())
        if (auto *match = visible(child, name)) return match;
    return nullptr;
}

static void click(QQuickItem *button) {
    if (!button || !button->isEnabled()) qFatal("missing enabled button");
    auto pos = button->mapToScene(button->boundingRect().center()).toPoint();
    QTest::mouseMove(button->window(), pos);
    QTest::mouseClick(button->window(), Qt::LeftButton, Qt::NoModifier, pos);
}

// Do not pump the event queue between delivery and observing the acknowledgement.
// The cancellable receipt lookup can finish while its blocking read is still held.
static void requestStop(QQuickWindow *window, QQuickItem *button, bool escape) {
    if (escape) {
        for (auto type : {QEvent::KeyPress, QEvent::KeyRelease}) {
            QKeyEvent event(type, Qt::Key_Escape, Qt::NoModifier);
            QCoreApplication::sendEvent(window, &event);
        }
        return;
    }
    const auto point = button->mapToScene(button->boundingRect().center());
    for (auto type : {QEvent::MouseMove, QEvent::MouseButtonPress, QEvent::MouseButtonRelease}) {
        QMouseEvent event(type, point, window->mapToGlobal(point),
                          type == QEvent::MouseMove ? Qt::NoButton : Qt::LeftButton,
                          type == QEvent::MouseButtonPress ? Qt::LeftButton : Qt::NoButton,
                          Qt::NoModifier);
        QCoreApplication::sendEvent(window, &event);
        if (type == QEvent::MouseButtonPress && !button->property("pressed").toBool())
            qFatal("restore stop missed press at %g,%g", double(point.x()), double(point.y()));
    }
}

static void run() {
    auto *timer = new QTimer(qApp);
    QObject::connect(timer, &QTimer::timeout, timer, [timer] {
        static int step = 0, ticks = 0;
        static ProgressFrame frame;
        static QRectF hovered;
        if (++ticks > 750) qFatal("restore timeout at step %d", step);
        for (auto *window : QGuiApplication::allWindows()) {
            auto *w = qobject_cast<QQuickWindow *>(window);
            if (!w || !w->isExposed()) continue;
            auto *model = w->findChild<QObject *>("trashModel");
            auto *panel = w->findChild<QObject *>("trashPanel");
            if (!model || !panel) continue;
            auto item = [w](const char *name) { return visible(w->contentItem(), name); };
            auto flag = [model](const char *name) { return model->property(name).toBool(); };
            auto *progress = item("trashRestoreProgress");
            auto *stop = item("trashRestoreStop");
            auto *restore = item("trashRestore-0");
            const auto text = progress ? progress->property("text").toString() : QString();
            const bool opened = panel->property("opened").toBool();
            const bool pending = opened && flag("busy") && flag("restoreActive")
                && !flag("restoreCancelled");
            switch (step) {
            case 0:
                if (!item("trashButton")) return;
                click(item("trashButton"));
                break;
            case 1:
                if (!opened || flag("busy") || !restore || !restore->isEnabled()) {
                    hovered = {};
                    return;
                }
                // Hover can trigger a deferred relayout of the delegate.
                // Require a stable, rendered target before the only click.
                {
                    const auto rect = restore->mapRectToScene(restore->boundingRect());
                    if (rect.isEmpty() || !w->contentItem()->boundingRect().contains(rect)) return;
                    if (hovered != rect) {
                        hovered = rect;
                        QTest::mouseMove(w, rect.center().toPoint());
                        if (w->grabWindow().isNull()) qFatal("restore layout capture failed");
                        return;
                    }
                }
                if (model->property("count").toInt() != 1) qFatal("unexpected fixture");
                if (stat("/work/data/Trash/info/probe.trashinfo", &fixture)
                    || !S_ISREG(fixture.st_mode)) qFatal("invalid metadata fixture");
                phase = Armed;
                frame.start(w, item, "trashRestoreProgress", "trashRestoreStop",
                            QStringLiteral("Restoring from Trash…"));
                click(restore);
                break;
            case 2:
                if (!pending || flag("restoreStopping")) qFatal("premature completion: phase=%d open=%d busy=%d active=%d cancelled=%d error=%s",
                    int(phase.load()), int(opened), int(flag("busy")), int(flag("restoreActive")),
                    int(flag("restoreCancelled")), qPrintable(model->property("error").toString()));
                if (frame.clock.elapsed() > 1000) qFatal("late metadata barrier");
                if (!frame.heldPastDeadline() || phase != Reading) return;
                if (!progress || !stop) qFatal("progress disappeared");
                if (!stop->isEnabled() || text != QStringLiteral("Restoring from Trash…")
                    || !w->grabWindow().save("/work/progress.png")) qFatal("progress");
                requestStop(w, stop, qEnvironmentVariable("MODE") == "escape");
                {
                    auto *status = item("trashRestoreProgress");
                    auto *button = item("trashRestoreStop");
                    const auto message = status ? status->property("text").toString() : QString();
                    if (phase != Reading || !panel->property("opened").toBool() || !flag("busy")
                        || !flag("restoreActive") || flag("restoreCancelled") || !flag("restoreStopping")
                        || !button || button->isEnabled()
                        || message != QStringLiteral("Stopping… The item may still be restored."))
                        qFatal("stop acknowledgement: phase=%d open=%d busy=%d active=%d cancelled=%d "
                               "stopping=%d enabled=%d text=%s", int(phase.load()),
                               int(panel->property("opened").toBool()), int(flag("busy")),
                               int(flag("restoreActive")), int(flag("restoreCancelled")),
                               int(flag("restoreStopping")), button ? int(button->isEnabled()) : -1,
                               qPrintable(message));
                    if (!w->grabWindow().save("/work/stopping.png")) qFatal("stop capture");
                }
                if (phase != Reading) qFatal("missing pending read");
                std::fprintf(stderr, "ACK restore stop while reading\n");
                phase = Released;
                phase.notify_all();
                break;
            case 3:
                if (flag("busy") || phase == Released) return;
                if (phase != Returned || !opened
                    || !flag("restoreCancelled") || flag("restoreActive") || stop
                    || text != QStringLiteral("Restore cancelled.") || !restore || !restore->isEnabled()
                    || !model->property("error").toString().isEmpty()
                    || model->property("count").toInt() != 1
                    || !w->grabWindow().save("/work/cancelled.png")) qFatal("cancel result");
                timer->stop();
                frame.report("restore", qEnvironmentVariable("MODE") == "escape" ? "escape" : "button");
                std::fprintf(stderr, "PASS restore cancellation\n");
                QCoreApplication::quit();
                return;
            }
            ++step;
            return;
        }
    });
    timer->start(20);
}
Q_COREAPP_STARTUP_FUNCTION(run)
