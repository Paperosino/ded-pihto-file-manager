// REQ-KBD-131 §8.2.3. Observe actual publication while the controller is paused.
#include "../../crates/hics-fm-qt/cpp/smoke_result.h"
#include <QElapsedTimer>
#include <QDir>
#include <QGuiApplication>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <QUrl>
#include <cerrno>
#include <cstdlib>
#include <sys/inotify.h>
#include <unistd.h>

#ifdef HICS_CENTER_TEST
#include "operation-center.h"
#endif
static void exercise(QQuickWindow *w, QQuickItem *left, QQuickItem *right, QObject *job) {
    const int total = qEnvironmentVariableIntValue("F5_ROWS");
    auto item = [w](const char *name) { return w->findChild<QQuickItem *>(name); };
    auto focus = [w] { return w->activeFocusItem() ? w->activeFocusItem()->objectName() : QString(); };
    auto report = [job] {
        return QJsonDocument::fromJson(job->property("snapshot").toByteArray()).object();
    };
    auto busy = [job] { return job->property("busy").toBool(); };
    auto require = [&](bool ok, const char *why) {
        if (!ok) {
            qCritical() << "FAIL keyboard F5" << why << focus() << report()["phase"]
                        << report()["processed"] << report()["pauseStatus"];
            std::_Exit(smokeResult(91));
        }
    };
    auto wait = [&](auto condition, const char *why) {
        require(QTest::qWaitFor(condition, 15000), why);
    };
    auto key = [w](Qt::Key code, Qt::KeyboardModifiers mods = Qt::NoModifier) {
        QTest::keyClick(w, code, mods);
    };
    auto tab = [&](const char *name) {
        for (int i = 0; i < 48 && focus() != name; ++i)
            key(Qt::Key_Tab);
        require(focus() == name && w->activeFocusItem()->isVisible() &&
                w->activeFocusItem()->isEnabled(), name);
    };
    auto open = [&](QQuickItem *pane, const QByteArray &path, int rows) {
        key(Qt::Key_L, Qt::ControlModifier);
        wait([&] { return focus() == "addressField"; }, "address");
        key(Qt::Key_A, Qt::ControlModifier);
        for (char c : path)
            QTest::keyClick(w, c);
        key(Qt::Key_Return);
        wait([&] {
            auto *model = pane->property("directoryModel").value<QObject *>();
            return model && pane->hasActiveFocus() && !model->property("busy").toBool() &&
                   !model->property("refreshing").toBool() && !model->property("sorting").toBool() &&
                   model->property("location").toString() == QString::fromLatin1(path) &&
                   model->property("count").toInt() == rows;
        }, "pane location and listing");
    };
    if (left->hasActiveFocus()) key(Qt::Key_F6);
    wait([&] { return right->hasActiveFocus(); }, "destination focus");
    open(right, "/work/home/b", 1);
    key(Qt::Key_F6, Qt::ShiftModifier);
    wait([&] { return left->hasActiveFocus(); }, "source focus");
    open(left, "/work/home/a", total);
    key(Qt::Key_A, Qt::ControlModifier);
    wait([&] { return left->property("selectionCount").toInt() == total; }, "all sources");
    key(Qt::Key_F5);
    wait([&] {
        auto *dialog = w->findChild<QObject *>("copyDialog");
        auto *path = item("copyDestinationPath");
        if (!dialog || !dialog->property("opened").toBool() || !path ||
            !item("copyStart") || !item("copyStart")->isEnabled()) return false;
        const auto text = path->property("text").toString();
        return text == "/work/home/b" || QUrl(text).toLocalFile() == "/work/home/b";
    }, "F5 destination");
    auto files = [] {
        return QDir("/work/home/b").entryList({"payload-*.bin"}, QDir::Files, QDir::Name);
    };
    require(files().isEmpty() && !busy(), "no publication before consent");
    tab("copyStart");
    key(Qt::Key_Space);
    auto running = [&](int threshold) {
        wait([&] {
            auto r = report();
            return busy() && r["phase"].toInt() == 2 && r["total"].toInt() == total &&
                   r["pauseStatus"] == "running" && r["processed"].toInt() >= threshold;
        }, "active transfer");
    };
    auto pause = [&](int number) {
        tab("copyPause");
        require(w->activeFocusItem()->property("text").toString() == "Pause", "pause label");
        key(Qt::Key_Space);
        auto *dialog = w->findChild<QObject *>("copyDialog");
        auto *phase = dialog ? dialog->findChild<QQuickItem *>("copyPhaseLabel") : nullptr;
        wait([&] {
            return busy() && report()["pauseStatus"] == "paused" && phase && phase->isVisible() &&
                   phase->property("text").toString() == "Paused";
        }, "worker and visible paused state");
        // Start observing only after acknowledgement, never at the request edge.
        const int fd = inotify_init1(IN_CLOEXEC | IN_NONBLOCK);
        require(fd >= 0 && inotify_add_watch(fd, "/work/home/b",
                IN_CREATE | IN_DELETE | IN_MODIFY | IN_ATTRIB | IN_MOVED_FROM | IN_MOVED_TO |
                IN_DELETE_SELF | IN_MOVE_SELF) >= 0, "destination watch");
        const auto before = files();
        const int processed = report()["processed"].toInt(-1);
        require(!before.isEmpty() && before.size() < total, "partial disk state");
        QElapsedTimer clock;
        clock.start();
        wait([&] {
            require(busy() && report()["pauseStatus"] == "paused" &&
                    report()["processed"].toInt(-1) == processed && focus() == "copyPause" &&
                    w->activeFocusItem()->property("text").toString() == "Resume",
                    "pause held with reachable resume");
            return clock.elapsed() >= 500;
        }, "observation interval");
        require(w->grabWindow().save(QString("/work/paused-%1.png").arg(number)), "pause frame");
        alignas(inotify_event) char events[4096];
        require(read(fd, events, sizeof(events)) == -1 && errno == EAGAIN && before == files(),
                "destination mutated during acknowledged pause");
        close(fd);
        fprintf(stderr, "F5 pause=%d processed=%d published=%d quiet_ms=%lld\n", number,
                processed, int(before.size()), static_cast<long long>(clock.elapsed()));
        return before;
    };
    running(total / 4);
    const auto first = pause(1);
#ifdef HICS_CENTER_TEST
    exerciseCenter(w, wait, require, key, open, left, total);
    tab("copyPause");
#endif
    const auto pausedAt = report()["processed"].toInt();
    key(Qt::Key_Space);
    running(qMax(total / 2, pausedAt + 1));
    const auto second = pause(2);
    require(second.size() > first.size(), "resume must publish additional files");
    for (const auto &name : first) require(second.contains(name), "lost an earlier publication");
    tab("copyCancel");
    require(busy() && report()["pauseStatus"] == "paused" &&
            w->activeFocusItem()->property("text").toString() == "Cancel", "cancel while paused");
    key(Qt::Key_Space);
    wait([&] { return !busy() && report()["phase"].toInt() == 4 && job->property("hasReport").toBool(); },
         "cancel without another resume");
    const auto result = report();
    const int copied = result["copied"].toInt(-1), processed = result["processed"].toInt(-1);
    require(copied == second.size() && files() == second && processed >= copied &&
            processed <= copied + 1 && processed < total && result["failed"].toInt(-1) == 0,
            "cancelled prefix");
    tab("copyCompletedReport");
    key(Qt::Key_Space);
    wait([&] {
        QObject *dialog = nullptr;
        for (auto *candidate : w->findChildren<QObject *>("copyReportDialog"))
            if (candidate->property("copyJob").value<QObject *>() == job) dialog = candidate;
        auto *summary = dialog ? dialog->findChild<QQuickItem *>("copyReportSummary") : nullptr;
        return dialog && dialog->property("opened").toBool() && summary && summary->isVisible() &&
            summary->property("text").toString().startsWith(QString("Copied: %1 ·").arg(copied)) &&
            summary->property("text").toString().endsWith(QString("Not processed: %1").arg(total - processed));
    }, "visible partial result");
    require(w->grabWindow().save("/work/partial.png"), "report frame");
    tab("saveCopyReport");
    key(Qt::Key_Space);
    wait([&] {
        return !job->property("savingReport").toBool() && !job->property("reportError").toBool() &&
               job->property("reportStatus").toString() == "Report saved.";
    }, "full report saved");
    fprintf(stderr, "F5 cancelled copied=%d processed=%d unprocessed=%d\n", copied, processed, total - processed);
    qApp->quit();
}

static void start() {
    auto *timer = new QTimer(qApp);
    QObject::connect(timer, &QTimer::timeout, timer, [timer] {
        for (auto *surface : QGuiApplication::allWindows()) {
            auto *w = qobject_cast<QQuickWindow *>(surface);
            if (!w || !w->isVisible() || !w->property("orthodoxLayout").toBool() ||
                !w->property("splitOpen").toBool()) continue;
            auto *left = w->findChild<QQuickItem *>("folderView");
            auto *right = w->findChild<QQuickItem *>("folderViewSecondary");
            auto *job = w->findChild<QObject *>("copyJob");
            if (left && right && job && (left->hasActiveFocus() || right->hasActiveFocus())) {
                timer->stop();
                exercise(w, left, right, job);
                return;
            }
        }
    });
    timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(start)
