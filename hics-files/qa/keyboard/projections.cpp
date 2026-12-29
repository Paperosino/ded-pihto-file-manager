// REQ-KBD-131, §8.2.1. Observe the actual visible projection after each key.
#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QJSValue>
#include <QLocale>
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
          !model->rowCount() || (!view->hasActiveFocus() && scenario != 117))
        continue;
      auto press = [&](Qt::Key key,
                       Qt::KeyboardModifiers mods = Qt::NoModifier) {
        fprintf(stderr, "stage %d key %d\n", ++step, key);
        QTest::keyClick(w, key, mods);
      };
      if (scenario == 117) {
        if (!step && view->hasActiveFocus())
          return press(Qt::Key_Home);
        if (step == 1 && view->hasActiveFocus() &&
            view->property("currentIndex").toInt() == 0 &&
            !model->property("refreshing").toBool() &&
            !model->property("sorting").toBool() &&
            !view->property("switching").toBool() &&
            model->property("selectedCount").toInt() == 1)
          return press(Qt::Key_S, Qt::ControlModifier | Qt::AltModifier);
        auto *dialog = w->findChild<QObject *>("propertiesDialog");
        auto *metadata = w->findChild<QObject *>("propertiesModel");
        static int probes = 0;
        if (++probes == 96) {
          auto *label = w->findChild<QQuickItem *>("folderUsage");
          auto *scroll = w->findChild<QObject *>("propertiesScroll");
          auto *port = scroll ? scroll->property("contentItem").value<QQuickItem *>() : nullptr;
          QString diagnostic;
          QDebug(&diagnostic) << "FAIL usage" << step << w->activeFocusItem()
                     << "expected" << qEnvironmentVariable("EXPECT_USAGE")
                     << "selected" << model->property("selectedCount")
                     << "dialog" << dialog << (dialog && dialog->property("opened").toBool())
                     << "metadata" << metadata << (metadata ? metadata->property("usage") : QVariant())
                     << "skipped" << (metadata ? metadata->property("skipped") : QVariant())
                     << "label" << label << (label ? label->property("text") : QVariant())
                     << "top" << (port && label ? label->mapToItem(port, QPointF()).y() : -1)
                     << "viewport" << port;
          fprintf(stderr, "%s\n", qPrintable(diagnostic));
          w->grabWindow().save("/work/117/failure.png");
          return qApp->exit(91);
        }
        if (!dialog || !metadata)
          return;
        if (step == 2 && dialog->property("opened").toBool()) {
          const auto bytes = qEnvironmentVariable("EXPECT_USAGE");
          auto *label = w->findChild<QQuickItem *>("folderUsage");
          auto *scroll = w->findChild<QObject *>("propertiesScroll");
          auto *port = scroll ? scroll->property("contentItem").value<QQuickItem *>() : nullptr;
          if (!label || !port || !label->isVisible() || label->height() <= 0 ||
              bytes.toULongLong() == 0 || metadata->property("usage").toString() != bytes ||
              metadata->property("skipped").toULongLong() ||
              !label->property("text").toString().contains(QLocale().toString(bytes.toULongLong())))
            return;
          const auto pending = dialog->property("usageRevealPending");
          if (!pending.isValid() || pending.toBool())
            return;
          static bool requested = false, presented = false;
          if (!requested) {
            requested = true;
            QObject::connect(w, &QQuickWindow::frameSwapped, timer, [] {
              presented = true;
            }, Qt::ConnectionType(Qt::QueuedConnection | Qt::SingleShotConnection));
            w->update();
            return;
          }
          if (!presented)
            return;
          const auto top = label->mapToItem(port, QPointF()).y();
          if (top < -0.5 || top + label->height() > port->height() + 0.5)
            return;
          fprintf(stderr, "folder usage allocated bytes=%s\n", qPrintable(bytes));
          return press(Qt::Key_Escape);
        }
        if (step == 3 && !dialog->property("visible").toBool() && view->hasActiveFocus()) {
          timer->stop();
          fprintf(stderr, "PASS 117 Ctrl+Alt+S allocated bytes visible Escape focus\n");
          return qApp->quit();
        }
        return;
      }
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
        const QString root = "file:///work/home/a";
        const bool expanded = (step >= 3 && step <= 5) || step == 7;
        if (uri != (step == 4 ? root + "/b" : root) ||
            count != (expanded ? 4 : 3))
          return;
        const auto data = item->property("rows");
        const auto rows = data.canConvert<QJSValue>()
                              ? data.value<QJSValue>().toVariant().toList()
                              : data.toList();
        if (rows.size() != count)
          return;
        const auto parent = rows.first().toMap();
        if (parent.value("uri") != root || !parent.contains("expanded") ||
            parent.value("expanded").toBool() != expanded ||
            parent.value("loading").toBool() || parent.value("failed").toBool())
          return;
        if (expanded && rows.at(1).toMap().value("uri") != root + "/b")
          return;
        if (step < 6)
          return press(step < 4 ? Qt::Key_Right : Qt::Key_Left);
        // §13 row 116: currentUri and view focus must survive both toggles.
        if (step < 8)
          return press(Qt::Key_Space, Qt::ControlModifier | Qt::AltModifier);
        fprintf(stderr, "PASS tree Ctrl+Alt+Space a/b expanded collapsed focus a\n");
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
