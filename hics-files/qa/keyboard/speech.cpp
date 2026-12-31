// REQ-A11Y-042 §5.3 steps 5–12 without an extra Escape.
// Observe Qt events before AT-SPI and Orca.
#include <QAbstractItemModel>
#include <QAccessible>
#include <QClipboard>
#include <QDir>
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
  Collision,
  Restoring,
  Restored,
  OpeningTrash,
  ListedTrash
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
  } else if (text == "Trash. 2 entries") {
    if (stage != OpeningTrash)
      fail("Unexpected or duplicate Trash count");
    stage = ListedTrash;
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
    EXPECT(dialog && !dialog->property("visible").toBool() && ready(2) &&
           view->property("selectionCount").toInt() == 2 &&
           model->property("location").toString().endsWith("/work/dest"))
    EXPECT(contents("/work/home") && contents("/work/dest"))
    auto *bar = w->findChild<QQuickItem *>("batchUndoBar");
    EXPECT(bar)
    bool offerFrame = false, returnFrame = false, falseReturn = false;
    auto sample = [&] {
      const auto offset =
          bar->mapToItem(bar->parentItem(), QPointF()).y() - bar->y();
      if (bar->property("trashOffer").toBool() && offset > 0.01)
        offerFrame = true;
      if (bar->property("trashReturn").toBool()) {
        falseReturn |= stage == Collision || !contents("/work/dest");
        returnFrame |= offset < -0.01;
      }
    };
    QObject guard;
    QObject::connect(w, &QQuickWindow::afterAnimating, &guard, sample);
    auto snapshots = [&] {
      QStringList result;
      for (int i = 0; i < model->rowCount(); ++i) {
        QString snapshot;
        if (!QMetaObject::invokeMethod(model, "rowSourceSnapshot",
                                       Q_RETURN_ARG(QString, snapshot),
                                       Q_ARG(int, i)) ||
            snapshot.isEmpty())
          fail("missing model identity");
        result << snapshot;
      }
      result.sort();
      return result;
    };
    const auto originals = snapshots();
    stage = Trashing;
    QTest::keyClick(w, Qt::Key_Delete);
    auto trashCount = [](const QString &subdir) {
      return QDir("/work/data/Trash/" + subdir).entryList(QDir::Files).size();
    };
    EXPECT(stage == Trashed && ready(0) && trashCount("files") == 4 &&
           trashCount("info") == 4)
    EXPECT(offerFrame && bar->property("trashOffer").toBool())
    EXPECT(qAbs(bar->mapToItem(bar->parentItem(), QPointF()).y() - bar->y()) <
           0.01)
    const bool conflict = qEnvironmentVariableIsSet("HICS_SPEECH_CONFLICT");
    if (conflict) {
      stage = Collision;
      for (const auto *name : {"/work/dest/a", "/work/dest/b"}) {
        QFile other(name);
        if (!other.open(QIODevice::WriteOnly | QIODevice::NewOnly) ||
            other.write("different") != 9)
          fail("conflict fixture");
      }
      ctrl(Qt::Key_R);
      EXPECT(ready(2))
      const auto replacements = snapshots();
      for (const auto &original : originals)
        if (replacements.contains(original))
          fail("original row exposed under a replacement name");
      ctrl(Qt::Key_Z);
      auto *popup = w->findChild<QObject *>("undoMoveConflict");
      EXPECT(popup && popup->property("opened").toBool())
      EXPECT(w->grabWindow().save("/work/conflict.png"))
      if (falseReturn || bar->property("undone").toBool() ||
          bar->property("trashRestored").toInt() || trashCount("files") != 4 ||
          trashCount("info") != 4 || snapshots() != replacements)
        fail("false restore during conflict");
      for (const auto *name : {"/work/dest/a", "/work/dest/b"}) {
        QFile other(name);
        if (!other.open(QIODevice::ReadOnly) ||
            other.readAll() != "different" || !other.remove())
          fail("replacement overwritten");
      }
      QTest::keyClick(w, Qt::Key_Escape);
      EXPECT(!popup->property("visible").toBool() && view->hasActiveFocus())
      ctrl(Qt::Key_R);
      EXPECT(ready(0))
    }
    stage = Restoring;
    ctrl(Qt::Key_Z);
    EXPECT(stage == Restored && ready(2))
    EXPECT(contents("/work/home") && contents("/work/dest"))
    EXPECT(trashCount("files") == 2 && trashCount("info") == 2)
    EXPECT(returnFrame && bar->property("trashReturn").toBool() && !falseReturn)
    EXPECT(qAbs(bar->mapToItem(bar->parentItem(), QPointF()).y() - bar->y()) <
           0.01)
    fprintf(stderr, "PASS motion trash %s\n",
            conflict ? "conflict retry" : "direct");
    stage = OpeningTrash;
    auto *sidebar = w->findChild<QQuickItem *>("widePlacesSidebar");
    EXPECT(sidebar && sidebar->isVisible())
    auto *places = sidebar->findChild<QQuickItem *>("placesList");
    QTest::keyClick(w, Qt::Key_F6);
    EXPECT(places && places->hasActiveFocus())
    auto currentPlace = [&] {
      auto *row = places->property("currentItem").value<QQuickItem *>();
      return row && row->findChild<QQuickItem *>("place-trash/action");
    };
    for (int i = 0; i < places->property("count").toInt() && !currentPlace();
         ++i)
      QTest::keyClick(w, Qt::Key_Down);
    EXPECT(currentPlace())
    QTest::keyClick(w, Qt::Key_Return);
    auto *trash = w->findChild<QObject *>("trashPanel");
    EXPECT(trash && trash->property("opened").toBool() && stage == ListedTrash)
    QAccessible::installUpdateHandler(previous);
    fprintf(stderr, "PASS keyboard speech\n");
    qApp->quit();
    return;
  }
  fail("No folder window");
}
static void setup() { QTimer::singleShot(0, qApp, probe); }
Q_COREAPP_STARTUP_FUNCTION(setup)
