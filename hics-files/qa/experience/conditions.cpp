#include <QDir>
#include <QFile>
#include <QGuiApplication>
#include <QQmlEngine>
#include <QQmlExpression>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTest>
#include <QTimer>
#include <cerrno>
#include <sys/inotify.h>
#include <unistd.h>

static QQuickItem *find(QQuickItem *root, const QString &name) {
  if (!root || !root->isVisible())
    return nullptr;
  if (root->objectName() == name)
    return root;
  for (auto *child : root->childItems())
    if (auto *item = find(child, name))
      return item;
  return nullptr;
}
static void probe(QQuickWindow *w, QQuickItem *) {
  auto *input = w->findChild<QQuickItem *>("searchQuery");
  auto *list = w->findChild<QQuickItem *>("searchResults");
  auto *model = w->findChild<QObject *>("indexedSearch");
  auto item = [&](QString name) { return find(w->contentItem(), name); };
  auto wait = [&](auto fn, const char *label) {
    if (!QTest::qWaitFor(fn, 7000)) {
      w->grabWindow().save("/work/fail.png");
      qFatal("FAIL %s query=%s count=%d", label,
             qPrintable(input->property("text").toString()), list->property("count").toInt());
    }
  };
  auto hit = [&](const char *name) {
    wait([&] { return item(name) && item(name)->isEnabled(); }, name);
    QSignalSpy frame(w, &QQuickWindow::frameSwapped);
    w->update();
    wait([&] { return !frame.isEmpty(); }, "frame");
    auto *button = item(name);
    QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier,
                      button->mapToScene(button->boundingRect().center()).toPoint());
  };
  QTest::keyClick(w, Qt::Key_F, Qt::ControlModifier | Qt::ShiftModifier);
  wait([&] { return input->hasActiveFocus(); }, "search");
  hit("searchConditions");
  hit("condition-type:file");
  hit("condition-mtime:<last7d");
  hit("condition-size:<1M");
  hit("condition--name:.tmp");
  hit("condition-\"tag:Team A\"");
  const QString expected = "type:file mtime:<last7d size:<1M -name:.tmp \"tag:Team A\"";
  wait([&] {
    return input->property("text") == expected && item("conditionPreview") &&
           item("conditionPreview")->property("text") == expected &&
           item("conditionCount")->property("text").toString().endsWith("1") &&
           list->property("count") == 1 && !model->property("busy").toBool() &&
           model->property("snapshot").toString().contains("invoice.txt");
  }, "combined hit");
  if (!w->grabWindow().save("/work/conditions.png"))
    std::exit(1);
  hit("conditionsToText");
  wait([&] { return input->hasActiveFocus(); }, "text");
  const auto original = "  " + expected + "  ";
  input->setProperty("text", original);
  hit("searchConditions");
  wait([&] { return item("condition-type:file") &&
                   item("condition-type:file")->property("checked").toBool() &&
                   item("condition-\"tag:Team A\"") &&
                   item("condition-\"tag:Team A\"")->property("checked").toBool(); }, "reload");
  hit("conditionsToText");
  wait([&] { return input->hasActiveFocus() && input->property("text")==original; }, "lossless");
  const QString complex = "(type:file | type:dir) -name:tmp";
  input->setProperty("text", complex);
  wait([&] { return !item("searchConditions")->isEnabled() &&
                   input->property("text")==complex && !input->property("readOnly").toBool(); }, "complex");
  fprintf(stderr,"PASS search conditions mouse count roundtrip complex\n");
  qApp->quit();
}
static void setup() {
  qunsetenv("LD_PRELOAD");
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      auto *view = w ? w->findChild<QQuickItem *>("folderView") : nullptr;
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
