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
  press(control("pickerViewButton"));
  if (!picker->property("details").toBool())
    qFatal("Table toggle");
  press(control("pickerFindButton"));
  auto *needle = control("filterNeedle");
  needle->forceActiveFocus();
  QInputMethodEvent query;
  query.setCommitString("sub57");
  QCoreApplication::sendEvent(needle, &query);
  if (!QTest::qWaitFor([&] { return list->property("count").toInt() == 1; }))
    qFatal("Filter did not narrow the list");
  list->forceActiveFocus();
  QTest::keyClick(window, Qt::Key_F, Qt::ControlModifier);
  if (!needle->hasActiveFocus() || needle->property("selectedText") != "sub57")
    qFatal("Picker must select the existing filter on Ctrl+F");
  if (!QTest::qWaitFor([&] {
        auto *current = list->property("currentItem").value<QQuickItem *>();
        if (!current)
          return false;
        auto *date = current->findChild<QQuickItem *>("pickerModified0");
        if (!date || !date->isVisible())
          return false;
        bool epoch = false;
        const auto text = date->property("text").toString();
        text.toLongLong(&epoch);
        return !epoch && !text.isEmpty() && text != "—";
      }))
    qFatal("Expected a readable modification date");
  if (!window->grabWindow().save("/work/find.png"))
    qFatal("Missing filtered table capture");
  QTest::keyClick(window, Qt::Key_Escape);
  if (!QTest::qWaitFor([&] { return list->property("count").toInt() == 80; }))
    qFatal("Clearing the filter lost rows");
  ready("home");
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
  auto *places = control("pickerPlaces");
  if (!places->isVisible())
    press(control("pickerPlacesButton"));
  auto *search = control("pickerPlaceSearch");
  auto searchFor = [&](QString value, int matches) {
    search->forceActiveFocus();
    QInputMethodEvent query;
    query.setCommitString(value);
    QCoreApplication::sendEvent(search, &query);
    if (!QTest::qWaitFor([&] { return places->property("count").toInt() == matches; }))
      qFatal("Incorrect place search result");
  };
  if (!QTest::qWaitFor([&] { return places->property("count").toInt() >= 3; }))
    qFatal("Missing initial places");
  searchFor("absentPlace", 0);
  if (!control("pickerPlaceEmpty")->isVisible())
    qFatal("Missing empty state");
  QTest::keyClick(window, Qt::Key_Escape);
  if (!picker->property("opened").toBool() || !search->property("text").toString().isEmpty())
    qFatal("Escape must first clear place search");
  searchFor("/WORK/d", 1);
  if (!window->grabWindow().save("/work/place-match.png"))
    qFatal("Missing place search frame");
  QQuickItem *favorite = nullptr;
  if (!QTest::qWaitFor([&] {
        auto *content = places->property("contentItem").value<QQuickItem *>();
        if (content)
          for (auto *item : content->childItems())
            if (item->property("text").toString() == "Picker fixture" && item->isEnabled()) {
              favorite = item;
              return true;
            }
        return false;
      }))
    qFatal("Missing available bookmark");
  if (favorite->property("toolTipText").toString().contains("file:"))
    qFatal("Raw URI in bookmark tooltip");
  press(favorite);
  ready("D");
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
  if (!picker->setProperty("width", 480))
    qFatal("Failed to constrain picker");
  QMetaObject::invokeMethod(picker, "open");
  ready("home");
  if (picker->property("wide").toBool() || !list->isVisible())
    qFatal("Narrow picker should start in the file list");
  press(control("pickerPlacesButton"));
  if (!QTest::qWaitFor([&] {
        auto *drawer = picker->findChild<QQuickItem *>("pickerPlaces");
        return drawer && drawer->isVisible() && !list->isVisible() &&
               drawer->property("count").toInt() >= 3;
      }))
    qFatal("Places must replace the list at narrow width");
  places = control("pickerPlaces");
  search = control("pickerPlaceSearch");
  if (!window->grabWindow().save("/work/narrow.png"))
    qFatal("Missing narrow places capture");
  if (control("pickerDestinationPath")->isVisible() || !field->isVisible() ||
      field->property("text").toString() != "/work/home")
    qFatal("Narrow picker must retain only the complete address field");
  if (control("pickerConfirm")->isEnabled())
    qFatal("Hidden folder list must not allow confirmation");
  searchFor("fixture", 1);
  QTest::keyClick(window, Qt::Key_Return);
  ready("D");
  if (!search->property("text").toString().isEmpty())
    qFatal("Stale search after visiting bookmark");
  if (!list->isVisible())
    qFatal("Cannot return to list");
  press(control("pickerPlacesButton"));
  searchFor("projects", 30);
  QTest::keyClick(window, Qt::Key_Down);
  QTest::keyClick(window, Qt::Key_Up);
  if (!search->hasActiveFocus())
    qFatal("Up from first place must return to search");
  QTest::keyClick(window, Qt::Key_Down);
  for (int i = 1; i < 30; ++i)
    QTest::keyClick(window, Qt::Key_Down);
  if (!QTest::qWaitFor([&] {
        auto current = places->property("currentItem").value<QQuickItem *>();
        return current && current->property("text").toString() == "Project 39" &&
               places->mapRectToScene(places->boundingRect()).contains(
                   current->mapToScene(current->boundingRect().center()));
      }))
    qFatal("Keyboard match not scrolled into view");
  if (!window->grabWindow().save("/work/last-place.png"))
    qFatal("Missing focused bookmark capture");
  QTest::keyClick(window, Qt::Key_Return);
  ready("target39");
  if (!list->isVisible() || !control("pickerConfirm")->isEnabled())
    qFatal("Cannot confirm visited folder");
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
