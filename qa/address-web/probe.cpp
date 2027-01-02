#include <QDesktopServices>
#include <QGuiApplication>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <cstdlib>

bool QDesktopServices::openUrl(const QUrl &) {
  qCritical("address probe: unsolicited external launch");
  std::_Exit(27);
}

static void capture() {
  auto *timer = new QTimer(qApp);
  timer->setSingleShot(true);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    static int stage = 0;
    static QString initial;
    static const bool escape = qEnvironmentVariable("CASE") == "escape";
    static const QString origin =
        escape ? "http://example.invalid" : "https://example.invalid";
    static const QString url = origin + "/sample.txt?private=123";
    // Single-shot: QTest may dispatch events before a key release.
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      if (!w || !w->isExposed())
        continue;
      auto *model = w->findChild<QObject *>("folderModel");
      if (!model)
        continue;
      auto item = [w](const char *name) {
        return w->findChild<QQuickItem *>(QString::fromLatin1(name));
      };
      auto *field = item("addressField");
      auto *view = item("folderView");
      auto *offer = item("webDownloadOffer");
      auto *launch = item("openWebDownload");
      auto *close = item("webDownloadClose");
      auto *host = item("webDownloadHost");
      if (!field || !view || !offer || !launch || !close || !host)
        std::_Exit(11);
      const auto path = model->property("location").toString();
      if (stage && (path != initial || model->property("count").toInt() != 1 ||
                    model->property("busy").toBool()))
        std::_Exit(12);
      if (!stage) {
        if (path.isEmpty() || model->property("busy").toBool() ||
            model->property("count").toInt() != 1)
          break;
        if (offer->isVisible())
          std::_Exit(13);
        initial = path;
        QTest::keyClick(w, Qt::Key_L, Qt::ControlModifier);
      } else if (stage == 1) {
        if (!field->hasActiveFocus())
          break;
        for (char c : url.toLatin1())
          QTest::keyClick(w, c);
        if (field->property("text").toString() != url || offer->isVisible())
          std::_Exit(14);
        QTest::keyClick(w, Qt::Key_Return);
      } else if (stage == 2 || stage == 3) {
        auto *focused = stage == 2 ? launch : close;
        if (!offer->isVisible() || !focused->hasActiveFocus())
          break;
        if (offer->property("webUrl").toString() != url ||
            host->property("text").toString() != origin || !host->isVisible() ||
            !launch->isVisible() || !close->isVisible())
          std::_Exit(15);
        for (auto *child : {host, launch, close}) {
          const auto bounds =
              child->mapRectToItem(offer, child->boundingRect());
          if (bounds.isEmpty() ||
              !offer->boundingRect().adjusted(-1, -1, 1, 1).contains(bounds))
            std::_Exit(16);
        }
        if (!w->grabWindow().save(stage == 2 ? "/work/offer.png"
                                             : "/work/tab.png"))
          std::_Exit(17);
        if (stage == 2)
          QTest::keyClick(w, Qt::Key_Tab);
        else
          QTest::keyClick(w, escape ? Qt::Key_Escape : Qt::Key_Space);
      } else {
        if (offer->isVisible() || !view->hasActiveFocus())
          break;
        if (!offer->property("webUrl").toString().isEmpty() ||
            !w->grabWindow().save("/work/closed.png"))
          std::_Exit(18);
        qInfo("PASS address offer closed without launch");
        QCoreApplication::quit();
        return;
      }
      ++stage;
      qInfo("address probe stage %d", stage);
      break;
    }
    timer->start(100);
  });
  timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(capture)
