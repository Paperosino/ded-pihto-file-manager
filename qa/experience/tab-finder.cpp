#include <QDir>
#include <QFile>
#include <QGuiApplication>
#include <QQmlEngine>
#include <QQmlExpression>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTest>
#include <QTimer>
#include <cerrno>
#include <sys/inotify.h>
#include <unistd.h>

static QQuickItem *find(QQuickItem *root, const QString &name) {
  if (!root || !root->isVisible())
    return nullptr;
  if (root->objectName() == name)
    return root;
  for (auto *child : root->childItems())
    if (auto *item = find(child, name))
      return item;
  return nullptr;
}
static void exercise(QQuickWindow *w) {
  const bool child = qEnvironmentVariableIsSet("TEST_FINDER_PEER");
  const auto prefix = child ? QString("/work/child") : QString("/work/parent");
  auto *left = w->findChild<QObject *>("folderModel");
  auto *view = w->findChild<QQuickItem *>("folderView");
  auto eval = [&](QString code) {
    QQmlExpression expr(qmlContext(view), view, code);
    auto result = expr.evaluate();
    if (expr.hasError())
      qFatal("%s", qPrintable(expr.error().toString()));
    return result;
  };
  auto wait = [&](auto fn, const char *label) {
    if (!QTest::qWaitFor(fn, 15000)) {
      w->grabWindow().save(prefix + "-fail.png");
      QFile err(prefix + "-fail.txt");
      if (err.open(QFile::WriteOnly))
        err.write(QByteArray(label) + " " +
                  eval("JSON.stringify([window.tabLocations,window.activeTab,"
                       "window.secondaryActive,view.mode,view.zoomLevel,"
                       "secondaryLoader.item?.fileView.mode,secondaryLoader."
                       "item?.fileView.zoomLevel,window.anyModalOpen])")
                      .toString()
                      .toUtf8());
      fprintf(stderr, "FAIL %s %s\n", qPrintable(prefix), label);
      std::exit(1);
    }
  };
  auto ready = [&](QObject *folder, QString path) {
    return folder && folder->property("location") == path &&
           !folder->property("busy").toBool() &&
           !folder->property("refreshing").toBool() &&
           folder->property("error").toString().isEmpty();
  };
  auto right = [&] { return w->findChild<QObject *>("folderModelSecondary"); };
  auto hit = [&](const char *name) {
    auto item = [&] { return find(w->contentItem(), name); };
    wait([&] { return item() && item()->isVisible() && item()->isEnabled(); },
         name);
    QSignalSpy frame(w, &QQuickWindow::frameSwapped);
    w->update();
    wait([&] { return !frame.isEmpty(); }, "layout");
    auto *button = item();
    QTest::mouseClick(
        w, Qt::LeftButton, Qt::NoModifier,
        button->mapToScene(button->boundingRect().center()).toPoint());
  };
  auto go = [&](QString path, QObject *folder) {
    QTest::keyClick(w, Qt::Key_L, Qt::ControlModifier);
    auto *field = w->findChild<QQuickItem *>("addressField");
    wait([&] { return field && field->hasActiveFocus(); }, "address");
    field->setProperty("text", path);
    QTest::keyClick(w, Qt::Key_Return);
    wait([&] { return ready(folder, path); }, "change directory");
  };
  auto mark = [](const char *name) {
    QFile f(name);
    if (!f.open(QFile::WriteOnly | QFile::NewOnly))
      std::exit(2);
  };
  wait([&] { return ready(left, "/work/home") && view->hasActiveFocus(); }, "home");
  if (child) {
    go("/work/remote/common", left);
    // At default width this command lives in the overflow menu.
    w->resize(2560, w->height());
    hit("splitPanelButton");
    wait([&] { return right() && w->property("secondaryActive").toBool() &&
                     !right()->property("busy").toBool(); }, "split");
    go("/work/right", right());
    eval("window.focusPrimary()");
    wait([&] { return !w->property("secondaryActive").toBool(); }, "primary");
    mark("/work/ready");
    wait([&] { return w->property("secondaryActive").toBool() &&
                     ready(right(), "/work/right"); }, "peer activated");
    mark("/work/selected");
    wait([&] { return QFile::exists("/work/stop"); }, "close request");
  } else {
    wait([&] { return QFile::exists("/work/ready"); }, "peer ready");
    eval("window.openNewTab('file:///work/local/common')");
    wait([&] { return ready(left, "/work/local/common"); }, "local tab");
    auto open = [&] {
      eval("registry.dispatch('findWindowTab')");
      wait([&] { return eval("tabFinder.opened && tabFinder.results.length === 4").toBool(); },
           "both windows");
      return find(w->contentItem(), "tabFinderQuery");
    };
    auto *field = open();
    if (!field || !field->hasActiveFocus())
      std::exit(3);
    auto count = [&] { return find(w->contentItem(), "tabFinderMatches")->property("count").toInt(); };
    for (char c : QByteArray("OMMo")) QTest::keyClick(w, c);
    wait([&] { return count() == 2; }, "case insensitive matches");
    QSignalSpy frame(w, &QQuickWindow::frameSwapped);
    w->update();
    wait([&] { return !frame.isEmpty(); }, "render");
    if (!w->grabWindow().save("/work/matches.png"))
      std::exit(4);
    field->setProperty("text", "/right");
    wait([&] { return count() == 1; }, "unique remote pane");
    QTest::keyClick(w, Qt::Key_Return);
    wait([&] { return !w->property("anyModalOpen").toBool() &&
                     QFile::exists("/work/selected"); }, "remote switch");
    field = open();
    mark("/work/stop");
    wait([&] { return count() == 2 && eval("tabFinder.results.every(row => !row.owner)").toBool(); },
         "peer removed");
    field->setProperty("text", "/home");
    wait([&] { return count() == 1; }, "local match");
    QTest::keyClick(w, Qt::Key_Return);
    wait([&] { return ready(left, "/work/home") && w->property("activeTab") == 0; }, "local switch");
    go("/work/local", left);
    eval("registry.dispatch('findWindowTab')");
    wait([&] { return eval("tabFinder.opened && tabFinder.recent.length>0").toBool(); },
         "local history");
    field = find(w->contentItem(), "tabFinderQuery");
    if (!field || !field->hasActiveFocus())
      std::exit(5);
    field->setProperty("text", "/work/home");
    wait([&] { return count() == 1; }, "unique recent location");
    QTest::keyClick(w, Qt::Key_Return);
    wait([&] { return ready(left, "/work/home") && w->property("activeTab") == 0 &&
                     !w->property("anyModalOpen").toBool(); }, "history in same tab");
    fprintf(stderr, "PASS finder local history\n");
    fprintf(stderr, "PASS finder homonyms remote secondary closed local\n");
  }
  qApp->quit();
}
static void start() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      if (!w || !w->isVisible() || !w->findChild<QObject *>("folderModel"))
        continue;
      timer->stop();
      exercise(w);
      return;
    }
  });
  timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(start)
