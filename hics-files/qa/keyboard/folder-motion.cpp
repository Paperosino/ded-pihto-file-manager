// HM-DPF-002. Drive the packaged application, including an out-of-order
// listing.
#include <QAbstractItemModel>
#include <QFile>
#include <QGuiApplication>
#include <QJsonArray>
#include <QJsonDocument>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>

static void run(QQuickWindow *w, QAbstractItemModel *model) {
  auto *view = w->findChild<QQuickItem *>("folderView");
  auto *flight =
      view ? view->property("folderFlight").value<QObject *>() : nullptr;
  if (!flight)
    qFatal("Missing pane transition");
  auto key = [&](Qt::Key k, Qt::KeyboardModifiers m = Qt::NoModifier) {
    QTest::keyClick(w, k, m);
  };
  auto cursor = [&] { return view->property("currentIndex").toInt(); };
  auto path = [&] { return model->property("location").toString(); };
  auto active = [&] { return flight->property("running").toBool(); };
  auto wait = [&](auto condition, const char *label) {
    if (!QTest::qWaitFor(condition, 5000)) {
      auto *pane = w->findChild<QQuickItem *>("listViewport");
      if (pane) {
        QQuickItem *row = nullptr;
        QMetaObject::invokeMethod(pane, "itemAtIndex",
                                  Q_RETURN_ARG(QQuickItem *, row),
                                  Q_ARG(int, cursor()));
        qCritical() << "layout" << view->property("mode")
                    << view->property("currentItem") << row
                    << pane->property("currentIndex")
                    << pane->property("moving")
                    << pane->property("contentHeight")
                    << pane->property("originY") << pane->property("contentY");
      }
      w->grabWindow().save("/work/failure.png");
      qCritical() << "FAIL" << label << path() << cursor()
                  << view->hasActiveFocus() << model->property("selectedCount")
                  << flight->property("motionKey")
                  << flight->property("sourceRect")
                  << flight->property("targetRect") << active()
                  << model->property("busy") << model->property("refreshing");
      std::exit(1);
    }
  };
  auto at = [&](QString folder) {
    return path() == folder &&
           view->property("activeLocation").toString() == folder &&
           view->hasActiveFocus() && !model->property("busy").toBool() &&
           !model->property("refreshing").toBool() &&
           !model->property("sorting").toBool() &&
           model->property("error").toString().isEmpty();
  };
  auto current = [&] {
    return view->property("currentItem").value<QQuickItem *>();
  };
  auto scroll = [&] {
    auto *item = current();
    while (item && !item->property("contentY").isValid())
      item = item->parentItem();
    return item ? item->property("contentY").toDouble() -
                      item->property("originY").toDouble()
                : -1.;
  };
  auto selected = [&] {
    QString json;
    if (!QMetaObject::invokeMethod(model, "selectedUrisJson",
                                   Q_RETURN_ARG(QString, json)))
      qFatal("No selection");
    return QJsonDocument::fromJson(json.toUtf8()).array();
  };
  const QString home = "/work/home";
  wait(
      [&] {
        return at(home) && model->rowCount() == 61 && cursor() == 0 &&
               current() && current()->height() > 0 && scroll() >= 0;
      },
      "initial");
  if (w->grabWindow().isNull())
    qFatal("Missing initial list frame");
  key(Qt::Key_End);
  wait([&] { return cursor() == 60 && current() && scroll() > 0; },
       "scroll to A");
  const auto saved = scroll();
  const auto location = current()->mapToScene({0, 0});
  const auto selection = selected();
  if (selection.size() != 1 ||
      selection.first().toString() != "file:///work/home/A")
    qFatal("Wrong initial selection %s",
           qPrintable(QString::fromUtf8(QJsonDocument(selection).toJson())));
  auto descend = [&](QString folder, QString frame) {
    key(Qt::Key_Return);
    wait(
        [&] {
          const auto box = flight->property("windowRect").toRectF();
          return path() == folder && active() &&
                 flight->property("expanded").toBool() &&
                 flight->property("motionKey").toString() ==
                     "file://" + folder &&
                 box.height() >
                     flight->property("sourceRect").toRectF().height() + 10 &&
                 box.height() <
                     flight->property("targetRect").toRectF().height() - 10;
        },
        "folder expands");
    if (!w->grabWindow().save("/work/" + frame + ".png"))
      qFatal("Frame failed");
    wait([&] { return at(folder) && !active(); }, "entered folder");
  };
  descend(home + "/A", "A");
  key(Qt::Key_Home);
  wait([&] { return cursor() == 0 && current(); }, "B selected");
  descend(home + "/A/B", "B");
  auto mark = [](const char *name) {
    QFile f(name);
    if (!f.open(QIODevice::NewOnly | QIODevice::WriteOnly))
      qFatal("marker");
  };
  mark("/work/armed");
  key(Qt::Key_Left, Qt::AltModifier);
  wait([&] { return path() == home + "/A" && QFile::exists("/work/blocked"); },
       "first back blocked");
  key(Qt::Key_Left, Qt::AltModifier);
  wait([&] { return path() == home; }, "second back while A pending");
  mark("/work/release");
  wait(
      [&] {
        const auto box = flight->property("windowRect").toRectF();
        return active() && !flight->property("expanded").toBool() &&
               flight->property("motionKey").toString() ==
                   "file:///work/home/A" &&
               box.height() >
                   flight->property("sourceRect").toRectF().height() + 10 &&
               box.height() <
                   flight->property("targetRect").toRectF().height() - 10;
      },
      "return to restored A");
  if (!w->grabWindow().save("/work/return.png"))
    qFatal("Missing reverse frame");
  wait(
      [&] {
        return QFile::exists("/work/released") && at(home) && !active() &&
               cursor() == 60 && current() && selected() == selection &&
               qAbs(scroll() - saved) < 1 &&
               QLineF(current()->mapToScene({0, 0}), location).length() < 1;
      },
      "restored A and offset");
  fprintf(stderr, "scroll %.1f -> %.1f\n", saved, scroll());
  if (!w->grabWindow().save("/work/restored.png"))
    qFatal("No final frame");
  fprintf(stderr, "PASS folder motion A/B delayed back twice cursor scroll "
                  "selection focus\n");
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
