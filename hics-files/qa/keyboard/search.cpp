// REQ-KBD-131, §8.2.5. Only key events change the application state.
#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>

#include <QFile>
#include <atomic>
#include <dlfcn.h>
#include <sys/stat.h>
#include <unistd.h>

// Hold only the completed, unpublished saved-search fixture in the private profile.
static std::atomic<int> saveGate{0};
extern "C" int fsync(int fd) {
  static auto syncFile = reinterpret_cast<int (*)(int)>(dlsym(RTLD_NEXT, "fsync"));
  if (!syncFile) std::abort();
  const int result = syncFile(fd);
  const int saved = errno;
  if (result == 0 && saveGate.load() == 1) {
    struct stat st{};
    char bytes[2048];
    if (fstat(fd, &st) == 0 && S_ISREG(st.st_mode) && st.st_size > 0 &&
        st.st_size <= static_cast<off_t>(sizeof bytes) &&
        pread(fd, bytes, sizeof bytes, 0) == st.st_size &&
        QByteArray(bytes, st.st_size).contains("cancel fixture")) {
      saveGate.store(2);
      saveGate.wait(2);
    }
  }
  errno = saved;
  return result;
}

static void saveAndOpen(QQuickWindow *w, QAbstractItemModel *model) {
  auto *places = w->findChild<QObject *>("placesModel");
  auto *sidebar = w->findChild<QQuickItem *>("widePlacesSidebar");
  auto *list =
      sidebar ? sidebar->findChild<QQuickItem *>("placesList") : nullptr;
  auto *name = w->findChild<QQuickItem *>("savedSearchName");
  auto *view = w->findChild<QQuickItem *>("folderView");
  auto check = [&](auto condition, const char *label) {
    if (!QTest::qWaitFor(condition, 6000)) {
      fprintf(
          stderr, "FAIL saved %s location=%s rows=%d focus=%s\n", label,
          qPrintable(model->property("location").toString()), model->rowCount(),
          w->activeFocusItem() ? qPrintable(w->activeFocusItem()->objectName())
                               : "");
      std::exit(1);
    }
  };
  QTest::keyClick(w, Qt::Key_S, Qt::ControlModifier);
  check([&] { return name && name->hasActiveFocus(); }, "name field");
  auto *query = w->findChild<QQuickItem *>("searchQuery");
  check([&] {
    if (!query || !name->isVisible() || name->width() <= 0 ||
        name->height() != query->height())
      return false;
    for (const char *role : {"color", "placeholderTextColor", "selectionColor",
                             "selectedTextColor", "leftPadding", "rightPadding"}) {
      const auto expected = query->property(role);
      if (!expected.isValid() || name->property(role) != expected)
        return false;
    }
    return true;
  }, "field style and size");
  if (!w->grabWindow().save("/work/saved/name-field.png"))
    qFatal("cannot save search field frame");
  auto *search = w->findChild<QObject *>("indexedSearch");
  auto *cancel = w->findChild<QQuickItem *>("cancelSavedSearch");
  auto *progress = w->findChild<QQuickItem *>("savedSearchProgress");
  const auto file = QStringLiteral("/work/saved/config/hics-fm/searches.toml");
  for (char c : QByteArray("cancel fixture"))
    QTest::keyClick(w, c);
  saveGate.store(1);
  QTest::keyClick(w, Qt::Key_Return);
  check([&] {
    return saveGate.load() == 2 && search && search->property("saving").toBool()
           && cancel && cancel->isVisible() && cancel->isEnabled()
           && progress && progress->isVisible() && !QFile::exists(file);
  }, "pending save and cancellation control");
  if (!w->grabWindow().save("/work/saved/save-pending.png"))
    qFatal("cannot save pending search frame");
  QTest::keyClick(w, Qt::Key_Escape);
  saveGate.store(3);
  saveGate.notify_all();
  check([&] {
    return !search->property("saving").toBool() && !name->isVisible()
           && query->hasActiveFocus() && !progress->isVisible() && !QFile::exists(file);
  }, "cancel before publish");
  QTest::keyClick(w, Qt::Key_S, Qt::ControlModifier);
  check([&] { return name->hasActiveFocus(); }, "retry name field");
  QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
  for (char c : QByteArray("my collection"))
    QTest::keyClick(w, c);
  QTest::keyClick(w, Qt::Key_Return);
  QString id, uri;
  check(
      [&] {
        if (!places || places->property("busy").toBool())
          return false;
        const auto entries =
            QJsonDocument::fromJson(places->property("entries").toByteArray())
                .array();
        for (const auto &entry : entries) {
          auto row = entry.toObject();
          if (row["kind"] == "saved" && row["label"] == "my collection") {
            id = row["id"].toString();
            uri = row["uri"].toString();
            return uri.startsWith("search:///.hics-saved/");
          }
        }
        return false;
      },
      "published definition");
  QTest::keyClick(w, Qt::Key_Escape);
  check([&] { return view && view->hasActiveFocus(); }, "return from search");
  QTest::keyClick(w, Qt::Key_F6);
  check([&] { return list && list->hasActiveFocus(); }, "places");
  QTest::keyClick(w, Qt::Key_Home);
  auto current = [&] {
    auto *row = list->property("currentItem").value<QQuickItem *>();
    return row && row->findChild<QQuickItem *>("place-" + id);
  };
  for (int n = 0; n < list->property("count").toInt() && !current(); ++n)
    QTest::keyClick(w, Qt::Key_Down);
  check(current, "saved row");
  QTest::keyClick(w, Qt::Key_Return);
  const int role = model->roleNames().key("entryUri", -1);
  check(
      [&] {
        return model->property("location").toString() == uri &&
               !model->property("busy").toBool() && model->rowCount() == 1 &&
               role >= 0 &&
               model->index(0, 0).data(role).toString() ==
                   "file:///work/home/child/needle";
      },
      "virtual folder and physical target");
  fprintf(stderr, "PASS saved search Ctrl+S, Places and real target URI\n");
  qApp->quit();
}

static void probe() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    static int stage = 0, tabs = 0;
    const auto mode = qgetenv("CASE");
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      if (!w || !w->isVisible())
        continue;
      auto item = [w](const char *name) {
        return w->findChild<QQuickItem *>(name);
      };
      auto *model = w->findChild<QAbstractItemModel *>("folderModel");
      auto *view = item("folderView");
      auto *query = item("searchQuery");
      auto *results = item("searchResults");
      auto *search = w->findChild<QObject *>("indexedSearch");
      auto *fallback = item("searchFallback");
      if (!model || !view || !query || !results || !search || !fallback ||
          model->property("busy").toBool() || !model->rowCount())
        continue;
      auto path = model->property("location").toString();
      if (mode == "portable") {
        const int role = model->roleNames().key("entryUri", -1);
        if (!view->hasActiveFocus() || model->property("sorting").toBool() ||
            model->property("refreshing").toBool())
          return;
        auto at = [&](int row) { return model->index(row, 0).data(role).toString(); };
        if (role < 0)
          qFatal("Missing URI role");
        if (!stage) {
          if (path != "/work/home" || model->rowCount() != 2)
            return;
          const int row = at(0) == "file:///work/home/result.hicsquery" ? 0 : 1;
          if (at(row) != "file:///work/home/result.hicsquery")
            qFatal("Missing portable query");
          QTest::keyClick(w, row ? Qt::Key_End : Qt::Key_Home);
          if (view->property("currentIndex").toInt() != row)
            qFatal("Wrong selected query");
          QTest::keyClick(w, Qt::Key_Return);
        } else if (stage == 1) {
          if (path != "search:///work/home/result.hicsquery")
            return;
          if (model->rowCount() != 1 || at(0) != "file:///work/home/child/needle")
            qFatal("Wrong portable query result");
          QTest::keyClick(w, Qt::Key_Left, Qt::AltModifier);
        } else if (stage == 2 || stage == 3) {
          if (path != "/work/home" || model->rowCount() != 2)
            return;
          const QString wanted = stage == 2 ? "file:///work/home/result.hicsquery"
                                            : "file:///work/home/renamed.hicsquery";
          const int row = at(0) == wanted ? 0 : 1;
          if (at(row) != wanted)
            return;
          QTest::keyClick(w, row ? Qt::Key_End : Qt::Key_Home);
          if (view->property("currentIndex").toInt() != row ||
              view->property("selectionCount").toInt() != 1)
            qFatal("Portable query not selected");
          if (stage == 2) {
            timer->stop();
            QTest::keyClick(w, Qt::Key_F2);
            if (!QTest::qWaitFor([&] {
                  return w->activeFocusItem() &&
                         w->activeFocusItem()->objectName() == "newFolderName";
                }, 3000))
              qFatal("Missing portable query editor");
            QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
            for (char c : QByteArray("renamed.hicsquery"))
              QTest::keyClick(w, c);
            QTest::keyClick(w, Qt::Key_Return);
            timer->start();
          } else {
            QTest::keyClick(w, Qt::Key_Delete);
          }
        } else {
          if (path != "/work/home" || model->rowCount() != 1 ||
              at(0) != "file:///work/home/child")
            return;
          timer->stop();
          fprintf(stderr, "PASS portable query Enter target URI and Alt+Left focus F2 Delete\n");
          qApp->quit();
          return;
        }
        fprintf(stderr, "portable stage %d location %s\n", ++stage, qPrintable(path));
        return;
      }
      if (!stage) {
        if (!view->hasActiveFocus() || path != "/work/home")
          return;
        QTest::keyClick(w, Qt::Key_F, Qt::ControlModifier | Qt::ShiftModifier);
      } else if (stage == 1) {
        if (!query->hasActiveFocus())
          return;
        for (char c : QByteArray("needle"))
          QTest::keyClick(w, c);
        QTest::keyClick(w, Qt::Key_Return);
      } else if (stage == 2) {
        if (search->property("busy").toBool() ||
            results->property("count").toInt() != 1)
          return;
        if (mode == "saved") {
          timer->stop();
          saveAndOpen(w, model);
          return;
        }
        auto report =
            QJsonDocument::fromJson(search->property("snapshot").toByteArray())
                .object();
        if (report.value("indexed") != QJsonValue(mode == "indexed") ||
            fallback->isVisible() != (mode == "fallback"))
          qFatal("Wrong search mode or warning");
        if (!results->hasActiveFocus()) {
          if (++tabs > 20)
            qFatal("Cannot reach search results by Tab");
          QTest::keyClick(w, Qt::Key_Tab);
          return;
        }
        QTest::keyClick(w, Qt::Key_Up);
        if (!query->hasActiveFocus())
          qFatal("Up did not return to query");
        QTest::keyClick(w, Qt::Key_Down, Qt::ShiftModifier);
        if (!query->hasActiveFocus())
          qFatal("Shift+Down left query");
        QTest::keyClick(w, Qt::Key_Down);
        if (!query->hasActiveFocus())
          qFatal("Down left the query editor");
        for (int step = 0; step < 20 && !results->hasActiveFocus(); ++step)
          QTest::keyClick(w, Qt::Key_Tab);
        if (!results->hasActiveFocus() ||
            results->property("currentIndex").toInt() != 0)
          qFatal("Tab did not return to first result");
        QTest::keyClick(w, Qt::Key_Return);
      } else if (stage == 3) {
        if (path != "/work/home/child" || !view->hasActiveFocus() ||
            view->property("currentIndex").toInt() != 1)
          return;
        QTest::keyClick(w, Qt::Key_Return);
      } else {
        if (path != "/work/home/child/needle" || !view->hasActiveFocus())
          return;
        timer->stop();
        fprintf(stderr, "PASS %s search opened %s after %d Tabs\n",
                mode.constData(), qPrintable(path), tabs);
        qApp->quit();
        return;
      }
      fprintf(stderr, "stage %d location %s\n", ++stage, qPrintable(path));
      return;
    }
  });
  timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(probe)
