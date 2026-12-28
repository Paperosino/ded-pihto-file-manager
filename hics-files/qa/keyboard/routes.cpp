#include <QAbstractItemModel>
#include <QClipboard>
#include <QDir>
#include <QFile>
#include <QGuiApplication>
#include <QJSValue>
#include <QJsonDocument>
#include <QJsonObject>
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
    const int rows = id == 23                 ? 512
                     : id == 24               ? 100
                     : (id >= 17 && id <= 19) ? 3
                                              : 1;
    EXPECT(ready() && model->rowCount() == rows && view->hasActiveFocus())
    key(Qt::Key_Home);
    EXPECT(cursor() == 0)
    if (id == 23 || id == 24) {
      auto *job = w->findChild<QObject *>("copyJob");
      EXPECT(job)
      auto report = [&] {
        return QJsonDocument::fromJson(job->property("snapshot").toByteArray())
            .object();
      };
      auto processed = [&] { return report()["processed"].toInt(); };
      auto tabTo = [&](QString name) {
        for (int i = 0; i < 24 && focus() != name; ++i)
          key(Qt::Key_Tab);
        EXPECT(focus() == name)
      };
      ctrl(Qt::Key_A);
      EXPECT(count() == rows)
      ctrl(Qt::Key_C);
      EXPECT(QGuiApplication::clipboard()->mimeData() &&
             QGuiApplication::clipboard()->mimeData()->urls().size() == rows)
      ctrl(Qt::Key_L);
      type("/work/dest");
      key(Qt::Key_Return);
      EXPECT(ready() &&
             model->property("location").toString() == "/work/dest" &&
             view->hasActiveFocus() && view->property("pasteEnabled").toBool())
      ctrl(Qt::Key_V);
      if (id == 24) {
        auto *dialog = w->findChild<QObject *>("copyDialog");
        EXPECT(dialog && dialog->property("defaultSkip").toBool() &&
               dialog->property("conflictsLeft").toInt() == rows)
        tabTo("copyKeepBoth");
        key(Qt::Key_Space);
        EXPECT(w->activeFocusItem()->property("checked").toBool() &&
               !dialog->property("defaultSkip").toBool())
        tabTo("copyStart");
        key(Qt::Key_Space);
        EXPECT(report()["copied"].toInt() == rows &&
               !job->property("busy").toBool())
      } else {
        EXPECT(report()["phase"].toInt() == 2 &&
               report()["total"].toInt() == rows && processed() >= rows / 2)
        tabTo("copyPause");
        key(Qt::Key_Space);
        EXPECT(report()["pauseStatus"].toString() == "paused")
        const int paused = processed();
        QTest::qWait(500);
        EXPECT(processed() == paused && focus() == "copyPause" &&
               w->activeFocusItem()->property("text").toString() == "Resume")
        key(Qt::Key_Space);
        EXPECT(processed() > paused && job->property("busy").toBool())
        tabTo("copyCancel");
        key(Qt::Key_Space);
        EXPECT(!job->property("busy").toBool() &&
               report()["phase"].toInt() == 4)
        const int copied = report()["copied"].toInt();
        fprintf(stderr, "paused=%d copied=%d processed=%d\n", paused, copied,
                processed());
        EXPECT(copied > paused && processed() < rows && processed() >= copied &&
               processed() <= copied + 1 && report()["failed"].toInt() == 0)
        EXPECT(
            QDir("/work/dest").entryList(QDir::Files | QDir::Hidden).size() ==
            copied)
        tabTo("copyCompletedReport");
        key(Qt::Key_Space);
        auto *summary = w->findChild<QQuickItem *>("copyReportSummary");
        EXPECT(summary && summary->isVisible() &&
               summary->property("text").toString().startsWith(
                   QString("Copied: %1 ·").arg(copied)) &&
               summary->property("text").toString().endsWith(
                   QString("Not processed: %1").arg(rows - processed())))
      }
    } else if (id == 21 || id == 22) {
      const bool move = id == 22;
      const QString home = "/work/home", parent = home + "/p";
      const QString child = parent + "/q", source = child + "/a";
      auto at = [&](const QString &path) {
        return ready() && view->hasActiveFocus() &&
               model->property("location").toString() == path;
      };
      for (const auto &path : {parent, child}) {
        key(Qt::Key_Return);
        EXPECT(at(path) && model->rowCount() == 1 && cursor() == 0)
      }
      ctrl(Qt::Key_A);
      EXPECT(count() == 1)
      ctrl(move ? Qt::Key_X : Qt::Key_C);
      auto copied = [&] {
        auto *data = QGuiApplication::clipboard()->mimeData();
        return data && data->urls() == QList<QUrl>{QUrl::fromLocalFile(source)};
      };
      EXPECT(copied())
      for (const auto &path : {parent, home}) {
        key(Qt::Key_Up, Qt::AltModifier);
        EXPECT(at(path) && model->rowCount() == 1)
      }
      EXPECT(copied() && view->property("pasteEnabled").toBool())
      ctrl(Qt::Key_V);
      EXPECT(w->property("transferJobsIdle").toBool() && at(home) &&
             model->rowCount() == 2 && readFile(home + "/a") == "source")
      EXPECT(QDir(child).exists() && !QFile::exists(parent + "/a") &&
             (move ? !QFile::exists(source) : readFile(source) == "source"))
    } else if (id == 17) {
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
        EXPECT(dialog->property("visible").toBool())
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
