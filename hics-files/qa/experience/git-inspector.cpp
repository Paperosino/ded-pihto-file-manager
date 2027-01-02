#include <QAbstractItemModel>
#include <QClipboard>
#include <QFile>
#include <QGuiApplication>
#include <QInputMethodEvent>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTest>
#include <QTimer>

// Delegates and popups can have a different QObject and visual parent.
static QQuickItem *entryNamed(QQuickItem *item, const QString &name) {
  if (!item || !item->isVisible())
    return nullptr;
  if (item->objectName() == name)
    return item;
  for (auto *child : item->childItems())
    if (auto *match = entryNamed(child, name))
      return match;
  return nullptr;
}
static void probe(QQuickWindow *w, QQuickItem *view) {
  auto wait = [&](auto fn, const char *label) {
    if (!QTest::qWaitFor(fn, 5000)) {
      w->grabWindow().save("/work/fail.png");
      qFatal("Failed %s", label);
    }
  };
  auto item = [&](QString name) { return entryNamed(w->contentItem(), name); };
  auto click = [&](const char *name) {
    wait(
        [&] {
          return item(name) && item(name)->isEnabled() &&
                 item(name)->width() > 0;
        },
        name);
    auto *i = item(name);
    QSignalSpy frame(w, &QQuickWindow::frameSwapped);
    w->update();
    if (!frame.wait(1500))
      qFatal("no frame");
    auto pt = i->mapToScene(i->boundingRect().center()).toPoint();
    QTest::mouseMove(w, pt);
    QTest::mousePress(w, Qt::LeftButton, Qt::NoModifier, pt);
    QTest::mouseRelease(w, Qt::LeftButton, Qt::NoModifier, pt);
  };
  auto *dialog = w->findChild<QObject *>("gitInspector");
  auto *action = w->findChild<QObject *>("gitInspectorAction");
  if (!dialog || !action)
    qFatal("inspector/action");
  auto open = [&] {
    if (!QMetaObject::invokeMethod(action, "triggered"))
      qFatal("cannot open");
    wait([&] { return dialog->property("opened").toBool(); }, "opened");
    if (dialog->property("enabledHere").toBool())
      qFatal("enabled by default");
  };
  w->resize(720, 580);
  open();
  if (QFile::exists("/work/invoked"))
    qFatal("unexpected process");
  click("gitToggle");
  auto idle = [&] { return !dialog->property("running").toBool(); };
  wait(idle, "git status");
  if (qEnvironmentVariableIsSet("NO_PLUGIN")) {
    if (!dialog->property("unavailable").toBool() ||
        dialog->property("issue").toString().contains("hics-fm-git") ||
        dialog->property("issue").toString().isEmpty())
      qFatal("missing plugin not reported");
    click("gitDetails");
    wait([&] { return item("gitDiagnostic") && item("gitDiagnostic")->isVisible() &&
                      item("gitDiagnostic")->property("text").toString().contains("hics-fm-git"); },
         "technical details");
    click("gitRefresh");
    wait([&] { return idle() && dialog->property("unavailable").toBool() &&
                      item("gitDetails") && !item("gitDetails")->property("checked").toBool(); }, "retry");
    w->grabWindow().save("/work/missing.png");
  } else {
    wait(
        [&] {
          return item("gitBranch") && item("gitBranch")
                                          ->property("text")
                                          .toString()
                                          .startsWith("inside");
        },
        "branch");
    wait([&] { return item("gitRow-3"); }, "status rows");
    w->grabWindow().save("/work/rows.png");
    click("gitRow-3");
    wait(
        [&] {
          return idle() &&
                 dialog->property("patch").toString().contains("+working");
        },
        "working diff");
    if (!dialog->property("patch").toString().contains("+indexed"))
      qFatal("staged diff");
    w->grabWindow().save("/work/diff.png");
    auto *diff = item("gitPatch");
    if (!diff || !diff->hasActiveFocus() || !diff->property("readOnly").toBool())
      qFatal("diff focus");
    auto openTextMenu = [&] {
      const auto pos = diff->mapToScene(QPointF(18, 12)).toPoint();
      QTest::mouseClick(w, Qt::RightButton, Qt::NoModifier, pos);
      wait([&] { return item("readOnlySelectAll") && item("readOnlyCopy"); }, "read-only menu");
    };
    openTextMenu();
    if (item("readOnlyCopy")->isEnabled())
      qFatal("copy without selection");
    click("readOnlySelectAll");
    wait([&] { return !item("readOnlyCopy") && diff->hasActiveFocus() && diff->property("selectedText").toString() ==
                     diff->property("text").toString(); }, "select all from menu");
    auto *clipboard = QGuiApplication::clipboard();
    clipboard->clear();
    openTextMenu();
    click("readOnlyCopy");
    wait([&] { return !item("readOnlyCopy") && diff->hasActiveFocus() &&
                     clipboard->text() == diff->property("text").toString(); }, "copy from menu");
    QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
    if (!diff->property("selectedText").toString().contains("+working"))
      qFatal("select patch");
    QTest::keyClick(w, Qt::Key_Left, Qt::AltModifier);
    auto selected = [&] {
      auto *rows = item("gitRows");
      return rows && rows->hasActiveFocus() && rows->property("currentIndex").toInt() == 3;
    };
    wait(selected, "back to selected path");
    QTest::keyClick(w, Qt::Key_F5);
    wait([&] { return idle() && selected(); }, "refresh selection");
    QTest::keyClick(w, Qt::Key_Enter);
    wait([&] { return idle() && item("gitPatch") &&
                    dialog->property("patch").toString().contains("+working"); }, "keypad diff");
    click("gitBack");
    click("gitToggle");
    if (dialog->property("enabledHere").toBool() || item("gitRow-3"))
      qFatal("toggle off");
    QTest::keyClick(w, Qt::Key_Escape);
    wait([&] { return !dialog->property("visible").toBool(); }, "close");
    open();
    QFile f("/work/invoked");
    if (!f.open(QIODevice::ReadOnly) || f.readAll() != "xxxx")
      qFatal("expected exactly two list and patch pairs");
  }
  qInfo("PASS E05 panel");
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
