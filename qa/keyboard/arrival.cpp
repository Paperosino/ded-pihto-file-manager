// REQ-A11Y-042. Diagnostic for §5.3, not an Orca release protocol.
#include <QAbstractItemModel>
#include <QAccessible>
#include <QGuiApplication>
#include <QInputMethodEvent>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <private/qguiapplication_p.h>
#include <qpa/qplatformaccessibility.h>
#include <qpa/qplatformintegration.h>

static QStringList messages;
static void capture(QAccessibleEvent *event) {
  if (event->type() != QAccessible::Announcement)
    return;
  auto text = static_cast<QAccessibleAnnouncementEvent *>(event)->message();
  fprintf(stderr, "Qt announcement %s\n", qPrintable(text));
  messages.append(text);
}

static void probe() {
  auto *bridge = QGuiApplicationPrivate::platformIntegration()->accessibility();
  if (!bridge)
    std::exit(2);
  bridge->setActive(true);
  auto previous = QAccessible::installUpdateHandler(capture);
  for (auto *window : QGuiApplication::allWindows()) {
    auto *w = qobject_cast<QQuickWindow *>(window);
    if (!w || !w->isVisible())
      continue;
    auto *model = w->findChild<QAbstractItemModel *>("folderModel");
    auto *view = w->findChild<QQuickItem *>("folderView");
    if (!model || !view)
      continue;
    auto ready = [&] {
      return !model->property("busy").toBool() &&
             !model->property("refreshing").toBool() && view->hasActiveFocus();
    };
    auto index = [&] { return view->property("currentIndex").toInt(); };
    auto selected = [&] { return view->property("selectionCount").toInt(); };
    auto state = [&](int step) {
      fprintf(stderr, "step %d rows=%d index=%d selected=%d messages=%lld\n",
              step, model->rowCount(), index(), selected(),
              (long long)messages.size());
    };
    if (!QTest::qWaitFor(ready, 5000))
      std::exit(3);
    QTest::keyClick(w, Qt::Key_L, Qt::ControlModifier);
    if (!w->activeFocusItem() ||
        w->activeFocusItem()->objectName() != "addressField")
      std::exit(4);
    QInputMethodEvent ime;
    ime.setCommitString("~/Documents");
    QCoreApplication::sendEvent(w->activeFocusItem(), &ime);
    messages.clear();
    QTest::keyClick(w, Qt::Key_Return);
    if (!QTest::qWaitFor([&] { return ready() && model->rowCount() == 42; },
                         5000)) {
      state(2);
      std::exit(5);
    }
    QTest::qWait(450);
    state(2);
    bool ok = model->property("sortField").toInt() == 0 &&
              !model->property("sortDescending").toBool() &&
              messages.join(" ").contains("42") && index() == 0;
    messages.clear();
    QTest::keyClick(w, Qt::Key_Down);
    QTest::qWait(450);
    state(3);
    ok &= index() == 1 && messages.size() == 1 &&
          messages.first().contains("Тест-01.txt") &&
          messages.first().contains("2 из 42");
    messages.clear();
    for (int i = 0; i < 3; ++i)
      QTest::keyClick(w, Qt::Key_Down);
    QTest::qWait(450);
    state(4);
    ok &= index() == 4 && messages.size() == 1 &&
          messages.first().contains("Тест-04.txt");
    messages.clear();
    QTest::keyClick(w, Qt::Key_Space, Qt::ControlModifier | Qt::ShiftModifier);
    QTest::keyClick(w, Qt::Key_Space, Qt::ControlModifier);
    QTest::qWait(350);
    state(5);
    ok &= selected() == 1;
    messages.clear();
    QTest::keyClick(w, Qt::Key_Down, Qt::ShiftModifier);
    QTest::qWait(350);
    state(6);
    ok &= selected() == 2 && index() == 5;
    QAccessible::installUpdateHandler(previous);
    fprintf(stderr, "%s Qt arrival, first item, coalescing and selection\n",
            ok ? "PASS" : "FAIL");
    qApp->exit(ok ? 0 : 6);
    return;
  }
  std::exit(7);
}
static void setup() { QTimer::singleShot(0, qApp, probe); }
Q_COREAPP_STARTUP_FUNCTION(setup)
