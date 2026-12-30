#include <QAbstractItemModel>
#include <QClipboard>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QGuiApplication>
#include <QJSValue>
#include <QJsonArray>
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

static bool rawLabel(QQuickItem *item) {
  if (!item->isVisible() || item->opacity() <= 0)
    return false;
  if (item->objectName() == "cutVisualName") {
    auto text = item->property("text").toString();
    if (text.startsWith(QChar(0x2068)) && text.endsWith(QChar(0x2069)))
      text = text.mid(1, text.size() - 2);
    return text == QStringLiteral("\uFFFD[FF]\uFFFD[FE]") && item->width() > 0 &&
           item->height() > 0 && !item->property("truncated").toBool();
  }
  for (auto *child : item->childItems())
    if (rawLabel(child))
      return true;
  return false;
}

static void probe() {
  const bool cancelPaused = qgetenv("CASE") == "cancel-paused";
  const int id = cancelPaused ? 23 : qEnvironmentVariableIntValue("CASE");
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
    const bool batch = id == 25 || id == 26;
    const int rows = batch                    ? 2
                     : id == 23               ? 512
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
        auto *phase = w->findChild<QQuickItem *>("copyPhaseLabel");
        auto *batchEta = w->findChild<QQuickItem *>("copyBatchEta");
        auto *estimate = w->findChild<QQuickItem *>("copyTransferEstimate");
        auto pausedUi = [&] {
          return job->property("busy").toBool() &&
                 job->property("pauseRequested").toBool() &&
                 report()["pauseStatus"].toString() == "paused" && phase &&
                 phase->isVisible() && phase->property("text") == "Paused" &&
                 batchEta && !batchEta->isVisible() && estimate &&
                 !estimate->isVisible();
        };
        EXPECT(pausedUi())
        auto publishedFiles = [&] {
          return QDir("/work/dest").entryList({"payload-*.bin"}, QDir::Files);
        };
        QStringList published;
        if (cancelPaused) {
          published = publishedFiles();
        } else {
          key(Qt::Key_Space);
          EXPECT(processed() > paused && job->property("busy").toBool())
        }
        tabTo("copyCancel");
        if (cancelPaused) {
          EXPECT(pausedUi() && processed() == paused && !published.isEmpty() &&
                 published == publishedFiles())
        }
        key(Qt::Key_Space);
        EXPECT(!job->property("busy").toBool() &&
               report()["phase"].toInt() == 4)
        const int copied = report()["copied"].toInt();
        fprintf(stderr, "paused=%d copied=%d processed=%d\n", paused, copied,
                processed());
        if (cancelPaused) {
          EXPECT(phase->isVisible() &&
                 phase->property("text") ==
                     "Cancelled. Completed copies are kept." &&
                 copied == published.size() && published == publishedFiles())
        } else {
          EXPECT(copied > paused)
        }
        EXPECT(processed() < rows && processed() >= copied &&
               processed() <= copied + 1 && report()["failed"].toInt(-1) == 0)
        EXPECT(
            QDir("/work/dest").entryList(QDir::Files | QDir::Hidden).size() ==
            copied)
        tabTo("copyCompletedReport");
        key(Qt::Key_Space);
        auto *summary = w->findChild<QQuickItem *>("copyReportSummary");
        EXPECT(summary && summary->isVisible() &&
               summary->property("text").toString().startsWith(
                   QString("Copied: %1 · Errors: 0 ·").arg(copied)) &&
               summary->property("text").toString().endsWith(
                   QString("Not processed: %1").arg(rows - processed())))
      }
    } else if (id == 21 || id == 22 || (id >= 28 && id <= 30)) {
      const bool move = id == 22 || id == 28;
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
      ctrl(id == 22 ? Qt::Key_X : Qt::Key_C);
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
      if (id >= 28) {
        auto *menu = view->findChild<QObject *>("keyboardPasteAsMenu");
        for (bool cancel : {true, false}) {
          key(Qt::Key_V, Qt::ControlModifier | Qt::ShiftModifier);
          EXPECT(menu && menu->property("opened").toBool() &&
                 menu->property("currentIndex").toInt() == 0)
          for (int n = 0; n < id - 28; ++n)
            key(Qt::Key_Down);
          const QString action = id == 28 ? "pasteMove" : id == 29 ? "pasteCopy" : "pasteLink";
          EXPECT(w->activeFocusItem() &&
                 w->activeFocusItem()->property("actionId").toString() == action)
          key(cancel ? Qt::Key_Escape : Qt::Key_Return);
          EXPECT(!menu->property("visible").toBool())
          if (cancel) {
            EXPECT(at(home) && copied() && readFile(source) == "source" &&
                   !QFileInfo::exists(home + "/a") && !QFileInfo(home + "/a").isSymLink())
          }
        }
      } else {
        ctrl(Qt::Key_V);
      }
      if (id == 30) {
        auto *dialog = w->findChild<QObject *>("copyDialog");
        auto completed = [&] {
          if (!dialog || !dialog->property("opened").toBool())
            return false;
          const auto report = dialog->property("report").value<QJSValue>();
          return report.property("phase").toInt() == 3 &&
                 report.property("symbolicLinks").toBool() &&
                 report.property("copied").toInt() == 1;
        };
        EXPECT(completed())
        key(Qt::Key_Escape);
        EXPECT(!dialog->property("visible").toBool())
      }
      EXPECT(w->property("transferJobsIdle").toBool() && at(home) &&
             model->rowCount() == 2 && readFile(home + "/a") == "source")
      const QFileInfo target(home + "/a");
      EXPECT(target.isSymLink() == (id == 30) &&
             (id != 30 || target.symLinkTarget() == source))
      EXPECT(QDir(child).exists() && !QFile::exists(parent + "/a") &&
             (move ? !QFile::exists(source) : readFile(source) == "source"))
    } else if (id == 17) {
      const int role = model->roleNames().key("entryUri", -1);
      EXPECT(role >= 0)
      auto visible = [&] {
        QStringList result;
        for (int row = 0; row < model->rowCount(); ++row)
          result << model->index(row, 0).data(role).toUrl().toLocalFile();
        return result;
      };
      const auto original = visible();
      const QStringList match{QStringLiteral("/work/home/отчёт")};
      EXPECT(original.contains(match.first()))
      ctrl(Qt::Key_F);
      EXPECT(focus() == "filterNeedle")
      QInputMethodEvent ime;
      ime.setCommitString(QStringLiteral("отч"));
      QCoreApplication::sendEvent(w->activeFocusItem(), &ime);
      EXPECT(ready() && visible() == match)
      key(Qt::Key_Escape);
      EXPECT(ready() && visible() == original && view->hasActiveFocus())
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
      const bool moving = id == 8 || id == 26;
      if (batch)
        ctrl(Qt::Key_A);
      EXPECT(count() == rows)
      const QByteArray target = id == 7 || id == 25 || id == 27 ? "/work/dest"
                                : moving            ? "/work/move"
                                                    : "/work/occupied";
      if (id == 27) {
        EXPECT(rawLabel(view))
      }
      ctrl(moving ? Qt::Key_X : Qt::Key_C);
      EXPECT(QGuiApplication::clipboard()->mimeData() &&
             QGuiApplication::clipboard()->mimeData()->hasUrls())
      if (batch) {
        auto copiedPair = [] {
          auto *data = QGuiApplication::clipboard()->mimeData();
          if (!data)
            return false;
          const auto urls = data->urls();
          return urls.size() == 2 &&
                 urls.contains(QUrl::fromLocalFile("/work/home/a")) &&
                 urls.contains(QUrl::fromLocalFile("/work/home/z"));
        };
        EXPECT(copiedPair())
      }
      if (id == 27) {
        const auto urls = QGuiApplication::clipboard()->mimeData()->urls();
        EXPECT(urls.size() == 1 && urls.first().toEncoded() == "file:///work/home/%FF%FE")
      }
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
      } else if (id == 27) {
        EXPECT(w->property("transferJobsIdle").toBool() && ready() &&
               model->rowCount() == 1 && rawLabel(view))
      } else if (batch) {
        EXPECT(w->property("transferJobsIdle").toBool() && ready() &&
               model->rowCount() == 3 && readFile(target + "/a") == "source" &&
               readFile(target + "/z") == "second" &&
               readFile(target + "/m") == "untouched")
        if (moving) {
          EXPECT(QDir("/work/home").isEmpty())
        } else {
          // A pre-existing middle row makes automatic first-row selection and
          // an accidental Select All both distinguishable from publication.
          auto selectedPair = [&] {
            QString json;
            if (!QMetaObject::invokeMethod(model, "selectedUrisJson",
                                           Q_RETURN_ARG(QString, json)))
              return false;
            const auto uris = QJsonDocument::fromJson(json.toUtf8()).array();
            return count() == 2 && uris.size() == 2 &&
                   uris.contains(QStringLiteral("file:///work/dest/a")) &&
                   uris.contains(QStringLiteral("file:///work/dest/z"));
          };
          EXPECT(ready() && selectedPair())
        }
      } else {
        EXPECT(readFile(target + "/a") == "source" && ready() &&
               model->rowCount() == 1)
        EXPECT(id == 8 ? QDir("/work/home").isEmpty()
                       : count() == 1 && readFile("/work/home/a") == "source")
      }
    }
    if (cancelPaused)
      fprintf(stderr,
              "PASS keyboard cancel-paused stable files and partial report\n");
    else if (id == 27)
      fprintf(stderr, "PASS byte publication copy\n");
    else if (batch)
      fprintf(stderr, "PASS batch publication %s\n",
              id == 25 ? "copy" : "move");
    else
      fprintf(stderr, "PASS keyboard %d\n", id);
    qApp->quit();
    return;
  }
  exit(2);
}
static void setup() { QTimer::singleShot(0, qApp, probe); }
Q_COREAPP_STARTUP_FUNCTION(setup)
