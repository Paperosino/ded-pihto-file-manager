#include "../cancel-routes/progress_frame.h"
#include <QClipboard>
#include <QFile>
#include <QGuiApplication>
#include <QJsonDocument>
#include <QJsonObject>
#include <QMimeData>
#include <QTest>
#include <QTimer>
#include <dlfcn.h>
#include <fcntl.h>
#include <sys/stat.h>
#include <sys/sysmacros.h>
#include <unistd.h>

// Suspend only the return of a successful syscall on the chosen fixture.
enum Phase { Idle, Armed, Held, Released, Returned };
static std::atomic<Phase> phase{Idle};
static struct stat source{};
static bool compareMode;
static char stage[512];

static void hold() {
    if (gettid() == getpid())
        qFatal("blocking I/O on GUI thread");
    Phase expected = Armed;
    if (phase.compare_exchange_strong(expected, Held)) {
        phase.wait(Held);
        phase = Returned;
    }
}

extern "C" int fsync(int fd) {
    static auto real = reinterpret_cast<decltype(&fsync)>(dlsym(RTLD_NEXT, "fsync"));
    int result = real(fd);
    if (!result && phase == Armed && !compareMode) {
        const int saved = errno;
        char path[64], name[sizeof(stage)]{};
        snprintf(path, sizeof(path), "/proc/self/fd/%d", fd);
        if (readlink(path, name, sizeof(name) - 1) > 0 &&
            std::string_view(name).starts_with("/work/config/hics-fm/.hics-pending-")) {
            int input = open(path, O_RDONLY | O_CLOEXEC);
            if (input >= 0) {
                char data[4096]{};
                auto n = read(input, data, sizeof(data));
                close(input);
                if (n > 0 && std::string_view(data, n).find("ux-fixture") != std::string_view::npos) {
                    memcpy(stage, name, sizeof(stage));
                    hold();
                }
            }
        }
        errno = saved;
    }
    return result;
}

extern "C" int statx(int fd, const char *name, int flags, unsigned mask, struct statx *out) noexcept {
    static auto real = reinterpret_cast<decltype(&statx)>(dlsym(RTLD_NEXT, "statx"));
    int result = real(fd, name, flags, mask, out);
    if (!result && phase == Armed && compareMode && (flags & AT_STATX_FORCE_SYNC) &&
        out->stx_ino == source.st_ino && makedev(out->stx_dev_major, out->stx_dev_minor) == source.st_dev) {
        const int saved = errno;
        hold();
        errno = saved;
    }
    return result;
}

static QQuickItem *visible(QQuickItem *root, const QString &name) {
    if (!root->isVisible())
        return nullptr;
    if (root->objectName() == name)
        return root;
    for (auto *child : root->childItems())
        if (auto *item = visible(child, name))
            return item;
    return nullptr;
}

static void run(QQuickWindow *w, QQuickItem *view, QObject *model) {
    static ProgressFrame frame;
    auto item = [w](const char *name) { return visible(w->contentItem(), name); };
    auto wait = [w](auto test, const char *step) {
        if (!QTest::qWaitFor(test, 5000))
            qFatal("settings %s phase=%d focus=%s", step, int(phase.load()),
                   w->activeFocusItem() ? qPrintable(w->activeFocusItem()->objectName()) : "-");
    };
    auto click = [&](const char *name) {
        auto *button = item(name);
        if (!button || !button->isEnabled())
            qFatal("disabled %s", name);
        QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier,
                          button->mapToScene(button->boundingRect().center()).toPoint());
    };
    auto key = [w](Qt::Key k, Qt::KeyboardModifiers m = Qt::NoModifier) { QTest::keyClick(w, k, m); };
    auto type = [w](QByteArray text) {
        for (char c : text)
            QTest::keyClick(w, c);
    };
    auto tab = [&](const char *name, bool back = false) {
        auto *target = item(name);
        if (!target || !target->isEnabled())
            qFatal("no %s", name);
        for (int i = 0; i < 40 && !target->hasActiveFocus(); ++i)
            key(back ? Qt::Key_Backtab : Qt::Key_Tab, back ? Qt::ShiftModifier : Qt::NoModifier);
        if (!target->hasActiveFocus())
            qFatal("cannot reach %s", name);
    };
    const auto mode = qgetenv("MODE");
    compareMode = mode == "compare";
    bool setting = mode == "setting", remove = mode == "remove";
    auto command = [&] {
        key(Qt::Key_P, Qt::ControlModifier | Qt::ShiftModifier);
        wait([&] { return item("commandQuery") && item("commandQuery")->hasActiveFocus(); }, "palette");
        type("singleclickopen");
        auto *palette = w->findChild<QObject *>("commandPalette");
        wait([&] { return palette && palette->property("selectedCode").toString() == "singleClickOpen"; },
             "command");
    };
    const char *action = remove ? "batchRenameDeletePreset" : "batchRenameSavePreset";
    QObject *dialog = nullptr, *job = nullptr;
    auto count = [&] {
        auto *picker = item("batchRenamePresets");
        return picker ? picker->property("count").toInt() : -1;
    };
    if (setting) {
        command();
    } else {
        key(Qt::Key_A, Qt::ControlModifier);
        wait([&] { return view->property("selectionCount").toInt() == (compareMode ? 1 : 2); }, "selection");
        if (compareMode) {
            if (lstat("/work/home/a.txt", &source))
                qFatal("source");
            key(Qt::Key_C, Qt::ControlModifier);
            wait(
                [] {
                    auto *data = QGuiApplication::clipboard()->mimeData();
                    return data && data->urls() == QList<QUrl>{QUrl::fromLocalFile("/work/home/a.txt")};
                },
                "clipboard");
            key(Qt::Key_L, Qt::ControlModifier);
            wait([&] { return item("addressField") && item("addressField")->hasActiveFocus(); }, "address");
            type("/work/dest");
            key(Qt::Key_Return);
            wait(
                [&] {
                    return view->hasActiveFocus() && model->property("location").toString() == "/work/dest" &&
                           !model->property("busy").toBool() && view->property("pasteEnabled").toBool();
                },
                "target");
            key(Qt::Key_V, Qt::ControlModifier);
            dialog = w->findChild<QObject *>("copyDialog");
            wait(
                [&] {
                    return dialog && dialog->property("opened").toBool() &&
                           dialog->property("conflictsLeft").toInt() == 1 && item("copyCompare");
                },
                "conflict");
            job = w->findChild<QObject *>("copyJob");
            if (!job || !job->property("conflictDetail").isValid())
                qFatal("copy job");
        } else {
            key(Qt::Key_R, Qt::ControlModifier | Qt::ShiftModifier);
            wait(
                [&] {
                    return count() == 1 && item("batchRenamePattern") &&
                           item("batchRenamePattern")->hasActiveFocus();
                },
                "preset");
            tab("batchRenamePresets", true);
            key(Qt::Key_Space);
            key(Qt::Key_Home);
            wait([&] { return item("batchRenamePresets")->property("highlightedIndex").toInt() == 0; },
                 "first preset");
            key(Qt::Key_Return);
            wait([&] { return item("batchRenamePattern")->property("text").toString() == "other-{nn}"; },
                 "applied preset");
            if (!remove) {
                tab("batchRenamePresetName");
                key(Qt::Key_A, Qt::ControlModifier);
                type("edited");
            }
            tab(action);
        }
    }
    auto trigger = [&] {
        if (compareMode)
            click("copyCompare");
        else
            key(setting ? Qt::Key_Return : Qt::Key_Space);
    };
    const char *label = compareMode ? "copyComparisonProgress"
                        : setting   ? "preferencesStatusLabel"
                                    : "batchPresetProgress";
    const char *stop = compareMode ? "copyCompare" : setting ? "cancelPreferenceSave" : "batchPresetCancel";
    phase = Armed;
    frame.start(w, item, label, stop, compareMode ? "Checking for conflicts…" : "Saving preferences…");
    trigger();
    wait([] { return phase == Held; }, "syscall");
    QElapsedTimer held;
    held.start();
    wait([&] { return held.nsecsElapsed() > 200000000 && frame.heldPastDeadline(); }, "delay");
    if (!item(label) || (!compareMode && !QFile::copy(stage, "/work/staged.toml")))
        qFatal("no held operation");
    const auto image = w->grabWindow();
    const auto area = item(label)->mapRectToScene(item(label)->boundingRect()).toAlignedRect();
    if (image.size() != w->size() || !image.rect().contains(area) || !image.save("/work/loading.png") ||
        !image.copy(area).save("/work/progress.png"))
        qFatal("missing progress pixels");
    if (compareMode && (item(stop)->property("text").toString() != "Cancel" ||
                        !job->property("conflictDetail").toString().isEmpty()))
        qFatal("comparison not pending");
    click(stop);
    if (compareMode &&
        (dialog->property("comparing").toBool() || dialog->property("pairIndex").toInt() != -1))
        qFatal("comparison still active");
    const auto duration = held.nsecsElapsed();
    phase = Released;
    phase.notify_all();
    wait([&] { return phase == Returned && !item(label); }, "stop");
    if (item("preferencesErrorLabel") || (setting && view->property("singleClickOpen").toBool()) ||
        (!compareMode && !setting && count() != 1))
        qFatal("cancel changed preferences");
    QFile marker("/work/stopped");
    if (!marker.open(QIODevice::WriteOnly | QIODevice::NewOnly))
        qFatal("stop marker");
    marker.close();
    wait([] { return QFile::exists("/work/retry"); }, "disk check");
    if (setting)
        command();
    else if (!compareMode)
        tab(action);
    else if (!job->property("conflictDetail").toString().isEmpty() || item("copyPairDecision"))
        qFatal("late comparison published");
    trigger();
    wait(
        [&] {
            if (setting)
                return !item(label) && view->property("singleClickOpen").toBool();
            if (!compareMode)
                return !item(label) && count() == (remove ? 0 : 2);
            auto pair = QJsonDocument::fromJson(job->property("conflictDetail").toString().toUtf8()).object();
            return item("copyPairDecision") && pair["left"].toObject()["size"].toString() == "3" &&
                   pair["right"].toObject()["size"].toString() == "5" && !job->property("busy").toBool();
        },
        "retry");
    std::fprintf(stderr, "HELD settings %s duration_ns=%lld\n", mode.constData(),
                 static_cast<long long>(duration));
    frame.report("settings", mode.constData());
    std::fprintf(stderr, "PASS settings %s cancel and retry\n", mode.constData());
    qApp->quit();
}

static void setup() {
    auto *timer = new QTimer(qApp);
    QObject::connect(timer, &QTimer::timeout, timer, [timer] {
        for (auto *window : QGuiApplication::allWindows()) {
            auto *w = qobject_cast<QQuickWindow *>(window);
            if (!w || !w->isExposed())
                continue;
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
