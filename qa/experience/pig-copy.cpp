// Run only in the isolated Pig Stump peer. Its own Copy action publishes the offer.
#include <QApplication>
#include <QAbstractButton>
#include <QLabel>
#include <QTimer>
static void copyScreenshot() {
  qunsetenv("LD_PRELOAD");
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [clicked = false]() mutable {
    for (auto *widget : QApplication::allWidgets()) {
      if (!widget->isVisible()) continue;
      if (!clicked && widget->accessibleName() == "Копировать изображение" && widget->isEnabled()) {
        if (auto *button = qobject_cast<QAbstractButton *>(widget)) {
          clicked = true;
          button->click();
          return;
        }
      }
      auto *label = qobject_cast<QLabel *>(widget);
      if (clicked && label && label->text() == "Изображение скопировано") {
        fprintf(stderr, "PASS Pig Stump Copy\n");
        QCoreApplication::exit(0);
        return;
      }
    }
  });
  timer->start(40);
  QTimer::singleShot(15000, qApp, [] { QCoreApplication::exit(3); });
}
Q_COREAPP_STARTUP_FUNCTION(copyScreenshot)
