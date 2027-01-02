#include "motion_mode.h"
#include <QJsonArray>
#include <QAbstractItemModel>
// External Qt observer, loaded only into the isolated benchmark process.
#include <QCoreApplication>
#include <QGuiApplication>
#include <QFile>
#include <QQuickWindow>
#include <QSGRendererInterface>
#include "frame_content.h"
#include <QDir>
#include <QUrl>
#include <QQuickItem>
#include <QPointer>
#include <QTest>
#include <QJsonObject>
#include <QJsonDocument>
#include <time.h>
#include <array>
#include <atomic>

namespace {
qint64 now() {
    timespec t{};
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec * 1000000000LL + t.tv_nsec;
}

qint64 processCpu() {
    timespec t{};
    if (clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &t)) qFatal("process clock unavailable");
    return t.tv_sec * 1000000000LL + t.tv_nsec;
}

int rss() {
    QFile f("/proc/self/status");
    if (f.open(QIODevice::ReadOnly)) {
        for (auto line : f.readAll().split('\n'))
            if (line.startsWith("VmRSS:")) return line.simplified().split(' ').at(1).toInt();
    }
    return -1;
}

class Observer final : public QObject {
    QPointer<QQuickWindow> window;
    QPointer<QQuickItem> view;
    const QString home = QDir::homePath();
    const QString homeUri = QUrl::fromLocalFile(home).toString(QUrl::FullyEncoded);
    const QString target = qEnvironmentVariable("BENCH_TARGET");
    int rows = qEnvironmentVariableIntValue("BENCH_ROWS");
    qint64 start = qgetenv("BENCH_START").toLongLong(), first = 0, ready = 0, tab = 0;
    qint64 scrolling = 0, last = 0;
    qint64 cpuStart = 0, longestGap = 0;
    const bool startupContent = rows == 1000 && target.isEmpty() && !qEnvironmentVariableIsSet("BENCH_GRID");
    // A fixed histogram avoids growing the observer's own RSS during long runs.
    std::array<int,19001> bins{};
    std::array<int,10> minuteRss{};
    int minutes = 0;
    int resets = 0, removed = 0, inserted = 0;
    int frames = 0, warmed = 0, moves = 0;
    qint64 warmStart = 0;
    int initial = 0, peak = 0, minIndex = INT_MAX, maxIndex = -1;
    QHash<QObject*,int> seen;
    bool recycled = false;
    const bool grid = qEnvironmentVariableIsSet("BENCH_GRID");
    const bool dense = qEnvironmentVariableIsSet("BENCH_DENSE_GRID");
    qint64 movedAt = 0;
    QJsonArray denseSwaps, arrivals;
    bool switched = false;
    QString glRenderer;
    std::atomic<bool> reportedGL{false};
    std::atomic<bool> completeTab{false};
    std::atomic<bool> emptyReady{false};
    int hits = 0, maxReady = 0, hundredFrames = 0;
    // Render-thread handoff. Do not query QML from the queued swap callback
    // to infer what was already present when that frame was synchronized.
    std::atomic<bool> synchronizedRows{false};
    qint64 firstContent = 0;
    qint64 nextMove = 0;

    bool eventFilter(QObject *obj, QEvent *event) override {
        if (!window && event->type() == QEvent::Show && (window = qobject_cast<QQuickWindow*>(obj))) {
            checkMotionMode(window);
            connect(window.data(), &QQuickWindow::afterSynchronizing, this, [this] {
                // Capture the synchronized model, not a later queued GUI state.
                if (!rows && target.isEmpty() && !grid) {
                    auto *folder = window->property("folder").value<QObject*>();
                    auto *empty = window->findChild<QQuickItem*>("emptyState");
                    const auto path = folder ? folder->property("location").toString() : QString();
                    const bool shown = folder && (path == home || path == homeUri)
                        && window->isActive() && !folder->property("busy").toBool()
                        && !folder->property("refreshing").toBool()
                        && folder->property("error").toString().isEmpty()
                        && empty && empty->isVisible() && empty->opacity() > 0
                        && !empty->boundingRect().isEmpty();
                    emptyReady.store(shown);
                }
                if (!tab || !view || window->property("activeTab").toInt() != 1) return;
                auto folder = window->property("folder").value<QObject*>();
                if (target.isEmpty() && (rows == 0 || rows == 10000)) {
                    const auto path = folder ? folder->property("location").toString() : QString();
                    completeTab.store((path == home || path == homeUri)
                        && view_probe::content(window.data(), folder, view.data(), rows));
                    return;
                }
                completeTab.store(folder && !folder->property("busy").toBool()
                    && view->isVisible() && view->property("count").toInt() == rows);
            }, Qt::DirectConnection);
            connect(window.data(), &QQuickWindow::beforeRendering, this, [this] {
                if (reportedGL.load()) return;
                const auto renderer = view_probe::renderer();
                if (renderer.isEmpty()) return;
                reportedGL.store(true);
                QMetaObject::invokeMethod(this, [this,renderer] { glRenderer = renderer; },
                                          Qt::QueuedConnection);
            }, Qt::DirectConnection);
            if (!target.isEmpty() || startupContent) {
                // During synchronization Qt blocks the GUI thread. This probe
                // navigates from an empty tab, so no old delegate can qualify.
                connect(window.data(), &QQuickWindow::afterSynchronizing, this, [this] {
                    if (startupContent && tab) return;
                    if (!startupContent && (!tab || window->property("activeTab").toInt() != 1)) return;
                    auto viewport = view.data();
                    if (startupContent && !viewport)
                        viewport = window->findChild<QQuickItem*>("listViewport");
                    if (view_probe::visibleRow(viewport)) synchronizedRows.store(true);
                }, Qt::DirectConnection);
            }
            connect(window.data(), &QQuickWindow::frameSwapped, this, [this] {
                const auto t = now();
                const bool content = synchronizedRows.exchange(false);
                const bool complete = completeTab.exchange(false);
                const bool empty = emptyReady.exchange(false);
                QMetaObject::invokeMethod(this, [this,t,content,complete,empty] {
                    if (!window || t <= qMax(tab,last)) return;
                    if (!first) first = t;
                    if (!rows && target.isEmpty() && !grid && !empty) { window->update(); return; }
                    if (content && !firstContent) firstContent = t;
                    if (tab && !complete) { window->update(); return; }
                    frame(t);
                }, Qt::QueuedConnection);
            }, Qt::DirectConnection);
        }
        return false;
    }

    void frame(qint64 t) {
        if (!view) {
            if (grid && !switched && window->isActive() && window->findChild<QQuickItem*>("listViewport")) {
                switched = true;
                if (dense) window->resize(2560, 1440);
                QTest::keyClick(window.data(), Qt::Key_1, Qt::ControlModifier);
                window->update();
                return;
            }
            for (auto item : window->findChildren<QQuickItem*>(grid ? "gridViewport" : "listViewport"))
                if (item->isVisible()) { view = item; break; }
        }
        if (!view || view->property("count").toInt() != (!target.isEmpty() && !tab ? 0 : rows)) {
            window->update();
            return;
        }
        auto content = view->property("contentItem").value<QQuickItem*>();
        if (!content) qFatal("no content item");
        bool visible = false;
        for (auto child : content->childItems()) {
            bool ok = false;
            const int i = child->property("index").toInt(&ok);
            if (!ok || i < 0 || !child->isVisible()) continue;
            if (child->y()+child->height() <= -content->y() ||
                child->y() >= -content->y()+view->height()) continue;
            visible = true;
            minIndex = qMin(i,minIndex);
            maxIndex = qMax(i,maxIndex);
            if (!seen.contains(child)) {
                seen.insert(child,i);
                connect(child,&QObject::destroyed,this,[this,child]{seen.remove(child);});
            } else if (seen.value(child) != i) recycled = true;
        }
        if (rows && (target.isEmpty() || tab) && !visible) { window->update(); return; }
        auto folder=window->property("folder").value<QObject*>();
        if (!folder || folder->property("busy").toBool() || !window->isActive()) {window->update(); return;}
        if (startupContent && !firstContent) { window->update(); return; }
        if (!ready) {
            ready = t;
            initial = rss();
            if (!grid && (rows < 100000 || !target.isEmpty())) {
                auto model = qobject_cast<QAbstractItemModel*>(folder);
                if (!model) qFatal("no live directory model");
                connect(model, &QAbstractItemModel::modelReset, this, [this]{ ++resets; });
                connect(model, &QAbstractItemModel::rowsRemoved, this,
                        [this](const QModelIndex &, int a, int b){ removed += b-a+1; });
                connect(model, &QAbstractItemModel::rowsInserted, this,
                        [this](const QModelIndex &, int a, int b){ inserted += b-a+1; arrivals.append((now()-tab)/1e6); });
                tab = now();
                if (target.isEmpty()) {
                    QTest::keyClick(window.data(), Qt::Key_T, Qt::ControlModifier);
                } else if (!QMetaObject::invokeMethod(window.data(), "openNewTab", Q_ARG(QVariant, QVariant(target)))) {
                    qFatal("cannot open target");
                }
            } else {
                warmStart = now();
                if (qgetenv("BENCH_SECONDS").toInt() < 60) { scrolling = warmStart; cpuStart = processCpu(); }
            }
        } else if (tab && window->property("activeTab").toInt() == 1) {
            finish(t);
            return;
        }
        if (warmStart) {
            if (!scrolling && t-warmStart >= 60000000000LL) {
                scrolling = t;
                cpuStart = processCpu();
                warmed = rss();
                last = 0;
            }
            if (last && t > last && scrolling) {
                // 10 µs buckets through 100 ms, then 100 µs through 1 s.
                const qint64 delta = t-last;
                longestGap = qMax(longestGap, delta);
                const auto bin = delta <= 100000000 ? (delta+9999)/10000
                    : 10000 + (delta-100000000+99999)/100000;
                ++bins[qMin<qint64>(19000,bin)];
                ++frames;
            }
            last = t;
            if (scrolling && (grid || frames%120 == 0)) peak = qMax(peak,rss());
            const qint64 elapsed = t-scrolling;
            if (scrolling && minutes < int(minuteRss.size()) && elapsed >= (minutes+1)*60000000000LL) {
                minuteRss[minutes++] = rss();
            }
            if (scrolling && elapsed >= qgetenv("BENCH_SECONDS").toLongLong()*1000000000LL) {
                finish(t);
                return;
            }
            bool readyForMove = false;
            if (grid) {
                // Ignore queued swaps that predate the actual displacement.
                if (movedAt && t > movedAt) {
                    denseSwaps.append((t-movedAt)/1e6);
                    movedAt = 0;
                }
                if (t < nextMove) { window->update(); return; }
                // Dwell on each page long enough to exercise actual cache lookups.
                nextMove = t + 300000000;
                int loaded = 0;
                for (auto child : content->childItems()) {
                    if (!child->isVisible() || child->y() < -content->y() ||
                        child->y()+child->height() > -content->y()+view->height()) continue;
                    auto image = child->findChild<QQuickItem*>("gridCachedThumbnail");
                    if (image && image->isVisible() && image->property("status").toInt()==1) {
                        const auto url = image->property("source").toUrl();
                        if (url.scheme() != "image" || url.host() != "hics" ||
                            !url.path().mid(1).toULongLong() || !image->property("asynchronous").toBool())
                            qFatal("unexpected grid texture route");
                        ++loaded;
                    }
                }
                if (scrolling) {
                    maxReady = qMax(maxReady, loaded);
                    if (loaded >= 100) { ++hundredFrames; readyForMove = true; }
                }
                if (loaded > 0) {
                    if (scrolling && (dense ? (readyForMove && hundredFrames == 1) : !hits)) {
                        if (!window->grabWindow().save(qEnvironmentVariable("BENCH_GRID")))
                            qFatal("cannot capture cache frame");
                    }
                    if (scrolling) ++hits;
                }
            }
            const double range = view->property("contentHeight").toDouble()-view->height();
            const int steps = grid ? 160 : 1000;
            const auto step = (++moves)%(2*steps);
            const auto prior = view->property("contentY").toDouble();
            const auto issued = now();
            view->setProperty("contentY", view->property("originY").toDouble() +
                              range * qMin(step,2*steps-step)/steps);
            if (dense && scrolling && readyForMove && prior != view->property("contentY").toDouble())
                movedAt = issued;
        }
        window->update();
    }

    void finish(qint64 t) {
        int threshold = (frames*99+99)/100;
        int bucket = 0;
        while (bucket < 19000 && (threshold -= bins[bucket]) > 0) ++bucket;
        QJsonObject report{{"rows",rows},{"navigation",!target.isEmpty()},{"swap_ms",(first-start)/1e6},{"ready_ms",(ready-start)/1e6},
            {"tab_ms",tab ? (t-tab)/1e6 : 0},{"rss_kib",initial},{"final_kib",rss()},
            {"peak_sample_kib",peak},{"recycled",recycled},{"low",minIndex},{"high",maxIndex},
            {"frames",frames},{"warm_kib",warmed},{"scroll_ms",scrolling ? (t-scrolling)/1e6 : 0},
            {"p99_ms",bucket <= 10000 ? bucket/100. : 100. + (bucket-10000)/10.},
            {"p99_saturated",bucket == 19000}};
        report.insert("platform", QGuiApplication::platformName());
        report.insert("qt_version", QString::fromLatin1(qVersion()));
        report.insert("window_dpr", window->devicePixelRatio());
        report.insert("exec_ns", start);
        report.insert("first_swap_ns", first);
        // Only a synchronized, presented Ctrl+T response proves interaction.
        if (tab && target.isEmpty()) {
            report.insert("input_ns", tab);
            report.insert("response_ns", t);
            report.insert("input_ms", (tab-start)/1e6);
            report.insert("response_ms", (t-start)/1e6);
        }
        report.insert("batch_ms", arrivals);
        report.insert("tab_resets", resets);
        report.insert("tab_removed", removed);
        report.insert("tab_inserted", inserted);
        const auto api = window->rendererInterface()->graphicsApi();
        report.insert("graphics_api", api == QSGRendererInterface::OpenGL ? "opengl" :
                      api == QSGRendererInterface::Software ? "software" : "other");
        report.insert("gl_renderer", glRenderer);
        report.insert("output", view_probe::output(window.data()));
        if (!target.isEmpty()) {
            if (firstContent <= tab || firstContent > t) qFatal("no synchronized navigation frame");
            report.insert("first_content_ms", (firstContent-tab)/1e6);
        }
        QJsonArray samples;
        for (int i=0; i<minutes; ++i) samples.append(minuteRss[i]);
        report.insert("minute_rss_kib",samples);
        if (grid) {
            if (dense) report.insert("move100_ms",denseSwaps);
            report.insert("loadedPages",hits);
            report.insert("maxReadyVisible",maxReady);
            report.insert("framesWith100Ready",hundredFrames);
        }
        if (startupContent) report.insert("startup_content_ms", (firstContent-start)/1e6);
        if (scrolling) {
            report.insert("scroll_cpu_ns", processCpu()-cpuStart);
            report.insert("longest_gap_ns", longestGap);
        }
        report.insert("quit_requested_ns", now());
        fprintf(stdout,"%s\n",QJsonDocument(report).toJson(QJsonDocument::Compact).constData());
        fflush(stdout);
        QCoreApplication::quit();
    }
public:
    explicit Observer(QObject *app):QObject(app) { app->installEventFilter(this); }
};

void install() {
    if (qEnvironmentVariableIsSet("BENCH_START")) {
        new Observer(qApp);
        qunsetenv("LD_PRELOAD");
    }
}
}
Q_COREAPP_STARTUP_FUNCTION(install)
