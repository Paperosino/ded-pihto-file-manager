#include <QDir>
#include <QGuiApplication>
#include <QJSValue>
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
      auto a = QUrl::fromLocalFile(QDir::homePath() + "/A").toString();
      auto b = QUrl::fromLocalFile(QDir::homePath() + "/B").toString();
      const bool restart = qEnvironmentVariableIsSet("RESTART");
      const auto uris =
          w->property("tabLocations").value<QJSValue>().toVariant().toList();
      fprintf(stderr, "stage %d count %d active %d path %s\n", stage,
              int(uris.size()), w->property("activeTab").toInt(),
              qPrintable(current));
      if (!restart && stage < 3) {
        auto path = stage == 1 ? b : a;
        if (!QMetaObject::invokeMethod(w, "openNewTab", Q_ARG(QVariant, path)))
          QCoreApplication::exit(5);
        ++stage;
        want = path;
        return;
      }
      if (uris.size() != 4 || uris[1].toString() != a ||
          uris[2].toString() != b || uris[3].toString() != a ||
          w->property("activeTab").toInt() != 3 ||
          current != QUrl(a).toLocalFile()) {
        QCoreApplication::exit(7);
        return;
      }
      if (!w->grabWindow().save(qEnvironmentVariable("D") +
                                (restart ? "/after.png" : "/before.png"))) {
        QCoreApplication::exit(8);
        return;
      }
      fprintf(stdout, "PASS folder-state tabs %s\n",
              restart ? "restored" : "initial");
      timer->stop();
      QCoreApplication::quit();
      return;
    }
  });
  timer->start(300);
}
Q_COREAPP_STARTUP_FUNCTION(capture)
