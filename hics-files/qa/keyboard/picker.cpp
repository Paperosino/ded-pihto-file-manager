// REQ-KBD-001/131: drive the public SelectFolder consumer with real keys.
#include <QGuiApplication>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>

static void checkPicker(QQuickWindow *window, QQuickItem *view) {
  fprintf(stderr, "picker consumer\n");
  QQmlComponent consumer(qmlEngine(view));
  consumer.setData(R"(
import QtQuick
import Hics.Files 1.0
Item {
    FilePicker {
        objectName: "keyboardPicker"
        mode: FilePicker.SelectFolder
        startDirectory: "/work/home"
        property int calls: 0
        property string pickedJson
        onPicked: (uris, sources) => {
            calls++
            pickedJson = JSON.stringify(uris)
        }
    }
})", QUrl("qrc:/hics/files/KeyboardPicker.qml"));
  if (consumer.isError())
    fprintf(stderr, "%s\n", qPrintable(consumer.errorString()));
  auto *host = qobject_cast<QQuickItem *>(consumer.create());
  if (!host)
    qFatal("%s", qPrintable(consumer.errorString()));
  host->setParent(window);
  host->setParentItem(window->contentItem());
  auto *picker = host->findChild<QObject *>("keyboardPicker");
  if (!picker || !QMetaObject::invokeMethod(picker, "open"))
    qFatal("Cannot open SelectFolder");
  auto *list = picker->findChild<QQuickItem *>("pickerFolderList");
  auto *confirm = picker->findChild<QQuickItem *>("pickerConfirm");
  auto *up = picker->findChild<QQuickItem *>("pickerUpButton");
  if (!list || !confirm || !up)
    qFatal("Missing picker controls");
  auto key = [&](Qt::Key k) { QTest::keyClick(window, k); };
  auto focus = [&](QQuickItem *item) {
    for (int n = 0; n < 32 && !item->hasActiveFocus(); ++n)
      key(Qt::Key_Tab);
    if (!item->hasActiveFocus())
      qFatal("Cannot Tab to %s", qPrintable(item->objectName()));
  };
  auto ready = [&](const QString &uri) {
    fprintf(stderr, "waiting for %s\n", qPrintable(uri));
    if (!QTest::qWaitFor([&] {
          return picker->property("opened").toBool() &&
                 picker->property("settled").toBool() &&
                 picker->property("currentUri").toString() == uri &&
                 list->property("count").toInt() == 1 &&
                 list->property("currentIndex").toInt() == 0;
        }) ||
        picker->property("selectionCount").toInt() ||
        picker->property("calls").toInt())
      qFatal("Expected %s, got %s", qPrintable(uri),
             qPrintable(picker->property("currentUri").toString()));
  };
  const QString archive = "archive:///work/home/sample.zip!/";
  ready("file:///work/home");
  focus(list);
  key(Qt::Key_Return);
  ready(archive);
  focus(list);
  key(Qt::Key_Space);
  ready(archive + "docs");
  focus(up);
  key(Qt::Key_Space);
  ready(archive);
  focus(list);
  key(Qt::Key_Return);
  ready(archive + "docs");
  fprintf(stderr, "confirm nested folder\n");
  focus(confirm);
  key(Qt::Key_Space);
  if (!QTest::qWaitFor([&] { return !picker->property("visible").toBool(); }) ||
      picker->property("calls").toInt() != 1 ||
      picker->property("pickedJson").toString() != "[\"" + archive + "docs\"]")
    qFatal("Wrong folder selection or duplicate confirmation");
  fprintf(stderr, "PASS keyboard SelectFolder archive and nested directory\n");
  qApp->quit();
}

static void start() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *w : QGuiApplication::allWindows()) {
      auto *window = qobject_cast<QQuickWindow *>(w);
      if (!window || !window->isVisible())
        continue;
      auto *view = window->findChild<QQuickItem *>("folderView");
      if (view && view->hasActiveFocus()) {
        timer->stop();
        checkPicker(window, view);
        return;
      }
    }
  });
  timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(start)
