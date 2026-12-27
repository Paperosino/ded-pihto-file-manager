// REQ-KBD-131, §8.2.1. Observe the actual visible projection after each key.
#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>

static void probe() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    static int step = 0;
    static const int scenario = qEnvironmentVariableIntValue("CASE");
    const bool columns = scenario == 3, tree = scenario == 4;
    const QString mode = columns ? "columns" : tree ? "tree" : "gallery";
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      if (!w || !w->isVisible())
        continue;
      auto *model = w->findChild<QAbstractItemModel *>("folderModel");
      auto *view = w->findChild<QQuickItem *>("folderView");
      if (!view || !model || model->property("busy").toBool() ||
          !model->rowCount() || !view->hasActiveFocus())
        continue;
      auto press = [&](Qt::Key key,
                       Qt::KeyboardModifiers mods = Qt::NoModifier) {
        fprintf(stderr, "stage %d key %d\n", ++step, key);
        QTest::keyClick(w, key, mods);
      };
      if (!step)
        return press(Qt::Key(Qt::Key_0 + scenario), Qt::ControlModifier);
      auto *item = view->findChild<QQuickItem *>(tree ? QString("treeViewport")
                                                      : mode + "View");
      if (!item || !item->isVisible() || view->property("mode") != mode)
        return;
      const auto uri = item->property("currentUri").toString();
      const auto location = item->property("activeLocation").toString();
      const int count = item->property(tree ? "count" : "columnCount").toInt();
      static QString last;
      auto state =
          QString("%1 %2 %3 %4").arg(step).arg(uri, location).arg(count);
      if (state != last) {
        fprintf(stderr, "%s\n", qPrintable(state));
        last = state;
      }
      if (step == 1)
        return press(Qt::Key_Home);
      if (columns) {
        // Stages 2..6 descend four levels. Stages 7..10 retrace
        // the chain with every child column and cursor still available.
        const QString path = "file:///work/home/a/b/c/d/nested.txt";
        const int depth = 4 - qAbs(step - 6);
        const auto directory = path.section('/', 0, 4 + depth);
        const auto cursor = path.section('/', 0, 5 + depth);
        if (location != directory || uri != cursor || (step >= 6 && count != 5))
          return;
        if (step < 10)
          return press(step < 6 ? Qt::Key_Right : Qt::Key_Left);
      } else if (tree) {
        if (!uri.endsWith(step == 4 ? "/home/a/b" : "/home/a") ||
            count != (step == 2 || step == 6 ? 3 : 4))
          return;
        if (step < 6)
          return press(step < 4 ? Qt::Key_Right : Qt::Key_Left);
      } else {
        if (!uri.endsWith(step == 2   ? "/home/a"
                          : step == 4 ? "/second.ppm"
                                      : "/first.ppm"))
          return;
        if (step < 5)
          return press(step == 4 ? Qt::Key_Left : Qt::Key_Right);
      }
      timer->stop();
      fprintf(stderr, "PASS %d %s keyboard traversal and return\n", scenario,
              qPrintable(mode));
      return qApp->quit();
    }
  });
  timer->start(125);
}
Q_COREAPP_STARTUP_FUNCTION(probe)
