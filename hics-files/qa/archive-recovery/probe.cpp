#include <QAbstractItemModel>
#include <QFile>
#include <QGuiApplication>
#include <QJsonArray>
#include <QJsonDocument>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
static QQuickItem *encodingButton(QQuickItem *root, int id) {
  if (!root->isVisible())
    return nullptr;
  if (root->objectName() == QString("archiveEncoding%1").arg(id))
    return root;
  for (auto *child : root->childItems())
    if (auto *result = encodingButton(child, id))
      return result;
  return nullptr;
}
static void run() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [] {
    static QString mode = qEnvironmentVariable("MODE");
    static int stage = mode == "choose" ? 0 : 4;
    auto dir = qEnvironmentVariable("D");
    for (auto *win : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(win);
      if (!w || !w->isVisible())
        continue;
      auto *model = w->findChild<QObject *>("folderModel");
      if (!model || model->property("busy").toBool() ||
          !model->property("totalCount").toInt())
        continue;
      const bool cut = stage < 2;
      QString stem = stage >= 4 ? "legacy" : cut ? "cut" : "whole";
      QString path = "archive://" + dir + "/" + stem + ".zip!/";
      if (stage % 2 == 0 && stage <= 4) {
        bool ok = false;
        if (!QMetaObject::invokeMethod(model, "openDirectory",
                                       Q_RETURN_ARG(bool, ok),
                                       Q_ARG(QString, path)) ||
            !ok)
          std::exit(11);
        ++stage;
        return;
      }
      auto *notice = w->findChild<QQuickItem *>("volumeReadOnlyNotice");
      if (!notice || !notice->isVisible())
        continue;
      auto text = notice->property("text").toString();
      if (stage >= 5) {
        auto *rows = qobject_cast<QAbstractItemModel *>(model);
        if (!rows || rows->rowCount() != 1)
          std::exit(14);
        auto index = rows->index(0, 0);
        auto name = index.data(rows->roleNames().key("name")).toString();
        auto uri = index.data(rows->roleNames().key("entryUri")).toString();
        constexpr int sequence[] = {0, 1, 3, 4, 5, 0, 2};
        const int offset = stage - 5;
        const int expected = mode == "restart" ? 2 : sequence[offset];
        const QStringList labels = {"р.txt", "р.txt", "а.txt",
                                    "\\u{FFFD}.txt", "α.txt", "à.txt"};
        if (model->property("archiveEncoding").toInt() != expected)
          std::exit(19);
        fprintf(stderr, "%s %s %s\n", qPrintable(mode), qPrintable(name),
                qPrintable(uri));
        if (!name.contains(labels.at(expected)) ||
            !uri.contains("%E0.txt", Qt::CaseInsensitive))
          std::exit(15);
        auto *button =
            encodingButton(w->contentItem(), sequence[(offset + 1) % 7]);
        if (!button || !button->isVisible())
          continue;
        auto *sample = button->parentItem()->findChild<QQuickItem *>("archiveEncodingSample");
        if (!sample || !sample->isVisible() ||
            !sample->property("text").toString().contains(name))
          std::exit(24);
        if (offset < 6 && mode == "choose") {
          if (offset == 0) {
            w->grabWindow().save(dir + "/../before.png");
            if (!QFile::rename(dir + "/legacy.zip", dir + "/hidden.zip"))
              std::exit(16);
          }
          auto point =
              button->mapToScene(button->boundingRect().center()).toPoint();
          ++stage;
          QTest::mouseMove(w, point);
          QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier, point);
          return;
        }
        if (offset == 6 &&
            !QFile::rename(dir + "/hidden.zip", dir + "/legacy.zip"))
          std::exit(17);
        if (!w->grabWindow().save(dir + "/../" + mode + ".png"))
          std::exit(18);
        qApp->quit();
        return;
      }
      qInfo() << stage << text << model->property("totalCount");
      if (model->property("totalCount").toInt() != (cut ? 7 : 10) ||
          text.contains("повреждён") != cut || text.isEmpty())
        std::exit(12);
      if (!w->grabWindow().save(dir + "/../" + stem + ".png"))
        std::exit(13);
      ++stage;
      return;
    }
  });
  timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(run)
