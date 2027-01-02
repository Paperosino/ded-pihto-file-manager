#include <QAbstractItemModel>
#include <QClipboard>
#include <QGuiApplication>
#include <QUrl>
#include <QPointer>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTest>
#include <QTimer>
#include <array>
#include <cstdlib>
static void check(bool ok, const char *why) {
  if (!ok) {
    fprintf(stderr, "FAIL properties %s\n", why);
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
  auto next = [&](int page) {
    QTest::keyClick(w, Qt::Key_Tab, Qt::ControlModifier);
    wait([&] { return d->property("page").toInt() == page; }, "page");
  };
  auto visible = [&](QQuickItem *i) {
    auto scroll = item("propertiesScroll");
    auto flick = scroll->property("contentItem").value<QQuickItem *>();
    check(flick, "flick");
    flick->setProperty(
        "contentY",
        qBound(0.,
               flick->property("contentY").toDouble() + rect(i).center().y() -
                   rect(scroll).center().y(),
               qMax(0., flick->property("contentHeight").toDouble() -
                            flick->height())));
    frame();
    check(i->isVisible() && rect(scroll).contains(rect(i).center()),
          "reachable");
  };
  for (QString name : {"file", "folder", "link", "dav:host=fixture"}) {
    fprintf(stderr, "case %s\n", qPrintable(name));
    bool cloud = name.startsWith("dav:");
    auto uri = (cloud ? "file:///work/run/gvfs/" : "file:///work/home/") + name;
    QSignalSpy measurements(m, SIGNAL(measuringChanged()));
    check(measurements.isValid(), "measurement observer");
    check(QMetaObject::invokeMethod(d, "showFor", Q_ARG(QVariant, uri),
                                    Q_ARG(QVariant, name)),
          "show");
    wait(
        [&] {
          return d->property("opened").toBool() &&
                 !m->property("busy").toBool();
        },
        "ready");
    check(m->property("error").toString().isEmpty() &&
              m->property("requestedUri").toString() == uri,
          "inspect");
    QString usage, allocation;
    if (name == "folder") {
      wait([&] {
        return !m->property("measuring").toBool() &&
               !m->property("usage").toString().isEmpty();
      }, "automatic folder measurement");
      usage = m->property("usage").toString();
      auto label = item("folderUsage");
      check(d->property("page").toInt() == 0 && measurements.count() == 2 &&
                usage.toULongLong() > 0 && label->isVisible() &&
                rect(item("propertiesScroll")).contains(rect(label)) &&
                label->property("text").toString().contains(QLocale().toString(usage.toULongLong())),
            "automatic total visible in overview");
    } else {
      check(measurements.isEmpty() && !m->property("measuring").toBool() &&
                m->property("usage").toString().isEmpty(),
            "no scan for file, symlink or cloud");
    }
    check(item("propertiesDisplayName")->property("text").toString() == name,
          "object name");
    if (name == "file" || name == "folder") {
      auto modified = item("overviewModified");
      check(modified->isVisible() && !modified->property("value").toString().isEmpty(),
            "modified in overview");
      auto copy = item("propertiesCopyPath");
      check(copy->isVisible() && rect(item("propertiesScroll")).contains(rect(copy)),
            "path action in overview");
      click(copy);
      check(QGuiApplication::clipboard()->text() == "/work/home/" + name,
            "copy current path");
    }
    if (name == "file") {
      const auto size = item("propertiesSizeField");
      auto viewport = item("propertiesScroll");
      check(size->isVisible() && rect(viewport).contains(rect(size)) &&
                size->property("value").toString().contains("4"),
            "initial size");
      auto disk = item("overviewAllocation");
      allocation = disk->property("value").toString();
      check(disk->isVisible() && rect(viewport).contains(rect(disk)) &&
                !rect(size).intersects(rect(disk)) &&
                !disk->property("value").toString().isEmpty(),
            "allocated next to logical size");
      for (int index = 0; index < 4; ++index) {
        auto tab = item(qPrintable(QString("propertiesTab%1").arg(index)));
        check(tab->isVisible() && tab->width() >= 44 && tab->height() >= 44 &&
                  !tab->property("compact").toBool(),
              "named tabs");
      }
    }
    grab(name);
    if (cloud) {
      check(m->property("cloudFolder").toBool() &&
                !item("folderMeasure")->isVisible(),
            "cloud");
      close();
      continue;
    }
    check(item("propertiesOverviewSection")->isVisible(), "overview");
    if (name == "link")
      check(m->property("kind").toInt() == 3, "symlink");
    next(1);
    grab(name + "-access");
    if (name == "file") {
      auto field = item("octalField");
      visible(field);
      click(field);
      for (int n = 0; n < 3; ++n)
        QTest::keyClick(w, Qt::Key_8);
      auto apply = item("applyOctalButton");
      visible(apply);
      click(apply);
      wait([&] { return !m->property("modeError").toString().isEmpty(); },
           "invalid");
      auto error = m->property("modeError").toString();
      next(2);
      grab("dates");
      QTest::keyClick(w, Qt::Key_Left);
      frame();
      check(d->property("page").toInt() == 1 &&
                field->property("text").toString() == "888" &&
                m->property("modeError").toString() == error,
            "retention");
    }
    next(2);
    check(item("propertiesTimeSection")->isVisible(), "dates");
    if (name != "link") {
      next(3);
      grab(name + "-storage");
      if (name == "file")
        check(item("propertiesAllocationField")->property("value").toString() ==
                  allocation,
              "same allocation on both tabs");
      if (name == "folder") {
        check(!item("folderUsage")->isVisible() && !item("folderMeasure")->isVisible(),
              "no duplicate in storage");
        next(0);
        check(item("folderUsage")->isVisible() && measurements.count() == 2 &&
                  m->property("usage").toString() == usage,
              "measurement retained");
        auto button = item("folderMeasure");
        visible(button);
        click(button);
        wait([&] { return measurements.count() == 4 &&
                         m->property("usage").toString() == usage; },
             "manual recalculation");
        QTest::keyClick(w, Qt::Key_Tab, Qt::ControlModifier | Qt::ShiftModifier);
        frame();
        check(d->property("page").toInt() == 3 && measurements.count() == 4,
              "backward tab without rescan");
      }
    }
    close();
  }
  w->resize(480, 600);
  frame();
  const QString special = QStringLiteral("Имя #1 50%.txt");
  const auto local = "/work/run/" + special;
  const auto encoded = QUrl::fromLocalFile(local).toString(QUrl::FullyEncoded);
  check(QMetaObject::invokeMethod(d, "showFor", Q_ARG(QVariant, encoded),
                                  Q_ARG(QVariant, special)), "special name");
  wait([&] { return d->property("opened").toBool() &&
                    !m->property("busy").toBool(); }, "narrow overview");
  auto copy = item("propertiesCopyPath");
  check(copy->isVisible() && rect(item("propertiesScroll")).contains(rect(copy)),
        "copy reachable on narrow window");
  click(copy);
  check(QGuiApplication::clipboard()->text() == local, "literal UTF-8 path");
  grab("narrow-path");
  close();
  w->resize(1024, 600);
  frame();
  auto v = item("folderView");
  v->forceActiveFocus();
  QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
  frame();
  QTest::keyClick(w, Qt::Key_Return, Qt::AltModifier);
  wait([&] { return d->property("opened").toBool(); }, "multi");
  check(d->property("groupCount").toInt() == 3 &&
            item("propertiesSelection")->isVisible() &&
            !item("permissionsEditor")->isVisible(),
        "selection");
  check(!item("propertiesTab0")->isVisible() &&
            !item("editMetadata")->isVisible() &&
            !item("showExtensions")->isVisible(),
        "no single-object commands");
  auto names = d->property("groupNames").toString().split('\n');
  names.sort();
  check(names == QStringList{"file", "folder", "link"}, "group snapshot");
  grab("group");
  close();
  fprintf(stderr, "PASS properties tabs\n");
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
