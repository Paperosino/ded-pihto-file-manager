// Delay the return of a real read on the disposable report inode only.
#include "../../crates/hics-fm-qt/cpp/smoke_result.h"
#include <QClipboard>
#include <QElapsedTimer>
#include <QGuiApplication>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <atomic>
#include <cerrno>
#include <cstdio>
#include <cstdlib>
#include <dlfcn.h>
#include <sys/stat.h>
#include <unistd.h>

static std::atomic<int> gate{0};
static std::atomic<int> oldFd{-1};
static std::atomic<int> released{0};
static std::atomic<int> oldReads{0};
static int stage = 0;
static QElapsedTimer elapsed;
static qint64 visibleAt = -1;
static std::atomic<qint64> frameAt{-1};

static void require(bool ok, const char *what) {
    if (!ok) {
        fprintf(stderr, "FAIL report stage=%d gate=%d %s\n", stage, gate.load(), what);
        std::_Exit(smokeResult(91));
    }
}

extern "C" ssize_t read(int fd, void *data, size_t count) {
    static auto real = reinterpret_cast<decltype(&read)>(dlsym(RTLD_NEXT, "read"));
    const auto n = real(fd, data, count);
    int expected = gate.load();
    if (n <= 0 || expected == 0) return n;
    const int saved = errno;
    struct stat wanted{}, actual{};
    const char *path = std::getenv("REPORT_FIXTURE");
    if (path && !stat(path, &wanted) && !fstat(fd, &actual)
        && actual.st_dev == wanted.st_dev && actual.st_ino == wanted.st_ino) {
        if (expected == -1) oldFd = fd;
        if (oldFd == fd && released < 2) oldReads.fetch_add(1);
        if (expected < 0 && gate.compare_exchange_strong(expected, -expected)) {
            int seen = released.load();
            while (seen < -expected) {
                released.wait(seen);
                seen = released.load();
            }
        }
    }
    errno = saved;
    return n;
}

static bool oldReaderOpen() {
    struct stat st{}, fixture{};
    require(!stat(std::getenv("REPORT_FIXTURE"), &fixture), "fixture disappeared");
    if (!fstat(oldFd.load(), &st))
        return st.st_dev == fixture.st_dev && st.st_ino == fixture.st_ino;
    require(errno == EBADF, "unexpected old descriptor failure");
    return false;
}

#include "../keyboard/journal-command.h"

static void openJournal(QQuickWindow *w, auto click, auto beforeActivation) {
    const bool overflow = prepareJournalCommand(w, click);
    beforeActivation();
    if (overflow) QTest::keyClick(w, Qt::Key_Return);
    else click(w->findChild<QQuickItem *>("recoveryButton"));
}

#include "operations.h"

static void start() {
    auto timer = new QTimer(qApp);
    QTimer::singleShot(20000, qApp, [] { require(false, "timeout"); });
    QObject::connect(timer, &QTimer::timeout, timer, [timer] {
        const auto action = qgetenv("REPORT_ACTION");
        for (auto window : QGuiApplication::allWindows()) {
            auto w = qobject_cast<QQuickWindow *>(window);
            if (!w || !w->isVisible()) continue;
            auto model = w->findChild<QObject *>("folderModel");
            auto job = w->findChild<QObject *>("copyJob");
            auto dialog = w->findChild<QObject *>("recoveryDialog");
            if (!model || !job || !dialog) continue;
            auto load = w->findChild<QQuickItem *>("loadSavedCopyReportButton");
            auto status = w->findChild<QQuickItem *>("savedCopyReportLoadStatus");
            auto pending = [job] { return job->property("restoringReport").toBool(); };
            auto has = [job] { return job->property("hasReport").toBool(); };
            auto click = [w](QQuickItem *item) {
                require(item && item->isVisible() && item->isEnabled(), "control unavailable");
                auto pos = item->mapToScene(item->boundingRect().center()).toPoint();
                if (!w->contentItem()->boundingRect().contains(pos))
                    qWarning() << item->objectName() << pos << w->size();
                require(w->contentItem()->boundingRect().contains(pos), "control outside window");
                QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier, pos);
            };
            if (stage == 0) {
                static bool configured = false;
                if (!configured) {
                    configured = true;
                    w->resize(1366, 768);
                    return;
                }
                if (model->property("busy").toBool() || !w->isExposed()) return;
            }
            if (action == "metadata" || action == "search" || action == "page" || action == "export") {
                timer->stop();
                reportOperation(w, dialog, job, action, click);
                return;
            }
            if (action == "review") {
                static ProgressFrame progress;
                auto review = w->findChild<QObject *>("recoveryModel");
                if (!review) return;
                const auto entries = review->property("entries").toString();
                const bool busy = review->property("busy").toBool();
                switch (stage) {
                case 0:
                    if (model->property("busy").toBool() || busy) return;
                    require(entries.isEmpty(), "expected an unopened review");
                    openJournal(w, click, [&] {
                        gate = -1;
                        progress.start(w, [w](const char *name) -> QQuickItem * {
                            auto *item = w->findChild<QQuickItem *>(name);
                            if (!item || (!std::strcmp(name, "reviewJournalClose")
                                && (!item->hasActiveFocus() || item->property("text").toString() != "Close")))
                                return nullptr;
                            for (auto *node = item; node; node = node->parentItem())
                                if (node->opacity() <= 0) return nullptr;
                            return item;
                        }, "reviewJournalProgress", "reviewJournalClose",
                           QStringLiteral("Reading and writing the journal…"));
                    });
                    break;
                case 1:
                    if (gate != 1 || !dialog->property("opened").toBool()) return;
                    require(busy && entries.isEmpty(), "review not held before delivery");
                    elapsed.start();
                    break;
                case 2: {
                    if (elapsed.elapsed() < 230) return;
                    std::fprintf(stderr, "review frame ready=%lld swapped=%lld focus=%s\n",
                        static_cast<long long>(progress.ready), static_cast<long long>(progress.swapped.load()),
                        w->activeFocusItem() ? qPrintable(w->activeFocusItem()->objectName()) : "-");
                    require(progress.heldPastDeadline(), "missing journal progress frame");
                    auto *exit = w->findChild<QQuickItem *>("reviewJournalClose");
                    require(exit && exit->hasActiveFocus() && exit->isEnabled()
                            && exit->isVisible(), "unavailable journal exit");
                    require(busy && w->grabWindow().save("../pending.png"), "review capture");
                    QTest::keyClick(w, Qt::Key_Escape);
                    break;
                }
                case 3:
                    if (dialog->property("visible").toBool()) return;
                    require(!busy && entries.isEmpty(), "Escape did not detach journal read");
                    gate = 0;
                    released = 1;
                    released.notify_all();
                    break;
                case 4:
                    if (busy || oldReaderOpen()) return;
                    require(entries.isEmpty(), "closed review published late journal rows");
                    openJournal(w, click, [] {});
                    break;
                case 5:
                    if (!dialog->property("opened").toBool() || busy) return;
                    require(entries.contains(QStringLiteral("01D39ZY06FGSCTVN4T2V9PKHFZ")),
                            "fresh review did not show pending fixture");
                    timer->stop();
                    progress.report("review", "escape");
                    fprintf(stderr, "PASS report cancellation review late delivery suppressed\n");
                    qApp->quit();
                    return;
                }
                ++stage;
                return;
            }
            static QMetaObject::Connection clipboardGuard;
            const auto sentinel = QStringLiteral("unrelated clipboard after cancellation");
            switch (stage) {
            case 0: {
                openJournal(w, click, [] {});
                break;
            }
            case 1:
                if (!dialog->property("opened").toBool()) return;
                gate = -1;
                elapsed.start();
                click(load);
                break;
            case 2:
                require(pending() && !has(), "missing pending load");
                if (visibleAt < 0 && load && load->isVisible() && load->isEnabled()
                    && load->property("text").toString() == QStringLiteral("Cancel")
                    && status && status->isVisible() && !status->property("text").toString().isEmpty())
                {
                    visibleAt = elapsed.nsecsElapsed();
                    QObject::connect(w, &QQuickWindow::frameSwapped, timer, [clock = elapsed] {
                        frameAt.store(clock.nsecsElapsed());
                    }, Qt::ConnectionType(Qt::DirectConnection | Qt::SingleShotConnection));
                    w->update();
                }
                if (elapsed.nsecsElapsed() < 200000000) return;
                require(visibleAt > 0 && visibleAt <= frameAt.load() && frameAt.load() <= 200000000,
                        "late or missing status / stop frame");
                if (gate != 1) return;
                require(w->grabWindow().save("../pending.png"), "capture");
                if (action == "escape") QTest::keyClick(w, Qt::Key_Escape);
                else click(load);
                break;
            case 3:
                if (action == "escape" && dialog->property("visible").toBool()) return;
                require(!pending() && !has() && !job->property("reportError").toBool(),
                        "stop did not detach the pending read");
                if (action == "escape") openJournal(w, click, [] {});
                break;
            case 4: {
                if (!dialog->property("opened").toBool()) return;
                require(QGuiApplication::platformName() == "offscreen", "private clipboard required");
                auto *clipboard = QGuiApplication::clipboard();
                clipboard->setText(sentinel);
                require(clipboard->text() == sentinel, "cannot seed clipboard");
                clipboardGuard = QObject::connect(clipboard, &QClipboard::dataChanged, timer, [] {
                    require(false, "background report changed clipboard");
                });
                require(clipboardGuard, "missing clipboard observer");
                gate = -2;
                click(load);
                require(pending(), "retry did not start");
                break;
            }
            case 5: {
                require(pending() && !has(), "late completion reset retry");
                if (gate != 2) return;
                released = 1;
                released.notify_all();
                if (oldReaderOpen()) return;
                require(oldReads == 1, "cancelled reader consumed another block");
                break;
            }
            case 6:
                require(pending() && !has() && !job->property("reportError").toBool(),
                        "cancelled delivery changed retry");
                require(job->property("reportErrors").toString().isEmpty(),
                        "cancelled load published error text");
                gate = 0;
                released = 2;
                released.notify_all();
                break;
            case 7:
                if (pending()) return;
                require(has() && !job->property("reportError").toBool()
                        && !job->property("reportUri").toString().isEmpty(), "retry failed");
                require(job->property("reportErrors").toString() ==
                        QStringLiteral("[…]\nfile:///first: […]\nfile:///second: […]"),
                        "retry lost or exposed diagnostics");
                require(QGuiApplication::clipboard()->text() == sentinel, "clipboard replaced");
                click(w->findChild<QQuickItem *>("lastCopyReportButton"));
                break;
            case 8: {
                auto *report = w->findChild<QObject *>("copyReportDialog");
                if (!report || !report->property("opened").toBool()) return;
                auto *outcome = report->findChild<QQuickItem *>("copyOutcome");
                const auto expected = action == "escape"
                    ? QStringLiteral("Result unconfirmed. Check the destination before trying again.")
                    : QStringLiteral("Job cancelled. Completed copies are kept.");
                require(outcome && outcome->isVisible() && outcome->property("text").toString() == expected,
                        "restored outcome must distinguish uncertain publication from cancellation");
                require(w->grabWindow().save("../outcome.png"), "capture restored outcome");
                QObject::disconnect(clipboardGuard);
                timer->stop();
                fprintf(stderr, "PASS report cancellation %s ready_ns=%lld frame_ns=%lld\n",
                        action.constData(), static_cast<long long>(visibleAt),
                        static_cast<long long>(frameAt.load()));
                qApp->quit();
                return;
            }
            }
            ++stage;
            return;
        }
    });
    timer->start(10);
}
Q_COREAPP_STARTUP_FUNCTION(start)
