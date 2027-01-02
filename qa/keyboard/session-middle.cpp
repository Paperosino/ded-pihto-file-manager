// REQ-KBD-131. Restore a nonterminal tab twice without supplying a launch URI.
#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QJSValue>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <QUrl>
#include <cstdio>

static void run(QQuickWindow *w, QAbstractItemModel *model) {
  auto *view = w->findChild<QQuickItem *>("folderView");
  auto *field = w->findChild<QQuickItem *>("addressField");
  const int role = model->roleNames().key("entryUri", -1);
  const auto phase = qgetenv("SESSION_STEP");
  if (!view || !field || role < 0 ||
      (phase != "create" && phase != "enter" && phase != "cycle"))
    qFatal("Invalid session-middle fixture");
  auto key = [w](Qt::Key k, Qt::KeyboardModifiers m = Qt::NoModifier) {
    QTest::keyClick(w, k, m);
  };
  const QString home = "/work/home", one = home + "/one", two = home + "/two";
  const QString nested = one + "/child folder";
  QStringList paths{home};
  auto check = [&](int active) {
    const auto path = paths.at(active);
    QStringList expected;
    if (path == home)
      expected = {one, two};
    else if (path == one)
      expected = {nested};
    else
      expected = {path + (path == two ? "/neighbor" : "/payload")};
    auto ready = [&] {
      auto tabs = w->property("tabLocations")
                      .value<QJSValue>()
                      .toVariant()
                      .toStringList();
      for (auto &tab : tabs)
        if (!tab.startsWith('/'))
          tab = QUrl(tab).toLocalFile();
      if (!w->property("tabSessionReady").toBool() || tabs != paths ||
          w->property("activeTab").toInt() != active ||
          !view->hasActiveFocus() ||
          view->property("activeLocation").toString() != path ||
          model->property("busy").toBool() ||
          model->property("refreshing").toBool() ||
          !model->property("error").toString().isEmpty() ||
          model->rowCount() != expected.size())
        return false;
      QStringList entries;
      for (int i = 0; i < model->rowCount(); ++i)
        entries << QUrl(model->index(i, 0).data(role).toString()).toLocalFile();
      entries.sort();
      return entries == expected;
    };
    if (!QTest::qWaitFor(ready, 5000)) {
      qCritical() << phase << paths << active << w->property("activeTab")
                  << view->property("activeLocation") << model->rowCount()
                  << w->activeFocusItem();
      qFatal("session-middle state mismatch");
    }
  };
  if (phase == "create") {
    check(0);
    for (const auto &path : {one, two}) {
      paths.append(paths.last());
      key(Qt::Key_T, Qt::ControlModifier);
      check(paths.size() - 1);
      key(Qt::Key_L, Qt::ControlModifier);
      if (!QTest::qWaitFor([&] { return field->hasActiveFocus(); }, 5000))
        qFatal("No address focus");
      key(Qt::Key_A, Qt::ControlModifier);
      for (char c : path.toLatin1())
        QTest::keyClick(w, c);
      key(Qt::Key_Return);
      paths.last() = path;
      check(paths.size() - 1);
    }
    key(Qt::Key_Tab, Qt::ControlModifier | Qt::ShiftModifier);
    check(1);
  } else {
    paths = {home, phase == "enter" ? one : nested, two};
    check(1); // Before sending any input to the restored process.
    if (phase == "enter") {
      key(Qt::Key_Home);
      key(Qt::Key_Return);
      paths[1] = nested;
      check(1);
    } else {
      for (int i : {2, 0, 1}) {
        key(Qt::Key_Tab, Qt::ControlModifier);
        check(i);
      }
    }
  }
  std::printf("READY session-middle %s\n", phase.constData());
  std::fflush(stdout);
  qApp->quit();
}

static void start() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      if (!w || !w->isExposed())
        continue;
      auto *model = w->findChild<QAbstractItemModel *>("folderModel");
      if (model && model->rowCount() && !model->property("busy").toBool()) {
        timer->stop();
        run(w, model);
        return;
      }
    }
  });
  timer->start(50);
}
Q_COREAPP_STARTUP_FUNCTION(start)
