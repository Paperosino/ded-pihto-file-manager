// REQ-KBD-131, REQ-NAV-102. Only key events change application state.
#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QJSValue>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QSet>
#include <QUrl>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>

static void run(QQuickWindow *w, QAbstractItemModel *model) {
  auto *query = w->findChild<QQuickItem *>("commandQuery");
  auto *palette = w->findChild<QObject *>("commandPalette");
  auto *menu = w->findChild<QObject *>("locationTabMenu");
  auto *view = w->findChild<QQuickItem *>("folderView");
  if (!query || !palette || !menu || !view)
    qFatal("Missing keyboard controls");
  auto key = [w](Qt::Key k, Qt::KeyboardModifiers m = Qt::NoModifier) {
    QTest::keyClick(w, k, m);
  };
  auto expect = [&](auto condition, const char *label) {
    if (!QTest::qWaitFor(condition, 3000)) {
      QString info;
      QDebug(&info) << label << w->property("tabLocations")
                    << w->property("tabLocations").value<QJSValue>().toVariant()
                    << w->property("activeTab") << model->property("location")
                    << w->activeFocusItem() << palette->property("selectedCode")
                    << menu->property("currentIndex") << w->property("jumpLists").value<QJSValue>().toVariant();
      if (auto *search = w->findChild<QObject *>("indexedSearch"))
        QDebug(&info) << search->property("busy") << search->property("snapshot").toByteArray().left(1024);
      fprintf(stderr, "FAIL %s\n", qPrintable(info));
      std::exit(1);
    }
  };
  auto tabs = [&](QStringList paths, int index) {
    QStringList locations = paths;
    for (auto &path : locations)
      if (path != "/work/home")
        path = QUrl::fromLocalFile(path).toString();
    expect(
        [&] {
          return w->property("tabLocations")
                         .value<QJSValue>()
                         .toVariant()
                         .toStringList() == locations &&
                 w->property("activeTab").toInt() == index &&
                 model->property("location").toString() == paths.at(index) &&
                 !model->property("busy").toBool() &&
                 !model->property("refreshing").toBool();
        },
        "tab order and current location");
    fprintf(stderr, "tabs %s %d\n", qPrintable(paths.join(",")), index);
  };
  auto action = [&](int row) {
    key(Qt::Key_P, Qt::ControlModifier | Qt::ShiftModifier);
    expect([&] { return query->hasActiveFocus(); }, "palette");
    for (char c : QByteArray("tab actions"))
      QTest::keyClick(w, c);
    expect(
        [&] {
          return palette->property("selectedCode").toString() == "tabMenu";
        },
        "tab actions");
    key(Qt::Key_Return);
    expect(
        [&] {
          return menu->property("opened").toBool() &&
                 menu->property("row") == w->property("activeTab");
        },
        "current tab menu");
    for (int i = 0; i < 6 && menu->property("currentIndex").toInt() != row; ++i)
      key(Qt::Key_Down);
    expect([&] { return menu->property("currentIndex").toInt() == row; },
           "menu selection");
    key(Qt::Key_Return);
    expect([&] { return !menu->property("visible").toBool(); },
           "menu dismissed");
  };
  auto keys = [&] {
    const auto logs = w->property("jumpLists").value<QJSValue>();
    QList<int> ids;
    for (int i = 0; i < logs.property("length").toInt(); ++i)
      ids.append(logs.property(i).property("key").toInt());
    return ids;
  };
  auto verifyKeys = [&](const QList<int> &expected) {
    expect([&] {
      return keys() == expected && view->hasActiveFocus() &&
             QSet<int>(expected.begin(), expected.end()).size() == expected.size() &&
             !expected.contains(0);
    }, "stable distinct tab identities and focus");
    qDebug() << "tab keys" << keys() << "active" << w->property("activeTab").toInt();
  };
  const QString a = "/work/home", b = a + "/a", c = b + "/scope", d = c + "/c";
  QStringList paths{a};
  tabs(paths, 0);
  for (const auto &child : {b, c, d}) {
    expect(
        [&] {
          return view->hasActiveFocus() && model->rowCount() == 1 &&
                 view->property("currentIndex").toInt() == 0;
        },
        "selected folder");
    key(Qt::Key_A, Qt::ControlModifier);
    expect([&] { return view->property("selectionCount").toInt() == 1; },
           "selection");
    key(Qt::Key_Enter, Qt::ControlModifier);
    paths << child;
    tabs(paths, paths.size() - 1);
  }
  const auto original = keys();
  expect([&] { return original.size() == 4; }, "four tab identities");
  action(0);
  tabs({a, b, c, d, d}, 4);
  const int copy = keys().value(4);
  auto order = original;
  order.append(copy);
  verifyKeys(order);
  action(3);
  tabs({a, b, c, d, d}, 3);
  order.move(4, 3);
  verifyKeys(order);
  action(3);
  tabs({a, b, d, c, d}, 2);
  order.move(3, 2);
  verifyKeys(order);
  action(4);
  tabs({a, b, c, d, d}, 3);
  order.move(2, 3);
  verifyKeys(order);
  action(3);
  tabs({a, b, d, c, d}, 2);
  order.move(3, 2);
  verifyKeys(order);
  action(1);
  tabs({d, c, d}, 0);
  order = order.mid(2);
  verifyKeys(order);
  key(Qt::Key_Tab, Qt::ControlModifier | Qt::ShiftModifier);
  tabs({d, c, d}, 2);
  verifyKeys(order);
  key(Qt::Key_Tab, Qt::ControlModifier);
  tabs({d, c, d}, 0);
  verifyKeys(order);
  fprintf(stderr, "PASS tabs move right and wrap between distinct same-URI tabs\n");

  // Both scopes contain a directory named scope. Only Home contains both URIs.
  auto *dialog = w->findChild<QObject *>("searchDialog");
  auto *search = w->findChild<QObject *>("indexedSearch");
  auto *field = w->findChild<QQuickItem *>("searchQuery");
  auto *results = w->findChild<QQuickItem *>("searchResults");
  auto *warning = w->findChild<QQuickItem *>("searchFallback");
  key(Qt::Key_F, Qt::ControlModifier | Qt::ShiftModifier);
  expect([&] {
    return dialog && search && results && warning && field &&
           dialog->property("opened").toBool() && field->hasActiveFocus();
  }, "open search in duplicate");
  for (char ch : QByteArray("scope")) QTest::keyClick(w, ch);
  key(Qt::Key_Return);
  auto activate = [&](const char *name, bool reverse) {
    auto *button = w->findChild<QQuickItem *>(name);
    expect([&] { return button && button->isVisible() && button->isEnabled(); }, name);
    for (int n = 0; n < 12 && !button->hasActiveFocus(); ++n)
      key(reverse ? Qt::Key_Backtab : Qt::Key_Tab, reverse ? Qt::ShiftModifier : Qt::NoModifier);
    expect([&] { return button->hasActiveFocus(); }, name);
    key(Qt::Key_Space);
    expect([&] { return button->property("checked").toBool(); }, name);
  };
  auto matches = [&](bool home, bool walk, const char *stage) {
    const auto uri = [](const QString &path) { return QUrl::fromLocalFile(path).toString(); };
    QStringList expected{uri(d + "/scope")};
    if (home) expected << uri(c);
    expected.sort();
    expect([&] {
      if (search->property("busy").toBool() || !dialog->property("opened").toBool() ||
          dialog->property("queryRoot").toString() != uri(home ? a : d) ||
          dialog->property("walk").toBool() != walk || field->property("text").toString() != "scope" ||
          results->property("count").toInt() != expected.size() || warning->isVisible() != walk ||
          (walk && warning->property("text").toString().isEmpty()))
        return false;
      const auto report = QJsonDocument::fromJson(search->property("snapshot").toByteArray()).object();
      if (report.value("indexed") != QJsonValue(!walk) || report.value("scanIncomplete").toBool() ||
          report.value("totalRows").toInt() != expected.size()) return false;
      QStringList actual;
      for (const auto &hit : report.value("rows").toArray()) {
        const auto row = hit.toObject();
        if (!row.value("directory").toBool()) return false;
        actual << row.value("uri").toString();
      }
      actual.sort();
      if (actual != expected) return false;
      fprintf(stderr, "search %s root=%s indexed=%d uris=%s\n", stage,
              qPrintable(dialog->property("queryRoot").toString()), int(!walk),
              qPrintable(actual.join(",")));
      return true;
    }, stage);
  };
  matches(false, false, "initial indexed subtree");
  activate("searchWalk", false);
  matches(false, true, "explicit scan in subtree");
  activate("searchHome", true);
  matches(true, true, "both same-name directories in Home");
  activate("searchSubtree", true);
  matches(false, true, "discard out-of-scope result");
  key(Qt::Key_Escape);
  expect([&] { return !dialog->property("visible").toBool(); }, "search closed");
  tabs({d, c, d}, 0);
  verifyKeys(order);
  fprintf(stderr, "PASS tabs search index to scan, subtree Home subtree, exact URIs and focus\n");
  action(2);
  tabs({d}, 0);
  verifyKeys({copy});

  // The fixture starts with Recent, then Locations and Home.
  key(Qt::Key_F6);
  auto *sidebar = w->findChild<QQuickItem *>("widePlacesSidebar");
  if (!sidebar)
    qFatal("Missing wide sidebar");
  auto *places = sidebar->findChild<QQuickItem *>("placesList");
  expect([&] { return places && places->hasActiveFocus(); }, "places focus");
  auto *placeMenu = sidebar->findChild<QObject *>("placeMenu");
  key(Qt::Key_Home);
  for (int n = 0; n < 3; ++n)
    key(Qt::Key_Down);
  key(Qt::Key_F10, Qt::ShiftModifier);
  expect([&] { return placeMenu && placeMenu->property("opened").toBool(); },
         "places context menu");
  key(Qt::Key_Escape);
  expect([&] { return !placeMenu->property("visible").toBool() &&
                      places->hasActiveFocus(); },
         "places focus restored");
  auto checkPlaceTab = [&] {
    key(Qt::Key_Return, Qt::ControlModifier);
    expect(
        [&] {
          const auto opened = w->property("tabLocations")
                                  .value<QJSValue>().toVariant().toStringList();
          return opened.size() == 2 && opened.first() == QUrl::fromLocalFile(d).toString() &&
                 w->property("activeTab").toInt() == 1 &&
                 !model->property("busy").toBool() && w->property("canReceiveTab").toBool() &&
                 model->property("location").toString() == a;
        },
        "Home in new tab with original tab preserved and drawer closed");
  };
  checkPlaceTab();
  key(Qt::Key_W, Qt::ControlModifier);
  tabs({d}, 0);
  w->resize(660, w->height());
  expect([&] { return w->property("narrowPlaces").toBool(); }, "compact layout");
  auto *drawer = w->findChild<QQuickItem *>("narrowPlacesSidebar");
  auto *narrowList = drawer ? drawer->findChild<QQuickItem *>("placesList") : nullptr;
  key(Qt::Key_F9);
  expect([&] { return narrowList && narrowList->hasActiveFocus(); }, "places drawer focus");
  key(Qt::Key_Home);
  for (int n = 0; n < 3; ++n)
    key(Qt::Key_Down);
  checkPlaceTab();
  fprintf(stderr, "Verified narrow Places Ctrl+Return at width %d\n", w->width());
  fprintf(stderr, "PASS tabs Ctrl+Enter, duplicate, move left twice, close "
                  "left of third of five, close right\n");
  qApp->quit();
}
static void start() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      if (!w || !w->isVisible())
        continue;
      auto *m = w->findChild<QAbstractItemModel *>("folderModel");
      if (!m || m->property("busy").toBool() || !m->rowCount())
        continue;
      timer->stop();
      run(w, m);
      return;
    }
  });
  timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(start)
