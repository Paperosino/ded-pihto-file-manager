// REQ-UX-003. Hold one real worker before its publication boundary.
// No production timing switches, synthetic results or changes to the report.
#pragma once
#include "../cancel-routes/progress_frame.h"
#include <QFile>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QSignalSpy>
#include <QThread>
#include <QTranslator>
#include <cstring>
#include <limits.h>

namespace {
enum class Hold { Idle, Page, Export, Waiting };
std::atomic<Hold> hold{Hold::Idle};

void pauseWorker(Hold expected) {
    if (hold.compare_exchange_strong(expected, Hold::Waiting))
        hold.wait(Hold::Waiting);
}

// ReportPages::search translates this label after its first token check,
// before filtering or rendering any page. Return null for normal translation.
class ReportTranslator final : public QTranslator {
public:
    bool isEmpty() const override { return false; }
    QString translate(const char *context, const char *source, const char *, int) const override {
        if (hold == Hold::Page && QThread::currentThread() != qApp->thread()
            && context && source && !std::strcmp(context, "hics")
            && !std::strcmp(source, "The job ended before this item was processed."))
            pauseWorker(Hold::Page);
        return {};
    }
};
}

// Wait after the successful sync of the temporary report and before persist.
// Exclude the directory sync, the existing snapshot and other application IO.
extern "C" int fsync(int fd) {
    static auto real = reinterpret_cast<decltype(&fsync)>(dlsym(RTLD_NEXT, "fsync"));
    const int result = real(fd);
    if (result != 0 || hold != Hold::Export) return result;
    const int saved = errno;
    char path[PATH_MAX], descriptor[64];
    std::snprintf(descriptor, sizeof(descriptor), "/proc/self/fd/%d", fd);
    const auto size = readlink(descriptor, path, sizeof(path));
    const auto fixture = qgetenv("REPORT_FIXTURE");
    const auto dir = fixture.left(fixture.lastIndexOf('/') + 1);
    struct stat st{};
    if (size > 0 && size < PATH_MAX && !dir.isEmpty() && !fstat(fd, &st)
        && S_ISREG(st.st_mode) && st.st_size > 0
        && QByteArrayView(path, size).startsWith(dir + ".tmp"))
        pauseWorker(Hold::Export);
    errno = saved;
    return result;
}

static void reportOperation(QQuickWindow *w, QObject *recovery, QObject *job,
                            const QByteArray &action, auto click) {
    const bool saving = action == "export";
    const bool search = action == "search";
    auto item = [w](const char *name) { return w->findChild<QQuickItem *>(name); };
    auto wait = [](const char *reason, auto condition) {
        ++stage;
        require(QTest::qWaitFor(condition, 3000), reason);
    };
    auto shown = [w](QQuickItem *control) {
        if (!control || !control->isVisible() || control->width() <= 0 || control->height() <= 0)
            return false;
        const auto center = control->mapToScene(control->boundingRect().center());
        for (auto *p = control; p; p = p->parentItem())
            if (p->opacity() <= 0 || (p->clip() && !p->contains(p->mapFromScene(center))))
                return false;
        return w->contentItem()->contains(center);
    };
    openJournal(w, click, [] {});
    wait("recovery open", [&] { return recovery->property("opened").toBool(); });
    click(item("loadSavedCopyReportButton"));
    wait("load fixture", [&] { return job->property("hasReport").toBool(); });
    click(item("lastCopyReportButton"));
    QObject *dialog = nullptr;
    wait("open report", [&] {
        dialog = w->findChild<QObject *>("copyReportDialog");
        return dialog && dialog->property("opened").toBool();
    });
    auto *toggle = item("viewCopyReportResults");
    auto *list = item("copyReportResults");
    if (action == "metadata") {
        click(toggle);
        auto find = [&](auto &self, QQuickItem *node, const char *name, const char *text) -> QQuickItem * {
            if (!node) return nullptr;
            if (shown(node) && (!*name || node->objectName() == name)
                && node->property("text").toString().contains(text)) return node;
            for (auto *child : node->childItems())
                if (auto *match = self(self, child, name, text)) return match;
            return nullptr;
        };
        wait("readable metadata summary", [&] {
            return find(find, list, "", "Some file properties could not be saved.")
                && find(find, list, "copyReportDetails", "Details");
        });
        require(!find(find, list, "", "diagnostic-17"), "raw diagnostic in summary");
        list->forceActiveFocus();
        QTest::keyClick(w, Qt::Key_Return);
        wait("keyboard expand", [&] {
            return find(find, list, "copyReportFullDetail", "diagnostic-17") != nullptr;
        });
        QTest::keyClick(w, Qt::Key_Enter);
        wait("keyboard collapse", [&] {
            return !find(find, list, "copyReportFullDetail", "diagnostic-17");
        });
        click(find(find, list, "copyReportDetails", "Details"));
        wait("specific metadata failures", [&] {
            auto *detail = find(find, list, "copyReportFullDetail", "diagnostic-17");
            if (!detail) return false;
            const auto text = detail->property("text").toString();
            return text.contains("operation-17") && text.contains("Extended attributes")
                && text.contains("owner could not be preserved") && !text.contains("SELinux");
        });
        require(w->grabWindow().save("../details.png"), "details capture");
        fprintf(stderr, "PASS saved metadata summary and details\n");
        qApp->quit();
        return;
    }
    auto page = [&] {
        return QJsonDocument::fromJson(job->property("reportPage").toByteArray()).object();
    };
    auto initial = [&] {
        click(toggle);
        wait("first 25 rows", [&] {
            auto p = page();
            return !job->property("reportLoading").toBool() && p["count"].toInt() == 26
                && p["pages"].toInt() == 2 && p["page"].toInt(-1) == 0
                && p["query"].toString().isEmpty() && list && list->property("count").toInt() == 25
                && p["rows"].toArray().first().toObject()["uri"] == "file:///row-00.txt";
        });
    };
    ReportTranslator translator;
    if (!saving) {
        require(qApp->installTranslator(&translator), "worker observer");
        initial();
    }
    const auto path = qgetenv("REPORT_FIXTURE");
    QFile original(QString::fromLocal8Bit(path));
    require(original.open(QIODevice::ReadOnly), "open previous snapshot");
    const auto bytes = original.readAll();
    struct stat before{};
    require(!bytes.isEmpty() && !fstat(original.handle(), &before), "snapshot identity");
    auto unchanged = [&] {
        struct stat st{};
        return !stat(path.constData(), &st) && st.st_dev == before.st_dev && st.st_ino == before.st_ino
            && original.seek(0) && original.readAll() == bytes;
    };
    auto busy = [&] { return job->property(saving ? "savingReport" : "reportLoading").toBool(); };
    const char *statusName = saving ? "copyReportStatus" : "copyReportPagination";
    const char *stopName = saving ? "cancelCopyReportSave" : "viewCopyReportResults";
    auto *status = item(statusName);
    auto *stop = saving ? item("cancelCopyReportSave") : toggle;
    const auto label = saving ? QStringLiteral("Saving the report…")
                              : search ? QStringLiteral("Search…") : QStringLiteral("Reading report…");
    auto controls = [&] {
        return shown(status) && shown(stop) && stop->isEnabled()
            && stop->property("text").toString() == "Cancel"
            && status->property("text").toString() == label;
    };
    static ProgressFrame progress;
    auto dispatch = [&](bool measure) {
        if (search) {
            QTest::keyClick(w, Qt::Key_F, Qt::ControlModifier);
            wait("focus query", [&] {
                auto *field = item("copyReportSearch");
                return field && field->hasActiveFocus();
            });
        }
        if (measure) {
            progress.start(w, [item, stopName](const char *name) -> QQuickItem * {
                auto *control = item(name);
                if (control && !std::strcmp(name, stopName)
                    && control->property("text").toString() != "Cancel")
                    return nullptr;
                return control;
            }, statusName, stopName, label);
        }
        if (search) QTest::keyClick(w, Qt::Key_Z);
        else if (!measure && !saving) QTest::keyClick(w, Qt::Key_PageDown, Qt::AltModifier);
        else click(item(saving ? "saveCopyReport" : "copyReportNext"));
    };
    hold = saving ? Hold::Export : Hold::Page;
    dispatch(true);
    wait("progress and Cancel", controls);
    wait("worker checkpoint", [] { return hold == Hold::Waiting; });
    QElapsedTimer held;
    held.start();
    QSignalSpy changes(job, SIGNAL(reportPageChanged()));
    require(changes.isValid(), "page observer");
    wait("hold worker over 200 ms", [&] {
        require(busy() && controls() && changes.isEmpty(), "premature completion");
        return held.elapsed() >= 230;
    });
    require(progress.heldPastDeadline(), "missing progress frame");
    require(unchanged() && w->grabWindow().save("../pending.png"), "pending snapshot");
    const auto blocked = held.nsecsElapsed();
    click(stop);
    require(busy() && unchanged() && (saving || !dialog->property("showResults").toBool()),
            "cancel before worker release");
    hold = Hold::Idle;
    hold.notify_all();
    wait("worker completion", [&] { return !busy(); });
    require(changes.isEmpty() && job->property("reportPage").toString().isEmpty()
            && job->property("reportPageError").toString().isEmpty()
            && !job->property("reportError").toBool() && unchanged(), "late publication");
    if (saving)
        require(job->property("reportStatus").toString() == "The operation was cancelled.",
                "export cancellation status");
    else initial();
    dispatch(false);
    if (saving) {
        wait("export retry", [&] {
            return !busy() && job->property("reportStatus").toString() == "Report saved.";
        });
        struct stat after{};
        require(!stat(path.constData(), &after) && before.st_ino != after.st_ino,
                "retry did not replace snapshot");
    } else {
        wait("retry result", [&] {
            const auto p = page();
            const auto rows = p["rows"].toArray();
            return !busy() && p["page"].toInt(-1) == (search ? 0 : 1)
                && p["query"].toString() == (search ? "z" : "")
                && p["count"].toInt() == (search ? 1 : 26) && rows.size() == 1
                && rows.first().toObject()["uri"] == "file:///zulu.txt"
                && list->property("count").toInt() == 1;
        });
        auto visibleName = [&](auto &self, QQuickItem *node) -> bool {
            if (shown(node) && node->property("text").toString().contains("zulu.txt"))
                return true;
            for (auto *child : node->childItems())
                if (self(self, child)) return true;
            return false;
        };
        wait("visible retry delegate", [&] { return visibleName(visibleName, list); });
        qApp->removeTranslator(&translator);
    }
    require(w->grabWindow().save("../retry.png"), "retry capture");
    fprintf(stderr, "PASS report cancellation %s ready_ns=%lld frame_ns=%lld held_ns=%lld retry=1\n",
            action.constData(), static_cast<long long>(progress.ready),
            static_cast<long long>(progress.swapped.load()), static_cast<long long>(blocked));
    qApp->quit();
}
