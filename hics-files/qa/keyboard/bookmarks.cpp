// REQ-KBD-131 §8.2.2. Drive only the visible Places list and bookmark editor.
#include <QGuiApplication>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QSignalSpy>
#include <QTimer>
#include <cstdio>
#include <cstdlib>

static void exercise(QQuickWindow *w, QQuickItem *view, QObject *places) {
  const bool reopen = qEnvironmentVariable("CASE") == "reopen";
  auto key = [&](Qt::Key code, Qt::KeyboardModifiers mods = Qt::NoModifier) {
    QTest::keyClick(w, code, mods);
  };
  auto list = [&]() -> QQuickItem * {
    for (auto *item = w->activeFocusItem(); item; item = item->parentItem())
      if (item->objectName() == "placesList") return item;
    return nullptr;
  };
  auto current = [&]() -> QQuickItem * {
    auto *items = list();
    auto *row = items ? items->property("currentItem").value<QQuickItem *>() : nullptr;
    if (row)
      for (auto *child : row->childItems())
        if (child->objectName().startsWith("place-") || child->objectName() == "recentButton")
          return child;
    return nullptr;
  };
  auto wait = [&](auto condition, const char *stage) {
    if (QTest::qWaitFor(condition, 5000)) return;
    fprintf(stderr, "FAIL bookmarks %s phase=%s focus=%s row=%s busy=%d mask=%d error=%s\n",
            stage, reopen ? "reopen" : "edit",
            w->activeFocusItem() ? qPrintable(w->activeFocusItem()->objectName()) : "-",
            current() ? qPrintable(current()->objectName()) : "-",
            int(places->property("busy").toBool()), places->property("collapsed").toInt(),
            qPrintable(places->property("error").toString()));
    fflush(stderr);
    std::exit(1);
  };
  auto stable = [&] {
    return w->isActive() && places->property("ready").toBool() &&
           !places->property("busy").toBool() && !places->property("sectionError").toBool() &&
           places->property("error").toString().isEmpty();
  };
  auto selected = [&](const char *id) {
    auto *item = current();
    return stable() && item && item->isVisible() && item->objectName() == id;
  };
  auto count = [&] { return list() ? list()->property("count").toInt() : -1; };
  auto index = [&] { return list() ? list()->property("currentIndex").toInt() : -1; };
  auto heading = [&] {
    key(Qt::Key_Home);
    wait([&] { return index() == 0; }, "first row");
    const int limit = count();
    for (int i = 1; i < limit && !selected("place-section/bookmarks"); ++i) {
      key(Qt::Key_Down);
      wait([&] { return index() == i && current(); }, "advance to bookmarks");
    }
    wait([&] { return selected("place-section/bookmarks"); }, "bookmarks heading");
  };
  auto down = [&](const char *id) {
    key(Qt::Key_Down);
    wait([&] { return selected(id); }, id);
  };
  auto second = [&](const char *label) {
    return selected("place-second") && current()->property("text").toString() == label;
  };
  wait([&] { return stable() && view->hasActiveFocus() &&
                    places->property("collapsed").toInt() == (reopen ? 2 : 0); }, "initial mask");
  key(Qt::Key_F6);
  wait([&] { return list() && count() > 0; }, "F6 places");
  heading();
  const int initial = count();
  if (!reopen) {
    down("place-child");
    down("place-second");
    for (bool save : {false, true}) {
      key(Qt::Key_F2);
      wait([&] {
        auto *name = w->activeFocusItem();
        return name && name->objectName() == "bookmarkName" &&
               name->property("selectedText").toString() == "second";
      }, "rename selects old label");
      for (char c : QByteArray(save ? "renamed" : "discard")) QTest::keyClick(w, c);
      wait([&] { return w->activeFocusItem() && w->activeFocusItem()->property("text").toString()
                            == (save ? "renamed" : "discard"); }, "typed label");
      key(save ? Qt::Key_Return : Qt::Key_Escape);
      const char *label = save ? "renamed" : "second";
      wait([&] { return second(label); }, "rename and focus");
      // A file watcher may refresh the list after the mutation. Check the
      // displayed row again before dispatching the next shortcut.
      QSignalSpy frame(w, &QQuickWindow::frameSwapped);
      w->update();
      wait([&] { return !frame.isEmpty() && second(label); }, "rendered bookmark and focus");
    }
    const int old = index();
    key(Qt::Key_Up, Qt::AltModifier);
    wait([&] { return second("renamed") && index() == old - 1; }, "move up with focus");
    down("place-child");
    key(Qt::Key_Left);
    wait([&] { return selected("place-section/bookmarks"); }, "parent section");
    key(Qt::Key_Left);
    wait([&] { return selected("place-section/bookmarks") && count() == initial - 2 &&
                      places->property("collapsed").toInt() == 2; }, "collapse");
    fprintf(stderr, "PASS bookmarks cancel rename reorder collapse\n");
  } else {
    key(Qt::Key_Right);
    wait([&] { return selected("place-section/bookmarks") && count() == initial + 2 &&
                      places->property("collapsed").toInt() == 0; }, "expand");
    down("place-second");
    wait([&] { return second("renamed"); }, "restored label and order");
    down("place-child");
    key(Qt::Key_Delete);
    wait([&] { return stable() && count() == initial + 1 && current(); }, "delete and retain focus");
    heading();
    down("place-second");
    key(Qt::Key_Return);
    wait([&] {
      auto *folder = view->property("activeDirectoryModel").value<QObject *>();
      const auto location = view->property("activeLocation").toString();
      QString row;
      return folder && !folder->property("busy").toBool() && !folder->property("refreshing").toBool()
             && folder->property("error").toString().isEmpty() && folder->property("count").toInt() == 1
             && folder->property("listingFailure").toString().isEmpty()
             && !view->property("switching").toBool()
             && (location == "/work/home/second" || location == "file:///work/home/second")
             && QMetaObject::invokeMethod(folder, "rowUri", Q_RETURN_ARG(QString, row), Q_ARG(int, 0))
             && row == "file:///work/home/second/other.txt";
    }, "open saved target and verify child URI");
    if (list()) key(Qt::Key_Escape);
    wait([&] { return w->isActive() && view->hasActiveFocus(); }, "return to files");
    fprintf(stderr, "PASS bookmarks restore expand delete navigate focus\n");
  }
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
      exercise(w, view, places);
      return;
    }
  });
  timer->start(50);
}
Q_COREAPP_STARTUP_FUNCTION(setup)
