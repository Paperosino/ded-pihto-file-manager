#include <QFile>
#include <QGuiApplication>
#include <QJSValue>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQmlEngine>
#include <QQmlExpression>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTest>
#include <QTimer>
#include <QUrl>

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
  auto *input = w->findChild<QQuickItem *>("searchQuery");
  auto *list = w->findChild<QQuickItem *>("searchResults");
  auto *dialog = w->findChild<QObject *>("searchDialog");
  auto *recent = entryNamed(w->contentItem(), "recentButton");
  if (!input || !list || !dialog || !recent)
    qFatal("Missing recent controls");
  auto count = [&] { return list->property("count").toInt(); };
  auto index = [&] { return list->property("currentIndex").toInt(); };
  auto wait = [&](auto fn, const char *label) {
    if (!QTest::qWaitFor(fn, 4000)) {
      qCritical() << "FAIL" << label << w->activeFocusItem()
                  << input->property("text") << count() << index();
      std::exit(1);
    }
  };

  auto *model = w->findChild<QObject *>("indexedSearch");
  const auto *meta = model->metaObject();
  QSignalSpy busy(model,
                  meta->property(meta->indexOfProperty("busy")).notifySignal());
  if (!busy.isValid())
    qFatal("busy signal");
  auto sync = [&](const QString &step) {
    QFile marker("/work/" + step);
    if (!marker.open(QIODevice::WriteOnly | QIODevice::NewOnly))
      qFatal("marker");
    marker.close();
    wait([&] { return QFile::exists("/work/" + step + ".done"); },
         "mount change");
  };
  auto click = [&](QQuickItem *item) {
    if (!item || !item->isEnabled())
      qFatal("button");
    QTest::mouseClick(
        w, Qt::LeftButton, Qt::NoModifier,
        item->mapToScene(item->boundingRect().center()).toPoint());
  };
  click(recent);
  wait(
      [&] {
        return dialog->property("opened").toBool() && count() == 3 &&
               entryNamed(list, "searchResult-2");
      },
      "open");
  const bool ru = qEnvironmentVariable("HICS_FM_UI_LANGUAGE") == "ru";
  if (ru) {
    w->setWidth(660);
    wait([&] { return w->width() == 660 && list->width() < 660; }, "narrow");
    w->grabWindow();
  }
  auto row = [&](int i) {
    return entryNamed(list, "searchResult-" + QString::number(i));
  };
  auto point = [&](int i) {
    return row(i)->mapToScene(QPointF(30, row(i)->height() / 2)).toPoint();
  };
  auto *first = row(0);
  auto *neighbor = row(1);
  auto location = point(0), next = point(1);
  sync("detach");
  for (int n = 0; n < 2; ++n) {
    if (n == 0)
      QTest::mouseDClick(w, Qt::LeftButton, Qt::NoModifier, location);
    else
      QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier, location);
    wait(
        [&] {
          return !model->property("busy").toBool() &&
                 entryNamed(first, "recentRetry-0");
        },
        "missing");
    if (count() != 3 || row(0) != first || row(1) != neighbor ||
        location != point(0) || next != point(1) || index() != 0 ||
        dialog->property("unavailableCount").toInt() != 1 ||
        dialog->property("resolvingUri") != "file:///work/media/target.txt")
      qFatal("moved or neighbor");
  }
  auto *retry = entryNamed(first, "recentRetry-0");
  if (!retry->property("toolTipText")
           .toString()
           .contains(ru ? "Файл не найден" : "File not found"))
    qFatal("missing reason %s",
           qPrintable(retry->property("toolTipText").toString()));
  click(row(2));
  wait(
      [&] {
        auto *failed = entryNamed(row(2), "recentRetry-2");
        return failed &&
               failed->property("toolTipText")
                   .toString()
                   .contains(ru ? "Нет доступа" : "Access denied") &&
               dialog->property("unavailableCount").toInt() == 2;
      },
      "denied");
  if (!w->grabWindow().save("/work/failed.png"))
    qFatal("capture");
  const int before = busy.count();
  sync("attach");
  if (busy.count() != before || !dialog->property("opened").toBool())
    qFatal("automatic retry");
  click(retry);
  wait(
      [&] {
        return !dialog->property("visible").toBool() &&
               view->property("activeDirectoryModel")
                       .value<QObject *>()
                       ->property("selectionLeadUri") ==
                   "file:///work/media/target.txt";
      },
      "retry exact URI");
  fprintf(stderr, "PASS recent detach stable denied attach retry\n");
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
