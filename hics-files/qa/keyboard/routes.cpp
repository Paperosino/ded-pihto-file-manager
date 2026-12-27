#include <QAbstractItemModel>
#include <QClipboard>
#include <QDir>
#include <QFile>
#include <QGuiApplication>
#include <QJSValue>
#include <QMimeData>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <QUrl>

static QByteArray readFile(const QString &path) {
  QFile f(path);
  return f.open(QIODevice::ReadOnly) ? f.readAll() : QByteArray();
}

static void probe() {
  const int id = qEnvironmentVariableIntValue("CASE");
  for (auto *window : QGuiApplication::allWindows()) {
    auto *w = qobject_cast<QQuickWindow *>(window);
    if (!w || !w->isVisible())
      continue;
    auto *model = w->findChild<QAbstractItemModel *>("folderModel");
    auto *view = w->findChild<QQuickItem *>("folderView");
    if (!model || !view)
      continue;
    auto key = [&](Qt::Key k, Qt::KeyboardModifiers m = Qt::NoModifier) {
      QTest::keyClick(w, k, m);
    };
    auto ctrl = [&](Qt::Key k) { key(k, Qt::ControlModifier); };
    auto type = [&](QByteArray text) {
      for (char c : text)
        QTest::keyClick(w, c);
    };
    auto cursor = [&] { return view->property("currentIndex").toInt(); };
    auto count = [&] { return view->property("selectionCount").toInt(); };
    auto ready = [&] {
      return !model->property("busy").toBool() &&
             !model->property("refreshing").toBool();
    };
    auto focus = [&] {
      return w->activeFocusItem() ? w->activeFocusItem()->objectName()
                                  : QString();
    };
#define EXPECT(cond)                                                           \
  if (!QTest::qWaitFor([&] { return (cond); }, 3500)) {                        \
    fprintf(stderr,                                                            \
            "%d failed %s focus=%s rows=%d selected=%d cursor=%d path=%s\n",   \
            id, #cond, qPrintable(focus()), model->rowCount(), count(),        \
            cursor(), qPrintable(model->property("location").toString()));     \
    exit(1);                                                                   \
  }
    EXPECT(ready() && model->rowCount() == ((id >= 17 && id <= 19) ? 3 : 1) &&
           view->hasActiveFocus())
    key(Qt::Key_Home);
    EXPECT(cursor() == 0)
    if (id == 17) {
      ctrl(Qt::Key_F);
      EXPECT(focus() == "filterNeedle")
      QInputMethodEvent ime;
      ime.setCommitString(QStringLiteral("отч"));
      QCoreApplication::sendEvent(w->activeFocusItem(), &ime);
      EXPECT(model->rowCount() == 1)
      key(Qt::Key_Escape);
      EXPECT(model->rowCount() == 3 && view->hasActiveFocus())
    } else if (id == 18) {
      key(Qt::Key_P, Qt::ControlModifier | Qt::ShiftModifier);
      EXPECT(!view->hasActiveFocus())
      type("vim");
      key(Qt::Key_Return);
      EXPECT(w->property("vimMode").toBool() && view->hasActiveFocus())
      key(Qt::Key_J);
      key(Qt::Key_J);
      EXPECT(cursor() == 2)
      key(Qt::Key_G);
      key(Qt::Key_G);
      EXPECT(cursor() == 0)
      key(Qt::Key_G, Qt::ShiftModifier);
      EXPECT(cursor() == 2)
      key(Qt::Key_R, Qt::ShiftModifier);
      EXPECT(view->property("renamingEntry").toBool())
      key(Qt::Key_Escape);
    } else if (id == 19) {
      auto tab = [&] { return w->property("activeTab").toInt(); };
      auto tabs = [&] {
        return w->property("tabLocations")
            .value<QJSValue>()
            .property("length")
            .toInt();
      };
      ctrl(Qt::Key_T);
      EXPECT(tabs() == 2 && tab() == 1)
      ctrl(Qt::Key_Tab);
      EXPECT(tab() == 0)
      ctrl(Qt::Key_W);
      EXPECT(tabs() == 1 && tab() == 0)
    } else {
      EXPECT(count() == 1)
      const QByteArray target = id == 7   ? "/work/dest"
                                : id == 8 ? "/work/move"
                                          : "/work/occupied";
      ctrl(id == 8 ? Qt::Key_X : Qt::Key_C);
      EXPECT(QGuiApplication::clipboard()->mimeData() &&
             QGuiApplication::clipboard()->mimeData()->hasUrls())
      ctrl(Qt::Key_L);
      EXPECT(focus() == "addressField")
      type(target);
      key(Qt::Key_Return);
      EXPECT(ready() && view->hasActiveFocus() &&
             model->property("location").toString().endsWith(target))
      EXPECT(view->property("pasteEnabled").toBool())
      ctrl(Qt::Key_V);
      if (id == 20) {
        auto *dialog = w->findChild<QObject *>("copyDialog");
        EXPECT(dialog && dialog->property("visible").toBool())
        EXPECT(dialog->property("defaultSkip").toBool())
        key(Qt::Key_Tab);
        for (int n = 0; n < 40 && focus() != "copyStart"; ++n)
          key(Qt::Key_Tab);
        EXPECT(focus() == "copyStart" &&
               w->activeFocusItem()->property("text").toString() == "Skip")
        key(Qt::Key_Return);
        EXPECT(dialog->property("report")
                       .value<QJSValue>()
                       .property("skipped")
                       .toInt() == 1 &&
               dialog->property("report")
                       .value<QJSValue>()
                       .property("copied")
                       .toInt() == 0 &&
               w->property("transferJobsIdle").toBool())
        EXPECT(readFile(target + "/a") == "old" &&
               readFile("/work/home/a") == "source")
      } else {
        EXPECT(readFile(target + "/a") == "source" && ready() &&
               model->rowCount() == 1)
        EXPECT(id == 8 ? QDir("/work/home").isEmpty()
                       : count() == 1 && readFile("/work/home/a") == "source")
      }
    }
    fprintf(stderr, "PASS keyboard %d\n", id);
    qApp->quit();
    return;
  }
  exit(2);
}
static void setup() { QTimer::singleShot(0, qApp, probe); }
Q_COREAPP_STARTUP_FUNCTION(setup)
