#include <QDesktopServices>
#include <QGuiApplication>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <cstdlib>

bool QDesktopServices::openUrl(const QUrl &) {
  qCritical("invalid address triggered an external launch");
  std::_Exit(27);
}

static void rejectedAddress() {
  auto *timer = new QTimer(qApp);
  timer->setSingleShot(true);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    static int stage = 0;
    static QString initial;
    static const bool multiple = qEnvironmentVariable("CASE") == "multiple";
    static const QString raw =
        multiple ? QStringLiteral("https://first.invalid/a\r\nhttp://second.invalid/b")
                 : QStringLiteral("https://demo:probe-private@first.invalid/a");
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      if (!w || !w->isExposed())
        continue;
      auto *folder = w->findChild<QObject *>("folderModel");
      if (!folder)
        continue;
      const auto item = [w](const char *name) {
        return w->findChild<QQuickItem *>(QString::fromLatin1(name));
      };
      auto *field = item("addressField");
      auto *offer = item("webDownloadOffer");
      auto *launch = item("openWebDownload");
      auto *error = item("trashErrorLabel");
      auto *view = item("folderView");
      if (!field || !offer || !launch || !error || !view)
        std::_Exit(11);
      const auto path = folder->property("location").toString();
      const bool ready = !path.isEmpty() && !folder->property("busy").toBool() &&
                         folder->property("count").toInt() == 1;
      if (!stage && !ready)
        break;
      if (!ready || (stage && initial != path))
        std::_Exit(12);
      if (offer->isVisible() || launch->isVisible() ||
          !offer->property("webUrl").toString().isEmpty())
        std::_Exit(13);
      if (!stage) {
        initial = path;
        QTest::keyClick(w, Qt::Key_L, Qt::ControlModifier);
      } else if (stage == 1) {
        if (!field->hasActiveFocus())
          break;
        // A literal CR/LF must reach the validator, not submit the first URL
        // as a pair of simulated Enter keys. This is not a clipboard test.
        if (multiple)
          field->setProperty("text", raw);
        else
          for (char c : raw.toLatin1())
            QTest::keyClick(w, c);
        if (field->property("text").toString() != raw || error->isVisible())
          std::_Exit(14);
        QTest::keyClick(w, Qt::Key_Return);
      } else if (stage == 2) {
        if (!error->isVisible())
          break;
        const auto expected = QCoreApplication::translate(
            "HicsFileManager", "Could not open the browser.");
        if (!field->hasActiveFocus() || field->property("text").toString() != raw ||
            error->property("text").toString() != expected)
          std::_Exit(15);
        QTest::keyClick(w, Qt::Key_Escape);
      } else {
        if (!view->hasActiveFocus())
          break;
        if (field->property("text").toString() != initial)
          std::_Exit(16);
        qInfo("PASS invalid address rejected without launch");
        QCoreApplication::quit();
        return;
      }
      ++stage;
      break;
    }
    timer->start(100);
  });
  timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(rejectedAddress)
