#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <cmath>

static void probe(QQuickWindow *w, QQuickItem *view,
                  QAbstractItemModel *model) {
  auto item = [&](const char *id) { return w->findChild<QQuickItem *>(id); };
  auto *canvas = item("quickImageCanvas"), *img = item("quickViewImage"),
       *fit = item("quickFit"), *one = item("quickActualSize"),
       *plus = item("quickZoomIn"), *minus = item("quickZoomOut");
  auto *popup = w->findChild<QObject *>("quickView"),
       *preview = w->findChild<QObject *>("previewModel");
  if (!canvas || !img || !fit || !one || !plus || !minus || !popup || !preview)
    qFatal("missing objects");
  auto val = [&](const char *k) { return canvas->property(k).toDouble(); };
  auto require = [&](bool ok, const char *label) {
    if (ok)
      return;
    fprintf(stderr,
            "FAIL %s file=%s kind=%s ready=%d size=%.1fx%.1f native=%.1fx%.1f "
            "factor=%.3f x=%.1f y=%.1f DPR=%.2f\n",
            label, qPrintable(popup->property("entryName").toString()),
            qPrintable(preview->property("kind").toString()),
            canvas->property("ready").toBool(), img->width(), img->height(),
            img->implicitWidth(), img->implicitHeight(), val("factor"),
            val("contentX"), val("contentY"), w->devicePixelRatio());
    w->grabWindow().save("/work/fail.png");
    std::exit(1);
  };
  auto wait = [&](auto fn, const char *label) {
    require(QTest::qWaitFor(fn, 6000), label);
  };
  auto key = [&](Qt::Key k) { QTest::keyClick(w, k); };
  auto click = [&](QQuickItem *i) {
    require(i->isVisible() && i->isEnabled(), "enabled button");
    QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier,
                      i->mapToScene(i->boundingRect().center()).toPoint());
  };
  auto at = [&](const char *file) {
    return popup->property("entryName").toString() == file &&
           popup->property("opened").toBool() &&
           !preview->property("busy").toBool();
  };
  auto ready = [&] { return canvas->property("ready").toBool(); };
  auto fitted = [&] {
    return ready() && !one->property("checked").toBool() && val("zoom") == 1 &&
           val("contentX") == 0 && val("contentY") == 0 &&
           img->width() <= canvas->width() + 1 &&
           img->height() <= canvas->height() + 1;
  };
  const auto dpr = w->devicePixelRatio();
  w->setWidth(650);
  require(std::abs(dpr - qgetenv("QT_SCALE_FACTOR").toDouble()) < 0.01, "DPR");
  require(QMetaObject::invokeMethod(model, "sortBy", Q_ARG(int, 0),
                                    Q_ARG(bool, false)),
          "sort");
  wait(
      [&] {
        return !model->property("sorting").toBool() &&
               model->index(0, 0)
                   .data(model->roleNames().key("name"))
                   .toString()
                   .contains("a.png");
      },
      "order");
  key(Qt::Key_Home);
  key(Qt::Key_Space);
  wait([&] {
    auto *flight = popup->property("flight").value<QObject *>();
    return flight && !flight->property("running").toBool() &&
           popup->property("opened").toBool() && at("a.png") && fitted();
  }, "fit after opening transition");
  auto point = [&] {
    return img
        ->mapToScene(
            QPointF(img->width() * 1370 / 1440, img->height() * 82 / 900))
        .toPoint();
  };
  const QPoint focus = point();
  auto tap = [&](QPoint p) {
    QTest::mouseDClick(w, Qt::LeftButton, Qt::NoModifier, p);
  };
  auto actual = [&] {
    return one->property("checked").toBool() &&
           std::abs(img->width() * dpr - 1440) < 1 &&
           std::abs(img->height() * dpr - 900) < 1;
  };
  tap(focus);
  wait(actual, "pixel mapping");
  auto marker = point();
  require((marker - focus).manhattanLength() <= 4, "cursor anchor");
  auto frame = w->grabWindow();
  auto pixel = frame.pixelColor((QPointF(marker) * dpr).toPoint());
  require(pixel.red() > 140 && pixel.green() < 110 &&
              frame.save("/work/actual.png"),
          "red marker");
  // Verify the exact glyph mask, not just the bounding box of the marker.
  const QImage original("/work/home/a.png");
  auto sameMask = [&](QPoint topLeft) {
    for (int y = 0; y < 18; y++)
      for (int x = 0; x < 55; x++) {
        const auto p = topLeft + QPoint(x, y);
        if (!frame.rect().contains(p) ||
            (frame.pixelColor(p).green() > 145) !=
                (original.pixelColor(1332 + x, 72 + y).green() > 145))
          return false;
      }
    return true;
  };
  auto origin =
      (img->mapToScene(QPointF(0, 0)) * dpr).toPoint() + QPoint(1332, 72);
  bool found = false;
  for (int dx = -1; dx <= 1; dx++)
    for (int dy = -1; dy <= 1; dy++)
      found |= sameMask(origin + QPoint(dx, dy));
  require(found, "native text pixels");
  tap(marker);
  wait(fitted, "double fit");
  click(plus);
  wait([&] { return val("zoom") > 1; }, "zoom in");
  click(minus);
  wait(fitted, "zoom out");
  QTest::keyClick(w, Qt::Key_Equal, Qt::ControlModifier);
  wait([&] { return val("zoom") > 1; }, "keyboard zoom");
  QTest::keyClick(w, Qt::Key_Minus, Qt::ControlModifier);
  wait(fitted, "keyboard zoom out");
  QTest::keyClick(w, Qt::Key_1, Qt::ControlModifier);
  wait(actual, "keyboard actual size");
  QTest::keyClick(w, Qt::Key_0, Qt::ControlModifier);
  wait(fitted, "keyboard fit");
  click(one);
  wait(actual, "button actual");
  const auto start =
      canvas->mapToScene(canvas->boundingRect().center()).toPoint();
  const auto initial = val("contentX");
  QTest::keyClick(w, Qt::Key_Left, Qt::ShiftModifier);
  wait([&] { return val("contentX") < initial && at("a.png"); },
       "keyboard pan");
  const auto x = val("contentX");
  QTest::mousePress(w, Qt::LeftButton, Qt::NoModifier, start);
  for (int i = 1; i <= 5; ++i)
    QTest::mouseMove(w, start - QPoint(16 * i, 0), 15);
  QTest::mouseRelease(w, Qt::LeftButton, Qt::NoModifier, start - QPoint(80, 0));
  wait([&] { return val("contentX") > x + 15; }, "drag");
  click(fit);
  wait(fitted, "fit button");
  click(one);
  wait(actual, "before navigation");
  key(Qt::Key_Right);
  wait([&] { return at("b.png") && fitted(); }, "new file fit");
  require(img->implicitWidth() * dpr <= 1600.01 &&
              img->implicitHeight() * dpr <= 1200.01,
          "decode bound");
  // Exercise the UI branch for a Qt texture decode failure independently of the helper.
  require(popup->setProperty("imageFailed", true), "inject Qt image error");
  wait([&] {
    auto *external = item("quickViewExternal");
    return external && external->isVisible() && external->isEnabled();
  }, "external action after Qt image error");
  require(popup->setProperty("imageFailed", false), "clear Qt image error");
  wait(fitted, "fit after recovery");
  click(plus);
  key(Qt::Key_Right);
  auto off = [&] {
    return !canvas->isVisible() && !fit->isVisible() && !one->isVisible() &&
           !plus->isVisible() && !minus->isVisible();
  };
  wait(
      [&] {
        return at("c.txt") && item("quickViewText")->isVisible() && off();
      },
      "text");
  key(Qt::Key_Right);
  wait(
      [&] {
        return at("d.mp4") && preview->property("kind").toString() == "video" &&
               item("quickViewVideo") && item("quickViewVideo")->isVisible() &&
               off();
      },
      "video");
  key(Qt::Key_Escape);
  wait([&] { return view->hasActiveFocus(); }, "close");
  fprintf(
      stderr,
      "PASS quick zoom DPR=%.2f anchor buttons drag reset decode text video\n",
      dpr);
  qApp->quit();
}
static void setup() {
  qunsetenv("LD_PRELOAD");
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      auto *view = w ? w->findChild<QQuickItem *>("folderView") : nullptr;
      auto *folder =
          w ? w->findChild<QAbstractItemModel *>("folderModel") : nullptr;
      if (!folder || folder->property("busy").toBool() ||
          folder->property("sorting").toBool() ||
          folder->property("refreshing").toBool() ||
          folder->rowCount() !=
              QDir("/work/home").entryList({"*"}, QDir::Files).size())
        continue;
      if (view && w->isVisible() && view->hasActiveFocus()) {
        timer->stop();
        probe(w, view, folder);
        return;
      }
    }
  });
  timer->start(50);
}
Q_COREAPP_STARTUP_FUNCTION(setup)
