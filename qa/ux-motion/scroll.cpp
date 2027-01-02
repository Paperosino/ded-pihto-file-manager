#include <QAbstractItemModel>
#include <QElapsedTimer>
#include <QGuiApplication>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>

namespace {
void exercise(QQuickWindow *w) {
  auto wait = [](auto ready, const char *stage) {
    if (!QTest::qWaitFor(ready, 15000))
      qFatal("timeout %s", stage);
  };
  auto viewport = [&](const char *name) {
    for (auto *v : w->findChildren<QQuickItem *>(name))
      if (v->isVisible() && v->property("count").toInt() == 10000)
        return v;
    return static_cast<QQuickItem *>(nullptr);
  };
  wait([&] { return viewport("listViewport") && w->isActive(); }, "list");
  auto *v = viewport("listViewport");
  auto *content = v->property("contentItem").value<QQuickItem *>();
  if (!content)
    qFatal("missing content");
  int moves = 0, low = 10000, high = -1;
  auto sample = [&] {
    for (auto *r : content->childItems()) {
      bool ok = false;
      int index = r->property("index").toInt(&ok);
      if (!ok || index < 0 || !r->isVisible() ||
          r->y() + r->height() <= -content->y() ||
          r->y() >= v->height() - content->y())
        continue;
      low = qMin(low, index);
      high = qMax(high, index);
    }
  };
  sample();
  fprintf(stderr, "UX scroll_begin\n");
  auto connection = QObject::connect(w, &QQuickWindow::afterAnimating, w, [&] {
    sample();
    if (moves >= 600)
      return;
    int phase = (++moves) % 400;
    double fraction = qMin(phase, 400 - phase) / 200.;
    double range = v->property("contentHeight").toDouble() - v->height();
    v->setProperty("contentY",
                   v->property("originY").toDouble() + fraction * range);
  });
  v->setProperty("contentY", v->property("originY").toDouble() + 1);
  wait([&] { return moves == 600 && high == 9999 && low == 0; }, "full sweep");
  QObject::disconnect(connection);
  fprintf(stderr, "UX scroll_end %d %d %d\n", moves, low, high);
  QTest::keyClick(w, Qt::Key_Home, Qt::ControlModifier);
  QElapsedTimer timer;
  timer.start();
  QTest::keyClick(w, Qt::Key_1, Qt::ControlModifier);
  wait([&] { return viewport("gridViewport") != nullptr; }, "grid");
  auto *grid = viewport("gridViewport");
  auto *tiles = grid->property("contentItem").value<QQuickItem *>();
  if (!tiles)
    qFatal("missing grid content");
  wait(
      [&] {
        int ready = 0;
        for (auto *r : tiles->childItems()) {
          if (!r->isVisible() || r->y() < -tiles->y() ||
              r->y() + r->height() > grid->height() - tiles->y())
            continue;
          auto *img = r->findChild<QQuickItem *>("gridCachedThumbnail");
          if (img && img->isVisible() && img->property("ready").toBool() &&
              img->opacity() > .95)
            ++ready;
        }
        return ready >= 8;
      },
      "eight ready thumbnails");
  fprintf(stderr, "UX thumbnails %lld\n", timer.nsecsElapsed());
  if (!w->grabWindow().save("/work/grid.png"))
    qFatal("missing grid frame");
  fprintf(stderr, "PASS preview 10000 rows 600 moves 8 thumbnails\n");
  qApp->quit();
}
void start() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      if (!w || !w->isVisible() ||
          !w->findChild<QAbstractItemModel *>("folderModel"))
        continue;
      timer->stop();
      exercise(w);
      break;
    }
  });
  timer->start(100);
}
} // namespace
Q_COREAPP_STARTUP_FUNCTION(start)
