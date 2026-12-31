#include <QAbstractItemModel>
#include <QDir>
#include <QFile>
#include <QGuiApplication>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
static void probe(QQuickWindow *w, QQuickItem *view) {
  if (!QTest::qWaitFor([&] { return w->isActive(); }))
    qFatal("window inactive");
  QTest::qWaitFor(
      [] {
        QFile f(qEnvironmentVariable("HICS_ORCA_SPEECH_LOG"));
        return f.open(QIODevice::ReadOnly) && f.readAll().count("speak\"") > 1;
      },
      35000);
  QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
  if (!QTest::qWaitFor([&] { return view->property("selectionCount") == 2; }))
    qFatal("no selection");
  QTest::keyClick(w, Qt::Key_R, Qt::ControlModifier | Qt::ShiftModifier);
  QQuickItem *label = nullptr;
  auto find = [&](auto &&self, QQuickItem *parent) -> QQuickItem * {
    if (!parent)
      return nullptr;
    if (parent->objectName() == "batchNameChange" && parent->isVisible() &&
        parent->property("before") == "first.txt" &&
        parent->property("after").toString().startsWith("first-"))
      return parent;
    for (auto *child : parent->childItems())
      if (auto *result = self(self, child))
        return result;
    return nullptr;
  };
  if (!QTest::qWaitFor([&] {
        return (label = find(find, w->findChild<QQuickItem *>(
                                       "batchRenamePreview"))) != nullptr;
      })) {
    w->grabWindow().save("failure.png");
    qFatal("no name");
  }
  QFile speech(qEnvironmentVariable("HICS_ORCA_SPEECH_LOG"));
  if (!speech.open(QIODevice::ReadOnly))
    qFatal("no speech");
  speech.seek(speech.size());
  auto after = label->property("after").toByteArray();
  label->forceActiveFocus();
  if (!label->hasActiveFocus())
    qFatal("focus failed");
  QByteArray log;
  if (!QTest::qWaitFor(
          [&] {
            log += speech.readAll();
            for (const auto &line : log.split('\n'))
              if (line.contains("\"speak\"") && line.contains("first.txt") &&
                  line.contains(after))
                return true;
            return false;
          },
          45000))
    qFatal("missing speech");
  qApp->quit();
}
static void setup() {
  qunsetenv("LD_PRELOAD");
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      auto *view = w ? w->findChild<QQuickItem *>("folderView") : nullptr;
      auto *folder =
          w ? w->findChild<QAbstractItemModel *>("folderModel") : nullptr;
      if (!folder || folder->property("busy").toBool() ||
          folder->property("sorting").toBool() ||
          folder->property("refreshing").toBool() ||
          folder->rowCount() !=
              QDir::home().entryList({"*.txt"}, QDir::Files).size())
        continue;
      if (view && w->isVisible() && view->hasActiveFocus()) {
        timer->stop();
        probe(w, view);
        return;
      }
    }
  });
  timer->start(50);
}
Q_COREAPP_STARTUP_FUNCTION(setup)
