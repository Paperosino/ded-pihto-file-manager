// REQ-KBD-131, REQ-THM-154. Only key events change application state.
#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>

static void run(QQuickWindow *w, QAbstractItemModel *model) {
  auto *view = w->findChild<QQuickItem *>("folderView");
  auto *preview = w->findChild<QObject *>("quickView");
  if (!view || !preview)
    qFatal("Missing folder view or quick view");
  auto expect = [&](auto condition, const char *label) {
    if (!QTest::qWaitFor(condition, 8000)) {
      qCritical() << "FAIL" << label << w->activeFocusItem()
                  << preview->property("entryUri")
                  << preview->property("bodyText")
                  << preview->property("opened") << model->property("location");
      std::exit(1);
    }
  };
  auto inFolder = [&] {
    return model->property("location").toString() == "/work/home" &&
           !model->property("busy").toBool() && model->rowCount() == 1 &&
           view->hasActiveFocus() &&
           view->property("currentIndex").toInt() == 0 &&
           !preview->property("visible").toBool();
  };
  expect(inFolder, "initial folder focus");
  QTest::keyClick(w, Qt::Key_Space);
  expect(
      [&] {
        auto *body = w->findChild<QQuickItem *>("quickViewText");
        return preview->property("opened").toBool() &&
               preview->property("modal").toBool() && !view->hasActiveFocus() &&
               preview->property("entryUri").toUrl().toLocalFile() ==
                   "/work/home/sample.txt" &&
               body && body->isVisible() &&
               body->property("text").toString() == "Keyboard preview fixture";
      },
      "Space opens a modal with the current file's text");
  QTest::keyClick(w, Qt::Key_Space);
  expect(inFolder, "second Space closes preview and restores folder focus");
  fprintf(stderr, "PASS preview Space shows sample.txt content, second Space "
                  "restores folder focus\n");
  qApp->quit();
}
static void start() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      if (!w || !w->isVisible())
        continue;
      auto *m = w->findChild<QAbstractItemModel *>("folderModel");
      if (!m || m->property("busy").toBool() || !m->rowCount())
        continue;
      timer->stop();
      run(w, m);
      return;
    }
  });
  timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(start)
