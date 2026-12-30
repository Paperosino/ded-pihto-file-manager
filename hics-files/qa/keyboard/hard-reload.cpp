// REQ-KBD-001 / REQ-KBD-131, #45. Drive only real window key events.
#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QMetaProperty>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTest>
#include <QTimer>
#include <cstdio>
#include <cstdlib>
#include <atomic>
#include <cerrno>
#include <dlfcn.h>
#include <sys/stat.h>
#include <sys/statvfs.h>

// Observe a real backend-local space query, without altering the result.
static std::atomic<quint64> measuredBytes{0};
static std::atomic<unsigned> samples{0};

extern "C" int fstatvfs(int fd, struct statvfs *out) noexcept {
    static const auto original = reinterpret_cast<int (*)(int, struct statvfs *)>(
        dlsym(RTLD_NEXT, "fstatvfs"));
    if (!original) std::abort();
    const int result = original(fd, out);
    const int saved = errno;
    struct stat target {}, actual {};
    if (!result && fstat(fd, &actual) == 0 && stat("/work/home", &target) == 0 &&
        actual.st_dev == target.st_dev && actual.st_ino == target.st_ino) {
        measuredBytes.store(quint64(out->f_frsize) * out->f_bavail);
        ++samples;
    }
    errno = saved;
    return result;
}

static void exercise(QQuickWindow *w, QQuickItem *view, QAbstractItemModel *folder) {
    auto *host = w->findChild<QObject *>("batchRenameDialogLoader");
    auto *batch = w->findChild<QObject *>("batchRenameModel");
    auto check = [&](bool ok, const char *why) {
        if (ok) return;
        std::fprintf(stderr, "FAIL hard-reload %s rows=%d selected=%d focus=%s\n", why,
                     folder->rowCount(), folder->property("selectedCount").toInt(),
                     w->activeFocusItem() ? qPrintable(w->activeFocusItem()->objectName()) : "-");
        std::exit(1);
    };
    auto wait = [&](auto condition, const char *why) {
        check(QTest::qWaitFor(condition, 8000), why);
    };
    auto capture = [&](const char *name) {
        check(w->grabWindow().save(QString("/work/%1.png").arg(name)), name);
    };
    auto verified = [](const char *name) {
        std::fprintf(stderr, "verified hard-reload %s\n", name);
    };
    const int role = folder->roleNames().key("entryUri", -1);
    check(host && batch && role >= 0, "controls");
    auto ready = [&] {
        return view->hasActiveFocus() && !host->property("showing").toBool() &&
               !folder->property("busy").toBool() && !folder->property("refreshing").toBool() &&
               !folder->property("listingActive").toBool() &&
               !folder->property("sorting").toBool() &&
               folder->property("listingFailure").toString().isEmpty() &&
               folder->rowCount() == 2 &&
               folder->index(0, 0).data(role).toUrl().toLocalFile() == "/work/home/a.txt" &&
               folder->index(1, 0).data(role).toUrl().toLocalFile() == "/work/home/b.txt";
    };
    wait(ready, "initial folder");
    auto signal = [](QObject *o, const char *name) {
        const auto *meta = o->metaObject();
        return meta->property(meta->indexOfProperty(name)).notifySignal();
    };
    QSignalSpy listings(folder, signal(folder, "listingActive"));
    QSignalSpy manual(folder, signal(folder, "manualRefreshActive"));
    QSignalSpy applied(folder, SIGNAL(refreshApplied()));
    QSignalSpy dialogs(host, signal(host, "showing"));
    check(listings.isValid() && manual.isValid() && applied.isValid() && dialogs.isValid(),
          "observable transitions");
    auto selected = [&](int n) {
        return view->property("selectionCount").toInt() == n &&
               folder->property("selectedCount").toInt() == n;
    };
    const auto chord = Qt::ControlModifier | Qt::ShiftModifier;
    auto clear = [&] {
        if (!selected(0))
            QTest::keyClick(w, Qt::Key_Space, chord);
        wait([&] { return selected(0) && ready(); }, "clear selection");
    };
    QSignalSpy space(folder, signal(folder, "volumeFreeBytes"));
    QSignalSpy busy(folder, signal(folder, "busy"));
    check(space.isValid() && busy.isValid(), "volume and navigation signals");
    auto volume = [&] { return folder->property("volumeFreeBytes").toString(); };
    auto measured = [&] {
        return samples.load() > 0 && volume() == QString::number(measuredBytes.load());
    };
    wait([&] { return ready() && measured(); }, "initial volume probe");
    auto reset = [&] {
        manual.clear();
        applied.clear();
        space.clear();
        listings.clear();
        busy.clear();
        samples.store(0);
    };
    // A hit returns asynchronously through the same property but does not
    // enter fstatvfs. Probe only the cache, never dispatch a reload by API.
    auto cached = [&] {
        const auto previous = volume();
        reset();
        check(!previous.isEmpty() && QMetaObject::invokeMethod(folder, "refreshVolumeSpace"),
              "volume control invocation");
        check(volume().isEmpty(), "volume probe did not clear old result");
        wait([&] { return space.size() == 2 && volume() == previous && ready(); },
             "cached space did not return");
        check(samples.load() == 0 && applied.isEmpty() && manual.isEmpty() &&
              listings.isEmpty() && busy.isEmpty(), "expected a cache hit without folder refresh");
    };
    QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
    wait([&] { return ready() && selected(2); }, "select before clearing");
    clear();
    const auto initial = volume();
    reset();
    QTest::keyClick(w, Qt::Key_F5);
    wait([&] { return !applied.isEmpty() && ready(); }, "F5 did not finish");
    check(manual.size() == 2 && listings.isEmpty() && dialogs.isEmpty() && busy.isEmpty() &&
          space.isEmpty() && samples.load() == 0 && volume() == initial,
          "ordinary refresh unexpectedly measured volume space");
    capture("control");
    verified("control");

    // F5 invalidated the initial space entry without querying it. Populate it
    // so the first hard reload cannot pass just because the cache was cold.
    reset();
    check(QMetaObject::invokeMethod(folder, "refreshVolumeSpace"), "prime space");
    wait([&] { return space.size() == 2 && measured() && ready(); }, "prime after F5");

    // requestHardRefresh keeps the projection but invalidates display_space.
    // The value must be cleared and republished even if free bytes did not change.
    for (int n : {0, 1}) {
        clear();
        if (n) {
            QTest::keyClick(w, Qt::Key_Home);
            clear();
            QTest::keyClick(w, Qt::Key_Space, Qt::ControlModifier);
        }
        wait([&] { return ready() && selected(n); }, "selection before reload");
        cached();
        check(selected(n), "cache control changed selection");
        reset();
        QTest::keyClick(w, Qt::Key_R, chord);
        wait([&] {
            return manual.size() == 2 && applied.size() == 1 && space.size() == 2 &&
                   measured() && ready();
        }, "missing refresh or fresh volume measurement");
        check(listings.isEmpty() && busy.isEmpty(), "navigation instead of hard refresh");
        check(dialogs.isEmpty(), "batch dialog during hard reload");
        std::fprintf(stderr, "hard-reload selected=%d samples=%u bytes=%s\n",
                     n, samples.load(), qPrintable(volume()));
        cached();
        std::fprintf(stderr, "view_cache space selected=%d hit-miss-hit\n", n);
        capture(n ? "single" : "empty");
        verified(n ? "single" : "empty");
    }

    QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
    wait([&] { return ready() && selected(2); }, "select both");
    cached();
    const auto previous = volume();
    reset();
    QTest::keyClick(w, Qt::Key_R, chord);
    wait([&] {
        auto *pattern = w->findChild<QQuickItem *>("batchRenamePattern");
        auto *dialog = w->findChild<QObject *>("batchRenameDialog");
        return dialog && dialog->property("opened").toBool() && pattern && pattern->hasActiveFocus() &&
               batch->property("canApply").toBool();
    }, "batch preview");
    const auto report = QJsonDocument::fromJson(batch->property("previewJson").toString().toUtf8());
    QStringList sources;
    for (const auto &row : report.object().value("rows").toArray())
        sources << row.toObject().value("old").toString();
    sources.sort();
    check(sources == QStringList{"a.txt", "b.txt"}, "incorrect batch sources");
    // batch_rename::prepare reads max_name_bytes once per distinct parent.
    // This direct backend call must not touch the FolderModel space cache.
    auto batchState = [&](const char *stage, int transitions) {
        const auto count = samples.load();
        const auto undo = batch->property("canUndo");
        std::fprintf(stderr,
                     "batch %s samples=%u volumeSignals=%lld busy=%lld listing=%lld "
                     "manual=%lld applied=%lld visibility=%lld undo=%d selected=%d\n",
                     stage, count, static_cast<long long>(space.size()),
                     static_cast<long long>(busy.size()), static_cast<long long>(listings.size()),
                     static_cast<long long>(manual.size()), static_cast<long long>(applied.size()),
                     static_cast<long long>(dialogs.size()), int(undo.toBool()),
                     folder->property("selectedCount").toInt());
        check(space.isEmpty(), "batch signalled volumeFreeBytes");
        check(volume() == previous, "batch changed displayed free space");
        check(busy.isEmpty(), "batch changed folder busy");
        check(listings.isEmpty(), "batch started listing");
        check(manual.isEmpty(), "batch started manual refresh");
        check(applied.isEmpty(), "batch applied refresh");
        check(dialogs.size() == transitions, "unexpected batch visibility transitions");
        check(undo.isValid(), "missing batch canUndo");
        check(!undo.toBool(), "batch produced undo receipt");
        check(count == 1, "expected exactly one parent name-limit query");
    };
    batchState("preview", 1);
    capture("batch");
    QTest::keyClick(w, Qt::Key_Escape);
    wait(ready, "dismiss batch");
    batchState("dismissed", 2);
    cached();
    verified("batch");
    qApp->quit();
}

static void setup() {
    qunsetenv("LD_PRELOAD");
    auto *timer = new QTimer(qApp);
    QObject::connect(timer, &QTimer::timeout, timer, [timer] {
        for (auto *window : QGuiApplication::allWindows()) {
            auto *w = qobject_cast<QQuickWindow *>(window);
            auto *view = w ? w->findChild<QQuickItem *>("folderView") : nullptr;
            auto *model = w ? w->findChild<QAbstractItemModel *>("folderModel") : nullptr;
            if (!view || !view->hasActiveFocus() || !model) continue;
            timer->stop();
            exercise(w, view, model);
            return;
        }
    });
    timer->start(50);
}
Q_COREAPP_STARTUP_FUNCTION(setup)
