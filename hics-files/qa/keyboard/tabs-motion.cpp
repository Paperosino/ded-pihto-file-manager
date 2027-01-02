// HM-DPF-006. Three tabs deliberately have identical URIs.
#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QJSValue>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>

static void run(QQuickWindow *w, QAbstractItemModel *) {
  auto *bar = w->findChild<QQuickItem *>("locationTabBar");
  auto *marker = w->findChild<QQuickItem *>("tabMotionMarker");
  if (!bar || !marker)
    qFatal("no strip");
  auto *pos = bar->property("markerPosition").value<QObject *>();
  auto *span = bar->property("markerWidth").value<QObject *>();
  if (!pos || !span)
    qFatal("no channels");
  auto keys = [&] {
    QList<int> values;
    for (auto item :
         w->property("jumpLists").value<QJSValue>().toVariant().toList())
      values.append(item.toMap()["key"].toInt());
    return values;
  };
  auto wait = [&](auto check, const char *label) {
    if (QTest::qWaitFor(check, 5000))
      return;
    qCritical() << label << keys() << bar->property("dropIndex")
                << w->property("activeTab") << pos->property("value")
                << span->property("value") << w->activeFocusItem();
    w->grabWindow().save("/work/error.png");
    std::exit(1);
  };
  auto tab = [&](int i) {
    QQuickItem *t = nullptr;
    QMetaObject::invokeMethod(bar, "itemAt", qReturnArg(t), Q_ARG(int, i));
    return t;
  };
  auto settled = [&](int count, int selected) {
    return w->property("canReceiveTab").toBool() &&
           bar->property("count").toInt() == count &&
           w->property("activeTab").toInt() == selected &&
           bar->property("dropIndex").toInt() == -1 && marker->isVisible() &&
           marker->width() > 0 &&
           span->property("value").toDouble() == 1.0 / count &&
           pos->property("value").toDouble() == (selected + 0.5) / count &&
           tab(selected) &&
           qAbs(marker->mapToScene(marker->boundingRect().center()).x() -
                tab(selected)
                    ->mapToScene(tab(selected)->boundingRect().center())
                    .x()) < 2;
  };
  bool moving = false;
  auto watch = QObject::connect(w, &QQuickWindow::afterAnimating, w, [&] {
    const double value = pos->property("value").toDouble();
    moving |= value > 0.5 && value < 0.75;
  });
  wait([&] { return w->property("canReceiveTab").toBool(); }, "ready");
  for (int i : {1, 2}) {
    QTest::keyClick(w, Qt::Key_T, Qt::ControlModifier);
    wait([&] { return settled(i + 1, i); }, "open");
  }
  const auto original = keys();
  const bool reduced = qEnvironmentVariableIntValue("HICS_FM_REDUCED_MOTION") == 1;
  if (moving == reduced || original.size() != 3 ||
      QSet<int>(original.begin(), original.end()).size() != 3)
    qFatal("motion or identity");
  for (bool cancel : {true, false}) {
    auto center = [&](int i) {
      auto *t = tab(i);
      return t->mapToScene(t->boundingRect().center()).toPoint();
    };
    auto start = center(2), end = center(0);
    QTest::mouseMove(w, start);
    QTest::mousePress(w, Qt::LeftButton, Qt::NoModifier, start);
    QTest::mouseMove(w, start - QPoint(40, 0));
    QTest::mouseMove(w, end);
    wait(
        [&] {
          return bar->property("dropIndex").toInt() == 0 &&
                 pos->property("value").toDouble() == 0.5 / 3;
        },
        "hover");
    if (cancel)
      QTest::keyClick(w, Qt::Key_Escape);
    QTest::mouseRelease(w, Qt::LeftButton, Qt::NoModifier, end);
    wait([&] { return settled(3, cancel ? 2 : 0); }, "release");
    auto expected = original;
    if (!cancel)
      expected.move(2, 0);
    if (keys() != expected)
      qFatal("order");
  }
  if (!w->grabWindow().save("/work/moved.png"))
    qFatal("frame");
  const auto moved = keys();
  QTest::keyClick(w, Qt::Key_W, Qt::ControlModifier);
  wait([&] { return settled(2, 0) && keys() == moved.mid(1); }, "close");
  QTest::keyClick(w, Qt::Key_T, Qt::ControlModifier | Qt::ShiftModifier);
  wait([&] { return settled(3, 0) && keys() == moved; }, "restore");
  QObject::disconnect(watch);
  fprintf(stderr, "PASS tabs motion open cancel drag reorder close restore\n");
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
