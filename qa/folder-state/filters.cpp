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
      if (model->property("sorting").toBool())
        return;
      if (stage == 0) {
        ++stage;
        go("A");
        return;
      }
      if (stage == 1 && !restart) {
        if (!QMetaObject::invokeMethod(model, "sortBy", Q_ARG(int, 1),
                                       Q_ARG(bool, true)) ||
            !QMetaObject::invokeMethod(view, "changeZoom",
                                       Q_ARG(QVariant, 1))) {
          QCoreApplication::exit(6);
          return;
        }
        ++stage;
        return;
      }
      if (stage == 2 && !restart) {
        auto *owner = w->findChild<QObject *>("ownerColumnAction");
        if (!owner || !QMetaObject::invokeMethod(owner, "click") ||
            !QMetaObject::invokeMethod(model, "setFilter",
                                       Q_ARG(QString, QStringLiteral("*.txt")),
                                       Q_ARG(int, 1), Q_ARG(bool, true))) {
          QCoreApplication::exit(7);
          return;
        }
        ++stage;
        return;
      }
      if (stage == 3 && !restart) {
        if (!QMetaObject::invokeMethod(model, "rememberMode",
                                       Q_ARG(QString, QStringLiteral("list")),
                                       Q_ARG(bool, false))) {
          QCoreApplication::exit(8);
          return;
        }
        stage = 4;
        go("B");
        return;
      }
      int rows = model->property("count").toInt();
      int zoom = view->property("iconSize").toInt();
      int field = model->property("sortField").toInt();
      fprintf(stderr, "stage %d rows %d mask %d zoom %d sort %d\n", stage, rows,
              mask, zoom, field);
      if (stage == 4) {
        if (rows != 2 || mask != 0) {
          QCoreApplication::exit(9);
          return;
        }
        ++stage;
        go("A");
        return;
      }
      if (rows != 1 || mask != 1 || field != 1 ||
          !model->property("sortDescending").toBool() ||
          view->property("mode").toString() != "list" || zoom <= 32) {
        QCoreApplication::exit(10);
        return;
      }
      if (!w->grabWindow().save(qEnvironmentVariable("D") +
                                (restart ? "/after.png" : "/before.png"))) {
        QCoreApplication::exit(11);
        return;
      }
      fprintf(stdout, "PASS folder-state filters %s\n",
              restart ? "restored" : "initial");
      timer->stop();
      QCoreApplication::quit();
      return;
    }
  });
  timer->start(300);
}
Q_COREAPP_STARTUP_FUNCTION(capture)
