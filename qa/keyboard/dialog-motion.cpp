// HM-DPF-011. Real menus and keyboard focus, including lazy surfaces.
#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
static void run(QQuickWindow *w, QAbstractItemModel *model) {
  auto item = [&](const char *id) { return w->findChild<QQuickItem *>(id); };
  auto dialog = [&](const char *id) { return w->findChild<QObject *>(id); };
  auto open = [&](const char *id) {
    auto *d = dialog(id);
    return d && d->property("opened").toBool();
  };
  auto fail = [&](const char *why) {
    qCritical() << why << w->activeFocusItem()
                << (w->activeFocusItem()
                        ? w->activeFocusItem()->property("actionId")
                        : QVariant());
    w->grabWindow().save("/work/error.png");
    std::exit(1);
  };
  auto wait = [&](auto check, const char *why) {
    if (!QTest::qWaitFor(check, 5000))
      fail(why);
  };
  auto key = [&](Qt::Key k, Qt::KeyboardModifiers m = Qt::NoModifier) {
    QTest::keyClick(w, k, m);
    QCoreApplication::processEvents();
  };
  auto focus = [&](const char *id) {
    return w->activeFocusItem() && w->activeFocusItem()->objectName() == id;
  };
  auto tab = [&](const char *id) {
    wait(
        [&] {
          return item(id) && item(id)->isVisible() && item(id)->isEnabled();
        },
        id);
    for (int i = 0; i < 120 && !focus(id); ++i)
      key(Qt::Key_Tab);
    if (!focus(id))
      fail(id);
  };
  auto home = [&] {
    return item("folderView") && item("folderView")->hasActiveFocus() &&
           model->rowCount() == 2;
  };
  wait(home, "view");
  QSet<QString> moved;
  QObject observer;
  QObject::connect(w, &QQuickWindow::afterAnimating, &observer, [&] {
    for (auto name : {"propertiesDialog", "aclEditor", "batchRenameDialog"}) {
      auto *d = dialog(name);
      if (!d || !d->property("visible").toBool())
        continue;
      double scale = d->property("scale").toDouble();
      if (scale > 0.975 && scale < 1)
        moved.insert(name);
    }
  });
  auto arrive = [&](const char *name) {
    wait(
        [&] {
          return open(name) && moved.contains(name) &&
                 dialog(name)->property("scale").toDouble() == 1;
        },
        name);
    if (!w->grabWindow().save(QString("/work/%1.png").arg(name)))
      fail("frame");
  };
  key(Qt::Key_Home);
  key(Qt::Key_Menu);
  wait([&] { return open("fileContextMenu"); }, "file menu");
  key(Qt::Key_End);
  key(Qt::Key_Return);
  arrive("propertiesDialog");
  tab("showExtensions");
  key(Qt::Key_Space);
  wait([&] { return focus("extensionsClose"); }, "extensions");
  key(Qt::Key_Escape);
  wait([&] { return focus("showExtensions") && open("propertiesDialog"); },
       "properties return");
  tab("editAclButton");
  key(Qt::Key_Space);
  arrive("aclEditor");
  wait([&] { return focus("aclCancelButton"); }, "acl focus");
  key(Qt::Key_Escape);
  wait(
      [&] {
        return focus("editAclButton") && !open("aclEditor") &&
               open("propertiesDialog");
      },
      "acl return");
  key(Qt::Key_Escape);
  wait(home, "file return");
  key(Qt::Key_A, Qt::ControlModifier);
  key(Qt::Key_F10);
  wait([&] { return open("applicationMenu"); }, "application menu");
  key(Qt::Key_Home);
  key(Qt::Key_Down);
  key(Qt::Key_Right);
  wait([&] { return open("applicationEditMenu"); }, "edit menu");
  auto batch = [&] {
    return w->activeFocusItem() &&
           w->activeFocusItem()->property("actionId").toString() ==
               "batchRename";
  };
  for (int n = 0; n < 20 && !batch(); ++n)
    key(Qt::Key_Down);
  if (!batch())
    fail("batch menu action");
  key(Qt::Key_Return);
  arrive("batchRenameDialog");
  tab("batchRenameMode");
  auto *mode = item("batchRenameMode");
  auto *popup = mode->property("popup").value<QObject *>();
  auto before = mode->property("currentIndex");
  key(Qt::Key_Space);
  wait([&] { return popup && popup->property("opened").toBool(); },
       "mode popup");
  key(Qt::Key_Down);
  key(Qt::Key_Escape);
  wait(
      [&] {
        return !popup->property("visible").toBool() &&
               focus("batchRenameMode") && open("batchRenameDialog") &&
               mode->property("currentIndex") == before;
      },
      "batch return");
  key(Qt::Key_Escape);
  wait(home, "final focus");
  fprintf(
      stderr,
      "PASS dialog motion menus properties ACL batch nested Escape focus\n");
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
