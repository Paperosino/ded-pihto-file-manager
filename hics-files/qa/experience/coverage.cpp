#include <sys/stat.h>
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
  const auto snapshot = [&] { return model->property("snapshot").toString(); };
  input->setProperty("text", "hiddeninvoice");
  QTest::keyClick(w, Qt::Key_Return);
  wait([&] {
    return item("searchIncomplete") && item("showSearchCoverage") &&
           !model->property("busy").toBool() && list->property("count") == 0;
  }, "incomplete");
  if (item("searchEmptyState") || snapshot().contains("PRIVATE-123") ||
      !snapshot().contains("parent/blocked"))
    qFatal("false empty state, missing folder or child disclosure");
  hit("showSearchCoverage");
  wait([&] {
    const auto *label = item("coverageExplanation");
    return label && label->property("text").toString().contains("blocked") &&
           label->property("text").toString().contains(
              qgetenv("LANG").startsWith("ru") ? "только по именам" : "Names only");
  }, "scope");
  QSignalSpy frame(w, &QQuickWindow::frameSwapped);
  w->update();
  wait([&] { return !frame.isEmpty(); }, "frame");
  if (!w->grabWindow().save("/work/coverage.png") ||
      ::chmod("/work/home/parent/blocked", 0700) != 0)
    std::exit(1);
  hit("repeatCoverageWalk");
  wait([&] {
    return list->property("count") == 1 && snapshot().contains("PRIVATE-123") &&
           !item("searchIncomplete") && item("showSearchCoverage") &&
           !model->property("busy").toBool() &&
           item("searchWalk") && item("searchWalk")->property("checked").toBool();
  }, "new traversal");
  // Coverage is also available on complete searches to explain .hidden.
  hit("showSearchCoverage");
  wait([&] {
    auto *label = item("coverageExplanation");
    if (!label) return false;
    const auto text = label->property("text").toString();
    return text.contains(".hidden") && !text.contains("parent/blocked") &&
           !text.contains("PRIVATE-123") && input->property("text") == "hiddeninvoice";
  }, "complete coverage without stale denial");
  fprintf(stderr,"PASS search coverage denied private retry\n");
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
