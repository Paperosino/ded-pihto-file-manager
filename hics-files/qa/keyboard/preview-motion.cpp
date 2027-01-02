// REQ-KBD-131, REQ-THM-154. Only key events change application state.
#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QSignalSpy>
#include <QTimer>
#include <QElapsedTimer>
#include <QImage>
#include <limits>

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
  QList<QImage> frames;
  QElapsedTimer clock;
  QTimer recorder;
  recorder.setTimerType(Qt::PreciseTimer);
  auto capture = [&] {
    if (frames.size() >= 90) return;
    auto image = w->grabWindow();
    if (image.isNull()) qFatal("Missing scene");
    fprintf(stderr, "sample %lld %lld rect %.1f %.1f %.1f %.1f progress %.3f live %d\n",
            static_cast<long long>(frames.size()), static_cast<long long>(clock.elapsed()),
            rect().x(), rect().y(), rect().width(), rect().height(),
            flight->property("blend").toDouble(), flight->property("liveTransfer").toBool());
    frames.append(image);
  };
  QObject::connect(&recorder, &QTimer::timeout, &recorder, capture);
  auto frame = [&](const char *name) {
    auto pixels = w->grabWindow();
    if (pixels.isNull() || !pixels.save(QString("/work/%1.png").arg(name)))
      qFatal("Failed to capture preview");
    if (!moving())
      return;
    auto *source = flight->property("sourceVisual").value<QQuickItem *>();
    auto *target = flight->property("targetVisual").value<QQuickItem *>();
    if (!source || !target || !flight->property("liveTransfer").toBool() ||
        source->property("entryUri") != preview->property("entryUri") ||
        flight->property("showingPlaceholder").toBool())
      qFatal("Missing live endpoints");
    auto bounds = rect();
    auto color = flight->property("surfaceColor").value<QColor>();
    int matched = 0;
    for (int i = 1; i <= 9; ++i) {
      auto point =
          QPointF(bounds.x() + bounds.width() * i / 10., bounds.y() + 30);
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
#include "../ux-motion/inspector.inc"
#include "../ux-motion/flight.inc"
  if (qEnvironmentVariableIsSet("HICS_RECORD_MORPH")) {
    clock.start();
    capture();
    recorder.start(16);
  }
  key(Qt::Key_Space);
  auto source = flight->property("sourceRect").toRectF();
  auto target = flight->property("targetRect").toRectF();
  qInfo() << "flight" << source << target << uri() << moving()
          << flight->property("fading");
  if (source.isEmpty() || target.isEmpty() || !uri().endsWith("/a.txt") ||
      flight->property("showingPlaceholder").toBool())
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
  // Sample the synchronous key reaction without QtTest pumping animation
  // frames between press and release (especially during PNG recording).
  auto dispatch = [&](Qt::Key k) {
    for (auto type : {QEvent::KeyPress, QEvent::KeyRelease}) {
      QKeyEvent event(type, k, Qt::NoModifier);
      QCoreApplication::sendEvent(w, &event);
    }
  };
  const auto beforeChange = rect();
  dispatch(Qt::Key_Right);
  if (!moving() || qAbs(rect().height() - beforeChange.height()) > 60)
    qFatal("Interrupted flight snapped to the destination");
  expect(
      [&] {
        return uri().endsWith("/b.txt") && body("Beta") && !moving() &&
               preview->property("opacity").toDouble() == 1;
      },
      "new result after pending read");
  frame("beta");
  const auto beta = w->grabWindow();
  key(Qt::Key_Left);
  expect([&] { return uri().endsWith("/a.txt") && body("Alpha"); },
         "previous file");
  QSignalSpy rendered(w, &QQuickWindow::frameSwapped);
  w->update();
  expect([&] { return !rendered.isEmpty(); }, "Alpha presented");
  rendered.clear();
  w->update();
  expect([&] { return !rendered.isEmpty(); }, "Alpha texture presented");
  auto *bg = preview->property("background").value<QQuickItem *>();
  if (!bg || bg->window() != w || !preview->property("activeFocus").toBool() ||
      flight->property("liveTransfer").toBool())
    qFatal("Preview lost its window or did not finish handing off");
  frame("alpha");
  const auto alpha = w->grabWindow();
  dispatch(Qt::Key_Escape);
  if (!moving() || !flight->property("liveTransfer").toBool())
    qFatal("Expected an active return at Escape");
  const auto returning = w->grabWindow();
  returning.save("/work/return.png");
  const auto offset = (rect().center() - target.center()).toPoint();
  // Compare only pixels distinguishing the two document headings and
  // bodies. Ignore the rest of the chrome and the shifting dim layer.
  expect(
      [&] {
        return moving() && rect().height() > source.height() + 80 &&
               rect().height() < source.height() + 160 &&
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
  auto distance = [&](const QImage &reference, int top, int bottom) {
    auto best = std::numeric_limits<qint64>::max();
    const auto origin = target.topLeft().toPoint();
    for (int dy = -12; dy <= 12; ++dy)
      for (int dx = -12; dx <= 12; ++dx) {
        qint64 error = 0;
        for (int y = top; y < bottom; ++y)
          for (int x = 20; x < 110; ++x) {
            const auto pt = origin + QPoint(x, y);
            if (alpha.pixel(pt) != beta.pixel(pt))
              error += qAbs(qGray(reference.pixel(pt)) -
                            qGray(returning.pixel(pt + offset + QPoint(dx, dy))));
          }
        best = qMin(best, error);
      }
    return best;
  };
  if (distance(alpha, 24, 80) >= distance(beta, 24, 80) ||
      distance(alpha, 105, 145) >= distance(beta, 105, 145))
    qFatal("Return texture did not follow the latest file");
  if (recorder.isActive()) {
    recorder.stop();
    capture();
    if (frames.size() < 5) qFatal("Too few frames");
    for (int i = 0; i < frames.size(); ++i)
      if (!frames[i].save(QString("/work/frame-%1.png").arg(i, 3, 10, QChar('0'))))
        qFatal("Failed to save frame");
  }
  // Exercise an idle host as well as the immediate reversal above.
  QTest::qWait(1500);
  key(Qt::Key_Space);
  expect([&] { return moving() && flight->property("liveTransfer").toBool() &&
                       rect().height() > source.height() + 40 &&
                       rect().height() < target.height() - 40; }, "reopen after idle");
  expect([&] { return !moving() && preview->property("opened").toBool(); }, "settled after idle");
  key(Qt::Key_Escape);
  expect([&] { return !moving() && !preview->property("visible").toBool()
                       && view->hasActiveFocus(); }, "returned after idle");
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
