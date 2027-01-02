// REQ-KBD-131 §8.2.3. No mouse or direct action dispatch.
#include <QFile>
#include <QGuiApplication>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>

static void run(QQuickWindow *w, QQuickItem *view) {
  auto key = [&](Qt::Key k, Qt::KeyboardModifiers m = Qt::NoModifier) {
    QTest::keyClick(w, k, m);
  };
  auto focus = [&]() {
    return w->activeFocusItem() ? w->activeFocusItem()->objectName() : QString();
  };
  auto expect = [&](auto condition, const char *label) {
    if (!QTest::qWaitFor(condition, 5000))
      qFatal("Template %s focus=%s", label, qPrintable(focus()));
  };
  key(Qt::Key_P, Qt::ControlModifier | Qt::ShiftModifier);
  expect([&] { return focus() == "commandQuery"; }, "palette");
  for (char c : QByteArray("create from template"))
    QTest::keyClick(w, c);
  auto *palette = w->findChild<QObject *>("commandPalette");
  expect([&] {
    return palette && palette->property("selectedCode").toString() == "createTemplate";
  }, "action");
  key(Qt::Key_Return);
  expect([&] {
    return focus() == "templateChoice0" &&
           w->activeFocusItem()->property("text").toString() == "Note.md";
  }, "first choice");
  key(Qt::Key_Return);
  expect([&] {
    return focus() == "newFolderName" &&
           w->activeFocusItem()->property("text").toString() == "Note.md";
  }, "suggestion");
  key(Qt::Key_A, Qt::ControlModifier);
  for (char c : QByteArray("new.md"))
    QTest::keyClick(w, c);
  key(Qt::Key_Return);
  expect([&] {
    return view->hasActiveFocus() && QFile::exists("/work/home/new.md") &&
           !view->property("newFolderEditing").toBool();
  }, "created and focus restored");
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
      if (view && view->hasActiveFocus()) {
        timer->stop();
        run(w, view);
        return;
      }
    }
  });
  timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(setup)
