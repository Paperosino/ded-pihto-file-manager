#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QQuickWindow>
#include <QQuickItem>
#include <QTest>
#include <QTimer>

static void run() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [] {
    static int stage = 0;
    for (auto *win : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(win);
      if (!w || !w->isVisible())
        continue;
      auto *rows = w->findChild<QAbstractItemModel *>("folderModel");
      if (!rows || rows->property("busy").toBool())
        continue;
      const auto mode = qEnvironmentVariable("MODE");
      if (stage == 2 && (mode == "disabled" || mode == "solid")) {
        auto *banner = w->findChild<QQuickItem *>("folderErrorBanner");
        auto *reason = w->findChild<QQuickItem *>("emptyStateReason");
        auto *primary = w->findChild<QQuickItem *>("emptyStatePrimary");
        auto *secondary = w->findChild<QQuickItem *>("emptyStateSecondary");
        if (!reason || !reason->isVisible() || !primary || !primary->isVisible()) continue;
        if ((banner && banner->isVisible()) || (secondary && secondary->isVisible()))
          std::_Exit(18);
        if (reason->property("text").toString() != (mode == "solid" ? QStringLiteral("Чтение одного файла может потребовать распаковки непрерывного блока 7z больше 1 ГиБ. Это превышает лимит просмотра.") : QStringLiteral("Эта сборка не поддерживает архивы RAR.")))
          std::_Exit(16);
        std::_Exit(w->grabWindow().save("view.png") ? 0 : 17);
      }
      if (!rows->rowCount()) continue;
      if (!stage) {
        if (rows->rowCount() != 1)
          std::_Exit(11);
        stage = 1;
        QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
        return;
      }
      if (stage == 1) {
        stage = 2;
        QTest::keyClick(w, Qt::Key_Return);
        return;
      }
      if (!rows->property("location").toString().startsWith("archive://"))
        continue;
      auto *notice = w->findChild<QQuickItem *>("volumeReadOnlyNotice");
      if (!notice || !notice->isVisible())
        continue;
      const int count = mode.startsWith("rar") ? 1 : 2;
      if (rows->rowCount() != count)
        std::_Exit(13);
      for (int i = 0; i < count; ++i) {
        const auto index = rows->index(i, 0);
        const auto expected = i ? "second.txt" : "first.txt";
        if (index.data(rows->roleNames().key("name")).toString() != (QString(QChar(0x2068)) + expected + QChar(0x2069)) ||
            !index.data(rows->roleNames().key("entryUri")).toString().endsWith(QString("!/") + expected))
          std::_Exit(14);
      }
      if (!w->grabWindow().save("view.png"))
        std::_Exit(15);
      std::_Exit(0);
    }
  });
  timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(run)
