// REQ-KBD-131, REQ-NAV-102. Only key events change application state.
#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QJSValue>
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
                    << menu->property("currentIndex");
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
  const QString a = "/work/home", b = a + "/a", c = b + "/b", d = c + "/c";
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
  action(0);
  tabs({a, b, c, d, d}, 4);
  action(3);
  tabs({a, b, c, d, d}, 3);
  action(3);
  tabs({a, b, d, c, d}, 2);
  action(1);
  tabs({d, c, d}, 0);
  action(2);
  tabs({d}, 0);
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
