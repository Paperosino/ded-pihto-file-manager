// Disposable guest only. Drive the ordinary application through Qt's generic
// plugin interface. Never link the helper, access its bus or modify the file.
#include "progress_frame.h"
#include <QDir>
#include <QFile>
#include <QGenericPlugin>
#include <QGuiApplication>
#include <QKeyEvent>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTimer>
#include <QUrl>
#include <cstdio>
#include <sys/stat.h>
#include <unistd.h>

namespace {
constexpr auto home = "/var/tmp/ownership-fixture/home";

QByteArray readGuest(const char *path) {
    QFile input(path);
    return input.open(QIODevice::ReadOnly) ? input.readAll().trimmed() : QByteArray();
}

QQuickItem *findItem(QQuickItem *item, const QString &name) {
    if (!item || !item->isVisible()) return nullptr;
    if (item->objectName() == name) return item;
    for (auto *child : item->childItems())
        if (auto *match = findItem(child, name)) return match;
    return nullptr;
}

class Driver final : public QObject {
    const bool cancel = QFile::exists("/gui-cancel");
    QElapsedTimer prompt;
    const bool partial = QFile::exists("/gui-partial");
    const char *const file = partial ? "/var/tmp/ownership-fixture/home/tree"
                                     : "/var/tmp/ownership-fixture/home/file2.txt";
    QTimer timer;
    int stage = 0;
    int ticks = 0;
    struct stat original {};

    void stop(const char *message) {
        timer.stop();
        std::fprintf(stderr, "ownership guest GUI failure stage=%d %s\n", stage, message);
        QCoreApplication::exit(81);
    }

    bool matches(uid_t id) const {
        struct stat st {};
        return !lstat(file, &st)
            && (partial ? S_ISDIR(st.st_mode) : S_ISREG(st.st_mode) && st.st_nlink == 1)
            && st.st_uid == id && st.st_gid == id && st.st_dev == original.st_dev
            && st.st_ino == original.st_ino && st.st_size == original.st_size;
    }

    void step() {
        // One operation per process. Render callbacks may outlive the driver.
        static ProgressFrame progress;
        if (++ticks > 200) return stop("timeout");
        if (!stage) {
            if (getuid() != 2101 || geteuid() != 2101 || getegid() != 2101
                || QDir::homePath() != home || QDir(home).canonicalPath() != home
                || !readGuest("/proc/cmdline").split(' ').contains("hics_ownership_test=1")
                || !readGuest("/sys/class/dmi/id/sys_vendor").contains("QEMU")
                || lstat(file, &original) || !matches(2101))
                return stop("fixture");
            stage = 1;
        }
        for (auto *top : QGuiApplication::topLevelWindows()) {
            auto *window = qobject_cast<QQuickWindow *>(top);
            if (!window || !window->isVisible()) continue;
            auto *dialog = window->findChild<QObject *>("propertiesDialog");
            if (!dialog) continue;
            const auto uri = QUrl::fromLocalFile(file).toString(QUrl::FullyEncoded);
            if (stage == 1) {
                if (!QMetaObject::invokeMethod(dialog, "showFor", Q_ARG(QVariant, QVariant(uri)),
                        Q_ARG(QVariant, QVariant(partial ? QStringLiteral("tree") : QStringLiteral("file2.txt"))))) return stop("showFor");
                ++stage;
                return;
            }
            auto *metadata = window->findChild<QObject *>("propertiesModel");
            if (!metadata || metadata->property("busy").toBool() || !dialog->property("opened").toBool()) return;
            if (metadata->property("requestedUri").toString() != uri) return stop("wrong URI");
            auto item = [&](const char *name) { return findItem(window->contentItem(), name); };
            auto click = [&](QQuickItem *button) {
                const auto point = button->mapToScene(button->boundingRect().center());
                QMouseEvent down(QEvent::MouseButtonPress, point, point, Qt::LeftButton, Qt::LeftButton, Qt::NoModifier);
                QMouseEvent up(QEvent::MouseButtonRelease, point, point, Qt::LeftButton, Qt::NoButton, Qt::NoModifier);
                down.setTimestamp(20000 + stage * 500);
                up.setTimestamp(down.timestamp() + 10);
                QCoreApplication::sendEvent(window, &down);
                QCoreApplication::sendEvent(window, &up);
            };
            auto key = [&](int code, const QString &text) {
                QKeyEvent down(QEvent::KeyPress, code, Qt::NoModifier, text);
                QKeyEvent up(QEvent::KeyRelease, code, Qt::NoModifier, text);
                QCoreApplication::sendEvent(window, &down);
                QCoreApplication::sendEvent(window, &up);
            };
            if (stage == 2 || stage == 3) {
                auto *access = item("propertiesTab1");
                if (access && !access->property("checked").toBool()) {
                    click(access);
                    return;
                }
                auto *trigger = item("changeOwner");
                if (!trigger || !trigger->isEnabled()) return;
                if (stage == 2) trigger->forceActiveFocus(Qt::TabFocusReason);
                else click(trigger);
            } else if (stage == 4 || stage == 5) {
                auto *field = item(stage == 4 ? "ownershipUid" : "ownershipGid");
                if (!field || !field->hasActiveFocus()) return;
                key(Qt::Key_unknown, "2102");
                if (field->property("text").toString() != "2102") return stop("input");
                if (stage == 4) key(Qt::Key_Return, {});
            } else if (partial && stage == 6) {
                auto *recursive = item("ownershipRecursive");
                if (!recursive || !recursive->isEnabled() || recursive->property("checked").toBool())
                    return stop("initial recursive state");
                recursive->forceActiveFocus(Qt::TabFocusReason);
                click(recursive);
            } else if (stage == (partial ? 7 : 6)) {
                auto *apply = item("ownershipApply");
                auto *recursive = item("ownershipRecursive");
                if (!apply || !apply->isEnabled() || !matches(2101)
                    || (partial ? !recursive || !recursive->property("checked").toBool() : recursive != nullptr))
                    return stop("before Apply");
                if (cancel) {
                    auto shown = [window](const char *name) -> QQuickItem * {
                        auto *target = findItem(window->contentItem(), name);
                        if (!target || target->property("truncated").toBool() ||
                            target->property("contentHeight").toReal() > target->height() + 1)
                            return nullptr;
                        const auto rect = target->mapRectToScene(QRectF(0, 0, target->width(), target->height()));
                        if (!window->contentItem()->boundingRect().contains(rect)) return nullptr;
                        for (auto *p = target; p; p = p->parentItem()) {
                            if (p->opacity() < .95 || !p->isVisible()) return nullptr;
                            if (p->clip() && !p->mapRectToScene(p->clipRect()).adjusted(-1, -1, 1, 1).contains(rect))
                                return nullptr;
                        }
                        if (target->objectName() == "ownershipCancel" &&
                            target->property("text").toString() != "Stop") return nullptr;
                        return target;
                    };
                    progress.start(window, shown, "ownershipProgress", "ownershipCancel",
                                   QStringLiteral("Waiting for authorization or changes…"));
                }
                click(apply);
            } else if (cancel) {
                auto *editor = window->findChild<QObject *>("ownershipEditor");
                if (!editor || !matches(2101)) return stop("editor or identity changed");
                auto *button = item("ownershipCancel");
                if (stage == 7) {
                    if (!editor->property("pending").toBool() || !button || !button->isEnabled()
                        || !button->hasActiveFocus() || button->property("text").toString() != "Stop"
                        || !item("ownershipProgress") || item("ownershipApply"))
                        return stop("missing cancellable authorization");
                    if (!progress.heldPastDeadline()) return;
                    if (!readGuest("/var/tmp/ownership-fixture/agent-gui.log").contains("Password:"))
                        return;
                    if (!prompt.isValid()) prompt.start();
                    if (prompt.elapsed() < 500) return;
                    if (!window->grabWindow().save("/var/tmp/ownership-fixture/gui-pending.png"))
                        return stop("pending frame");
                    progress.report("owner", "stop");
                    std::fprintf(stderr, "OWNER prompt_held_ms=%lld\n", static_cast<long long>(prompt.elapsed()));
                    click(button);
                } else if (stage == 8) {
                    if (editor->property("pending").toBool()) {
                        if (!editor->property("stopping").toBool()) return stop("Stop not delivered");
                        return;
                    }
                    auto *result = item("ownershipResult");
                    if (!result || !button || !button->isEnabled() || item("ownershipProgress")
                        || button->property("text").toString() != "Close"
                        || result->property("text").toString() !=
                            "Stopped. Completed changes were kept.\nChanged: 0. Errors: 0."
                        || result->property("truncated").toBool()
                        || !window->grabWindow().save("/var/tmp/ownership-fixture/gui-result.png"))
                        return stop("missing confirmed cancellation");
                    click(button);
                } else {
                    if (editor->property("visible").toBool()) return;
                    if (editor->property("pending").toBool()) return stop("pending after close");
                    timer.stop();
                    std::fprintf(stderr, "PASS ownership guest GUI stopped changed=0 errors=0 closed\n");
                    QCoreApplication::exit(0);
                    return;
                }
            } else {
                auto *editor = window->findChild<QObject *>("ownershipEditor");
                auto *result = item("ownershipResult");
                if (!editor || !result || editor->property("pending").toBool()) return;
                const auto text = result->property("text").toString();
                const auto expected = partial
                    ? "Some items could not be changed.\nChanged: 2. Errors: 1.\nVisited: 3. Skipped: 0."
                    : "Ownership changed.\nChanged: 1. Errors: 0.";
                if (text != expected || !matches(2102)
                    || !editor->property("submitted").toBool() || result->property("truncated").toBool()) {
                    qWarning() << text;
                    return stop("result");
                }
                if (!window->grabWindow().save("/var/tmp/ownership-fixture/gui-result.png"))
                    return stop("capture");
                timer.stop();
                std::fprintf(stderr, "PASS ownership guest GUI 2102:2102\n");
                QCoreApplication::exit(0);
                return;
            }
            ++stage;
            return;
        }
    }

public:
    Driver() {
        connect(&timer, &QTimer::timeout, this, &Driver::step);
        timer.start(300);
    }
};
}

class OwnershipGuest final : public QGenericPlugin {
    Q_OBJECT
    Q_PLUGIN_METADATA(IID "org.qt-project.Qt.QGenericPluginFactoryInterface" FILE "gui.json")
public:
    QObject *create(const QString &name, const QString &) override {
        return name == "ownershipguest" ? new Driver : nullptr;
    }
};

#include "gui.moc"
