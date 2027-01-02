#include "../cancel-routes/progress_frame.h"
#include <QFile>
#include <QGuiApplication>
#include <QTest>
#include <QTimer>
#include <cerrno>
#include <cstdlib>
#include <dlfcn.h>
#include <sys/stat.h>
#include <sys/statvfs.h>

// Hold the real result of the namespace preflight, never a mutating syscall.
// Cancellation must reach the waiting request before we return the result.
enum Phase { Idle, Armed, Held, Released, Returned };
static std::atomic<Phase> phase{Idle};
static struct stat folder{}, source{};

extern "C" int fstatvfs(int fd, struct statvfs *out) noexcept {
    static const auto real = reinterpret_cast<int (*)(int, struct statvfs *)>(
        dlsym(RTLD_NEXT, "fstatvfs"));
    if (!real) std::abort();
    const int result = real(fd, out);
    if (!result && phase == Armed) {
        const int saved = errno;
        struct stat actual{};
        Phase expected = Armed;
        if (!fstat(fd, &actual) && actual.st_dev == folder.st_dev && actual.st_ino == folder.st_ino
            && phase.compare_exchange_strong(expected, Held)) {
            phase.wait(Held);
            phase = Returned;
        }
        errno = saved;
    }
    return result;
}

static QQuickItem *visible(QQuickItem *parent, const QString &name) {
    if (!parent->isVisible()) return nullptr;
    if (parent->objectName() == name) return parent;
    for (auto *child : parent->childItems())
        if (auto *match = visible(child, name)) return match;
    return nullptr;
}

static void untouched() {
    struct stat actual{};
    QFile file("/work/home/origin");
    if (lstat("/work/home/origin", &actual) || actual.st_dev != source.st_dev
        || actual.st_ino != source.st_ino || !file.open(QIODevice::ReadOnly)
        || file.readAll() != "sentinel\n"
        || !lstat("/work/home/result", &actual) || errno != ENOENT)
        qFatal("namespace changed before commit");
}

static void run(QQuickWindow *w, QQuickItem *view, QObject *model) {
    static ProgressFrame frame;
    const auto route = qgetenv("ROUTE");
    const auto mode = qgetenv("MODE");
    auto item = [w](const char *name) { return visible(w->contentItem(), name); };
    auto busy = [model] { return model->property("creatingDirectory").toBool(); };
    auto expect = [&](auto condition, const char *why) {
        if (!QTest::qWaitFor(condition, 5000))
            qFatal("namespace %s %s %s phase=%d busy=%d focus=%s error=%s", route.constData(),
                   mode.constData(), why, int(phase.load()), int(busy()),
                   w->activeFocusItem() ? qPrintable(w->activeFocusItem()->objectName()) : "-",
                   qPrintable(model->property("creationError").toString()));
    };
    if (stat("/work/home", &folder) || lstat("/work/home/origin", &source)
        || !S_ISREG(source.st_mode)) qFatal("namespace fixture");
    untouched();
    auto edit = [&] {
        if (!item("newFolderName")) {
            expect([&] { return view->hasActiveFocus() && !model->property("refreshing").toBool(); },
                   "folder focus");
            if (route == "rename") {
                QTest::keyClick(w, Qt::Key_Home);
                expect([&] { return view->property("selectionCount").toInt() == 1; }, "select");
                QTest::keyClick(w, Qt::Key_F2);
            } else if (route == "mkdir" || route == "create") {
                QTest::keyClick(w, route == "mkdir" ? Qt::Key_N : Qt::Key_M,
                                Qt::ControlModifier | Qt::ShiftModifier);
            } else qFatal("unknown route");
        }
        expect([&] {
            auto *field = item("newFolderName");
            return field && field->hasActiveFocus() && !field->property("readOnly").toBool();
        }, "editor focus");
        QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
        for (char c : QByteArray("result")) QTest::keyClick(w, c);
        expect([&] {
            auto *field = item("newFolderName");
            return field && field->property("text").toString() == "result";
        }, "typed name");
    };
    edit();
    const QString label = route == "mkdir" ? QStringLiteral("Creating folder…")
                        : route == "create" ? QStringLiteral("Creating file…")
                                            : QStringLiteral("Renaming…");
    phase = Armed;
    frame.start(w, item, "namespaceEditProgress", "createFolderCancel", label);
    QTest::keyClick(w, Qt::Key_Return);
    expect([&] { return busy() && phase == Held; }, "preflight");
    QElapsedTimer held;
    held.start();
    expect([&] { return held.nsecsElapsed() > 200000000 && frame.heldPastDeadline(); }, "held");
    auto *stop = item("createFolderCancel");
    auto *activity = item("namespaceEditProgress");
    if (!busy() || !stop || !stop->isEnabled() || !activity
        || activity->property("text").toString() != label) qFatal("progress or stop missing");
    const auto image = w->grabWindow();
    const auto area = activity->mapRectToScene(activity->boundingRect()).toAlignedRect();
    const auto button = stop->mapRectToScene(stop->boundingRect()).toAlignedRect();
    if (image.size() != w->size() || !image.rect().contains(area) || !image.rect().contains(button)
        || !image.save("/work/loading.png") || !image.copy(area).save("/work/progress.png")
        || !image.copy(button).save("/work/stop.png")) qFatal("namespace pixels");
    untouched();
    if (mode == "escape") QTest::keyClick(w, Qt::Key_Escape);
    else if (mode == "button") {
        const auto center = stop->mapToScene(stop->boundingRect().center()).toPoint();
        QTest::mouseMove(w, center);
        QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier, center);
    } else qFatal("unknown mode");
    expect([&] { return !busy() && !item("namespaceEditProgress"); }, "cancel before release");
    if (phase != Held) qFatal("preflight prematurely released");
    untouched();
    phase = Released;
    phase.notify_all();
    expect([] { return phase == Returned; }, "release");
    untouched();
    edit();
    QTest::keyClick(w, Qt::Key_Return);
    expect([&] {
        return !busy() && !item("newFolderName") && model->property("creationError").toString().isEmpty()
            && QFile::exists("/work/home/result");
    }, "retry");
    frame.report(route.constData(), mode.constData());
    std::fprintf(stderr, "PASS namespace %s %s held cancel retry\n", route.constData(), mode.constData());
    qApp->quit();
}

static void setup() {
    auto *timer = new QTimer(qApp);
    QObject::connect(timer, &QTimer::timeout, timer, [timer] {
        for (auto *window : QGuiApplication::allWindows()) {
            auto *w = qobject_cast<QQuickWindow *>(window);
            if (!w || !w->isExposed()) continue;
            auto *view = w->findChild<QQuickItem *>("folderView");
            auto *model = w->findChild<QObject *>("folderModel");
            if (model && view && view->hasActiveFocus() && !model->property("busy").toBool()
                && !model->property("refreshing").toBool() && model->property("count").toInt() == 1) {
                timer->stop();
                run(w, view, model);
                return;
            }
        }
    });
    timer->start(50);
}
Q_COREAPP_STARTUP_FUNCTION(setup)
