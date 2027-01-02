#include <QGuiApplication>
#include <QMimeData>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTest>
#include <QTimer>

namespace {
void exercise(QQuickWindow *window) {
  auto *view = window->findChild<QQuickItem *>("folderView");
  auto *bar = window->findChild<QQuickItem *>("actionToolbar");
  auto *path = window->findChild<QQuickItem *>("navigationPathBar");
  if (!view || !bar || !path)
    qFatal("Missing chrome");
  window->resize(1055, 720);
  QTest::keyClick(window, Qt::Key_Home);
  auto row = [&] {
    return view->property("currentItem").value<QQuickItem *>();
  };
  if (!QTest::qWaitFor([&] { return row() && row()->width() > 350; }))
    qFatal("Missing list");
  auto point = [&](int x) {
    return row()->mapToScene(QPointF(x, row()->height() / 2)).toPoint();
  };
  auto zoom = [&] { return view->property("zoomLevel").toInt(); };
  const int initial = zoom();
  auto wheel = [&](int delta) {
    auto pos = point(110);
    QWheelEvent event(pos, window->mapToGlobal(pos), {}, QPoint(0, delta),
                      Qt::NoButton, Qt::ControlModifier, Qt::NoScrollPhase,
                      false);
    static ulong stamp = 100;
    event.setTimestamp(stamp++);
    QGuiApplication::sendEvent(window, &event);
  };
  wheel(120);
  if (!QTest::qWaitFor([&] { return zoom() == initial + 1; }))
    qFatal("Ctrl+wheel failed %d -> %d", initial, zoom());
  wheel(-120);
  if (!QTest::qWaitFor([&] { return zoom() == initial; }))
    qFatal("Ctrl+wheel reverse failed");
  auto center = [](QQuickItem *item) {
    return item->mapToScene(item->boundingRect().center()).y();
  };
  fprintf(stderr, "bar=%g path=%g width=%g\n", center(bar), center(path),
          path->width());
  window->grabWindow().save("/work/bar.png");
  if (qAbs(center(bar) - center(path)) > 10)
    qFatal("Unexpected wrap");
  auto ready = [&] {
    auto *model = view->property("activeDirectoryModel").value<QObject *>();
    return model && !model->property("busy").toBool() &&
           !model->property("refreshing").toBool() &&
           !model->property("sorting").toBool() &&
           !view->property("switching").toBool();
  };
  if (!QTest::qWaitFor([&] { return ready() && row(); }))
    qFatal("List not ready");
  int h = qRound(row()->height());
  auto from = point(200);
  auto to = from + QPoint(-140, 2 * h);
  QTest::mousePress(window, Qt::LeftButton, {}, from);
  for (int i = 1; i <= 10; ++i)
    QTest::mouseMove(window, from + (to - from) * i / 10, 16);
  bool active = view->property("bandActive").toBool();
  QTest::mouseRelease(window, Qt::LeftButton, {}, to);
  if (!active || !QTest::qWaitFor([&] {
        return view->property("selectionCount").toInt() == 3;
      }))
    qFatal("band=%d count=%d", active,
           view->property("selectionCount").toInt());
  view->forceActiveFocus();
  QTest::keyClick(window, Qt::Key_End);
  if (!QTest::qWaitFor([&] {
        return ready() && row() &&
               row()->property("entryUri").toString().endsWith("/z.txt");
      }))
    qFatal("Missing file index=%d uri=%s focus=%d",
           view->property("currentIndex").toInt(),
           row() ? qPrintable(row()->property("entryUri").toString()) : "null",
           view->hasActiveFocus());
  auto *area = view->findChild<QQuickItem *>("fileDropTarget");
  QSignalSpy errors(view, SIGNAL(transferProblem(QString)));
  if (!area || !errors.isValid())
    qFatal("Drop observer missing");
  QMimeData mime;
  mime.setUrls({QUrl("file:///work/home/alpha")});
#if QT_VERSION >= QT_VERSION_CHECK(6, 12, 0)
  QPointF pos(point(70));
#else
  QPoint pos(point(70));
#endif
  QDragEnterEvent enter(pos, Qt::CopyAction, &mime, Qt::LeftButton,
                        Qt::NoModifier);
  QCoreApplication::sendEvent(window, &enter);
  QDragMoveEvent move(pos, Qt::CopyAction, &mime, Qt::LeftButton,
                      Qt::NoModifier);
  QCoreApplication::sendEvent(window, &move);
  if (area->property("reason").toString() != "Drop files on a folder.")
    qFatal("Unexpected feedback %s",
           qPrintable(area->property("reason").toString()));
  QDropEvent drop(pos, Qt::CopyAction, &mime, Qt::LeftButton, Qt::NoModifier);
  QCoreApplication::sendEvent(window, &drop);
  if (drop.isAccepted() || !errors.isEmpty() ||
      area->property("lastReason").toString() != "Drop files on a folder.")
    qFatal("Unsafe drop or persistent warning");
  QTest::mouseClick(window, Qt::LeftButton, {}, point(65));
  QTest::qWait(qMax(600, view->property("doubleClickInterval").toInt()) + 100);
  QTest::mouseClick(window, Qt::LeftButton, {}, point(65));
  if (view->property("newFolderEditing").toBool() || !QTest::qWaitFor([&] {
        return view->property("inlineRenameUri").toString().endsWith("/z.txt");
      }))
    qFatal("Expected delayed rename on a separate second click");
  QTest::keyClick(window, Qt::Key_Escape);
  if (!QTest::qWaitFor(
          [&] { return !view->property("newFolderEditing").toBool(); }))
    qFatal("Rename still active");
  QTest::keyClick(window, Qt::Key_Home);
  QTest::mouseClick(window, Qt::LeftButton, {}, point(65));
  QTest::qWait(qMax(600, view->property("doubleClickInterval").toInt()) + 100);
  QTest::mouseDClick(window, Qt::LeftButton, {}, point(65));
  if (!QTest::qWaitFor([&] {
        return view->property("activeLocation").toString().endsWith("/alpha");
      }) ||
      !view->property("inlineRenameUri").toString().isEmpty())
    qFatal("Double click on selected name failed");
  auto *sidebar = window->findChild<QQuickItem *>("widePlacesSidebar");
  auto *places = window->findChild<QQuickItem *>("placesList");
  if (!sidebar || !places)
    qFatal("Missing sidebar");
  QSignalSpy opened(sidebar, SIGNAL(navigateRequested(QString)));
  places->forceActiveFocus();
  QTest::keyClick(window, Qt::Key_Home);
  for (int i = 0; i < 20; ++i) {
    auto *current = places->property("currentItem").value<QQuickItem *>();
    if (current && current->findChild<QQuickItem *>("place-home"))
      break;
    QTest::keyClick(window, Qt::Key_Down);
  }
  QTest::keyPress(window, Qt::Key_Space);
  for (int i = 0; i < 8; ++i) {
    QKeyEvent repeat(QEvent::KeyPress, Qt::Key_Space, Qt::NoModifier, " ",
                     true);
    QCoreApplication::sendEvent(window, &repeat);
  }
  QTest::keyRelease(window, Qt::Key_Space);
  if (!QTest::qWaitFor([&] {
        return view->property("activeLocation").toString().endsWith("/home") &&
               ready();
      }) ||
      opened.count() != 1)
    qFatal("Space navigation count=%d location=%s", int(opened.count()),
           qPrintable(view->property("activeLocation").toString()));
  fprintf(stderr,
          "PASS pointer zoom toolbar band double-click space drop rename\n");
  qApp->quit();
}
void start() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *w : QGuiApplication::allWindows()) {
      auto *window = qobject_cast<QQuickWindow *>(w);
      if (!window || !window->isVisible())
        continue;
      if (window->property("themeTokens").value<QObject *>()) {
        timer->stop();
        exercise(window);
        return;
      }
    }
  });
  timer->start(100);
}
} // namespace
Q_COREAPP_STARTUP_FUNCTION(start)
