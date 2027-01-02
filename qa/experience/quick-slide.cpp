#include <QAbstractItemModel>
#include <QElapsedTimer>
#include <QGuiApplication>
#include <QMetaProperty>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTest>
#include <QTimer>
#include <cmath>

static void probe(QQuickWindow *w, QQuickItem *view,
                  QAbstractItemModel *model) {
  auto item = [&](const char *id) { return w->findChild<QQuickItem *>(id); };

  auto *popup = w->findChild<QObject *>("quickView");
  auto *menu = w->findChild<QObject *>("quickSlideMenu");
  auto *opts = item("quickSlideOptions"), *play = item("quickSlide"),
       *canvas = item("quickImageCanvas");
  if (!popup || !menu || !opts || !play || !canvas)
    qFatal("missing objects");
  auto name = [&] { return popup->property("entryName").toString(); };
  auto playing = [&] { return popup->property("playing").toBool(); };
  auto check = [&](bool ok, const char *label) {
    if (ok)
      return;
    fprintf(stderr,
            "FAIL %s name=%s playing=%d remaining=%d ready=%d rows=%d\n", label,
            qPrintable(name()), playing(),
            popup->property("remainingSlides").toInt(),
            canvas->property("ready").toBool(), model->rowCount());
    w->grabWindow().save("/work/fail.png");
    std::exit(1);
  };
  auto wait = [&](auto fn, const char *reason) {
    check(QTest::qWaitFor(fn, 6000), reason);
  };
  auto click = [&](QQuickItem *i) {
    check(i && i->isEnabled() && i->isVisible(), "clickable");
    QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier,
                      i->mapToScene(i->boundingRect().center()).toPoint());
  };
  auto key = [&](Qt::Key k) { QTest::keyClick(w, k); };
  auto broken = qgetenv("SLIDE_MODE") == "broken";
  auto first = broken ? "a.jpg" : "a.JPEG";
  check(QMetaObject::invokeMethod(model, "sortBy", Q_ARG(int, 0),
                                  Q_ARG(bool, false)),
        "sort");
  wait(
      [&] {
        return !model->property("sorting").toBool() &&
               model->property("sortField").toInt() == 0 &&
               !model->property("sortDescending").toBool();
      },
      "sorted");
  int row = 0;
  while (row < model->rowCount() && !model->index(row, 0)
                                         .data(model->roleNames().key("name"))
                                         .toString()
                                         .contains(first))
    ++row;
  check(row < model->rowCount(), "first row");
  key(Qt::Key_Home);
  for (int i = 0; i < row; ++i)
    key(Qt::Key_Down);
  key(Qt::Key_Space);
  wait(
      [&] {
        return popup->property("opened").toBool() && name() == first &&
               (broken ? popup->property("skipFrame").toBool()
                       : canvas->property("ready").toBool());
      },
      "initial");
  auto choose = [&](const char *id) {
    click(opts);
    wait([&] { return menu->property("opened").toBool(); }, "menu open");
    if (!broken)
      check(w->grabWindow().save("/work/menu.png"), "capture");
    auto *choice = item(id);
    check(choice &&
              choice->mapToScene(QPointF(0, 0)).y() <
                  opts->mapToScene(QPointF(0, 0)).y() &&
              std::abs(choice->mapToScene(QPointF(0, 0)).x() -
                       opts->mapToScene(QPointF(0, 0)).x()) < choice->width(),
          "anchored menu");
    click(choice);
    wait([&] { return !menu->property("visible").toBool(); }, "menu closed");
  };
  check(opts->property("text").toString().contains("4"), "default interval");
  choose("quickSlidePhotos");
  check(popup->property("photosOnly").toBool(), "photos");
  choose("quickSeconds-1");
  check(opts->property("text").toString().contains("1") &&
            popup->property("slideSeconds").toInt() == 1,
        "interval");
  const auto *meta = popup->metaObject();
  QSignalSpy changes(
      popup, meta->property(meta->indexOfProperty("entryName")).notifySignal());
  check(changes.isValid(), "observe every preview change");
  QStringList seen;
  QTimer observer;
  QObject::connect(&observer, &QTimer::timeout, &observer, [&] {
    if (seen.isEmpty() || seen.last() != name())
      seen.append(name());
    check(!name().endsWith(".zip") && !name().endsWith(".txt") &&
              name() != "folder",
          "foreign format");
  });
  observer.start(5);
  QElapsedTimer elapsed;
  elapsed.start();
  click(play);
  check(playing(), "start");
  if (broken) {
    wait([&] { return !playing(); }, "bounded termination");
    check(seen.count("c.png") == 1 && seen.count("a.jpg") <= 1 &&
              popup->property("remainingSlides").toInt() == 0 &&
              changes.count() == 1 && name() == "c.png",
          "single traversal");
  } else {
    auto ready = [&](const char *file) {
      return name() == file && canvas->property("ready").toBool();
    };
    wait([&] { return ready("d.png"); }, "skip archive directory and corrupt");
    check(elapsed.elapsed() >= 850 && elapsed.elapsed() < 3000,
          "one second dwell");
    wait([&] { return ready("e.bmp"); }, "third frame");
    wait([&] { return ready("a.JPEG"); }, "wrap");
    check(changes.count() == 4 &&
              seen ==
                  QStringList{"a.JPEG", "c.png", "d.png", "e.bmp", "a.JPEG"},
          "only expected frames");
    QWindow peer;
    peer.resize(60, 60);
    peer.show();
    peer.requestActivate();
    wait([&] { return !w->isActive() && !playing(); }, "pause");
    peer.close();
    w->requestActivate();
    wait([&] { return w->isActive(); }, "focus");
    check(!playing() && name() == first, "paused on return");
  }
  observer.stop();
  fprintf(stderr, "PASS quick slide %s %s\n", qgetenv("SLIDE_MODE").constData(),
          qPrintable(seen.join(",")));
  key(Qt::Key_Escape);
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
              QDir("/work/home")
                  .entryList({"*"}, QDir::AllEntries | QDir::NoDotAndDotDot)
                  .size())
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
