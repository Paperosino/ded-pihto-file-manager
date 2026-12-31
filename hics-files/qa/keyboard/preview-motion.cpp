// REQ-KBD-131, REQ-THM-154. Only key events change application state.
#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>

static void run(QQuickWindow *w, QAbstractItemModel *model) {
  auto *view = w->findChild<QQuickItem *>("folderView");
  auto *preview = w->findChild<QObject *>("quickView");
  if (!view || !preview)
    qFatal("Missing folder view or quick view");
  auto expect = [&](auto condition, const char *label) {
    if (!QTest::qWaitFor(condition, 8000)) {
      qCritical() << "FAIL" << label << w->activeFocusItem()
                  << preview->property("entryUri")
                  << preview->property("bodyText")
                  << preview->property("opened") << model->property("location");
      std::exit(1);
    }
  };
  auto *flight = preview->property("flight").value<QObject *>();
  if (!flight)
    qFatal("Missing motion proxy");
  auto moving = [&] { return flight->property("running").toBool(); };
  auto rect = [&] { return flight->property("windowRect").toRectF(); };
  auto frame = [&](const char *name) {
    auto pixels = w->grabWindow();
    if (pixels.isNull() || !pixels.save(QString("/work/%1.png").arg(name)))
      qFatal("Failed to capture preview");
    if (!moving())
      return;
    auto bounds = rect();
    auto color = flight->property("surfaceColor").value<QColor>();
    int matched = 0;
    for (int i = 1; i <= 9; ++i) {
      auto point =
          QPointF(bounds.x() + bounds.width() * i / 10., bounds.center().y());
      if (pixels.pixelColor((point * pixels.devicePixelRatio()).toPoint()) ==
          color)
        ++matched;
    }
    fprintf(stderr, "%s %.1f %.1f %.1f %.1f pixels %d\n", name, bounds.x(),
            bounds.y(), bounds.width(), bounds.height(), matched);
    if (matched < 5)
      qFatal("Missing proxy surface");
  };
  auto uri = [&] { return preview->property("entryUri").toString(); };
  auto key = [&](Qt::Key k) { QTest::keyClick(w, k); };
  auto body = [&](const char *text) {
    auto *item = w->findChild<QQuickItem *>("quickViewText");
    return item && item->isVisible() &&
           item->property("text").toString() == text &&
           !preview->property("waitingForFrame").toBool() &&
           flight->property("motionKey").toString() == uri();
  };
  expect(
      [&] {
        return view->hasActiveFocus() && model->rowCount() == 2 &&
               view->property("currentIndex").toInt() == 0;
      },
      "two files");
  key(Qt::Key_Space);
  auto source = flight->property("sourceRect").toRectF();
  auto target = flight->property("targetRect").toRectF();
  qInfo() << "flight" << source << target << uri() << moving()
          << flight->property("fading");
  if (source.isEmpty() || target.isEmpty() || !uri().endsWith("/a.txt") ||
      !flight->property("showingPlaceholder").toBool())
    qFatal("Missing card");
  expect(
      [&] {
        return moving() && rect().height() > source.height() + 80 &&
               rect().height() < target.height() - 2 &&
               !flight->property("fading").toBool();
      },
      "outbound");
  frame("outbound");
  key(Qt::Key_Space);
  if (preview->property("visible").toBool() || !moving() ||
      !view->hasActiveFocus())
    qFatal("Second Space did not reverse");
  key(Qt::Key_Space);
  if (!preview->property("opened").toBool() ||
      !preview->property("waitingForFrame").toBool())
    qFatal("Third Space did not start a pending read");
  key(Qt::Key_Right);
  expect(
      [&] {
        return uri().endsWith("/b.txt") && body("Beta") && !moving() &&
               preview->property("opacity").toDouble() == 1;
      },
      "new result after pending read");
  frame("beta");
  key(Qt::Key_Left);
  expect([&] { return uri().endsWith("/a.txt") && body("Alpha"); },
         "previous file");
  key(Qt::Key_Escape);
  expect(
      [&] {
        return moving() && rect().height() > source.height() + 80 &&
               rect().height() < target.height() - 2 &&
               !flight->property("fading").toBool();
      },
      "inbound");
  frame("inbound");
  expect(
      [&] {
        return !moving() && view->hasActiveFocus() &&
               !preview->property("visible").toBool() &&
               view->property("currentIndex").toInt() == 0 &&
               flight->property("sourceVisible").toBool();
      },
      "restored card");
  fprintf(stderr,
          "PASS preview motion Space x3 Right pending Left Escape focus\n");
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
