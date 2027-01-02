// REQ-KBD-001/131. Observe the packaged application without replacing its QML.
#include <QGuiApplication>
#include <QJSValue>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTest>
#include <QTimer>
#include <QUrl>

static QString uri(const QString &path) {
  return path.startsWith('/') ? QUrl::fromLocalFile(path).toString(QUrl::FullyEncoded) : path;
}

// Repeater delegates belong to the visual menu tree, which can differ from
// QObject ownership when Qt reparents a popup to the window overlay.
static QQuickItem *entryNamed(QQuickItem *item, const QString &name) {
  if (!item || !item->isVisible()) return nullptr;
  if (item->objectName() == name) return item;
  for (auto *child : item->childItems())
    if (auto *match = entryNamed(child, name)) return match;
  return nullptr;
}

static void probe(QQuickWindow *window, QQuickItem *view) {
  const bool columns = qEnvironmentVariableIsSet("HICS_TEST_COLUMNS");
  const QString home = "file:///work/home";
  const QStringList visits{home, home + "/a", home + "/a/b"};
  auto *model = window->findChild<QObject *>("folderModel");
  auto *menu = window->findChild<QObject *>("historyMenu");
  if (!model || !menu || !window->property("vimMode").isValid() ||
      window->property("vimMode").toBool())
    qFatal("Expected history controls and the default non-Vim profile");
  auto key = [&](Qt::Key code, Qt::KeyboardModifiers mods = Qt::NoModifier) {
    QTest::keyClick(window, code, mods);
  };
  auto wait = [&](auto condition, const char *step) {
#ifdef HICS_VISIT_TEST
    fprintf(stderr,"stage %s\n",step);
#endif
    if (!QTest::qWaitFor(condition, 5000))
      qFatal("Failed %s (columns=%d location=%s focus=%s)", step, columns,
             qPrintable(view->property("activeLocation").toString()),
             window->activeFocusItem() ? qPrintable(window->activeFocusItem()->objectName()) : "-");
  };
  auto at = [&](int index) {
    wait([&] {
      auto *active = view->property("activeDirectoryModel").value<QObject *>();
      QString row;
      const auto expected = index == 2 ? visits[2] + "/leaf" : visits[index + 1];
      return active && window->isActive() && view->hasActiveFocus() &&
             !view->property("switching").toBool() &&
             !active->property("busy").toBool() && !active->property("refreshing").toBool() &&
             active->property("error").toString().isEmpty() &&
             active->property("listingFailure").toString().isEmpty() &&
             active->property("count").toInt() == 1 &&
             uri(active->property("location").toString()) == visits[index] &&
             uri(view->property("activeLocation").toString()) == visits[index] &&
             QMetaObject::invokeMethod(active, "rowUri", Q_RETURN_ARG(QString, row), Q_ARG(int, 0)) &&
             row == expected;
    }, "active folder and returned focus");
  };
  auto snapshot = [&](int cursor) {
    QStringList items;
    int position = -1;
    if (columns) {
      auto list = view->property("columnsHistory").value<QJSValue>();
      if (!view->property("columnsActive").toBool() || !list.isArray() ||
          list.property("length").toInt() != visits.size())
        qFatal("Missing independent Columns history");
      for (int i = 0; i < visits.size(); ++i)
        items.append(uri(list.property(i).toString()));
      position = view->property("columnsHistoryIndex").toInt();
    } else {
      QString json;
      if (!QMetaObject::invokeMethod(model, "historyJson", Q_RETURN_ARG(QString, json)))
        qFatal("Missing historyJson");
      const auto obj = QJsonDocument::fromJson(json.toUtf8()).object();
      position = obj.value("at").toInt(-1);
      for (const auto &item : obj.value("items").toArray())
        items.append(item.toString());
    }
    if (items != visits || position != cursor ||
        view->property("canNavigateBack").toBool() != (cursor > 0) ||
        view->property("canNavigateForward").toBool() != (cursor < 2))
      qFatal("Wrong history branch or cursor %d, expected %d", position, cursor);
  };
#ifdef HICS_VISIT_TEST
  // The list restores its current location, Columns restores its base.
  at(qEnvironmentVariableIsSet("CHECK_RESTART") && !columns ? 2 : 0);
#else
  at(0);
#endif
  if (columns) {
    key(Qt::Key_3, Qt::ControlModifier);
    wait([&] { return view->property("columnsActive").toBool() &&
                      view->findChild<QQuickItem *>("columnsView"); }, "enter Columns");
    at(0);
  }
#ifdef HICS_VISIT_TEST
#include "../experience/visit-open.inc"
#endif
  for (int i = 1; i <= 2; ++i) {
    key(Qt::Key_Home);
    if (columns) {
      auto *pane = view->findChild<QQuickItem *>("columnsView");
      wait([&] { return pane && pane->property("currentUri").toString() == visits[i]; },
           "Columns cursor before descent");
    }
    key(columns ? Qt::Key_Right : Qt::Key_Return);
    at(i);
  }
  snapshot(2);
#ifdef HICS_VISIT_TEST
#include "../experience/visit-search.inc"
#endif
  if (!columns) {
    for (int index : {-1, 3, 0, 2}) {
      bool result = false;
      if (!QMetaObject::invokeMethod(model, "goHistory", Q_RETURN_ARG(bool, result),
                                     Q_ARG(int, index)) || result != (index == 0 || index == 2))
        qFatal("Wrong goHistory result for %d", index);
      const int cursor = index == 0 ? 0 : 2;
      at(cursor);
      snapshot(cursor);
    }
  }
  auto open = [&](int cursor) {
    key(Qt::Key_Down, Qt::AltModifier);
    wait([&] { return menu->property("opened").toBool() &&
                      menu->property("count").toInt() == visits.size(); }, "Alt+Down");
    for (int i = 0; i < visits.size(); ++i) {
      auto *entry = entryNamed(menu->property("contentItem").value<QQuickItem *>(),
                               QString("historyEntry-%1").arg(i));
      if (!entry || !entry->isVisible() || !entry->isEnabled() ||
          entry->property("checked").toBool() != (i == cursor) ||
          uri(entry->property("modelData").toString()) != visits[i] ||
          entry->property("text").toString().isEmpty())
        qFatal("Wrong history menu entry %d", i);
    }
  };
  auto close = [&](Qt::Key action, int cursor) {
    key(action);
    wait([&] { return !menu->property("visible").toBool(); }, "close history");
    at(cursor);
    snapshot(cursor);
  };
  open(2);
  key(Qt::Key_Home);
  close(Qt::Key_Escape, 2);
  open(2);
  key(Qt::Key_Home);
  close(Qt::Key_Return, 0);
  key(Qt::Key_Right, Qt::AltModifier);
  at(1);
  snapshot(1);
  open(1);
  key(Qt::Key_End);
  close(Qt::Key_Return, 2);
  key(Qt::Key_Left, Qt::AltModifier);
  at(1);
  snapshot(1);
  fprintf(stderr, "PASS history %s cancel seek forward back focus\n",
          columns ? "columns" : "default");

  if (!columns) {
    QObject *app = nullptr;
    QObject *go = nullptr;
    auto *help = window->findChild<QObject *>("elementHelpDialog");
    auto *address = window->findChild<QQuickItem *>("addressField");
    if (!window->findChild<QQuickItem *>("applicationMenuButton") || !help || !address)
      qFatal("Application menu, help or address missing");
    auto openApp = [&](bool alternate) {
      if (alternate) key(Qt::Key_F10);
      else key(Qt::Key_M, Qt::ControlModifier);
      auto *current = window->findChild<QObject *>("applicationMenu");
      auto *submenu = window->findChild<QObject *>("applicationGoMenu");
      if (!current || !submenu || (app && app != current) || (go && go != submenu))
        qFatal("Missing or recreated application menu");
      app = current;
      go = submenu;
      wait([&] { return app->property("opened").toBool() &&
                        app->property("count").toInt() == 6; }, "application menu");
      key(Qt::Key_Home);
      wait([&] { return app->property("currentIndex").toInt() == 0; }, "first command");
    };
    auto dismissed = [&] {
      return !app->property("visible").toBool() && !go->property("visible").toBool() &&
             !app->property("chainOpen").toBool();
    };
    for (bool alternate : {false, true}) {
      openApp(alternate);
      key(Qt::Key_Down);
      wait([&] { return app->property("currentIndex").toInt() == 1; }, "menu navigation");
      key(Qt::Key_Escape);
      wait(dismissed, "dismiss application menu");
      at(1);
      snapshot(1);
    }
    // Start in the middle. Forward must reach the leaf directory, then Back
    // must retain the forward branch, unlike opening the parent as a new visit.
    for (bool back : {false, true}) {
      openApp(back);
      for (int i = 1; i <= 4; ++i) {
        key(Qt::Key_Down);
        wait([&] { return app->property("currentIndex").toInt() == i; }, "select Go");
      }
      key(Qt::Key_Right);
      wait([&] { return go->property("opened").toBool(); }, "open Go submenu");
      key(Qt::Key_Home);
      if (!back) key(Qt::Key_Down);
      const QString action = back ? "back" : "forward";
      wait([&] {
        auto *item = window->activeFocusItem();
        return item && item->isEnabled() && item->isVisible() &&
               item->property("actionId").toString() == action &&
               go->property("currentIndex").toInt() == (back ? 0 : 1);
      }, "focused Go command");
      snapshot(back ? 2 : 1);
      QSignalSpy triggered(window->activeFocusItem(), SIGNAL(triggered()));
      if (!triggered.isValid()) qFatal("Go command has no triggered signal");
      key(Qt::Key_Return);
      wait(dismissed, "close menu chain after activation");
      const int destination = back ? 1 : 2;
      at(destination);
      snapshot(destination);
      if (triggered.size() != 1)
        qFatal("Expected one activation of %s", qPrintable(action));
    }
    fprintf(stderr, "PASS application menu Ctrl+M F10 cancel Go forward back focus\n");
    key(Qt::Key_L, Qt::ControlModifier);
    wait([&] { return address->hasActiveFocus(); }, "address focus");
    key(Qt::Key_F1, Qt::ControlModifier);
    wait([&] {
      auto *label = window->findChild<QQuickItem *>("elementHelpName");
      return help->property("opened").toBool() && label && label->isVisible() &&
             label->property("text").toString() ==
                 QCoreApplication::translate("HicsFileManager", "Folder path");
    }, "help describes focused address");
    key(Qt::Key_Escape);
    wait([&] { return !help->property("visible").toBool() && address->hasActiveFocus(); },
         "restore address focus");
    key(Qt::Key_Escape);
    at(1);
    fprintf(stderr, "PASS element help Ctrl+F1 address name focus\n");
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
      if (view && w->isVisible() && view->hasActiveFocus()) {
        timer->stop();
        probe(w, view);
        return;
      }
    }
  });
  timer->start(50);
}
Q_COREAPP_STARTUP_FUNCTION(setup)
