#include "../cancel-routes/progress_frame.h"
#include <QGuiApplication>
#include <QMetaProperty>
#include <QSignalSpy>
#include <QTest>
#include <QTimer>
#include <cerrno>
#include <dlfcn.h>
#include <sys/stat.h>
#include <unistd.h>

// Hold the real profile read in the private guest. A retry must be able to
// finish while the old syscall is still blocked.
enum Phase { Idle, Armed, Reading, Released, Returned };
static std::atomic<Phase> phase{Idle};
static struct stat fixture{};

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
        if (auto *item = visible(child, name)) return item;
    return nullptr;
}

static void run(QQuickWindow *w, QQuickItem *view, QObject *model) {
    static ProgressFrame frame;
    auto item = [w](const char *name) { return visible(w->contentItem(), name); };
    auto expect = [](auto condition, const char *what) {
        if (!QTest::qWaitFor(condition, 5000)) qFatal("template %s phase=%d", what, int(phase.load()));
    };
    auto command = [&] {
        QTest::keyClick(w, Qt::Key_P, Qt::ControlModifier | Qt::ShiftModifier);
        expect([&] { return item("commandQuery") && item("commandQuery")->hasActiveFocus(); }, "palette");
        for (char c : QByteArray("create from template")) QTest::keyClick(w, c);
        auto *palette = w->findChild<QObject *>("commandPalette");
        expect([&] {
            return palette && palette->property("selectedCode").toString() == "createTemplate";
        }, "command");
    };
    command();
    if (stat("/work/config/user-dirs.dirs", &fixture) || !S_ISREG(fixture.st_mode)) qFatal("config");
    phase = Armed;
    frame.start(w, item, "templateLoading", "cancelTemplateCatalog", QStringLiteral("Loading templates…"), "label");
    QTest::keyClick(w, Qt::Key_Return);
    expect([] { return phase == Reading; }, "profile read");
    QElapsedTimer held;
    held.start();
    expect([&] { return held.nsecsElapsed() > 200000000 && frame.heldPastDeadline(); }, "held read");
    auto *stop = item("cancelTemplateCatalog");
    auto *loading = item("templateLoading");
    if (!stop || !stop->isEnabled() || !loading || item("templateChoice0"))
        qFatal("missing template activity or stale choice");
    const auto image = w->grabWindow();
    const auto area = loading->mapRectToScene(loading->boundingRect()).toAlignedRect();
    if (image.size() != w->size() || !image.rect().contains(area)
        || !image.save("/work/loading.png") || !image.copy(area).save("/work/progress.png"))
        qFatal("missing template activity pixels");
    const auto mode = qgetenv("MODE");
    if (mode == "escape") QTest::keyClick(w, Qt::Key_Escape);
    else if (mode == "button")
        QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier,
                          stop->mapToScene(stop->boundingRect().center()).toPoint());
    else qFatal("unknown mode");
    expect([&] {
        return view->hasActiveFocus() && !item("cancelTemplateCatalog")
            && model->property("templateChoices").toString() == QStringLiteral(R"({"state":"cancelled"})");
    }, "worker cancellation");
    if (phase != Reading || view->property("newFolderEditing").toBool()) qFatal("unexpected creation");
    // The first fd still refers to the previous XDG file. Neither the old
    // directory nor the default Templates fallback can satisfy this retry.
    if (std::rename("/work/next.dirs", "/work/config/user-dirs.dirs")) qFatal("switch catalog");
    command();
    QTest::keyClick(w, Qt::Key_Return);
    expect([&] {
        auto *choice = item("templateChoice0");
        return choice && choice->hasActiveFocus() && choice->property("text").toString() == "Note.md";
    }, "retry");
    const auto retry = model->property("templateChoices").toString();
    const auto *meta = model->metaObject();
    QSignalSpy changes(model, meta->property(meta->indexOfProperty("templateChoices")).notifySignal());
    if (!changes.isValid() || retry.contains("Previous.md") || item("templateChoice1"))
        qFatal("invalid fresh catalog");
    phase = Released;
    phase.notify_all();
    expect([] { return phase == Returned; }, "release");
    QTest::keyClick(w, Qt::Key_Return);
    expect([&] {
        auto *edit = item("newFolderName");
        return edit && edit->hasActiveFocus() && edit->property("text").toString() == "Note.md";
    }, "selected key");
    if (model->property("templateChoices").toString() != retry) qFatal("late publication");
    QTest::keyClick(w, Qt::Key_Escape);
    expect([&] { return !view->property("newFolderEditing").toBool(); }, "close editor");
    if (!changes.isEmpty()) qFatal("unexpected template publication after retry");
    frame.report("templates", mode.constData());
    std::fprintf(stderr, "PASS template %s cancel and retry\n", mode.constData());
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
            if (model && view && view->hasActiveFocus() && !model->property("busy").toBool()) {
                timer->stop();
                run(w, view, model);
                return;
            }
        }
    });
    timer->start(50);
}
Q_COREAPP_STARTUP_FUNCTION(setup)
