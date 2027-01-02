// REQ-KBD-131 §8.2.6. No programmatic focus, action dispatch or pointer input.
#include <QElapsedTimer>
#include <QGuiApplication>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <cstdio>
#include <cstdlib>
#include <ctime>

static void exercise(QQuickWindow *w, QQuickItem *view, QObject *folder) {
    auto *properties = w->findChild<QObject *>("propertiesDialog");
    auto *metadata = w->findChild<QObject *>("propertiesModel");
    auto *dialog = w->findChild<QObject *>("extensionDialog");
    auto *open = w->findChild<QQuickItem *>("showExtensions");
    auto *status = w->findChild<QQuickItem *>("extensionStatus");
    auto *viewport = w->findChild<QQuickItem *>("extensionViewport");
    if (!properties || !metadata || !dialog || !open || !status || !viewport) {
        fprintf(stderr, "FAIL missing extension controls\n");
        std::exit(1);
    }
    auto focus = [&] {
        auto *item = w->activeFocusItem();
        return item && item->isVisible() && item->isEnabled() ? item->objectName() : QString();
    };
    auto busy = [&] { return metadata->property("extensionBusy").toBool(); };
    auto response = [&] { return metadata->property("extensionResult").toString(); };
    auto check = [&](bool ok, const char *why) {
        if (ok) return;
        fprintf(stderr, "FAIL %s focus=%s ready=%d busy=%d result=%s status=%s\n", why,
                qPrintable(focus()), int(dialog->property("opened").toBool()), int(busy()),
                qPrintable(response().left(256)), qPrintable(status->property("text").toString().left(256)));
        fflush(stderr);
        std::exit(1);
    };
    auto wait = [&](auto condition, const char *why) { check(QTest::qWaitFor(condition, 6000), why); };
    auto key = [&](Qt::Key code, Qt::KeyboardModifiers mods = Qt::NoModifier) {
        QTest::keyClick(w, code, mods);
    };
    auto reach = [&](const QString &target, bool reverse = false) {
        for (int n = 0; n < 40 && focus() != target; ++n)
            key(reverse ? Qt::Key_Backtab : Qt::Key_Tab, reverse ? Qt::ShiftModifier : Qt::NoModifier);
        check(focus() == target, qPrintable(target));
    };
    auto mark = [](const char *event) {
        timespec now{};
        clock_gettime(CLOCK_REALTIME, &now);
        fprintf(stderr, "actions %s %lld\n", event, static_cast<long long>(now.tv_sec) * 1000000 + now.tv_nsec / 1000);
        fflush(stderr);
    };
    const QString uri = "file:///work/home/report%20%24HOME%20%3B%20%23.txt";
    wait([&] {
        return view->hasActiveFocus() && view->property("currentIndex").toInt() == 0 &&
               folder->property("count").toInt() == 1 && !folder->property("busy").toBool() &&
               !folder->property("refreshing").toBool() && folder->property("error").toString().isEmpty();
    }, "fixture");
    key(Qt::Key_A, Qt::ControlModifier);
    wait([&] { return view->property("selectionCount").toInt() == 1; }, "select file");
    key(Qt::Key_Return, Qt::AltModifier);
    wait([&] {
        return properties->property("opened").toBool() && focus() == "propertiesClose" &&
               metadata->property("requestedUri").toString() == uri && open->isEnabled();
    }, "properties on selected URI");
    reach("showExtensions", true);
    auto load = [&] {
        check(open->hasActiveFocus(), "extensions opener focus");
        key(Qt::Key_Space);
        wait([&] {
            return dialog->property("opened").toBool() && focus() == "extensionsClose" &&
                   !busy() && response().isEmpty() && !metadata->property("extensions").toString().isEmpty();
        }, "catalog ready");
    };
    auto action = [&](const QString &id, const QStringList &permissions) {
        const auto catalog = QJsonDocument::fromJson(metadata->property("extensions").toByteArray()).object();
        const auto rows = catalog.value("rows").toArray();
        int index = -1;
        for (int i = 0; i < rows.size(); ++i) {
            const auto row = rows.at(i).toObject();
            if (row.value("plugin").toString() != "keyboard.fixture" || row.value("action").toString() != id)
                continue;
            check(index < 0 && row.value("source").toString() == "user" &&
                  row.value("disabled") == QJsonValue(false) &&
                  row.value("permissions").toArray() == QJsonArray::fromStringList(permissions),
                  "unique enabled user action and scoped permissions");
            index = i;
        }
        check(index >= 0, "missing user action");
        reach("runExtension" + QString::number(index));
        wait([&] {
            auto *item = w->activeFocusItem();
            if (!item || focus() != "runExtension" + QString::number(index) || item->height() <= 0) return false;
            const auto y = item->mapToItem(viewport, QPointF()).y();
            return y >= -1 && y + item->height() <= viewport->height() + 1;
        }, "focused action visible in viewport");
    };
    auto close = [&] {
        key(Qt::Key_Escape);
        wait([&] {
            return !dialog->property("visible").toBool() && open->hasActiveFocus() &&
                   !busy() && response().isEmpty() && metadata->property("extensions").toString().isEmpty();
        }, "release catalog and restore focus");
    };
    const QStringList inspect{"spawn:printf", "read:path", "read:uri"};
    load();
    action("inspect", inspect);
    close();
    fprintf(stderr, "PASS extensions cancel before consent and return focus\n");
    load();
    action("delay", {"spawn:dirname"});
    QElapsedTimer elapsed;
    elapsed.start();
    mark("delay");
    key(Qt::Key_Space);
    wait(busy, "running extension");
    reach("extensionsClose");
    key(Qt::Key_Tab);
    check(busy() && focus() == "extensionStatus" && status->property("text").toString() == "Working…",
          "keyboard input while helper runs");
    wait([&] { return !busy() && response() == "timeout" && status->isVisible() &&
                      status->property("text").toString() == "The extension timed out."; }, "timeout notice");
    check(elapsed.elapsed() >= 1800 && elapsed.elapsed() < 6000, "deadline interval");
    mark("timeout");
    fprintf(stderr, "PASS extensions responsive during timeout\n");
    action("inspect", inspect);
    mark("inspect");
    key(Qt::Key_Space);
    wait([&] {
        const auto text = QJsonDocument::fromJson(response().toUtf8()).object().value("text").toString();
        return !busy() && text == "--%s\n/work/home/report $HOME ; #.txt\n" + uri + "\n" &&
               status->isVisible() && status->property("text").toString() == "Result: " + text.trimmed();
    }, "typed argv and visible result after timeout");
    mark("result");
    close();
    key(Qt::Key_Escape);
    wait([&] {
        return !properties->property("visible").toBool() && w->isActive() && view->hasActiveFocus() &&
               view->property("selectionCount").toInt() == 1 && folder->property("count").toInt() == 1;
    }, "selected file and focus restored");
    fprintf(stderr, "PASS extensions typed argv after timeout and return to files\n");
    qApp->quit();
}

static void setup() {
    qunsetenv("LD_PRELOAD");
    auto *timer = new QTimer(qApp);
    QObject::connect(timer, &QTimer::timeout, timer, [timer] {
        for (auto *window : QGuiApplication::allWindows()) {
            auto *w = qobject_cast<QQuickWindow *>(window);
            if (!w || !w->isVisible()) continue;
            auto *view = w->findChild<QQuickItem *>("folderView");
            auto *folder = w->findChild<QObject *>("folderModel");
            if (!view || !folder || !view->hasActiveFocus()) continue;
            timer->stop();
            exercise(w, view, folder);
            return;
        }
    });
    timer->start(50);
}
Q_COREAPP_STARTUP_FUNCTION(setup)
