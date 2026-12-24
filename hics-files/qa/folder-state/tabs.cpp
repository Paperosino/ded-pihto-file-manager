#include <QQuickItem>
#include <QTest>
#include <QDir>
#include <QGuiApplication>
#include <QJSValue>
#include <QQuickWindow>
#include <QTimer>
#include <QUrl>
static QQuickItem *findTab(QQuickItem *item, int index) {
  if (item->objectName() == QStringLiteral("locationTab%1").arg(index))
    return item;
  for (auto *child : item->childItems())
    if (auto *tab = findTab(child, index)) return tab;
  return nullptr;
}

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
      // busy clears before the queued layout application. Wait for the
      // receipt to be consumed, never for a particular expected mode/zoom.
      if (restart && stage == 0 &&
          w->property("startupTabView").value<QJSValue>().isObject())
        return;
      const auto uris =
          w->property("tabLocations").value<QJSValue>().toVariant().toList();
      fprintf(stderr, "stage %d count %d active %d path %s\n", stage,
              int(uris.size()), w->property("activeTab").toInt(),
              qPrintable(current));
      auto shortcut = [w](Qt::Key key) {
        QTest::keyClick(w, key, Qt::ControlModifier);
      };
      if (!restart && stage < 3) {
        if (stage == 1) {
          shortcut(Qt::Key_1);
          if (!view->setProperty("zoomLevel", 4)) return;
        }
        auto path = stage == 1 ? b : a;
        if (!QMetaObject::invokeMethod(w, "openNewTab", Q_ARG(QVariant, path)))
          QCoreApplication::exit(5);
        ++stage;
        want = path;
        return;
      }
      if (!restart && stage == 3) {
        shortcut(Qt::Key_2);
        if (!view->setProperty("zoomLevel", 1)) return;
        ++stage;
        return;
      }
      if (restart && stage == 1) {
        if (w->property("activeTab").toInt() != 0) return;
        ++stage;
        shortcut(Qt::Key_Tab);
        return;
      }
      for (int i = 0; i < 4; ++i) {
        auto *button = findTab(w->contentItem(), i);
        if (!button || !button->isVisible() ||
            button->property("checked").toBool() != (i == w->property("activeTab").toInt())) {
          fprintf(stderr, "tab marker mismatch at %d, stage %d\n", i, stage);
          QCoreApplication::exit(11);
          return;
        }
      }
      const bool first = restart && stage == 2;
      if (view->property("mode").toString() != (first ? "icons" : "list") ||
          view->property("zoomLevel").toInt() != (first ? 4 : 1)) {
        fprintf(stderr, "Wrong restored layout: %s %d\n",
                qPrintable(view->property("mode").toString()),
                view->property("zoomLevel").toInt());
        QCoreApplication::exit(9);
        return;
      }
      if (uris.size() != 4 || uris[1].toString() != a ||
          uris[2].toString() != b || uris[3].toString() != a ||
          w->property("activeTab").toInt() != (first ? 1 : 3) ||
          current != QUrl(a).toLocalFile()) {
        QCoreApplication::exit(7);
        return;
      }
      if (restart && stage == 0) {
        w->setPosition(47, 31);
        w->resize(860, 620);
        ++stage;
        shortcut(Qt::Key_Tab);
        return;
      }
      if (first) {
        auto *tab = findTab(w->contentItem(), 3);
        if (!tab || !tab->isVisible() || !tab->isEnabled()) return;
        const auto pos = tab->mapToScene(tab->boundingRect().center()).toPoint();
        if (!w->contentItem()->contains(pos)) return;
        ++stage;
        QTest::mouseMove(w, pos);
        QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier, pos);
        return;
      }
      if (qEnvironmentVariableIsSet("WAIT_CHECKPOINT")) {
        timer->stop();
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
