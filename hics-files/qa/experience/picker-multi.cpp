#include <QGuiApplication>
#include <QJSValue>
#include <QJsonArray>
#include <QJsonDocument>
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
import Hics.Native
Item {
    StorageModel { id: service; objectName: "dav" }
    FilePicker {
        objectName: "keyboardPicker"
        localOnly: false
        category: "move"
        mode: FilePicker.OpenFiles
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
  auto *service = host->findChild<QObject *>("dav");
  auto *model = picker->findChild<QObject *>("pickerDestinationModel");
  auto *list = picker->findChild<QQuickItem *>("pickerFolderList");
  auto control = [&](QString name) {
    auto find = [&](auto &&self, QQuickItem *parent) -> QQuickItem * {
      if (parent->objectName() == "picker" + name && parent->isVisible())
        return parent;
      for (auto *child : parent->childItems())
        if (auto *result = self(self, child))
          return result;
      return nullptr;
    };
    return find(find, window->contentItem());
  };
  auto wait = [&](auto predicate, const char *why) {
    if (!QTest::qWaitFor(predicate, 6000)) {
      window->grabWindow().save("/work/failure.png");
      qFatal("FAIL %s count=%d failure=%s", why,
             list->property("count").toInt(),
             qPrintable(service->property("failure").toString()));
    }
  };
  auto click = [&](QString name) {
    auto *item = control(name);
    if (!item || !item->isEnabled())
      qFatal("missing %s", qPrintable(name));
    QTest::mouseClick(
        window, Qt::LeftButton, Qt::NoModifier,
        item->mapToScene(item->boundingRect().center()).toPoint());
  };
  auto ready = [&](int n) {
    wait(
        [&] {
          return picker->property("opened").toBool() &&
                 picker->property("settled").toBool() &&
                 !picker->property("rechecking").toBool() &&
                 list->property("count").toInt() == n && control("Row0");
        },
        "listing");
  };
  auto count = [&](int n) {
    wait(
        [&] {
          return picker->property("selectionCount").toInt() == n &&
                 control("Confirm")->property("text").toString().endsWith(
                     QString("(%1)").arg(n)) &&
                 control("Confirm")->isEnabled() == (n > 0);
        },
        "counter");
  };
  auto marked = [&](int i, bool state) {
    wait(
        [&] {
          auto *mark = control("Mark" + QString::number(i));
          return mark && mark->property("symbol").toString() ==
                             (state ? "check_box" : "check_box_outline_blank");
        },
        "mark");
  };
  auto select = [&] {
    click("Row0");
    click("Row1");
    click("Row2");
    count(3);
    click("Row1");
    count(2);
    marked(0, true);
    marked(1, false);
    marked(2, true);
  };
  auto open = [&] {
    if (!QMetaObject::invokeMethod(picker, "open"))
      qFatal("open");
  };
  auto confirm = [&](QString prefix, int calls) {
    click("Confirm");
    wait([&] { return !picker->property("visible").toBool(); }, "close");
    auto values =
        QJsonDocument::fromJson(picker->property("pickedJson").toByteArray())
            .array();
    if (picker->property("calls").toInt() != calls || values.size() != 2 ||
        !values.contains(prefix + "a.txt") ||
        !values.contains(prefix + "c.txt"))
      qFatal("wrong URIs %s",
             qPrintable(picker->property("pickedJson").toString()));
  };
  open();
  ready(3);
  select();
  click("ClearSelection");
  count(0);
  marked(0, false);
  marked(2, false);
  if (!QMetaObject::invokeMethod(model, "sortBy", Q_ARG(int, 0),
                                 Q_ARG(bool, false)))
    qFatal("sort");
  ready(3);
  select();
  if (!QMetaObject::invokeMethod(model, "sortBy", Q_ARG(int, 0),
                                 Q_ARG(bool, true)))
    qFatal("reverse");
  ready(3);
  count(2);
  window->grabWindow().save("/work/local.png");
  confirm("file:///work/home/", 1);
  QString url = qEnvironmentVariable("DAV_URL");
  auto login = [&] {
    if (!QMetaObject::invokeMethod(
            service, "login", Q_ARG(QString, url), Q_ARG(QString, QString()),
            Q_ARG(QString, QString()), Q_ARG(bool, false), Q_ARG(bool, false),
            Q_ARG(QString, QString())))
      qFatal("login");
    wait(
        [&] {
          return !service->property("busy").toBool() &&
                 service->property("failure").toString().isEmpty();
        },
        "DAVS");
  };
  login();
  picker->setProperty("startDirectory", QString());
  if (!picker->setProperty("remoteModel", QVariant::fromValue(service)))
    qFatal("model");
  open();
  ready(3);
  select();
  login();
  ready(4);
  count(2);
  marked(0, false);
  marked(1, true);
  marked(2, false);
  marked(3, true);
  confirm(url, 2);
  open();
  ready(4);
  click("Row1");
  click("Row3");
  count(2);
  for (int i = 0; i < 3; i++) {
    login();
    ready(4);
    count(0);
    if (!control("SelectionLost") || picker->property("calls").toInt() != 2)
      qFatal("lost");
    if (i < 2) {
      click("Row1");
      count(1);
    }
  }
  window->grabWindow().save("/work/reselect.png");
  fprintf(stderr, "PASS picker multi\n");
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
