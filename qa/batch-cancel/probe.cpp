#include "../cancel-routes/progress_frame.h"
#include <QDir>
#include <QFile>
#include <QGuiApplication>
#include <QTest>
#include <QTimer>
#include <cerrno>
#include <cstdlib>
#include <cstring>
#include <dlfcn.h>
#include <sys/stat.h>

// Observe a genuine first staging rename and hold its successful return.
// No failure is injected. Only clicking the real button can stop this batch.
enum Phase { Idle, Armed, Held, Released, Returned };
static std::atomic<Phase> phase{Idle};
static std::atomic<unsigned> moves{}, reverted{};
static struct stat folder{}, first{}, second{};
static char staging[256]{};

static bool home(int fd) {
    struct stat s{};
    return !fstat(fd, &s) && s.st_dev == folder.st_dev && s.st_ino == folder.st_ino;
}

extern "C" int renameat2(int a, const char *from, int b, const char *to, unsigned flags) noexcept {
    static const auto real = reinterpret_cast<decltype(&renameat2)>(dlsym(RTLD_NEXT, "renameat2"));
    if (!real) std::abort();
    const int rc = real(a, from, b, to, flags);
    const int saved = errno;
    if (!rc && phase != Idle && home(a) && home(b)) {
        const unsigned n = ++moves;
        if (n == 1 && phase == Armed && !std::strcmp(from, "a.txt")
            && !std::strncmp(to, ".hics-rn-", 9) && std::strlen(to) < sizeof staging
            && flags == RENAME_NOREPLACE) {
            std::memcpy(staging, to, std::strlen(to) + 1);
            phase = Held;
            phase.wait(Held);
            phase = Returned;
        } else if (n == 2 && phase == Returned && !std::strcmp(from, staging)
                   && !std::strcmp(to, "a.txt") && flags == RENAME_NOREPLACE) {
            ++reverted;
        }
    }
    errno = saved;
    return rc;
}

static bool content(const QString &name, const struct stat &initial, const QByteArray &bytes) {
    struct stat actual{};
    QFile f(name);
    return !lstat(QFile::encodeName(name).constData(), &actual)
        && actual.st_dev == initial.st_dev && actual.st_ino == initial.st_ino
        && f.open(QIODevice::ReadOnly) && f.readAll() == bytes;
}

static void checkDisk(bool held) {
    const QString a = held ? QString::fromLatin1(staging) : QStringLiteral("a.txt");
    const auto files = QDir("/work/home").entryList(QDir::AllEntries | QDir::Hidden
                                                   | QDir::System | QDir::NoDotAndDotDot);
    if (files.size() != 2 || !files.contains(a) || !files.contains("b.txt")
        || !content(a, first, "first\n") || !content("b.txt", second, "second\n"))
        qFatal("batch unexpected disk state held=%d", int(held));
}

static QQuickItem *byText(QQuickItem *parent, const QString &text, bool button) {
    if (!parent || !parent->isVisible()) return nullptr;
    if (parent->property("text").toString() == text
        && (!button || parent->property("pressed").isValid())) return parent;
    for (auto *child : parent->childItems())
        if (auto *item = byText(child, text, button)) return item;
    return nullptr;
}

static void run(QQuickWindow *w, QQuickItem *view, QObject *batch) {
    static ProgressFrame frame;
    auto busy = [batch] { return batch->property("busy").toBool(); };
    auto expect = [&](auto condition, const char *why) {
        if (!QTest::qWaitFor(condition, 5000))
            qFatal("batch %s phase=%d moves=%u busy=%d focus=%s error=%s", why, int(phase.load()),
                   moves.load(), int(busy()),
                   w->activeFocusItem() ? qPrintable(w->activeFocusItem()->objectName()) : "-",
                   qPrintable(batch->property("error").toString()));
    };
    if (stat("/work/home", &folder) || lstat("a.txt", &first) || lstat("b.txt", &second))
        qFatal("batch fixture");
    checkDisk(false);
    QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
    expect([&] { return view->property("selectionCount").toInt() == 2; }, "select both");
    QTest::keyClick(w, Qt::Key_R, Qt::ControlModifier | Qt::ShiftModifier);
    expect([&] {
        return w->activeFocusItem() && w->activeFocusItem()->objectName() == "batchRenamePattern";
    }, "pattern");
    QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
    for (char c : QByteArray("doc##")) QTest::keyClick(w, c);
    expect([&] {
        auto *preview = w->findChild<QQuickItem *>("batchRenamePreview");
        return preview && preview->property("count").toInt() == 2 && !busy()
            && batch->property("canApply").toBool()
            && batch->property("previewJson").toString().contains("doc01.txt")
            && batch->property("previewJson").toString().contains("doc02.txt");
    }, "valid preview");
    auto *dialog = w->findChild<QObject *>("batchRenameDialog");
    expect([&] { return dialog && dialog->property("opened").toBool(); }, "batch dialog opened");
    auto find = [dialog](const char *name) {
        const bool button = !std::strcmp(name, "cancel");
        auto *parent = dialog->property(button ? "footer" : "contentItem").value<QQuickItem *>();
        return byText(parent, button ? QStringLiteral("Cancel operation")
                                    : QStringLiteral("Processing…"), button);
    };
    if (find("cancel") || find("progress")) qFatal("preview still in progress");
    phase = Armed;
    frame.start(w, find, "progress", "cancel", QStringLiteral("Processing…"));
    QTest::keyClick(w, Qt::Key_Return);
    expect([&] { return busy() && phase == Held; }, "first staged rename");
    QElapsedTimer held;
    held.start();
    expect([&] { return held.nsecsElapsed() > 200000000 && frame.heldPastDeadline(); }, "held");
    checkDisk(true);
    auto *stop = find("cancel");
    auto *status = find("progress");
    if (!busy() || moves != 1 || !stop || !stop->isEnabled() || !status
        || batch->property("undoPercent").toInt() != -1) qFatal("missing batch activity");
    const auto image = w->grabWindow();
    const auto area = status->mapRectToScene(status->boundingRect()).toAlignedRect();
    const auto button = stop->mapRectToScene(stop->boundingRect()).toAlignedRect();
    if (image.size() != w->size() || !image.rect().contains(area) || !image.rect().contains(button)
        || !image.save("/work/loading.png") || !image.copy(area).save("/work/progress.png")
        || !image.copy(button).save("/work/stop.png")) qFatal("batch pixels");
    const auto center = stop->mapToScene(stop->boundingRect().center()).toPoint();
    QTest::mouseMove(w, center);
    QTest::mousePress(w, Qt::LeftButton, Qt::NoModifier, center);
    if (!stop->property("pressed").toBool()) qFatal("batch stop not pressed");
    QTest::mouseRelease(w, Qt::LeftButton, Qt::NoModifier, center);
    if (phase != Held || !busy()) qFatal("batch finished before rename returned");
    checkDisk(true);
    phase = Released;
    phase.notify_all();
    expect([&] { return phase == Returned && !busy() && !find("progress") && !find("cancel"); },
           "rollback");
    checkDisk(false);
    if (moves != 2 || reverted != 1 || batch->property("canUndo").toBool()
        || batch->property("canRedo").toBool()) qFatal("invalid rollback or undo receipt");
    frame.report("batch-apply", "button");
    std::fprintf(stderr, "PASS batch apply button staged=1 restored=1 published=0\n");
    qApp->quit();
}

static void setup() {
    auto *timer = new QTimer(qApp);
    QObject::connect(timer, &QTimer::timeout, timer, [timer] {
        for (auto *window : QGuiApplication::allWindows()) {
            auto *w = qobject_cast<QQuickWindow *>(window);
            if (!w || !w->isExposed()) continue;
            auto *view = w->findChild<QQuickItem *>("folderView");
            auto *folderModel = w->findChild<QObject *>("folderModel");
            auto *batch = w->findChild<QObject *>("batchRenameModel");
            if (folderModel && batch && view && view->hasActiveFocus()
                && !folderModel->property("busy").toBool() && !folderModel->property("refreshing").toBool()
                && folderModel->property("count").toInt() == 2) {
                timer->stop();
                run(w, view, batch);
                return;
            }
        }
    });
    timer->start(50);
}
Q_COREAPP_STARTUP_FUNCTION(setup)
