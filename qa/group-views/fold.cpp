#include <QFile>
#include <QGuiApplication>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>

static void checkFolds() {
  auto timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    static int step = qEnvironmentVariableIsSet("RESTORE_FOLD") ? 3 : 0;
    for (auto window : QGuiApplication::allWindows()) {
      auto w = qobject_cast<QQuickWindow *>(window);
      if (!w || !w->isVisible())
        continue;
      auto model = w->findChild<QObject *>("folderModel");
      auto view = w->findChild<QQuickItem *>("listViewport");
      auto bar = w->findChild<QQuickItem *>("folderGroupHeader");
      if (!model || !view || !bar || !bar->isVisible() ||
          model->property("busy").toBool() ||
          model->property("refreshing").toBool() ||
          model->property("sorting").toBool())
        continue;
      const int rows = view->property("count").toInt();
      const int folded = model->property("collapsedCount").toInt();
      fprintf(stderr, "fold %d rows=%d collapsed=%d\n", step, rows, folded);
      auto click = [&](const char *id) {
        auto button = bar->findChild<QQuickItem *>(id);
        if (!button || !button->isVisible() || !button->isEnabled())
          return;
        ++step;
        QTest::mouseClick(
            w, Qt::LeftButton, Qt::NoModifier,
            button->mapToScene(button->boundingRect().center()).toPoint());
      };
      auto save = [&] {
        if (!w->grabWindow().save(qEnvironmentVariable("D") + "/fold" +
                                  QString::number(step) + ".png"))
          QCoreApplication::exit(11);
      };
      switch (step) {
      case 0:
        if (rows != 90 || folded || model->property("groupField").toInt() != 9)
          return;
        if (!QMetaObject::invokeMethod(model, "selectRow", Q_ARG(int, 0),
                                       Q_ARG(int, 0)))
          QCoreApplication::exit(12);
        ++step;
        return;
      case 1:
        if (model->property("selectedCount").toInt() == 1)
          click("collapseGroup");
        return;
      case 2:
        if (rows != 50 || folded != 1 ||
            model->property("selectedCount").toInt() != 0)
          return;
        save();
        puts("PASS collapse hides selected group");
        break;
      case 3:
        if (rows != 50 || folded != 1)
          return;
        if (!QMetaObject::invokeMethod(model, "setFilter",
                                       Q_ARG(QString, QStringLiteral("file4")),
                                       Q_ARG(int, 0), Q_ARG(bool, false)))
          QCoreApplication::exit(13);
        ++step;
        return;
      case 4:
        if (rows != 10 || folded != 1)
          return;
        if (!QMetaObject::invokeMethod(model, "clearFilter"))
          QCoreApplication::exit(14);
        ++step;
        return;
      case 5:
        if (rows != 50 || folded != 1)
          return;
        click("collapseGroup");
        return;
      case 6:
        if (rows || folded != 2)
          return;
        save();
        click("expandGroup");
        return;
      case 7: {
        if (rows != 50 || folded != 1)
          return;
        auto action = w->findChild<QObject *>("expandAllGroups");
        if (!action || !QMetaObject::invokeMethod(action, "click"))
          QCoreApplication::exit(15);
        ++step;
        return;
      }
      case 8:
        if (rows != 90 || folded)
          return;
        save();
        view->setProperty("contentY", view->property("originY"));
        step = 12;
        return;
      case 12: {
        auto title = bar->findChild<QQuickItem *>("folderGroupTitle");
        if (!title || title->property("text").toString() != "image/png")
          return;
        step = 8;
        click("collapseGroup");
        return;
      }
      case 9: {
        if (rows != 50 || folded != 1)
          return;
        QFile text("added.txt"), image("added.PNG");
        if (!text.open(QIODevice::NewOnly | QIODevice::WriteOnly) ||
            !image.open(QIODevice::NewOnly | QIODevice::WriteOnly) ||
            text.write("plain text sample\n") != 18 ||
            image.write(QByteArray::fromHex("89504e470d0a1a0a")) != 8)
          QCoreApplication::exit(16);
        ++step;
        return;
      }
      case 10: {
        if (rows != 51 || folded != 1)
          return;
        auto action = w->findChild<QObject *>("groupBy-2");
        if (!action || !QMetaObject::invokeMethod(action, "click"))
          QCoreApplication::exit(17);
        ++step;
        return;
      }
      case 11:
        if (rows != 92 || folded || model->property("groupField").toInt() != 2)
          return;
        puts("PASS restored folds filter empty undo and expand all");
        puts("PASS folded refresh and criterion reset");
        break;
      }
      timer->stop();
      QCoreApplication::quit();
      return;
    }
  });
  timer->start(300);
}
Q_COREAPP_STARTUP_FUNCTION(checkFolds)
