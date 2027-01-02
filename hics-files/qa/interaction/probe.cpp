#include <QAbstractItemModel>
#include <QClipboard>
#include <QDir>
#include <QFile>
#include <QGuiApplication>
#include <QJSValue>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QMimeData>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>

static void checkMap(QObject *registry) {
  QFile f(qEnvironmentVariable("ACTION_MAP"));
  if (!registry || !f.open(QIODevice::ReadOnly))
    qFatal("action map unavailable");
  const auto table = QJsonDocument::fromJson(f.readAll()).object();
  const auto array = registry->property("actions").value<QJSValue>();
  QSet<QString> entries;
  for (int i = 0; i < array.property("length").toInt(); ++i) {
    const auto item = array.property(i);
    const auto code = item.property("code").toString();
    if (code.isEmpty() || entries.contains(code) ||
        !item.property("run").isCallable() ||
        item.property("title").toString().isEmpty())
      qFatal("invalid action %s", qPrintable(code));
    entries.insert(code);
  }
  for (const auto &row : table)
    for (const auto &code : row.toArray())
      if (!entries.contains(code.toString()))
        qFatal("missing %s", qPrintable(code.toString()));
  if (table.size() != 43)
    qFatal("interaction table changed");
  puts("PASS live registry 43 rows");
}

static void probe() {
  if (qEnvironmentVariable("CHANNEL") == "mouse")
    QTest::createTouchDevice();
  auto timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    static int step = 0;
    const auto channel = qEnvironmentVariable("CHANNEL");
    for (auto window : QGuiApplication::allWindows()) {
      auto w = qobject_cast<QQuickWindow *>(window);
      if (!w || !w->isVisible())
        continue;
      auto list = w->findChild<QQuickItem *>("listViewport");
      auto view = w->findChild<QQuickItem *>("folderView");
      auto model = w->findChild<QAbstractItemModel *>("folderModel");
      auto registry = w->findChild<QObject *>("actionRegistry");
      if (!view || !list || !model || model->rowCount() != 5 ||
          model->property("busy").toBool() ||
          model->property("refreshing").toBool())
        continue;
      if (!step) {
        if (qEnvironmentVariable("EXEC_CHECK").isEmpty())
          checkMap(registry);
        if (channel == "mouse") {
          auto select = w->findChild<QQuickItem *>("selectionButton");
          if (!select || select->width() < 44 || select->height() < 44 ||
              view->property("rowHeight").toInt() < 44)
            qFatal("undersized selection control or row");
          puts("PASS touch selection button and file row");
        }
        view->forceActiveFocus();
        ++step;
        return;
      }
      if (step == 9) {
        const auto execCheck = qEnvironmentVariable("EXEC_CHECK");
        if (execCheck == "launch") {
          QFile marker(QDir::cleanPath(QDir(qEnvironmentVariable("HOME")).filePath("../launched")));
          if (marker.exists()) {
            puts("PASS exec launch setting runs file");
            timer->stop();
            QCoreApplication::quit();
            return;
          }
          auto activation = w->findChild<QObject *>("fileActivation");
          if (activation && !activation->property("preparing").toBool() &&
              !activation->property("preparationError").toString().isEmpty())
            qFatal("launch failed: %s",
                   qPrintable(activation->property("preparationError").toString()));
          return;
        }
        if (execCheck == "foreign") {
          auto alert = w->findChild<QObject *>("riskDialog");
          if (!alert || !alert->property("visible").toBool()) {
            static int waiting = 0;
            if (++waiting == 10) {
              auto *activation = w->findChild<QObject *>("fileActivation");
              if (activation)
                qWarning() << "foreign executable" << activation->property("preparationError")
                           << activation->property("needsChoice") << activation->property("foreignOwner");
              w->grabWindow().save("../foreign.png");
            }
            return;
          }
          if (!alert->property("launchOnly").toBool())
            qFatal("foreign executable confirmation lacks launch-only mode");
          puts("PASS foreign executable requires confirmation");
          timer->stop();
          QCoreApplication::quit();
          return;
        }
        if (execCheck == "open") {
          auto activation = w->findChild<QObject *>("fileActivation");
          auto alert = w->findChild<QObject *>("riskDialog");
          if (!activation) {
            qFatal("activation missing");
          }
          if (alert && alert->property("visible").toBool())
            qFatal("open mode showed the launch dialog");
          if (activation->property("preparing").toBool())
            return;
          if (activation->property("preparationError").toString().isEmpty() &&
              activation->property("portalError").toString().isEmpty())
            return;
          puts("PASS exec open setting opens document");
          timer->stop();
          QCoreApplication::quit();
          return;
        }
        auto alert = w->findChild<QObject *>("riskDialog");
        if (!alert || !alert->property("visible").toBool())
          return;
        auto button = w->findChild<QQuickItem *>("riskChooseButton");
        if (!button || !button->isVisible())
          return;
        printf("PASS %s executable chooser before launch\n",
               qPrintable(channel));
        timer->stop();
        QCoreApplication::quit();
        return;
      }
      const int role = model->roleNames().key("isSelected", -1);
      if (role < 0)
        qFatal("selection role absent");
      int mask = 0;
      for (int i = 0; i < 5; i++)
        if (model->index(i, 0).data(role).toBool())
          mask |= 1 << i;
      constexpr int expected[] = {0, 0, 1, 5, 3, 7, 0, 31, 0};
      fprintf(stderr, "%s step=%d mask=%d\n", qPrintable(channel), step, mask);
      if (mask != expected[step])
        qFatal("selection mismatch expected %d", expected[step]);
      if (step == 7) {
        static int copyStep = 0;
        if (!copyStep) {
          if (channel == "mouse") {
            QQuickItem *item = nullptr;
            if (!QMetaObject::invokeMethod(list, "itemAtIndex",
                                           Q_RETURN_ARG(QQuickItem *, item),
                                           Q_ARG(int, 1)) ||
                !item)
              return;
            QTest::mouseClick(
                w, Qt::RightButton, Qt::NoModifier,
                item->mapToScene(QPointF(90, item->height() / 2)).toPoint());
            copyStep = 1;
          } else if (channel == "keyboard") {
            QTest::keyClick(w, Qt::Key_C, Qt::ControlModifier);
            copyStep = 2;
          } else {
            QVariant ok;
            if (!QMetaObject::invokeMethod(registry, "dispatch",
                                           Q_RETURN_ARG(QVariant, ok),
                                           Q_ARG(QVariant, QVariant("copy"))) ||
                !ok.toBool())
              qFatal("copy dispatch");
            copyStep = 2;
          }
          return;
        }
        if (copyStep == 1) {
          auto button = w->findChild<QQuickItem *>("copyFilesAction");
          if (!button || !button->isVisible() || !button->isEnabled() ||
              !button->window())
            return;
          QTest::mouseClick(
              button->window(), Qt::LeftButton, Qt::NoModifier,
              button->mapToScene(button->boundingRect().center()).toPoint());
          copyStep = 2;
          return;
        }
        if (copyStep == 2) {
          const auto *offer = QGuiApplication::clipboard()->mimeData();
          if (!offer || !offer->hasUrls())
            return;
          auto urls = offer->urls();
          if (urls.size() != 5 ||
              offer->data("application/x-kde-cutselection") != "0")
            qFatal("copy effect or count");
          for (const auto *name : {"a.txt", "b.txt", "c.txt", "d.txt", "e.txt"})
            if (!urls.contains(
                    QUrl::fromLocalFile(QDir::home().filePath(name))))
              qFatal("copy lost %s", name);
          printf("PASS %s five exact copied URIs\n", qPrintable(channel));
          copyStep = 3;
        }
      }
      if (step == 6 || step == 7) {
        if (channel == "mouse") {
          static bool menuOpen = false;
          auto id = !menuOpen   ? "selectionButton"
                    : step == 6 ? "selectAllAction"
                                : "invertSelectionAction";
          auto button = w->findChild<QQuickItem *>(id);
          if (!button || !button->isVisible() || !button->isEnabled() ||
              !button->window())
            return;
          if (button->width() < 44 || button->height() < 44)
            qFatal("menu hit target below 44px");
          QTest::mouseClick(
              button->window(), Qt::LeftButton, Qt::NoModifier,
              button->mapToScene(button->boundingRect().center()).toPoint());
          menuOpen = !menuOpen;
          if (menuOpen)
            return;
        } else if (channel == "keyboard") {
          QTest::keyClick(w, Qt::Key_A,
                          step == 6 ? Qt::ControlModifier
                                    : Qt::ControlModifier | Qt::ShiftModifier);
        } else {
          QVariant ok;
          if (!QMetaObject::invokeMethod(
                  registry, "dispatch", Q_RETURN_ARG(QVariant, ok),
                  Q_ARG(QVariant, QVariant(step == 6 ? "all" : "invert"))) ||
              !ok.toBool())
            qFatal("all/invert dispatch");
        }
        ++step;
        return;
      }
      if (step == 8) {
        printf("PASS %s selection 1 5 3 7 0 31 0\n", qPrintable(channel));
        ++step;
        if (channel == "mouse") {
          QQuickItem *item = nullptr;
          if (!QMetaObject::invokeMethod(list, "itemAtIndex",
                                         Q_RETURN_ARG(QQuickItem *, item),
                                         Q_ARG(int, 0)) ||
              !item)
            qFatal("missing first executable");
          QTest::mouseDClick(
              w, Qt::LeftButton, Qt::NoModifier,
              item->mapToScene(QPointF(90, item->height() / 2)).toPoint());
        } else if (channel == "keyboard") {
          QTest::keyClick(w, Qt::Key_Home);
          QTest::keyClick(w, Qt::Key_Return);
        } else {
          timer->stop();
          QCoreApplication::quit();
        }
        return;
      }
      const int row = QList<int>{0, 0, 2, 1, 2, 0}[step];
      const auto mod =
          QList<Qt::KeyboardModifiers>{Qt::NoModifier,
                                       Qt::NoModifier,
                                       Qt::ControlModifier,
                                       Qt::ShiftModifier,
                                       Qt::ControlModifier | Qt::ShiftModifier,
                                       Qt::NoModifier}[step];
      if (channel == "mouse") {
        QQuickItem *item = nullptr;
        if (!QMetaObject::invokeMethod(list, "itemAtIndex",
                                       Q_RETURN_ARG(QQuickItem *, item),
                                       Q_ARG(int, row)) ||
            !item)
          return;
        const auto point =
            step == 5 ? list->mapToScene(QPointF(90, list->height() - 20))
                      : item->mapToScene(QPointF(90, item->height() / 2));
        QTest::mouseClick(w, Qt::LeftButton, mod, point.toPoint());
      } else if (channel == "keyboard") {
        if (step == 1)
          QTest::keyClick(w, Qt::Key_Home);
        if (step == 2) {
          for (int i = 0; i < 2; ++i)
            QTest::keyClick(w, Qt::Key_Down, mod);
          QTest::keyClick(w, Qt::Key_Space, mod);
        }
        if (step == 3)
          QTest::keyClick(w, Qt::Key_Up, mod);
        if (step == 4)
          QTest::keyClick(w, Qt::Key_Down, mod);
        if (step == 5)
          QTest::keyClick(w, Qt::Key_Space,
                          Qt::ControlModifier | Qt::ShiftModifier);
      } else {
        const QString code = QStringList{"",      "selectOne", "toggleItem",
                                         "range", "addRange",  "clear"}[step];
        view->setProperty("currentIndex", row);
        QVariant ok;
        if (!QMetaObject::invokeMethod(registry, "dispatch",
                                       Q_RETURN_ARG(QVariant, ok),
                                       Q_ARG(QVariant, QVariant(code))) ||
            !ok.toBool())
          qFatal("dispatch failed %s", qPrintable(code));
      }
      ++step;
      return;
    }
  });
  timer->start(300);
}
Q_COREAPP_STARTUP_FUNCTION(probe)
