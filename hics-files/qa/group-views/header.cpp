#include <QElapsedTimer>
#include <QGuiApplication>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTimer>
static void capture() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    static int stage = qEnvironmentVariableIsSet("RESTORE_GROUP") ? 5 : 0;
    static double top = 0;
    for (auto win : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(win);
      if (!w || !w->isVisible())
        continue;
      auto *viewport = w->findChild<QQuickItem *>("listViewport");
      auto *model = w->findChild<QObject *>("folderModel");
      if (!viewport || !model || model->property("busy").toBool() ||
          model->property("sorting").toBool() || model->property("refreshing").toBool() ||
          viewport->property("count").toInt() != 90)
        continue;
      if (stage == 0) {
        auto *action = w->findChild<QObject *>("groupBy-2");
        if (!action || !QMetaObject::invokeMethod(action, "click")) {
          QCoreApplication::exit(4);
          return;
        }
        ++stage;
        return;
      }
      auto *bar = w->findChild<QQuickItem *>("folderGroupHeader");
      auto *title = w->findChild<QQuickItem *>("folderGroupTitle");
      auto *count = w->findChild<QQuickItem *>("folderGroupCount");
      if (!bar || !bar->isVisible() || !title || !count)
        continue;
      const auto name = title->property("text").toString();
      const int n = count->property("text").toInt();
      double y = bar->mapToScene(QPointF()).y();
      if (stage == 1 || stage == 5)
        top = y;
      fprintf(stderr, "%d %s %d top %.1f\n", stage, qPrintable(name), n, y);
      if (!w->grabWindow().save(qEnvironmentVariable("D") + "/stage" +
                                QString::number(stage) + ".png")) {
        QCoreApplication::exit(5);
        return;
      }
      if (stage >= 3) {
        const int group = stage == 3 ? 8 : 9;
        if (model->property("groupField").toInt() != group ||
            (group == 8 ? (name != "work" || n != 90)
                        : !((name == "image/png" && n == 40) ||
                            (name == "text/plain" && n == 50)))) {
          QCoreApplication::exit(7);
          return;
        }
        if (stage == 3) {
          ++stage;
          auto *action = w->findChild<QObject *>("groupBy-9");
          if (!action || !QMetaObject::invokeMethod(action, "click"))
            QCoreApplication::exit(8);
          return;
        }
        timer->stop();
        puts(stage == 5 ? "PASS restored MIME group" : "PASS group tag and MIME");
        QCoreApplication::quit();
        return;
      }
      if (y != top ||
          (stage == 1 ? (name != "png" || n != 40)
                      : (name != "txt" || n != 50)) ||
          viewport->mapToScene(QPointF()).y() < y + bar->height()) {
        QCoreApplication::exit(6);
        return;
      }
      if (stage == 1) {
        stage++;
        viewport->setProperty("contentY",
                              viewport->property("contentHeight").toDouble() -
                                  viewport->height());
        return;
      }
      puts("PASS group header top and bottom");
      ++stage;
      auto *action = w->findChild<QObject *>("groupBy-8");
      if (!action || !QMetaObject::invokeMethod(action, "click"))
        QCoreApplication::exit(8);
      return;
    }
  });
  timer->start(300);
}
Q_COREAPP_STARTUP_FUNCTION(capture)
