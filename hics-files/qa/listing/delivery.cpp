#include <QAbstractItemModel>
#include <QElapsedTimer>
#include <QGuiApplication>
#include <QQuickWindow>
#include <QTimer>
#include <cstdio>
#include <cstdlib>

static void check(bool condition, const char *reason) {
    if (!condition) {
        fprintf(stderr, "FAIL listing: %s\n", reason);
        std::_Exit(41);
    }
}

static void probe() {
    auto timer = new QTimer(qApp);
    QObject::connect(timer, &QTimer::timeout, timer, [timer] {
        static QElapsedTimer clock;
        static int stage = 0, resets = 0, batches = 0, rows = 0;
        static qint64 last = -1;
        static bool inside = false;
        for (auto *window : QGuiApplication::allWindows()) {
            auto *w = qobject_cast<QQuickWindow *>(window);
            if (!w || !w->isVisible()) continue;
            auto *m = w->findChild<QAbstractItemModel *>("folderModel");
            if (!m) continue;
            auto open = [&](const QString &name) {
                bool accepted = false;
                const auto path = qEnvironmentVariable("HOME") + "/" + name;
                const int before = resets;
                inside = true;
                clock.start();
                check(QMetaObject::invokeMethod(m, "openDirectory", Qt::DirectConnection,
                    Q_RETURN_ARG(bool, accepted), Q_ARG(QString, path)) && accepted, "navigation");
                inside = false;
                check(resets == before + 1 && m->rowCount() == 0, "reset missing");
                last = -1;
                batches = rows = 0;
            };
            if (stage == 2 && batches >= 1 && m->property("busy").toBool()) {
                ++stage;
                open("small");
                return;
            }
            if (m->property("busy").toBool()) return;
            if (stage == 0) {
                if (m->rowCount() != 3) return;
                QObject::connect(m, &QAbstractItemModel::modelAboutToBeReset, timer, [] {
                    const auto elapsed = clock.nsecsElapsed();
                    fprintf(stderr, "MEASURE reset %d %lld ns\n", resets, static_cast<long long>(elapsed));
                    check(inside, "spurious reset");
                    if (!qEnvironmentVariableIsSet("HICS_FM_DISABLE_IO_URING"))
                        check(elapsed <= 16666667, "late reset");
                    ++resets;
                });
                QObject::connect(m, &QAbstractItemModel::rowsInserted, timer,
                    [](const QModelIndex &, int first, int end) {
                        auto now = clock.nsecsElapsed();
                        check(last < 0 || now - last >= 16000000, "burst");
                        check(first == rows && end >= first && end - first < 1024, "range");
                        last = now;
                        rows = end + 1;
                        ++batches;
                    });
                ++stage;
                open("large");
            } else if (stage == 1) {
                check(rows == 5121 && batches == 6 && m->rowCount() == rows, "incomplete");
                ++stage;
                open("interrupt");
            } else if (stage == 3) {
                check(resets == 3 && rows == 1 && m->rowCount() == 1, "stale generation");
                check(m->property("location").toString().endsWith("/small"), "location");
                check(w->grabWindow().save(qEnvironmentVariable("FRAME")), "capture");
                puts("PASS synchronous navigation resets, spaced batches and cancelled listing");
                timer->stop();
                QCoreApplication::quit();
            } else check(false, "missed interruption");
            return;
        }
    });
    timer->start(5);
}
Q_COREAPP_STARTUP_FUNCTION(probe)
