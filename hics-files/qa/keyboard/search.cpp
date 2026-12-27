// REQ-KBD-131, §8.2.5. Only key events change the application state.
#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>

static void probe() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    static int stage = 0, tabs = 0;
    const auto mode = qgetenv("CASE");
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      if (!w || !w->isVisible())
        continue;
      auto item = [w](const char *name) {
        return w->findChild<QQuickItem *>(name);
      };
      auto *model = w->findChild<QAbstractItemModel *>("folderModel");
      auto *view = item("folderView");
      auto *query = item("searchQuery");
      auto *results = item("searchResults");
      auto *search = w->findChild<QObject *>("indexedSearch");
      auto *fallback = item("searchFallback");
      if (!model || !view || !query || !results || !search || !fallback ||
          model->property("busy").toBool() || !model->rowCount())
        continue;
      auto path = model->property("location").toString();
      if (!stage) {
        if (!view->hasActiveFocus() || path != "/work/home")
          return;
        QTest::keyClick(w, Qt::Key_F, Qt::ControlModifier | Qt::ShiftModifier);
      } else if (stage == 1) {
        if (!query->hasActiveFocus())
          return;
        for (char c : QByteArray("needle"))
          QTest::keyClick(w, c);
        QTest::keyClick(w, Qt::Key_Return);
      } else if (stage == 2) {
        if (search->property("busy").toBool() ||
            results->property("count").toInt() != 1)
          return;
        auto report =
            QJsonDocument::fromJson(search->property("snapshot").toByteArray())
                .object();
        if (report.value("indexed") != QJsonValue(mode == "indexed") ||
            fallback->isVisible() != (mode == "fallback"))
          qFatal("Wrong search mode or warning");
        if (!results->hasActiveFocus()) {
          if (++tabs > 20)
            qFatal("Cannot reach search results by Tab");
          QTest::keyClick(w, Qt::Key_Tab);
          return;
        }
        QTest::keyClick(w, Qt::Key_Return);
      } else if (stage == 3) {
        if (path != "/work/home/child" || !view->hasActiveFocus() ||
            view->property("currentIndex").toInt() != 1)
          return;
        QTest::keyClick(w, Qt::Key_Return);
      } else {
        if (path != "/work/home/child/needle" || !view->hasActiveFocus())
          return;
        timer->stop();
        fprintf(stderr, "PASS %s search opened %s after %d Tabs\n",
                mode.constData(), qPrintable(path), tabs);
        qApp->quit();
        return;
      }
      fprintf(stderr, "stage %d location %s\n", ++stage, qPrintable(path));
      return;
    }
  });
  timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(probe)
