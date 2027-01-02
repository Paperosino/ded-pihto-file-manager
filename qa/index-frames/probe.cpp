#include <QElapsedTimer>
#include <QGuiApplication>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <algorithm>
#include <vector>

// The software backend emits frameSwapped on the GUI thread. Drive updates
// from this test only, and include time waiting for the event loop.
static void run() {
    auto *timer = new QTimer(qApp);
    timer->setTimerType(Qt::PreciseTimer);
    QObject::connect(timer, &QTimer::timeout, timer, [] {
        static int step = 0;
        static QElapsedTimer clock;
        static std::vector<qint64> intervals;
        static qint64 last = 0;
        for (auto *win : QGuiApplication::allWindows()) {
            auto *w = qobject_cast<QQuickWindow *>(win);
            if (!w || !w->isVisible()) continue;
            auto *m = w->findChild<QObject *>("folderModel");
            auto *s = w->findChild<QObject *>("indexedSearch");
            if (!m || !s || m->property("totalCount").toInt() != 1) continue;
            if (step == 0) {
                ++step;
                QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
                QTest::keyClick(w, Qt::Key_Return);
                return;
            }
            if (step == 1) {
                auto *dialog = w->findChild<QObject *>("searchDialog");
                if (!dialog || dialog->property("portableTitle").toString() != "Index timing"
                    || !s->property("busy").toBool()) return;
                clock.start();
                ++step;
                QObject::connect(w, &QQuickWindow::frameSwapped, w, [] {
                    if (step != 2) return;
                    const auto now = clock.nsecsElapsed();
                    intervals.push_back(now - last);
                    last = now;
                });
            }
            if (s->property("busy").toBool()) {
                w->update();
                return;
            }
            const auto report = QJsonDocument::fromJson(s->property("snapshot").toByteArray()).object();
            if (report.isEmpty()) return;
            ++step;
            if (!report["indexed"].toBool() || report["partial"].toBool() ||
                report["reused"].toBool() || report["visited"].toInt() < 10000 ||
                report["rows"].toArray().size() != 1 || intervals.size() < 100)
                std::exit(24);
            std::sort(intervals.begin(), intervals.end());
            auto p99 = intervals[(intervals.size()*99+99)/100-1];
            printf("frames=%zu visited=%d p99_ns=%lld max_ns=%lld\n", intervals.size(),
                   report["visited"].toInt(), static_cast<long long>(p99),
                   static_cast<long long>(intervals.back()));
            std::exit(p99 > 16700000 ? 25 : 0);
        }
    });
    timer->start(7);
}
Q_COREAPP_STARTUP_FUNCTION(run)
