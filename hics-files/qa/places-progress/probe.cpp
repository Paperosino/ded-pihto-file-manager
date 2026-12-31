// REQ-UX-003. Hold the worker after a successful private-stage sync, before publication.
#include "../cancel-routes/progress_frame.h"
#include <QDir>
#include <QFile>
#include <QGuiApplication>
#include <QImage>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QTest>
#include <QTimer>
#include <cerrno>
#include <cstdlib>
#include <dlfcn.h>
#include <fcntl.h>
#include <string_view>
#include <unistd.h>

static constexpr auto root = "/work/config/hics-fm/";
static std::atomic<int> gate{0}, stages{0};
static ProgressFrame progress;

static bool fixture(int fd) {
    char link[64], path[512], data[4096];
    snprintf(link, sizeof link, "/proc/self/fd/%d", fd);
    auto n = readlink(link, path, sizeof path);
    if (n <= 0 || !std::string_view(path, n).starts_with("/work/config/hics-fm/.hics-pending-"))
        return false;
    int reader = open(link, O_RDONLY | O_CLOEXEC);
    if (reader < 0) return false;
    n = read(reader, data, sizeof data);
    close(reader);
    if (n <= 0) return false;
    const std::string_view payload(data, n);
    return payload == "\x01\x02" || (payload.find("file:///work/home/original") != payload.npos &&
                                     payload.find("[[bookmark]]") != payload.npos);
}

extern "C" int fsync(int fd) {
    static auto real = reinterpret_cast<int (*)(int)>(dlsym(RTLD_NEXT, "fsync"));
    if (!real) std::_Exit(2);
    const int result = real(fd);
    const int saved = errno;
    if (!result && gate.load() && fixture(fd)) {
        ++stages;
        int armed = 1;
        if (gate.compare_exchange_strong(armed, 2)) gate.wait(2);
    }
    errno = saved;
    return result;
}

static void exercise(QQuickWindow *w, QObject *places) {
    const auto op = qgetenv("OP");
    const auto route = qgetenv("ROUTE");
    auto find = [w](const char *name) -> QQuickItem * {
        for (auto *item : w->findChildren<QQuickItem *>(QString::fromLatin1(name)))
            if (item->window() == w && item->isVisible()) return item;
        return nullptr;
    };
    auto flag = [&](const char *name) { return places->property(name).toBool(); };
    auto require = [&](bool ok, const char *step) {
        if (ok) return;
        fprintf(stderr, "FAIL places %s %s %s focus=%s busy=%d editing=%d stopping=%d "
                "gate=%d stages=%d mask=%d error=%s ready_ns=%lld frame_ns=%lld\n",
                op.constData(), route.constData(), step,
                w->activeFocusItem() ? qPrintable(w->activeFocusItem()->objectName()) : "-",
                flag("busy"), flag("editingBookmarks"), flag("editStopping"), gate.load(),
                stages.load(), places->property("collapsed").toInt(),
                qPrintable(places->property("error").toString()),
                (long long)progress.ready, (long long)progress.swapped.load());
        fflush(stderr);
        std::_Exit(1);
    };
    auto wait = [&](auto condition, const char *step) {
        require(QTest::qWaitFor(condition, 5000), step);
    };
    auto stable = [&] {
        return flag("ready") && !flag("busy") && !flag("editingBookmarks") &&
               !flag("editStopping") && !flag("sectionError") &&
               places->property("error").toString().isEmpty();
    };
    auto bookmarks = [&] {
        QStringList result;
        const auto entries = QJsonDocument::fromJson(places->property("entries").toByteArray()).array();
        for (auto entry : entries) {
            const auto row = entry.toObject();
            if (!row["bookmarkId"].toString().isEmpty())
                result << row["label"].toString() + "=" + row["uri"].toString();
        }
        result.sort();
        return result;
    };
    auto click = [&](const char *name) {
        auto *item = find(name);
        require(item && item->isEnabled(), name);
        QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier,
                          item->mapToScene(item->boundingRect().center()).toPoint());
    };
    const QStringList initial{"Kept=file:///work/home/original"};
    const QString marks = QString(root) + "bookmarks.toml";
    const QString sections = QString(root) + "places-sections";
    auto clean = [&] {
        return QDir(root).entryList({".hics-pending-*"}, QDir::Hidden | QDir::Files).isEmpty();
    };
    auto original = [&] {
        return stable() && bookmarks() == initial && !places->property("collapsed").toInt()
            && places->property("importResult").toString().isEmpty();
    };
    wait([&] { return w->isActive() && original() && find("widePlacesSidebar")
                     && find("pinCurrentFavorite") && find("pinCurrentFavorite")->isEnabled(); },
         "initial bookmarks");
    require(!find("cancelBookmarkEdit") && !find("hiddenPlacesWriteStatus") &&
            !find("editorWriteStatus"), "no initial progress");
    const auto before = places->property("entries").toByteArray();
    const char *label = "placesWriteStatus", *stop = "cancelBookmarkEdit";
    const char *trigger = "importBookmarksButton";
    QStringList expected = initial;
    auto heading = [&] {
        auto *list = find("placesList");
        auto *row = list ? list->property("currentItem").value<QQuickItem *>() : nullptr;
        if (row && list->hasActiveFocus())
            for (auto *item : row->childItems())
                if (item->objectName() == "place-section/bookmarks" && item->isVisible()) return true;
        return false;
    };
    auto selectSection = [&] {
        wait([&] { return find("placesList") && find("placesList")->hasActiveFocus(); }, "focus list");
        auto *list = find("placesList");
        QTest::keyClick(w, Qt::Key_Home);
        wait([&] { return list->property("currentIndex").toInt() == 0; }, "first row");
        const int count = list->property("count").toInt();
        for (int i = 1; i < count && !heading(); ++i) {
            QTest::keyClick(w, Qt::Key_Down);
            wait([&] { return list->property("currentIndex").toInt() == i &&
                              list->property("currentItem").value<QQuickItem *>(); }, "next row");
        }
        wait(heading, "bookmarks heading");
    };
    if (op == "section") {
        QTest::keyClick(w, Qt::Key_F6);
        selectSection();
    } else if (op == "editor") {
        // Open a fresh draft directly so no quick pin precedes the gated write.
        auto *panel = find("widePlacesSidebar")->findChild<QObject *>("bookmarkEditor");
        require(panel && QMetaObject::invokeMethod(panel, "showFor",
                Q_ARG(QVariant, QStringLiteral("file:///work/home")), Q_ARG(QVariant, QStringLiteral("home")),
                Q_ARG(QVariant, QString()), Q_ARG(QVariant, false), Q_ARG(QVariant, QString())), "open draft");
        wait([&] { return find("bookmarkName") && find("bookmarkName")->hasActiveFocus(); }, "editor");
        QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
        for (char c : QByteArray("draft")) QTest::keyClick(w, c);
        trigger = "bookmarkSave";
        label = "editorWriteStatus";
        stop = "cancelEditorWrite";
        expected << "draft=file:///work/home";
    } else if (op == "pin") {
        QTest::keyClick(w, Qt::Key_F9);
        wait([&] { return !find("widePlacesSidebar"); }, "hide sidebar");
        trigger = "pinCurrentFavorite";
        label = "hiddenPlacesWriteStatus";
        stop = "cancelHiddenPlacesWrite";
        expected << "home=file:///work/home";
    } else {
        require(op == "import", "operation");
        expected << "Amber=file:///work/home/middle" << "Violet=file:///work/home/other";
    }
    expected.sort();
    auto dispatch = [&] {
        if (op == "section") QTest::keyClick(w, Qt::Key_Return);
        else click(trigger);
    };
    wait([&] { return original() && (op == "section" || (find(trigger) && find(trigger)->isEnabled())); },
         "ready to write");
    auto prepareImport = [&] {
        if (op != "import") return;
        click("importBookmarksButton");
        wait([&] { return original() && find("confirmBookmarkImport")
                       && find("confirmBookmarkImport")->isEnabled(); }, "preview before write");
        trigger = "confirmBookmarkImport";
    };
    prepareImport();
    gate.store(1);
    progress.start(w, find, label, stop, QStringLiteral("Updating places…"));
    dispatch();
    wait([] { return gate.load() == 2; }, "synced stage");
    QElapsedTimer hold;
    hold.start();
    wait([&] { return hold.nsecsElapsed() > 200000000; }, "hold");
    const auto held = hold.nsecsElapsed();
    require(progress.ready > 0 && progress.ready <= progress.swapped.load() &&
            progress.swapped.load() <= 200000000 && !clean() && stages == 1 &&
            flag("editingBookmarks") && flag("busy") && !flag("editStopping"), "progress frame");
    require(w->grabWindow().save("/work/progress.png"), "capture progress");
    if (route == "escape") QTest::keyClick(w, Qt::Key_Escape);
    else click(stop);
    wait([&] { return flag("busy") && flag("editingBookmarks") && flag("editStopping") &&
                      find(label) && find(label)->property("text").toString() == QStringLiteral("Cancelling…") &&
                      find(stop) && !find(stop)->isEnabled(); }, "stopping while sync held");
    require(w->grabWindow().save("/work/stopping.png"), "capture stopping");
    gate.store(3);
    gate.notify_all();
    wait([&] { return original() && clean() && !find(label) &&
                      (op == "editor" || !find(stop)); }, "cancel acknowledged");
    require(before == places->property("entries").toByteArray() && stages == 1 &&
            QFile::copy(marks, "/work/cancelled.toml") &&
            QFile::copy(sections, "/work/cancelled.sections"), "cancel snapshot");
    if (op == "editor")
        wait([&] { return find("bookmarkName") && find("bookmarkName")->hasActiveFocus() &&
                          find("bookmarkName")->property("text").toString() == "draft"; }, "retained draft");
    if (op == "section") {
        if (!find("placesList") || !find("placesList")->hasActiveFocus()) {
            QTest::keyClick(w, Qt::Key_F9);
            wait([&] { return !find("widePlacesSidebar"); }, "hide after stop");
            QTest::keyClick(w, Qt::Key_F9);
        }
        selectSection();
    }
    prepareImport();
    dispatch();
    if (op == "pin") {
        wait([&] { return find("bookmarkName") && find("bookmarkName")->hasActiveFocus(); }, "quick pin offer");
        QTest::keyClick(w, Qt::Key_Escape);
    }
    wait([&] { return stable() && stages == 2 && clean() && bookmarks() == expected &&
                      places->property("collapsed").toInt() == (op == "section" ? 2 : 0) &&
                      places->property("importResult").toString() == (op == "import" ? "2,1,1" : "") &&
                      !find("bookmarkName") && !find(label); }, "retry committed");
    progress.report(("places-" + op).constData(), route.constData());
    fprintf(stderr, "PASS places %s %s held_ns=%lld stages=2 cancel and retry\n",
            op.constData(), route.constData(), (long long)held);
    qApp->quit();
}
static void setup() {
  qunsetenv("LD_PRELOAD");
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      auto *view = w ? w->findChild<QQuickItem *>("folderView") : nullptr;
      auto *places = w ? w->findChild<QObject *>("placesModel") : nullptr;
      if (!places || !view || !w->isVisible() || !view->hasActiveFocus()) continue;
      timer->stop();
      exercise(w, places);
      return;
    }
  });
  timer->start(50);
}
Q_COREAPP_STARTUP_FUNCTION(setup)
