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
  const bool child = qEnvironmentVariableIsSet("HICS_FM_VIEW_STORE_FILE");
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
    if (!QTest::qWaitFor(fn, child ? 6000 : 12000)) {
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
  if (child) {
    wait(
        [&] {
          return ready(left, "/work/local") && ready(right(), "/work/right") &&
                 eval("window.activeTab===2 && window.secondaryActive && "
                      "view.mode==='icons' && view.zoomLevel===3 && "
                      "secondaryLoader.item.fileView.mode==='list' && "
                      "secondaryLoader.item.fileView.zoomLevel===1 && "
                      "!window.anyModalOpen")
                     .toBool();
        },
        "restored layout");
    if (!w->grabWindow().save(prefix + ".png"))
      std::exit(2);
    eval("view.forceActiveFocus()");
    QTest::keyClick(w, Qt::Key_1, Qt::AltModifier);
    wait(
        [&] {
          return ready(left, "/work/home") &&
                 !w->property("anyModalOpen").toBool();
        },
        "local tab");
    QTest::keyClick(w, Qt::Key_3, Qt::AltModifier);
    wait(
        [&] {
          return ready(left, "/work/local") &&
                 view->property("mode") == "icons" &&
                 !w->property("anyModalOpen").toBool();
        },
        "return");
    QFile output("/work/child-ok");
    if (!output.open(QFile::WriteOnly | QFile::NewOnly))
      std::exit(2);
    output.write(qgetenv("HICS_FM_VIEW_STORE_FILE"));
    output.close();
  } else {
    wait([&] { return ready(left, "/work/home") && view->hasActiveFocus(); },
         "home");
    for (auto path : QStringList{"/work/nas", "/work/local"}) {
      const auto index = w->property("activeTab").toInt();
      QTest::keyClick(w, Qt::Key_T, Qt::ControlModifier);
      wait(
          [&] {
            return w->property("activeTab").toInt() == index + 1 &&
                   !left->property("busy").toBool();
          },
          "new tab");
      go(path, left);
    }
    eval("view.mode='icons';view.zoomLevel=3");
    w->resize(2560, w->height());
    hit("splitPanelButton");
    wait(
        [&] {
          return right() && w->property("secondaryActive").toBool() &&
                 !right()->property("busy").toBool();
        },
        "second pane");
    go("/work/right", right());
    eval("secondaryLoader.item.fileView.mode='list'; "
         "secondaryLoader.item.fileView.zoomLevel=1");
    if (!eval("registry.dispatch('workspaces')").toBool())
      qFatal("workspace action");
    auto *name = w->findChild<QQuickItem *>("workspaceName");
    wait(
        [&] {
          return name && name->hasActiveFocus() &&
                 !name->property("readOnly").toBool();
        },
        "name");
    name->setProperty("text", QString("Проект"));
    hit("workspaceSave");
    wait([&] { return eval("workspacePicker.names.length===1").toBool(); },
         "saved");
    name->forceActiveFocus();
    name->setProperty("text", QString("draft"));
    QTest::keyClick(w, Qt::Key_Down);
    wait([&] { return !name->hasActiveFocus() && eval("workspacePicker.names.length===1").toBool(); },
         "workspace navigation");
    QTest::keyClick(w, Qt::Key_Up);
    wait([&] { return name->hasActiveFocus() && name->property("text") == "draft"; },
         "workspace draft preserved");
    if (!eval("workspacePicker.counts[0]===3").toBool())
      qFatal("workspace tab count");
    if (!QDir().rename("/work/nas", "/work/offline"))
      std::exit(2);
    if (!w->grabWindow().save(prefix + ".png"))
      std::exit(2);
    // A disconnected mount can leave its empty mountpoint behind. Observe the
    // fresh directory, not the original inode still watched by the first
    // window.
    if (!QDir().mkdir("/work/nas"))
      std::exit(4);
    int watch = inotify_init1(IN_CLOEXEC | IN_NONBLOCK);
    if (watch < 0 ||
        inotify_add_watch(watch, "/work/nas", IN_OPEN | IN_ACCESS) < 0)
      std::exit(4);
    hit("workspaceOpen0");
    wait([&] { return QFile::exists("/work/child-ok"); }, "independent child");
    if (!ready(left, "/work/local") || !ready(right(), "/work/right") ||
        w->property("activeTab") != 2)
      std::exit(3);
    char events[4096];
    if (read(watch, events, sizeof events) != -1 || errno != EAGAIN)
      qFatal("inactive mount was opened");
    const auto control = QDir("/work/nas").entryList();
    if (control.isEmpty() || read(watch, events, sizeof events) <= 0)
      qFatal("inactive mount control failed");
    close(watch);
    fprintf(stderr, "PASS workspace separate child and original\n");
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
