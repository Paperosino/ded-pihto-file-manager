#include <QGuiApplication>
#include <QJsonArray>
#include <QJsonDocument>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>

static QString uri(const QString &path) {
  return QUrl::fromLocalFile(path).toString(QUrl::FullyEncoded);
}
static void run() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [] {
    static int stage = 0;
    auto dir = qEnvironmentVariable("D");
    for (auto *win : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(win);
      if (!w || !w->isVisible())
        continue;
      auto *model = w->findChild<QObject *>("folderModel");
      auto *view = w->findChild<QObject *>("folderView");
      if (!model || !view || model->property("busy").toBool() ||
          model->property("refreshing").toBool() ||
          model->property("sorting").toBool())
        continue;
      if (stage == 2 && w->grabWindow().isNull()) continue;
      auto count = model->property("count").toInt();
      if (stage == 0 && count == 90) {
        ++stage;
        QTest::keyClick(w, Qt::Key_2, Qt::ControlModifier);
        if (!QMetaObject::invokeMethod(model, "sortBy", Q_ARG(int, 0),
                                       Q_ARG(bool, false)))
          std::exit(7);
        return;
      }
      auto *list = w->findChild<QQuickItem *>("listViewport");
      if (!list || !list->isVisible())
        continue;
      if (stage == 1) {
        if (list->property("contentY").toReal() > 100)
          std::exit(2);
        ++stage;
        QJsonArray urls{uri(dir + "/src/zb.txt"), uri(dir + "/src/za.txt")};
        QString sources = QString::fromUtf8(
            QJsonDocument(urls).toJson(QJsonDocument::Compact));
        if (!QMetaObject::invokeMethod(
                w, "beginTransfer", Q_ARG(QVariant, QVariant::fromValue(view)),
                Q_ARG(QVariant, sources), Q_ARG(QVariant, uri(dir + "/home")),
                Q_ARG(QVariant, -1), Q_ARG(QVariant, QString())))
          std::exit(3);
        if (qEnvironmentVariable("CASE") == "move")
          w->setProperty("pasteMode", "move");
        return;
      }
      if (stage != 2 || count != 92 ||
          model->property("selectedCount").toInt() != 2)
        continue;
      QString selection;
      if (!QMetaObject::invokeMethod(model, "selectedUrisJson",
                                     Q_RETURN_ARG(QString, selection)))
        std::exit(4);
      QJsonArray expected{uri(dir + "/home/za.txt"), uri(dir + "/home/zb.txt")};
      if (QJsonDocument::fromJson(selection.toUtf8()).array() != expected)
        std::exit(5);
      QQuickItem *first = nullptr;
      QMetaObject::invokeMethod(list, "itemAtIndex",
                                Q_RETURN_ARG(QQuickItem *, first),
                                Q_ARG(int, 90));
      if (!first || view->property("currentIndex").toInt() != 90)
        continue;
      auto rect = first->mapRectToItem(list, first->boundingRect());
      for (const char *id : {"copyCancel", "batchUndoDismiss"}) {
        auto *button = w->findChild<QQuickItem *>(id);
        if (button && button->isVisible() && button->isEnabled()) {
          auto pos =
              button->mapToScene(button->boundingRect().center()).toPoint();
          QTest::mouseMove(w, pos);
          QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier, pos);
          return;
        }
      }
      if (rect.top() < 0 || rect.bottom() > list->height() + 1)
        continue;
      if (!w->grabWindow().save(dir + "/result.png"))
        std::exit(6);
      puts("PASS published selection and scroll");
      QCoreApplication::quit();
      return;
    }
  });
  timer->start(300);
}
Q_COREAPP_STARTUP_FUNCTION(run)
