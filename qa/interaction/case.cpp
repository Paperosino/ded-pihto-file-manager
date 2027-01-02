#include <QDir>
#include <QGuiApplication>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
static void runCase() {
  auto t = new QTimer(qApp);
  QObject::connect(t, &QTimer::timeout, t, [t] {
    static int step = 0;
    for (auto window : QGuiApplication::allWindows()) {
      auto w = qobject_cast<QQuickWindow *>(window);
      if (!w || !w->isVisible())
        continue;
      auto view = w->findChild<QQuickItem *>("folderView");
      auto model = w->findChild<QObject *>("folderModel");
      if (!view || !model || model->property("busy").toBool() ||
          model->property("refreshing").toBool() ||
          model->property("creatingDirectory").toBool())
        continue;
      auto names = QDir::home().entryList(QDir::AllEntries |
                                          QDir::NoDotAndDotDot | QDir::Hidden);
      fprintf(stderr, "case %d count %d file %s error %s\n", step,
              model->property("count").toInt(), qPrintable(names.join(",")),
              qPrintable(model->property("creationError").toString()));
      if (!model->property("creationError").toString().isEmpty()) {
        QCoreApplication::exit(2);
        return;
      }
      if (model->property("count").toInt() != 1)
        continue;
      if (step == 0) {
        if (names != QStringList{"Sample"})
          return;
        view->forceActiveFocus();
        QTest::keyClick(w, Qt::Key_Home);
        QTest::keyClick(w, Qt::Key_F2);
        ++step;
        return;
      }
      if (step == 1) {
        if (!view->property("newFolderEditing").toBool())
          return;
        QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
        for (auto key :
             {Qt::Key_S, Qt::Key_A, Qt::Key_M, Qt::Key_P, Qt::Key_L, Qt::Key_E})
          QTest::keyClick(w, key);
        QTest::keyClick(w, Qt::Key_Return);
        ++step;
        return;
      }
      if (names != QStringList{"sample"} ||
          view->property("newFolderEditing").toBool())
        return;
      t->stop();
      puts("PASS case-only rename via F2");
      QCoreApplication::quit();
      return;
    }
  });
  t->start(300);
}
Q_COREAPP_STARTUP_FUNCTION(runCase)
