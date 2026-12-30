#include <QAbstractItemModel>
#include <QClipboard>
#include <QDir>
#include <QGuiApplication>
#include <QQuickItem>
#include <QQuickWindow>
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
                       popup->property("entryName").toString() == names[row] &&
                       body->isVisible() &&
                       body->property("text").toString().contains(
                           QString("sample-%1 ").arg(names[row].first(1))) &&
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
  click(body);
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
