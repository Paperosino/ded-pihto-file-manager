// Fast source-level check. Loads QuickView.qml into the real application's
// registered QML environment. The AT-SPI test separately checks the packaged
// UI.
#include <QAbstractItemModel>
#include <QFile>
#include <QGuiApplication>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>

static void require(bool ok, const char *what) {
  if (!ok) {
    fprintf(stderr, "FAIL source probe: %s\n", what);
    std::exit(1);
  }
}

static void trashAll(QQuickWindow *window, QAbstractItemModel *model) {
  auto *original = window->findChild<QQuickItem *>("folderView");
  QFile source("/work/FileView.qml");
  require(original && source.open(QIODevice::ReadOnly), "view source");
  QQmlComponent component(qmlEngine(original));
  component.setData(source.readAll(),
                    QUrl("qrc:/hics/files/ViewUnderTest.qml"));
  if (!component.isReady())
    fprintf(stderr, "%s\n", qPrintable(component.errorString()));
  require(component.isReady(), "compile view");
  auto *view = qobject_cast<QQuickItem *>(component.createWithInitialProperties(
      {{"directoryModel", QVariant::fromValue(model)},
       {"motionStage", original->property("motionStage")},
       {"parent", QVariant::fromValue(window->contentItem())}},
      qmlContext(original)));
  require(view, "create view");
  view->setParent(window);
  view->setSize(window->contentItem()->size());
  view->forceActiveFocus();
  auto wait = [&](auto fn, const char *label) {
    if (!QTest::qWaitFor(fn, 5000)) {
      fprintf(stderr, "focus=%s selected=%d rows=%d\n",
              window->activeFocusItem()
                  ? qPrintable(window->activeFocusItem()->objectName())
                  : "-",
              view->property("selectionCount").toInt(), model->rowCount());
      require(false, label);
    }
  };
  auto selected = [&] { return view->property("selectionCount").toInt() == 2; };
  auto cancelFocus = [&] {
    return window->activeFocusItem() &&
           window->activeFocusItem()->objectName() == "cancelTrashAll";
  };
  wait(
      [&] {
        return view->hasActiveFocus() &&
               view->property("writableLocation").toBool();
      },
      "source view focus");
  QTest::keyClick(window, Qt::Key_A, Qt::ControlModifier);
  wait(selected, "select all");
  QTest::keyClick(window, Qt::Key_Delete);
  wait(cancelFocus, "cancel by default");
  QTest::keyClick(window, Qt::Key_Escape);
  wait(
      [&] {
        return view->hasActiveFocus() && selected() && model->rowCount() == 2;
      },
      "Escape preserves both files");
  QTest::keyClick(window, Qt::Key_Delete);
  wait(cancelFocus, "repeat");
  QTest::keyClick(window, Qt::Key_Tab);
  wait(
      [&] {
        return window->activeFocusItem() &&
               window->activeFocusItem()->objectName() == "confirmTrashAll";
      },
      "Tab reaches confirmation");
  QTest::keyClick(window, Qt::Key_Return);
  wait(
      [&] {
        return model->rowCount() == 0 &&
               QFile::exists("/work/data/Trash/files/folder/a") &&
               QFile::exists("/work/data/Trash/files/folder/b") &&
               QFile::exists("/work/data/Trash/info/empty.trashinfo");
      },
      "confirmed move");
  fprintf(stderr, "PASS preview source FileView Select All, Delete, Escape, "
                  "Delete, Tab, Return and trash contents\n");
}

static void probe(QQuickWindow *window, QAbstractItemModel *model) {
  auto *view = window->findChild<QQuickItem *>("folderView");
  auto *built = window->findChild<QObject *>("quickView");
  require(view && built && qmlEngine(built), "application context");
  QFile source("/work/QuickView.qml");
  require(source.open(QIODevice::ReadOnly), "source");
  QQmlComponent component(qmlEngine(built));
  component.setData(source.readAll(),
                    QUrl("qrc:/hics/files/PreviewUnderTest.qml"));
  if (!component.isReady())
    fprintf(stderr, "%s\n", qPrintable(component.errorString()));
  require(component.isReady(), "compile");
  auto *popup = component.createWithInitialProperties(
      {{"parent", built->property("parent")},
       {"motionStage", built->property("motionStage")},
       {"returnFocusItem", QVariant::fromValue(view)}},
      qmlContext(built));
  require(popup, "create");
  popup->setParent(window);
  const auto before = view->property("selectionCount");
  auto show = [&](const char *name) {
    require(QMetaObject::invokeMethod(
                popup, "showFor", Q_ARG(QVariant, QVariant(name)),
                Q_ARG(QVariant, QVariant(QString("file:///work/home/") + name)),
                Q_ARG(QVariant, QVariant(true))),
            "showFor");
  };
  auto ready = [&](int expected) {
    auto *listing = popup->property("folderPreview").value<QObject *>();
    return popup->property("opened").toBool() && listing &&
           !listing->property("busy").toBool() &&
           listing->property("error").toString().isEmpty() &&
           listing->property("count").toInt() == expected &&
           listing->property("selectedCount").toInt() == expected &&
           view->property("selectionCount") == before && model->rowCount() == 2;
  };
  show("folder");
  require(QTest::qWaitFor([&] { return ready(2); }, 5000),
          "two children selected");
  show("empty");
  require(QTest::qWaitFor(
              [&] {
                return ready(0) &&
                       popup->property("bodyText").toString() == "Empty folder";
              },
              5000),
          "stale items after switch");
  show("folder");
  require(QTest::qWaitFor([&] { return ready(2); }, 5000), "reopen");
  QTest::keyClick(window, Qt::Key_Space);
  require(QTest::qWaitFor(
              [&] {
                return !popup->property("visible").toBool() &&
                       !popup->property("folderPreview").value<QObject *>() &&
                       view->hasActiveFocus() &&
                       view->property("selectionCount") == before;
              },
              5000),
          "cleanup and focus");
  fprintf(stderr,
          "PASS preview source folder isolation, empty switch and focus\n");
  trashAll(window, model);
  qApp->quit();
}
static void setup() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      if (!w || !w->isVisible())
        continue;
      auto *model = w->findChild<QAbstractItemModel *>("folderModel");
      if (model && model->rowCount() == 2 &&
          !model->property("busy").toBool()) {
        timer->stop();
        probe(w, model);
        return;
      }
    }
  });
  timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(setup)
