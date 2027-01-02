#include <QAbstractItemModel>
#include <QFile>
#include <QGuiApplication>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTest>
#include <QTimer>
#include <cstdlib>
static void check(bool ok, const char *why) {
  if (!ok) {
    fprintf(stderr, "FAIL properties %s\n", why);
    for (auto *window : QGuiApplication::allWindows())
      if (auto *w = qobject_cast<QQuickWindow *>(window); w && w->isVisible())
        w->grabWindow().save("/work/failure.png");
    std::exit(1);
  }
}
static void probe(QQuickWindow *w, QQmlEngine *) {
  auto item = [&](const char *name) {
    auto i = w->findChild<QQuickItem *>(name);
    check(i, name);
    return i;
  };
  auto frame = [&] {
    for (int n = 0; n < 3; n++) {
      QSignalSpy spy(w, &QQuickWindow::frameSwapped);
      w->update();
      check(QTest::qWaitFor([&] { return spy.count() > 0; }, 2000), "frame");
    }
  };
  auto rect = [](QQuickItem *i) {
    return i->mapRectToScene(i->boundingRect());
  };
  auto click = [&](QQuickItem *i) {
    QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier,
                      rect(i).center().toPoint());
    frame();
  };
  w->resize(1024, 600);
  frame();
  auto d = w->findChild<QObject *>("propertiesDialog");
  auto m = w->findChild<QObject *>("propertiesModel");
  check(d && m && w->size() == QSize(1024, 600), "dialog/window");
  auto wait = [&](auto predicate, const char *what) {
    check(QTest::qWaitFor(predicate, 5000), what);
    frame();
  };
  auto grab = [&](QString label) {
    auto close = item("propertiesClose");
    check(close->isVisible() && close->isEnabled() &&
              QRectF(0, 0, 1024, 600).contains(rect(close)),
          "close");
    check(w->grabWindow().save("/work/" + label + ".png"), "grab");
  };
  auto close = [&] {
    click(item("propertiesClose"));
    wait([&] { return !d->property("visible").toBool(); }, "closed");
  };
  auto *model = w->findChild<QAbstractItemModel *>("folderModel");
  auto *view = item("folderView");
  wait([&] { return model && model->rowCount() == 1; }, "listing");
  QTest::keyClick(w, Qt::Key_Home);
  wait([&] { return view->property("currentIndex").toInt() == 0; }, "focus");
  QTest::keyClick(w, Qt::Key_Return, Qt::AltModifier);
  wait(
      [&] {
        return d->property("opened").toBool() && !m->property("busy").toBool();
      },
      "ready");
  auto press = [&](const char *id) {
    auto *button = item(id);
    check(button->isVisible() && button->isEnabled() &&
              QRectF(0, 0, w->width(), w->height()).contains(rect(button)),
          id);
    click(button);
  };
  auto result = [&](const char *expected) {
    wait([&] { return !m->property("versionBusy").toBool(); }, "worker");
    auto actual = m->property("versionResult").toString();
    fprintf(stderr, "expected=%s actual=%s rows=%s\n", expected,
            qPrintable(actual), qPrintable(m->property("versions").toString()));
    check(actual == expected, expected);
  };
  auto bytes = [](const char *path) {
    QFile f(path);
    check(f.open(QIODevice::ReadOnly), path);
    return f.readAll();
  };
  check(m->property("versions").toString().isEmpty(), "opt-in");
  press("previousVersions");
  result("found");
  check(item("versionInfo")->property("text").toString().contains("12"),
        "latest");
  press("compareVersion");
  result("different");
  grab("different");
  const auto latest = item("versionInfo")->property("text").toString();
  press("versionInfo");
  auto *timeline = item("snapshotTimeline");
  wait([&] { return timeline->hasActiveFocus() &&
                    timeline->property("count").toInt() == 3; }, "accessible snapshots only");
  grab("timeline");
  QTest::keyClick(w, Qt::Key_Down);
  QTest::keyClick(w, Qt::Key_Escape);
  wait([&] { return !timeline->isVisible() && item("versionInfo")->hasActiveFocus(); },
       "escape restores focus");
  check(item("versionInfo")->property("text") == latest && item("versionStatus")->isVisible(),
        "escape preserved comparison");
  press("versionInfo");
  wait([&] { return timeline->hasActiveFocus(); }, "keyboard timeline");
  QTest::keyClick(w, Qt::Key_Down);
  QTest::keyClick(w, Qt::Key_Down);
  wait([&] { return timeline->property("currentIndex").toInt() == 2; }, "third entry");
  QTest::keyClick(w, Qt::Key_Return);
  wait([&] { return !timeline->isVisible() &&
                    item("versionInfo")->property("text") != latest; }, "jump to oldest");
  check(!item("versionStatus")->isVisible() && !item("olderVersion")->isEnabled(),
        "stale result hidden");
  press("versionInfo");
  wait([&] { return timeline->hasActiveFocus() &&
                    timeline->property("currentIndex").toInt() == 2; }, "resume selection");
  auto *content = timeline->property("contentItem").value<QQuickItem *>();
  check(content, "timeline content");
  QQuickItem *first = nullptr;
  for (auto *child : content->childItems())
    if (child->property("text").toString() == latest)
      first = child;
  check(first && first->isVisible(), "latest entry");
  click(first);
  wait([&] { return !timeline->isVisible() && item("versionInfo")->property("text") == latest; },
       "pointer jump to latest");
  press("olderVersion");
  press("compareVersion");
  result("equal");
  press("newerVersion");
  check(QFile::remove("/work/.snapshots/12/snapshot/home/note #1.txt"),
        "remove");
  press("restoreVersion");
  result("failed");
  check(!QFile::exists("/work/home/restored-12-note #1.txt"), "no replay");
  grab("missing");
  press("refreshVersions");
  result("found");
  press("olderVersion");
  press("restoreVersion");
  result("saved:restored-4-note #1.txt");
  check(bytes("/work/home/restored-4-note #1.txt") == "saved",
        "restored bytes");
  grab("restored");
  QFile copy("/work/home/restored-4-note #1.txt");
  check(copy.open(QIODevice::WriteOnly) && copy.write("edited") == 6,
        "edit copy");
  copy.close();
  press("restoreVersion");
  result("failed");
  check(bytes("/work/home/restored-4-note #1.txt") == "edited" &&
            bytes("/work/home/note #1.txt") == "today",
        "both intact");
  check(QFile::rename("/work/.snapshots", "/work/offline"), "provider offline");
  press("refreshVersions");
  result("empty");
  check(!item("restoreVersion")->isVisible(), "no stale actions");
  grab("empty");
  check(QMetaObject::invokeMethod(m, "calculateChecksum"), "checksum API");
  wait([&] { return m->property("checksum").toString() == "b7c00b88"; },
       "original CRC32C");
  close();
  fprintf(stderr, "PASS E09 Snapper compare missing restore collision\n");
  qApp->quit();
}
static void setup() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      if (!w || !w->isVisible())
        continue;
      auto *view = w->findChild<QQuickItem *>("folderView");
      if (view && view->hasActiveFocus() && qmlEngine(view)) {
        timer->stop();
        probe(w, qmlEngine(view));
        return;
      }
    }
  });
  timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(setup)
