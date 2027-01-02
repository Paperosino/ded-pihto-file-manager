#include <QAbstractItemModel>
#include <QClipboard>
#include <QDir>
#include <QGuiApplication>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTest>
#include <QTimer>

static void probe(QQuickWindow *w, QQuickItem *view) {
  auto item = [&](const char *id) { return w->findChild<QQuickItem *>(id); };
  auto *popup = w->findChild<QObject *>("quickView");
  auto *prev = item("quickViewPrevious"), *next = item("quickViewNext"),
       *slide = item("quickSlide"), *body = item("quickViewText");
  if (!popup || !prev || !next || !body || !slide)
    qFatal("Missing controls");
  int count = QDir("/work/home").entryList({"*.txt"}, QDir::Files).size();
  auto check = [&](bool ok, const char *reason) {
    if (ok)
      return;
    fprintf(
        stderr,
        "FAIL %s count=%d row=%d name=%s text=%s focus=%d prev=%d next=%d\n",
        reason, count, view->property("currentIndex").toInt(),
        qPrintable(popup->property("entryName").toString()),
        qPrintable(body->property("text").toString()), body->hasActiveFocus(),
        prev->isEnabled(), next->isEnabled());
    w->grabWindow().save("/work/failure.png");
    std::exit(1);
  };
  auto key = [&](Qt::Key k) { QTest::keyClick(w, k); };
  auto click = [&](QQuickItem *i) {
    check(i->isVisible(), "hidden control");
    QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier,
                      i->mapToScene(i->boundingRect().center()).toPoint());
  };
  auto *folder = w->findChild<QAbstractItemModel *>("folderModel");
  int role = folder->roleNames().key("name", -1);
  check(role >= 0, "name role");
  auto *position = item("quickViewPosition");
  auto *header = item("quickViewHeader");
  check(position && header, "position controls");
  const auto separator =
      qgetenv("HICS_FM_UI_LANGUAGE") == "ru" ? " из " : " of ";
  auto label = [&](int row) {
    return QString::number(row + 1) + separator + QString::number(count);
  };
  auto sort = [&](bool reverse) {
    check(QMetaObject::invokeMethod(folder, "sortBy", Q_ARG(int, 0),
                                    Q_ARG(bool, reverse)),
          "sort request");
    check(QTest::qWaitFor([&] {
            return !folder->property("sorting").toBool() &&
                   folder->property("sortField").toInt() == 0 &&
                   folder->property("sortDescending").toBool() == reverse;
          }),
          "sort completion");
  };
  if (count == 17) {
    w->setWidth(550);
    sort(false);
  }
  QStringList names;
  for (int n = 0; n < count; ++n) {
    auto name = folder->index(n, 0)
                    .data(role)
                    .toString()
                    .remove(QChar(0x2068))
                    .remove(QChar(0x2069));
    check(!names.contains(name) && QFile::exists("/work/home/" + name),
          "unique file");
    names.append(name);
  }
  auto at = [&](int row) {
    check(QTest::qWaitFor(
              [&] {
                return popup->property("opened").toBool() &&
                       view->property("currentIndex").toInt() == row &&
                       position->isVisible() &&
                       position->property("text").toString() == label(row) &&
                       header->property("text").toString() == names[row] &&
                       popup->property("entryName").toString() == names[row] &&
                       body->isVisible() &&
                       body->property("text").toString().contains(
                           QString("sample-%1 ")
                               .arg(count == 17
                                        ? names[row].first(2).toInt()
                                        : names[row].first(1).toInt())) &&
                       prev->isEnabled() == (row > 0) &&
                       next->isEnabled() == (row < count - 1) &&
                       slide->isEnabled() == (count > 1);
              },
              6500),
          "row, body or button state");
  };
  key(Qt::Key_Home);
  key(Qt::Key_Space);
  at(0);
  if (count == 10) {
    auto *viewport = body->parentItem();
    while (viewport && !viewport->property("contentY").isValid())
      viewport = viewport->parentItem();
    check(viewport && QTest::qWaitFor([&] {
      return viewport->property("contentHeight").toReal() > viewport->height() + 80;
    }), "scrollable preview");
    auto offset = [&] {
      return viewport->property("contentY").toReal() - viewport->property("originY").toReal();
    };
    viewport->setProperty("contentY", viewport->property("originY").toReal() + 75);
    check(offset() > 70, "scrolled first file");
    click(next);
    at(1);
    check(QTest::qWaitFor([&] { return qAbs(offset()) < 1; }), "new file starts at top");
    click(prev);
    at(0);
  }
  if (count == 1) {
    // Inject only metadata flags. The listing, popup and file are real.
    for (const char *flag :
         {"listingActive", "archiveTruncated", "refreshing"}) {
      check(folder->setProperty(flag, true), "inject incomplete");
      check(!position->isVisible() &&
                position->property("text").toString().isEmpty(),
            "no false total");
      check(folder->setProperty(flag, false), "restore state");
      at(0);
    }
  }
  if (count == 17) {
    key(Qt::Key_Right);
    at(1);
    key(Qt::Key_Right);
    at(2);
    check(header->property("lineCount").toInt() > 1 &&
              !header->property("truncated").toBool() &&
              header->property("contentWidth").toDouble() <=
                  header->width() + 1,
          "full wrapped name");
    check(w->grabWindow().save("/work/long.png"), "long capture");
    sort(true);
    check(QTest::qWaitFor([&] {
            return position->property("text").toString() == label(14) &&
                   popup->property("entryName").toString() == names[2] &&
                   folder->index(14, 0).data(role).toString().contains(
                       names[2]);
          }),
          "position after sort");
    key(Qt::Key_Right);
    check(QTest::qWaitFor([&] {
            return position->property("text").toString() == label(15) &&
                   popup->property("entryName").toString() == names[1];
          }),
          "advance after sort");
    check(QFile::remove("/work/home/" + names[1]), "external deletion");
    check(QTest::qWaitFor(
              [&] {
                return folder->rowCount() == 16 &&
                       !popup->property("visible").toBool() &&
                       view->hasActiveFocus();
              },
              10000),
          "deleted preview closed");
    fprintf(stderr, "PASS quick boundaries count=17 long sort removal\n");
    qApp->quit();
    return;
  }
  click(prev);
  at(0);
  key(Qt::Key_Left);
  at(0);
  key(Qt::Key_Up);
  at(0);
  check(w->grabWindow().save("/work/first.png"), "capture first");
  for (int i = 1; i < count; i++) {
    click(next);
    at(i);
  }
  click(next);
  at(count - 1);
  key(Qt::Key_Right);
  at(count - 1);
  key(Qt::Key_Down);
  at(count - 1);
  check(w->grabWindow().save("/work/last.png"), "capture last");
  for (int i = count - 2; i >= 0; i--) {
    key(Qt::Key_Left);
    at(i);
  }
  for (int i = 1; i < count; i++) {
    key(Qt::Key_Right);
    at(i);
  }
  if (count == 2) {
    click(slide);
    check(popup->property("playing").toBool(), "slideshow start");
    at(0);
    click(slide);
    check(!popup->property("playing").toBool(), "slideshow stop");
    click(next);
    at(1);
    QSignalSpy external(popup, SIGNAL(openRequested(QString, QString)));
    QSignalSpy activate(view, SIGNAL(activationRequested(int)));
    QSignalSpy close(popup, SIGNAL(closed()));
    check(external.isValid() && activate.isValid() && close.isValid(),
          "command spies");
    for (int i = 0; i < 24 && !slide->hasActiveFocus(); ++i)
      key(Qt::Key_Tab);
    check(slide->hasActiveFocus(), "Tab to slideshow");
    key(Qt::Key_Space);
    check(popup->property("playing").toBool(), "Space starts slideshow");
    at(0);
    check(slide->hasActiveFocus(), "slideshow keeps focus");
    key(Qt::Key_Space);
    check(!popup->property("playing").toBool(), "Space stops slideshow");
    at(0);
    auto *menu = w->findChild<QObject *>("quickSlideMenu");
    auto *options = item("quickSlideOptions");
    check(menu && options, "nested menu");
    for (const auto enter : {Qt::Key_Return, Qt::Key_Enter}) {
      click(options);
      check(QTest::qWaitFor([&] { return menu->property("opened").toBool(); }),
            "slide menu opens");
      key(Qt::Key_End);
      const int seconds = enter == Qt::Key_Return ? 8 : 4;
      if (seconds == 4)
        key(Qt::Key_Up);
      auto *interval = item(seconds == 8 ? "quickSeconds-8" : "quickSeconds-4");
      check(interval && interval->hasActiveFocus(), "interval focus");
      key(enter);
      check(QTest::qWaitFor(
                [&] { return !menu->property("visible").toBool(); }) &&
                popup->property("slideSeconds").toInt() == seconds,
            "Enter applies interval");
      at(0);
      check(external.isEmpty() && activate.isEmpty() && close.isEmpty(),
            "no underlying command");
    }
    fprintf(stderr, "PASS command boundaries Space Return Enter\n");
  }
  for (int i = count - 2; i >= 0; i--) {
    click(prev);
    at(i);
  }
  // Read-only Qt TextArea has no editable caret. Require that even
  // directions with a valid neighbour retain the preview and text focus.
  if (count > 2) {
    key(Qt::Key_Right);
    at(1);
  }
  int focusedRow = count > 2 ? 1 : 0;
  // Long documents extend below the clipped viewport. Hit the first line.
  QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier,
                    body->mapToScene(QPointF(15, 12)).toPoint());
  check(body->hasActiveFocus(), "text focus");
  for (auto direction :
       {Qt::Key_Right, Qt::Key_Down, Qt::Key_Left, Qt::Key_Up}) {
    key(direction);
    at(focusedRow);
    check(body->hasActiveFocus(), "retained text focus");
  }
  QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
  check(body->property("selectedText").toString() ==
            body->property("text").toString(),
        "preview selection");
  QTest::keyClick(w, Qt::Key_C, Qt::ControlModifier);
  check(QGuiApplication::clipboard()->text() ==
            body->property("text").toString(),
        "preview copy");
  key(Qt::Key_Escape);
  check(QTest::qWaitFor([&] {
          return !popup->property("visible").toBool() && view->hasActiveFocus();
        }),
        "return focus");
  fprintf(stderr, "PASS quick boundaries count=%d mouse keyboard text focus\n",
          count);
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
              QDir("/work/home").entryList({"*.txt"}, QDir::Files).size())
        continue;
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
