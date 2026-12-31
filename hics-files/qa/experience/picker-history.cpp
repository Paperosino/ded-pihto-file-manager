#include <QJSValue>
// H23: verify each visit using the embedded consumer.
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
        localOnly: true
        category: "move"
        mode: FilePicker.SelectFolder
        startDirectory: "/work/home"
        property int calls: 0
        property string pickedJson
        onPicked: (uris, sources) => {
            calls++
            pickedJson = JSON.stringify(uris)
        }
    }
})",
                   QUrl("qrc:/hics/files/KeyboardPicker.qml"));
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
  auto control = [&](const char *name) {
    auto *item = picker->findChild<QQuickItem *>(name);
    if (!item)
      qFatal("Missing %s", name);
    return item;
  };
  auto *back = control("pickerBackButton");
  auto *forward = control("pickerForwardButton");
  auto *field = control("pickerDestinationInput");
  int expectedCalls = 0;
  auto ready = [&](QString path) {
    if (!QTest::qWaitFor([&] {
          return picker->property("opened").toBool() &&
                 picker->property("settled").toBool() &&
                 picker->property("currentUri").toString() ==
                     "file:///work/" + path &&
                 !picker->property("pendingVisit")
                      .value<QJSValue>()
                      .isObject() &&
                 list->property("count").toInt() == (path == "home" ? 80
                                                     : path == "B"  ? 1
                                                                    : 0);
        }))
      qFatal("Failed to reach %s, at %s", qPrintable(path),
             qPrintable(picker->property("currentUri").toString()));
    if (picker->property("calls").toInt() != expectedCalls)
      qFatal("Unexpected selection");
  };
  auto press = [&](QQuickItem *button) {
    if (!button->isVisible() || !button->isEnabled())
      qFatal("Unavailable %s", qPrintable(button->objectName()));
    button->forceActiveFocus();
    QTest::keyClick(window, Qt::Key_Space);
  };
  auto go = [&](QString path) {
    field->forceActiveFocus();
    QTest::keyClick(window, Qt::Key_A, Qt::ControlModifier);
    QInputMethodEvent edit;
    edit.setCommitString("/work/" + path);
    QCoreApplication::sendEvent(field, &edit);
    QTest::keyClick(window, Qt::Key_Return);
    ready(path);
  };
  ready("home");
  if (back->isEnabled() || forward->isEnabled())
    qFatal("History at opening");
  auto offset = [&] {
    return list->property("contentY").toDouble() -
           list->property("originY").toDouble();
  };
  list->setProperty("contentY", list->property("originY").toDouble() + 435);
  if (!QTest::qWaitFor([&] { return offset() > 430; }))
    qFatal("Cannot scroll");
  go("B");
  list->forceActiveFocus();
  QTest::keyClick(window, Qt::Key_Return);
  ready("B/C");
  press(back);
  ready("B");
  press(back);
  ready("home");
  if (!QTest::qWaitFor([&] { return qAbs(offset() - 435) < 1; }) ||
      back->isEnabled())
    qFatal("Lost offset %f", offset());
  window->grabWindow().save("/work/history.png");
  press(forward);
  ready("B");
  if (!forward->isEnabled())
    qFatal("Lost C");
  go("D");
  if (forward->isEnabled())
    qFatal("Stale branch");
  auto cancel = [&] {
    QTest::keyClick(window, Qt::Key_Escape);
    if (!QTest::qWaitFor(
            [&] { return !picker->property("visible").toBool(); }) ||
        picker->property("calls").toInt() != expectedCalls)
      qFatal("Cancel");
  };
  cancel();
  QMetaObject::invokeMethod(picker, "open");
  ready("home");
  if (back->isEnabled() || forward->isEnabled())
    qFatal("History survived close");
  auto *last = control("pickerPreviousFolder");
  if (last->isVisible())
    qFatal("Cancel remembered a category");
  go("B");
  press(control("pickerConfirm"));
  ++expectedCalls;
  if (!QTest::qWaitFor([&] { return !picker->property("visible").toBool(); }) ||
      picker->property("pickedJson").toString() != R"(["file:///work/B"])")
    qFatal("Expected B");
  QMetaObject::invokeMethod(picker, "open");
  ready("home");
  if (back->isEnabled() ||
      last->property("toolTipText").toString() != "Last used folder")
    qFatal("Category confused with history");
  press(last);
  ready("B");
  press(back);
  ready("home");
  cancel();
  fprintf(stderr, "PASS picker history scroll branch cancel reopen\n");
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
