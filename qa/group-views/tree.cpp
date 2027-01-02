#include <QGuiApplication>
#include <QJSValue>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
static void capture() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    static int stage = 0;
    static QPoint dest;
    for (auto win : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(win);
      if (!w || !w->isVisible())
        continue;
      auto *model = w->findChild<QObject *>("folderModel");
      if (!model || model->property("busy").toBool() ||
          model->property("count").toInt() != 3)
        continue;
      if (stage == 0) {
        ++stage;
        QTest::keyClick(w, Qt::Key_4, Qt::ControlModifier);
        return;
      }
      auto *tree = w->findChild<QQuickItem *>("treeViewport");
      if (!tree || !tree->isVisible() || tree->property("count").toInt() != 3)
        continue;
      if (stage == 1) {
        QQuickItem *first = nullptr;
        QMetaObject::invokeMethod(tree, "itemAtIndex",
                                  Q_RETURN_ARG(QQuickItem *, first),
                                  Q_ARG(int, 0));
        if (!first)
          return;
        int h = first->height();
        auto start =
            tree->mapToScene(QPointF(tree->width() - 45, h / 2)).toPoint();
        dest = tree->mapToScene(QPointF(100, h * 2.5)).toPoint();
        fprintf(stderr, "drag %d,%d to %d,%d\n", start.x(), start.y(), dest.x(),
                dest.y());
        ++stage;
        QTest::mouseMove(w, start);
        QTest::mousePress(w, Qt::LeftButton, Qt::NoModifier, start);
        QTest::mouseMove(w, (start + dest) / 2);
        QTest::mouseMove(w, dest);
        return;
      }
      if (stage == 2) {
        auto *band = tree->findChild<QQuickItem *>("treeSelectionBand");
        if (!band || !band->isVisible() ||
            !w->grabWindow().save(qEnvironmentVariable("D") + "/tree.png")) {
          QCoreApplication::exit(5);
          return;
        }
        ++stage;
        QTest::mouseRelease(w, Qt::LeftButton, Qt::NoModifier, dest);
        return;
      }
      auto uris = tree->property("selectedUris")
                      .value<QJSValue>()
                      .toVariant()
                      .toStringList();
      fprintf(stderr, "selection %s\n", qPrintable(uris.join(",")));
      if (uris.size() != 3 || uris.join(",").contains("hidden")) {
        QCoreApplication::exit(6);
        return;
      }
      timer->stop();
      puts("PASS tree band");
      QCoreApplication::quit();
      return;
    }
  });
  timer->start(300);
}
Q_COREAPP_STARTUP_FUNCTION(capture)
