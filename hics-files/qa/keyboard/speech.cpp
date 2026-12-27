// REQ-A11Y-042 §5.3 steps 5–11, including an explicit Escape to dismiss the
// copy report. Observe Qt events before AT-SPI and Orca.
#include <QAbstractItemModel>
#include <QAccessible>
#include <QClipboard>
#include <QFile>
#include <QGuiApplication>
#include <QMimeData>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <private/qguiapplication_p.h>
#include <qpa/qplatformaccessibility.h>
#include <qpa/qplatformintegration.h>

[[noreturn]] static void fail(const char *reason) {
  fprintf(stderr, "FAIL keyboard speech: %s\n", reason);
  exit(1);
}

static bool contents(const QString &dir) {
  QFile a(dir + "/a"), b(dir + "/b");
  return a.open(QIODevice::ReadOnly) && b.open(QIODevice::ReadOnly) &&
         a.readAll() == "first" && b.readAll() == "second";
}

enum Stage {
  BeforeCopy,
  Clipboard,
  Navigate,
  Starting,
  Running,
  Done,
  Trashing,
  Trashed,
  Restoring,
  Restored
};
static Stage stage = BeforeCopy;
static int spokenCount = -1;

static void observe(QAccessibleEvent *event) {
  if (event->type() != QAccessible::Announcement)
    return;
  const auto text =
      static_cast<QAccessibleAnnouncementEvent *>(event)->message();
  fprintf(stderr, "stage %d announcement %s\n", stage, qPrintable(text));
  if (text.contains("Selected: 1 of 2"))
    spokenCount = 1;
  if (text.contains("Selected: 2 of 2"))
    spokenCount = 2;
  if (text == "Copied 2 items to the clipboard") {
    if (stage != Clipboard)
      fail("Unexpected clipboard announcement");
    stage = Navigate;
  } else if (text == "Copying 2 entries started") {
    if (stage != Starting)
      fail("Unexpected copy start");
    stage = Running;
  } else if (text == "Copying finished, 2 entries") {
    if (stage != Running || !contents("/work/dest"))
      fail("Unexpected or premature copy completion");
    stage = Done;
  } else if (text == "Moved to Trash. Undo: Ctrl+Z") {
    if (stage != Trashing || QFile::exists("/work/dest/a") ||
        QFile::exists("/work/dest/b"))
      fail("Unexpected or premature trash completion");
    stage = Trashed;
  } else if (text == "Restored 2 items from Trash") {
    if (stage != Restoring || !contents("/work/dest"))
      fail("Unexpected or premature restore completion");
    stage = Restored;
  }
}

static void probe() {
  // Offscreen has no AT-SPI client to activate the platform bridge.
  auto *bridge = QGuiApplicationPrivate::platformIntegration()->accessibility();
  if (!bridge)
    fail("No platform accessibility");
  bridge->setActive(true);
  auto previous = QAccessible::installUpdateHandler(observe);
  for (auto *window : QGuiApplication::allWindows()) {
    auto *w = qobject_cast<QQuickWindow *>(window);
    if (!w || !w->isVisible())
      continue;
    auto *model = w->findChild<QAbstractItemModel *>("folderModel");
    auto *view = w->findChild<QQuickItem *>("folderView");
    if (!model || !view)
      continue;
    auto ctrl = [&](Qt::Key k) { QTest::keyClick(w, k, Qt::ControlModifier); };
    auto ready = [&](int rows) {
      return !model->property("busy").toBool() &&
             !model->property("refreshing").toBool() &&
             model->rowCount() == rows && view->hasActiveFocus();
    };
#define EXPECT(cond)                                                           \
  if (!QTest::qWaitFor([&] { return (cond); }, 5000))                          \
    fail(#cond);
    EXPECT(ready(2))
    QTest::keyClick(w, Qt::Key_Home);
    QTest::keyClick(w, Qt::Key_Space, Qt::ControlModifier | Qt::ShiftModifier);
    EXPECT(view->property("selectionCount").toInt() == 0)
    ctrl(Qt::Key_Space);
    EXPECT(spokenCount == 1)
    QTest::keyClick(w, Qt::Key_Down, Qt::ShiftModifier);
    EXPECT(spokenCount == 2)
    EXPECT(view->property("selectionCount").toInt() == 2)
    stage = Clipboard;
    ctrl(Qt::Key_C);
    EXPECT(QGuiApplication::clipboard()->mimeData() &&
           QGuiApplication::clipboard()->mimeData()->urls().size() == 2)
    EXPECT(stage == Navigate)
    ctrl(Qt::Key_L);
    EXPECT(w->activeFocusItem() &&
           w->activeFocusItem()->objectName() == "addressField")
    for (char c : QByteArray("/work/dest"))
      QTest::keyClick(w, c);
    QTest::keyClick(w, Qt::Key_Return);
    EXPECT(ready(0) &&
           model->property("location").toString().endsWith("/work/dest") &&
           view->property("pasteEnabled").toBool())
    stage = Starting;
    ctrl(Qt::Key_V);
    EXPECT(stage == Done && w->property("transferJobsIdle").toBool())
    auto *dialog = w->findChild<QObject *>("copyDialog");
    EXPECT(dialog && dialog->property("opened").toBool())
    QTest::keyClick(w, Qt::Key_Escape);
    EXPECT(ready(2) && view->property("selectionCount").toInt() == 2)
    stage = Trashing;
    QTest::keyClick(w, Qt::Key_Delete);
    EXPECT(stage == Trashed && ready(0))
    stage = Restoring;
    ctrl(Qt::Key_Z);
    EXPECT(stage == Restored && ready(2))
    EXPECT(contents("/work/home") && contents("/work/dest"))
    QAccessible::installUpdateHandler(previous);
    fprintf(stderr, "PASS keyboard speech\n");
    qApp->quit();
    return;
  }
  fail("No folder window");
}
static void setup() { QTimer::singleShot(0, qApp, probe); }
Q_COREAPP_STARTUP_FUNCTION(setup)
