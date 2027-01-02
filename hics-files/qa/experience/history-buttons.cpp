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
  return path.startsWith('/')
             ? QUrl::fromLocalFile(path).toString(QUrl::FullyEncoded)
             : path;
}

// Repeater delegates belong to the visual menu tree, which can differ from
// QObject ownership when Qt reparents a popup to the window overlay.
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
  auto *menu = w->findChild<QObject *>("historyMenu");
  auto *back = w->findChild<QQuickItem *>("backButton");
  auto *forward = w->findChild<QQuickItem *>("forwardButton");
  auto *up = w->findChild<QQuickItem *>("upButton");
  auto *field = w->findChild<QQuickItem *>("addressField");
  if (!back || !forward || !up || !field || !menu)
    std::exit(1);
  auto key = [&](Qt::Key k, Qt::KeyboardModifiers m = Qt::NoModifier) {
    QTest::keyClick(w, k, m);
  };
  auto wait = [&](auto fn, const char *label) {
    if (!QTest::qWaitFor(fn, 4000)) {
      fprintf(stderr, "FAIL %s at %s up=%s back=%s menu=%d\n", label,
              qPrintable(view->property("activeLocation").toString()),
              qPrintable(view->property("parentTarget").toString()),
              qPrintable(back->property("toolTipText").toString()),
              menu->property("count").toInt());
      std::exit(1);
    }
  };
  auto at = [&](QString path) {
    wait(
        [&] {
          auto *model =
              view->property("activeDirectoryModel").value<QObject *>();
          return model && !model->property("busy").toBool() &&
                 !model->property("refreshing").toBool() &&
                 model->property("error").toString().isEmpty() &&
                 uri(view->property("activeLocation").toString()) == uri(path);
        },
        qPrintable(path));
  };
  auto go = [&](QString path) {
    key(Qt::Key_L, Qt::ControlModifier);
    wait([&] { return field->hasActiveFocus(); }, "address");
    field->setProperty("text", path);
    key(Qt::Key_Return);
    at(path);
  };
  auto point = [](QQuickItem *item) {
    return item->mapToScene(item->boundingRect().center()).toPoint();
  };
  auto click = [&](QQuickItem *item, Qt::MouseButton button = Qt::LeftButton) {
    QTest::mouseClick(w, button, Qt::NoModifier, point(item));
  };
  auto tip = [](QQuickItem *item) {
    return item->property("toolTipText")
        .toString()
        .remove(QChar(0x2066))
        .remove(QChar(0x2068))
        .remove(QChar(0x2069));
  };
  QString home = "/work/home", a = home + "/a", b = a + "/b";
  at(home);
  wait([&] { return up->isEnabled() && tip(up).endsWith(": /work") &&
                    uri(view->property("parentTarget").toString()) == "file:///work"; },
       "home parent");
  go(a);
  go(b);
  wait([&] { return back->isEnabled() && tip(back).endsWith(": " + a); },
       "back destination");
  auto opened = [&] {
    return menu->property("opened").toBool() &&
           menu->property("count").toInt() == 3;
  };
  auto closed = [&] { return !menu->property("visible").toBool(); };
  QTest::mousePress(w, Qt::LeftButton, Qt::NoModifier, point(back));
  wait(opened, "hold");
  QTest::mouseRelease(w, Qt::LeftButton, Qt::NoModifier, point(back));
  wait(opened, "release");
  at(b);
  auto entry = [&](int i) {
    return entryNamed(menu->property("contentItem").value<QQuickItem *>(),
                      QString("historyEntry-%1").arg(i));
  };
  wait(
      [&] {
        return entry(0) && point(entry(0)).y() > point(back).y() &&
               uri(entry(0)->property("modelData").toString()) == uri(home);
      },
      "anchor");
  if (!w->grabWindow().save("/work/held.png"))
    std::exit(1);
  click(entry(0));
  wait(closed, "chosen");
  at(home);
  wait(
      [&] {
        return !back->isEnabled() && forward->isEnabled() &&
               tip(forward).endsWith(": " + a);
      },
      "forward destination");
  click(forward);
  at(a);
  click(back, Qt::RightButton);
  wait(opened, "right click");
  auto *model = view->property("activeDirectoryModel").value<QObject *>();
  bool ok = false;
  if (!QMetaObject::invokeMethod(model, "goHistory", Q_RETURN_ARG(bool, ok),
                                 Q_ARG(int, 2)) ||
      !ok)
    std::exit(1);
  at(b);
  if (!entry(0))
    std::exit(1);
  click(entry(0));
  wait(closed, "stale");
  at(b);
  key(Qt::Key_Up, Qt::AltModifier);
  at(a);
  click(up);
  at(home);
  go("archive:///work/home/sample.zip!/");
  wait(
      [&] {
        return tip(up).startsWith("Leave archive") &&
               tip(up).endsWith(": " + home) &&
               uri(view->property("parentTarget").toString()) == uri(home);
      },
      "archive");
  key(Qt::Key_Up, Qt::AltModifier);
  at(home);
  go("/");
  wait([&] { return !up->isEnabled() && tip(up) == "No parent folder"; },
       "root");
  key(Qt::Key_Up, Qt::AltModifier);
  at("/");
  go(home);
  auto *primary = view;
  key(Qt::Key_E, Qt::ControlModifier | Qt::AltModifier);
  wait(
      [&] {
        auto *other = w->findChild<QQuickItem *>("folderViewSecondary");
        if (!other || !other->hasActiveFocus())
          return false;
        view = other;
        return true;
      },
      "split");
  at(home);
  go(a);
  go(b);
  click(back, Qt::RightButton);
  wait(opened, "second history");
  if (menu->property("sourcePane").value<QQuickItem *>() != view)
    std::exit(1);
  click(entry(1));
  wait(closed, "split chosen");
  at(a);
  if (uri(primary->property("activeLocation").toString()) != uri(home))
    std::exit(1);
  fprintf(stderr, "PASS history buttons hold release right-click stale root "
                  "archive split\n");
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
