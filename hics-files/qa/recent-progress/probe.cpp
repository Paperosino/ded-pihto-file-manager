#include "../cancel-routes/progress_frame.h"
#include <QGuiApplication>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QMetaProperty>
#include <QSignalSpy>
#include <QTest>
#include <QTimer>
#include <cerrno>
#include <dlfcn.h>
#include <sys/stat.h>
#include <unistd.h>

// Delay delivery of the first real XBEL block. read_recent checks the token
// before the next read, including the read that would return EOF.
enum Phase { Idle, Armed, Reading, Released, Returned };
static std::atomic<Phase> phase{Idle};
static struct stat fixture{};
static std::atomic<int> oldReads{0};

extern "C" ssize_t read(int fd, void *buffer, size_t count) {
    static auto real = reinterpret_cast<decltype(&read)>(dlsym(RTLD_NEXT, "read"));
    const auto result = real(fd, buffer, count);
    if (phase != Idle && count && result >= 0) {
        const int saved = errno;
        struct stat actual{};
        if (!fstat(fd, &actual) && actual.st_dev == fixture.st_dev && actual.st_ino == fixture.st_ino) {
            ++oldReads;
            Phase expected = Armed;
            if (result > 0 && phase.compare_exchange_strong(expected, Reading)) {
                phase.wait(Reading);
                phase = Returned;
            }
        }
        errno = saved;
    }
    return result;
}

static QQuickItem *visible(QQuickItem *root, const QString &name) {
    if (!root || !root->isVisible() || root->opacity() <= 0) return nullptr;
    if (root->objectName() == name) return root;
    for (auto *child : root->childItems())
        if (auto *item = visible(child, name)) return item;
    return nullptr;
}

static void run(QQuickWindow *w, QQuickItem *view, QObject *search) {
    static ProgressFrame frame;
    auto item = [w](const char *name) { return visible(w->contentItem(), name); };
    auto expect = [](auto condition, const char *what) {
        if (!QTest::qWaitFor(condition, 5000)) qFatal("recent %s phase=%d", what, int(phase.load()));
    };
    auto click = [w](QQuickItem *target) {
        if (!target || !target->isEnabled()) qFatal("missing recent action");
        const auto point = target->mapToScene(target->boundingRect().center()).toPoint();
        if (!w->contentItem()->boundingRect().contains(point)) qFatal("offscreen recent action");
        QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier, point);
    };
    auto recent = [&] { return visible(item("widePlacesSidebar"), "recentButton"); };
    auto busy = [search] { return search->property("busy").toBool(); };
    auto snapshot = [search] { return search->property("snapshot").toString(); };
    const auto *meta = search->metaObject();
    QSignalSpy changes(search, meta->property(meta->indexOfProperty("snapshot")).notifySignal());
    if (!changes.isValid() || stat("/work/data/recently-used.xbel", &fixture)
        || !S_ISREG(fixture.st_mode)) qFatal("recent fixture");
    expect([&] { return recent() && !busy() && snapshot().isEmpty(); }, "sidebar");
    phase = Armed;
    frame.start(w, item, "recentLoading", "closeSearchDialog", QStringLiteral("Loading…"), "label");
    click(recent());
    expect([] { return phase == Reading; }, "XBEL read");
    QElapsedTimer held;
    held.start();
    expect([&] { return held.nsecsElapsed() > 200000000 && frame.heldPastDeadline(); }, "held read");
    auto *loading = item("recentLoading");
    auto *stop = item("closeSearchDialog");
    if (!loading || !stop || !stop->isEnabled() || !busy() || item("searchResult-0")
        || !snapshot().isEmpty() || !item("searchQuery") || !item("searchQuery")->hasActiveFocus())
        qFatal("recent loading state");
    const auto image = w->grabWindow();
    const auto area = loading->mapRectToScene(loading->boundingRect()).toAlignedRect();
    if (image.size() != w->size() || !image.rect().contains(area)
        || !image.save("/work/loading.png") || !image.copy(area).save("/work/progress.png"))
        qFatal("missing recent activity pixels");
    const auto mode = qgetenv("MODE");
    if (mode == "escape") QTest::keyClick(w, Qt::Key_Escape);
    else if (mode == "button") click(stop);
    else qFatal("unknown mode");
    expect([&] {
        return !busy() && !item("closeSearchDialog") && !item("recentLoading") && view->hasActiveFocus();
    }, "cancel");
    if (phase != Reading || !changes.isEmpty() || !snapshot().isEmpty()) qFatal("early XBEL delivery");
    if (std::rename("/work/next.xbel", "/work/data/recently-used.xbel")) qFatal("replace XBEL");

    // With the default single index permit the retry waits for the old read.
    click(recent());
    expect([&] { return busy() && item("recentLoading") && item("searchQuery")
                        && item("searchQuery")->hasActiveFocus(); }, "pending retry");
    if (!changes.isEmpty() || item("searchResult-0")) qFatal("stale recent row");
    phase = Released;
    phase.notify_all();
    expect([&] { return phase == Returned && !busy() && item("searchResult-0")
                        && !item("recentLoading"); }, "fresh result");
    const auto rows = QJsonDocument::fromJson(snapshot().toUtf8()).object()["rows"].toArray();
    if (rows.size() != 1) qFatal("unexpected recent row count");
    const auto row = rows.first().toObject();
    auto *match = visible(item("searchResult-0"), "searchMatch");
    if (oldReads != 1 || changes.size() != 1 || !match
        || match->property("text").toString() != "Current.txt"
        || row["name"].toString() != "Current.txt" || row["uri"].toString() != "file:///work/home/Current.txt"
        || item("searchResult-1") || !w->grabWindow().save("/work/retry.png"))
        qFatal("recent retry or cancellation failed");
    QTest::keyClick(w, Qt::Key_Escape);
    expect([&] { return view->hasActiveFocus() && snapshot().isEmpty() && !busy(); }, "close retry");
    frame.report("recent", mode.constData());
    std::fprintf(stderr, "PASS recent %s cancel and retry\n", mode.constData());
    qApp->quit();
}

static void setup() {
    auto *timer = new QTimer(qApp);
    QObject::connect(timer, &QTimer::timeout, timer, [timer] {
        for (auto *window : QGuiApplication::allWindows()) {
            auto *w = qobject_cast<QQuickWindow *>(window);
            if (!w || !w->isExposed()) continue;
            auto *view = w->findChild<QQuickItem *>("folderView");
            auto *model = w->findChild<QObject *>("folderModel");
            auto *search = w->findChild<QObject *>("indexedSearch");
            if (model && search && view && view->hasActiveFocus() && !model->property("busy").toBool()) {
                timer->stop();
                run(w, view, search);
                return;
            }
        }
    });
    timer->start(50);
}
Q_COREAPP_STARTUP_FUNCTION(setup)
