// REQ-KBD-131 / REQ-NET-163: keyboard-only download. UX-003 also exercises pointer cancel.
#include "../cancel-routes/progress_frame.h"
#include <QFile>
#include <QGuiApplication>
#include <QQuickItem>
#include <QQuickWindow>
#include <QJsonDocument>
#include <QJsonObject>
#include <QJsonArray>
#include <QSignalSpy>
#include <QTest>
#include <QTimer>
#include <cstdio>
#include <cstdlib>

template<typename... Args>
[[noreturn]] static void fail(const char *format, Args... args) {
    std::fprintf(stderr, "FAIL keyboard DAV: ");
    if constexpr (sizeof...(args) == 0) std::fputs(format, stderr);
    else std::fprintf(stderr, format, args...);
    std::fputc('\n', stderr);
    std::fflush(stderr);
    std::_Exit(91);
}

// ListView delegates belong to the visual tree, not necessarily the QObject tree.
static QQuickItem *visibleItem(QQuickItem *root, const QString &name) {
    if (!root || !root->isVisible() || !root->isEnabled()) return nullptr;
    if (root->objectName() == name) return root;
    for (auto *child : root->childItems())
        if (auto *found = visibleItem(child, name)) return found;
    return nullptr;
}

static void exercise(QQuickWindow *w, QQuickItem *view) {
    auto item = [&](const char *name) { return visibleItem(w->contentItem(), name); };
    auto focused = [&](const char *name) {
        auto *i = item(name);
        return i && i->hasActiveFocus();
    };
    auto key = [&](Qt::Key code, Qt::KeyboardModifiers mods = Qt::NoModifier) {
        QTest::keyClick(w, code, mods);
        QCoreApplication::processEvents();
    };
    auto wait = [&](auto condition, const char *why) {
        if (QTest::qWaitFor(condition, 10000)) return;
        auto *service = w->findChild<QObject *>("storageModel");
        fail("DAV keyboard %s focus=%s busy=%d waiting=%d failure=%s", why,
             w->activeFocusItem() ? qPrintable(w->activeFocusItem()->objectName()) : "-",
             service && service->property("busy").toBool(),
             service && service->property("waiting").toBool(),
             service ? qPrintable(service->property("failure").toString()) : "-");
    };
    auto reach = [&](const char *name) {
        wait([&] { return item(name) != nullptr; }, name);
        for (int n = 0; n < 100 && !focused(name); ++n) key(Qt::Key_Tab);
        wait([&] { return focused(name); }, name);
    };
    // Forward Tab from placesSearch skips storageButton when the list is populated.
    auto *places = w->findChild<QObject *>("placesModel");
    wait([&] {
        auto *list = item("placesList");
        return places && places->property("ready").toBool() && !places->property("busy").toBool() &&
               view->hasActiveFocus() && list && list->property("count").toInt() > 0;
    }, "populated places");
    key(Qt::Key_F6);
    wait([&] { return focused("placesList"); }, "places focus");
    key(Qt::Key_Backtab, Qt::ShiftModifier);
    wait([&] { return focused("storageButton"); }, "storage button");
    key(Qt::Key_Space);
    // ensureStorageDialog activates the synchronous Loader on first use.
    auto *dialog = w->findChild<QObject *>("storageDialog");
    auto *model = w->findChild<QObject *>("storageModel");
    if (!dialog || !model) fail("Missing storage controls after keyboard activation");
    auto flag = [&](const char *name) { return model->property(name).toBool(); };
    wait([&] { return dialog->property("opened").toBool() && !flag("busy") && item("serverAddress"); },
         "open storage");
    auto prepare = [&] {
        reach("serverAddress");
        key(Qt::Key_A, Qt::ControlModifier);
        const auto url = qEnvironmentVariable("DAV_URL");
        for (char c : url.toLatin1()) QTest::keyClick(w, c);
        if (!focused("serverAddress") || item("serverAddress")->property("text").toString() != url)
            fail("DAV address input");
        reach("anonymousAccess");
        if (!item("anonymousAccess")->property("checked").toBool()) key(Qt::Key_Space);
        reach("serverConnect");
    };
    prepare();
    const auto mode = qgetenv("DAV_MODE");
    auto click = [&](const char *name) {
        auto *target = item(name);
        if (!target) fail("Missing button %s", name);
        QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier,
                          target->mapToScene(target->boundingRect().center()).toPoint());
    };
    if (mode == "button" || mode == "escape") {
        const auto *meta = model->metaObject();
        QSignalSpy published(model, meta->property(meta->indexOfProperty("remote")).notifySignal());
        if (!published.isValid()) fail("Missing remote notification");
        auto clean = [&] {
            for (const char *field : {"remote", "preliminary", "failure"})
                if (!model->property(field).toString().isEmpty()) fail("Premature %s", field);
            if (!published.isEmpty()) fail("Early remote publication");
            if (flag("waiting") || item("remoteRowName")) fail("Unexpected listing or pending transfer");
        };
        auto capture = [&](const char *name) {
            if (!w->grabWindow().save(QString("/work/%1.png").arg(name))) fail("Missing %s frame", name);
        };
        QFile events("/work/events");
        if (!events.open(QIODevice::WriteOnly | QIODevice::Unbuffered)) fail("Connection channel");
        // ProgressFrame keeps its signal handlers until the window is destroyed.
        static ProgressFrame frames[2];
        bool motion = false;
        QObject observer;
        QObject::connect(w, &QQuickWindow::afterAnimating, &observer, [&] {
            auto *status = item("serverStatus");
            if (status && flag("busy") && status->property("text").toString() == QStringLiteral("Connecting…")
                && status->mapToItem(status->parentItem(), QPointF()).y() > status->y())
                motion = true;
        });
        for (int attempt = 0; attempt < 2; ++attempt) {
            const char *action = attempt ? "retry" : mode.constData();
            clean();
            if (flag("busy") || !focused("serverConnect")) fail("Unexpected start state");
            auto &frame = frames[attempt];
            frame.start(w, [w](const char *name) -> QQuickItem * {
                auto *found = visibleItem(w->contentItem(), name);
                if (found && found->objectName() == "serverConnect" &&
                    found->property("text").toString() != "Cancel") return nullptr;
                return found;
            }, "serverStatus", "serverConnect", QStringLiteral("Connecting…"));
            key(Qt::Key_Space);
            if (!flag("busy")) fail("Connection did not start");
            // Release the obsolete request only after the new generation is busy.
            if (attempt && mode == "escape" && events.write("C", 1) != 1) fail("Missing cancel acknowledgement");
            wait([&] {
                clean();
                if (!flag("busy")) fail("Connection ended before server response");
                return QFile::exists(attempt ? "/work/retry" : "/work/held");
            }, "held PROPFIND");
            QElapsedTimer hold;
            hold.start();
            wait([&] {
                clean();
                if (!flag("busy")) fail("Lost busy state");
                return frame.heldPastDeadline() && hold.elapsed() > 200;
            }, "progress deadline");
            auto *stop = item("serverConnect");
            auto *status = item("serverStatus");
            if (!stop || stop->property("text").toString() != "Cancel" || !status ||
                status->property("text").toString() != QStringLiteral("Connecting…"))
                fail("Lost cancellation control");
            if (!motion) fail("Missing local connection transition");
            frame.report("davs", action);
            capture(action);
            if (attempt) break;
            if (mode == "button") click("serverConnect");
            else key(Qt::Key_Escape);
            wait([&] {
                return !flag("busy") && (mode == "button" ? dialog->property("opened").toBool()
                    : !dialog->property("visible").toBool() && view->hasActiveFocus());
            }, "cancel connection");
            clean();
            if (mode == "escape") {
                key(Qt::Key_T, Qt::ControlModifier);
                wait([&] { return w->property("activeTab").toInt() == 1 &&
                                   view->hasActiveFocus(); }, "switch before DAV response");
                clean();
                click("storageButton");
                wait([&] { return dialog->property("opened").toBool() && !flag("busy") &&
                                   item("serverAddress"); }, "reopen storage");
                prepare();
            } else {
                if (events.write("C", 1) != 1) fail("Missing stop acknowledgement");
                wait([&] { clean(); return QFile::exists("/work/disconnected"); }, "socket shutdown");
                if (!item("serverConnect") || item("serverConnect")->property("text").toString() != "Connect")
                    fail("Missing reconnect button");
                reach("serverConnect");
            }
        }
        if (events.write("R", 1) != 1) fail("Missing retry acknowledgement");
        wait([&] { return !flag("busy") && item("remoteRowName"); }, "retried listing");
        const auto listing = QJsonDocument::fromJson(model->property("remote").toString().toUtf8());
        const auto rows = listing.object().value("items").toArray();
        if (published.size() != 1 || rows.size() != 1 ||
            rows.first().toObject().value("label").toString() != "remote.txt" ||
            item("remoteRowName")->property("text").toString() != "remote.txt" ||
            item("remoteItem-1") || model->property("remote").toString().contains("stale.txt") ||
            !model->property("failure").toString().isEmpty() || flag("waiting"))
            fail("Incorrect retry result");
        if (mode == "escape" && w->property("activeTab").toInt() != 1)
            fail("Late response selected original tab");
        capture("listed");
        std::fprintf(stderr, "DAV connection retry complete\n");
        qApp->quit();
        return;
    }
    key(Qt::Key_Space);
    wait([&] { return !flag("busy") && item("downloadRemote-0"); }, "DAV listing");
    reach("downloadRemote-0");
    if (mode == "transfer") {
        static ProgressFrame progress;
        progress.start(w, [w](const char *name) {
            return visibleItem(w->contentItem(), name);
        }, "remoteActivity", "remoteLeave", QStringLiteral("Waiting for the system…"));
        key(Qt::Key_Space);
        wait([&] { return flag("busy") && QFile::exists("/work/held") && progress.clock.elapsed() > 200; },
             "transfer before first byte");
        if (!item("remoteLeave") || item("remoteLeave")->property("text").toString() != "Cancel"
            || !w->grabWindow().save("/work/transfer.png")) fail("Missing transfer cancellation");
        if (!progress.heldPastDeadline()) fail("Missing progress deadline");
        click("remoteLeave");
        wait([&] { return !flag("busy") && !item("remoteLeave") && item("serverAddress"); }, "leave");
        QFile events("/work/events");
        if (!events.open(QIODevice::WriteOnly | QIODevice::Unbuffered) || events.write("C", 1) != 1)
            fail("Missing transfer barrier");
        wait([&] { return QFile::exists("/work/released"); }, "late answer");
        if (flag("waiting") || flag("busy") || item("remoteRowName") || QFile::exists("/work/home/remote.txt"))
            fail("Obsolete download");
        progress.report("davs", "transfer");
        qApp->quit();
        return;
    }
    key(Qt::Key_Space);
    // The server holds a partial response until the GUI event loop acknowledges it.
    wait([&] { return flag("busy") && QFile::exists("/work/partial"); }, "partial transfer");
    QFile channel("/work/events");
    if (!channel.open(QIODevice::WriteOnly | QIODevice::Unbuffered)) fail("DAV event channel");
    QTimer::singleShot(0, &channel, [&] {
        if (!flag("busy") || channel.write("U", 1) != 1) fail("No GUI event during transfer");
    });
    wait([&] { return flag("waiting") && !flag("busy") && item("transferWaiting") &&
                      focused("retryTransfer"); }, "automatic retry focus");
    if (QFile::exists("/work/home/remote.txt") || !w->grabWindow().save("/work/waiting.png"))
        fail("Premature publication or missing waiting frame");
    key(Qt::Key_Backtab, Qt::ShiftModifier);
    if (!focused("discardTransfer")) fail("Waiting queue keyboard traversal");
    reach("retryTransfer");
    if (!flag("waiting")) fail("Lost pending download");
    QTest::keyPress(w, Qt::Key_Space);
    if (channel.write("R", 1) != 1) fail("Missing keyboard event");
    QTest::keyRelease(w, Qt::Key_Space);
    wait([&] { return !flag("busy") && !flag("waiting") && !item("transferWaiting") &&
                      model->property("failure").toString().isEmpty() &&
                      model->property("notice").toString() == "download" &&
                      QFile::exists("/work/home/remote.txt"); }, "manual restart");
    if (!w->grabWindow().save("/work/download.png")) fail("Missing completion frame");
    key(Qt::Key_Escape);
    wait([&] { return !dialog->property("visible").toBool() && view->hasActiveFocus(); }, "return");
    fprintf(stderr, "keyboard DAV retry complete\n");
    qApp->quit();
}

static void setup() {
    qunsetenv("LD_PRELOAD");
    auto *timer = new QTimer(qApp);
    QObject::connect(timer, &QTimer::timeout, timer, [timer] {
        for (auto *window : QGuiApplication::allWindows()) {
            auto *w = qobject_cast<QQuickWindow *>(window);
            auto *view = w ? w->findChild<QQuickItem *>("folderView") : nullptr;
            if (!view || !view->hasActiveFocus()) continue;
            timer->stop();
            exercise(w, view);
            return;
        }
    });
    timer->start(50);
}
Q_COREAPP_STARTUP_FUNCTION(setup)
