// One scenario per disposable application process. Observe the actual ListView
// after swap.
#include <chrono>
#include <QAbstractEventDispatcher>
#include <QElapsedTimer>
#include <QGuiApplication>
#include <QJsonDocument>
#include <QJsonObject>
#include <QPixmapCache>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <sys/resource.h>

namespace {
QQuickItem *visible(QQuickItem *root, const QString &name) {
  if (!root || !root->isVisible())
    return nullptr;
  if (root->objectName() == name)
    return root;
  for (auto *item : root->childItems())
    if (auto *hit = visible(item, name))
      return hit;
  return nullptr;
}
class Chapter final : public QObject {
  QQuickWindow *window = nullptr;
  const QByteArray scenario = qgetenv("HICS_CHAPTER");
  int step = 0;
  int wakes = 0;
  int before = -1;
  QElapsedTimer timer;
  void finish(QJsonObject data) {
    step = 99;
    puts(QJsonDocument(data).toJson(QJsonDocument::Compact).constData());
    fflush(stdout);
    QCoreApplication::quit();
  }
  void idle() {
    rusage start{};
    if (getrusage(RUSAGE_SELF, &start))
      return;
    connect(QAbstractEventDispatcher::instance(),
            &QAbstractEventDispatcher::awake, this, [this] { ++wakes; });
    timer.start();
    QTimer::singleShot(10000, Qt::PreciseTimer, this, [this, start] {
      rusage end{};
      if (getrusage(RUSAGE_SELF, &end))
        return;
      auto us = [](timeval t) {
        return qint64(t.tv_sec) * 1000000 + t.tv_usec;
      };
      auto cpu = us(end.ru_utime) + us(end.ru_stime) - us(start.ru_utime) -
                 us(start.ru_stime);
      finish({{"duration", timer.nsecsElapsed()},
              {"cpu_us", cpu},
              {"wakeups", wakes}});
    });
  }
  void frame() {
    if (step == 99)
      return;
    auto *root = window->contentItem();
    if (step == 0) {
      auto *list = visible(root, "listViewport");
      if (!list ||
          list->property("count").toInt() !=
              qEnvironmentVariableIntValue("HICS_ITEMS") ||
          !window->isActive()) {
        window->update();
        return;
      }
      if (scenario == "resident") {
        step = 99;
        puts("resident");
        fflush(stdout);
        return;
      }
      if (scenario == "ready") {
        finish({{"ready",
                 qint64(std::chrono::duration_cast<std::chrono::nanoseconds>(
                            std::chrono::steady_clock::now().time_since_epoch())
                            .count())}});
        return;
      }
      if (scenario == "idle") {
        step = 99;
        QTimer::singleShot(1500, this, [this] { idle(); });
        return;
      }
      if (scenario == "icons") {
        QPixmap pix(64, 64);
        for (int i = 0; i < 2048; ++i) {
          pix.fill(QColor::fromRgb(i));
          if (!QPixmapCache::insert(QString::number(i), pix))
            return;
        }
        qint64 bytes = 0;
        for (int i = 0; i < 2048; ++i) {
          QPixmap out;
          if (QPixmapCache::find(QString::number(i), &out))
            bytes += out.toImage().sizeInBytes();
        }
        finish({{"bytes", bytes},
                {"capacity", QPixmapCache::cacheLimit() * 1024}});
        return;
      }
      if (scenario == "delegate") {
        auto *content = list->property("contentItem").value<QQuickItem *>();
        if (!content)
          return;
        auto rows = [content] {
          int n = 0;
          for (auto *child : content->childItems())
            if (child->property("index").isValid() &&
                child->property("name").isValid())
              ++n;
          return n;
        };
        if (before < 0) {
          before = rows();
          timer.start();
          window->resize(window->width(), window->height() + 2400);
          window->update();
          return;
        }
        if (rows() - before < 10 && timer.elapsed() < 2000) {
          window->update();
          return;
        }
        const auto elapsed = timer.nsecsElapsed();
        finish({{"count", rows() - before}, {"ns", elapsed}});
        return;
      }
      if (scenario != "columns")
        return;
      step = 1;
      timer.start();
      QTest::keyClick(window, Qt::Key_3, Qt::ControlModifier);
    } else {
      auto *columns = visible(root, "columnsView");
      if (columns && visible(root, QString("columnsRow-%1-0").arg(step - 1))) {
        if (step == 3) {
          finish({{"levels", columns->property("columnCount").toInt()},
                  {"ns", timer.nsecsElapsed()}});
          return;
        }
        const int index = step - 1;
        ++step;
        if (!QMetaObject::invokeMethod(
                columns, "choose", Q_ARG(QVariant, index), Q_ARG(QVariant, 0),
                Q_ARG(QVariant, 0), Q_ARG(QVariant, true)))
          return;
      }
    }
    window->update();
  }
  bool eventFilter(QObject *obj, QEvent *event) override {
    if (!window && event->type() == QEvent::Show &&
        (window = qobject_cast<QQuickWindow *>(obj))) {
      connect(window, &QQuickWindow::frameSwapped, this, &Chapter::frame,
              Qt::QueuedConnection);
      QTimer::singleShot(25000, this, [] { QCoreApplication::exit(2); });
    }
    return false;
  }

public:
  explicit Chapter(QObject *app) : QObject(app) {
    app->installEventFilter(this);
  }
};
void install() {
  if (qEnvironmentVariableIsSet("HICS_CHAPTER")) {
    new Chapter(qApp);
    qunsetenv("LD_PRELOAD");
  }
}
} // namespace
Q_COREAPP_STARTUP_FUNCTION(install)
