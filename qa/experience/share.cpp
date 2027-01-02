#include <QAbstractItemModel>
#include <QFile>
#include <QGuiApplication>
#include <QInputMethodEvent>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTest>
#include <QTimer>

// Delegates and popups can have a different QObject and visual parent.
static QQuickItem *entryNamed(QQuickItem *item, const QString &name) {
  if (!item || !item->isVisible())
    return nullptr;
  if (item->objectName() == name)
    return item;
  for (auto *child : item->childItems())
    if (auto *match = entryNamed(child, name))
      return match;
  return nullptr;
}
static void probe(QQuickWindow *w, QQuickItem *view) {
  auto wait = [&](auto fn, const char *label) {
    if (!QTest::qWaitFor(fn, 5000)) {
      w->grabWindow().save("/work/fail.png");
      qFatal("Failed %s", label);
    }
  };
  auto item = [&](QString name) { return entryNamed(w->contentItem(), name); };
  auto click = [&](const char *name) {
    wait(
        [&] {
          return item(name) && item(name)->isEnabled() &&
                 item(name)->width() > 0;
        },
        name);
    auto *i = item(name);
    QSignalSpy frame(w, &QQuickWindow::frameSwapped);
    w->update();
    if (!frame.wait(1500))
      qFatal("no frame");
    auto pt = i->mapToScene(i->boundingRect().center()).toPoint();
    QTest::mouseMove(w, pt);
    QTest::mousePress(w, Qt::LeftButton, Qt::NoModifier, pt);
    QTest::mouseRelease(w, Qt::LeftButton, Qt::NoModifier, pt);
  };
  auto *model = w->findChild<QAbstractItemModel *>("folderModel");
  wait([&] { return model && model->rowCount() == 1; }, "row");
  w->resize(qEnvironmentVariableIsSet("NO_DEVICE") ? 520 : 720, 580);
  QTest::keyClick(w, Qt::Key_Home);
  QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
  auto show = [&] {
    wait([&] { return view->hasActiveFocus(); }, "focus");
    if (!QMetaObject::invokeMethod(view, "shareRequested", Q_ARG(int, 0)))
      qFatal("signal");
    wait(
        [&] {
          auto *d = w->findChild<QObject *>("shareDialog");
          return d && d->property("opened").toBool();
        },
        "opened");
    wait([&] { return item("shareApp") && item("shareApp")->hasActiveFocus(); },
         "menu");
  };
  show();
  if (item("shareConfirm")->isEnabled())
    qFatal("initial confirmation enabled");
  click("shareMail");
  wait([&] { return item("shareAddress"); }, "recipient");
  if (item("shareConfirm")->isEnabled())
    qFatal("blank address");
  item("shareAddress")->setProperty("text", "a@example.org,b@example.org");
  if (item("shareConfirm")->isEnabled())
    qFatal("invalid address");
  item("shareAddress")->setProperty("text", "owner@example.org");
  item("shareAddress")->forceActiveFocus();
  QTest::keyClick(w, Qt::Key_Return);
  if (!item("shareConfirm")->hasActiveFocus() || QFile::exists("/work/mail"))
    qFatal("enter must focus confirmation without sending");
  w->grabWindow().save("/work/mail.png");
  QTest::keyClick(w, Qt::Key_Escape);
  show();
  click("shareApp");
  click("shareConfirm");
  wait([] { return QFile::exists("/work/app"); }, "open");
  show();
  click("shareMail");
  if (!item("shareAddress")->property("text").toString().isEmpty())
    qFatal("stale email");
  item("shareAddress")->setProperty("text", "owner@example.org");
  click("shareConfirm");
  wait([] { return QFile::exists("/work/mail"); }, "mail");
  if (!qEnvironmentVariableIsSet("NO_DEVICE")) {
    show();
    click("shareDevice");
    QTest::keyClick(w, Qt::Key_Escape);
    show();
    click("shareDevice");
    w->grabWindow().save("/work/device.png");
    if (QFile::exists("/work/device"))
      qFatal("premature send");
    click("shareConfirm");
    wait([] { return QFile::exists("/work/device"); }, "device");
  }
  show();
  if (qEnvironmentVariableIsSet("NO_DEVICE") && item("shareDevice"))
    qFatal("absent service advertised");
  click("sharePhone");
  click("shareConfirm");
  wait(
      [&] {
        auto *d = w->findChild<QObject *>("storageDialog");
        return d && d->property("visible").toBool() &&
               d->property("exportCount").toInt() == 1;
      },
      "phone handoff");
  qInfo("PASS E04");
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
