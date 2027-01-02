#include <QDir>
#include <QGuiApplication>
#include <QQuickWindow>
#include <QTimer>
#include <QUrl>
static void capture() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    static int stage = 0;
    static QString want;
    for (auto win : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(win);
      if (!w || !w->isVisible())
        continue;
      auto *view = w->findChild<QObject *>("folderView");
      if (!view)
        continue;
      auto *model = view->property("activeDirectoryModel").value<QObject *>();
      if (!model || model->property("busy").toBool())
        continue;
      auto current = view->property("activeLocation").toString();
      if (current.isEmpty() ||
          (!want.isEmpty() && current != QUrl(want).toLocalFile()))
        return;
      auto go = [&](QString leaf) {
        want = QUrl::fromLocalFile(QDir::homePath() + "/" + leaf).toString();
        if (!QMetaObject::invokeMethod(w, "navigatePlace",
                                       Q_ARG(QVariant, want)))
          QCoreApplication::exit(5);
      };
      const int mask = view->property("detailMask").toInt();
      const bool restart = qEnvironmentVariableIsSet("RESTART");
      const int expected = stage == 1   ? (restart ? 1 : 0)
                           : stage == 2 ? (restart ? 2 : 0)
                           : stage == 3 ? 1
                           : stage == 4 ? 2
                           : restart    ? 2
                                        : 0;
      fprintf(stderr, "stage %d path %s mask %d expected %d\n", stage,
              qPrintable(current), mask, expected);
      if (mask != expected) {
        QCoreApplication::exit(4);
        return;
      }
      if (!restart && (stage == 1 || stage == 2)) {
        auto *item = w->findChild<QObject *>(stage == 1 ? "ownerColumnAction"
                                                        : "targetColumnAction");
        if (!item || !QMetaObject::invokeMethod(item, "click") ||
            view->property("detailMask").toInt() != stage) {
          QCoreApplication::exit(3);
          return;
        }
      }
      if (stage == 4) {
        fprintf(stdout, "PASS folder-state columns %s\n",
                restart ? "restored" : "initial");
        timer->stop();
        QCoreApplication::quit();
        return;
      }
      ++stage;
      go(stage % 2 ? "A" : "B");
      return;
    }
  });
  timer->start(300);
}
Q_COREAPP_STARTUP_FUNCTION(capture)
