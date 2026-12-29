// REQ-KBD-131 §8.2.3. Only keyboard input drives the application.
#include <QAbstractItemModel>
#include <QClipboard>
#include <QFile>
#include <QGuiApplication>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QMimeData>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTest>
#include <QTimer>
#include <QUrl>
#include <cerrno>
#include <cstdio>

static void run(QQuickWindow *w, QQuickItem *view, QAbstractItemModel *model) {
  const QByteArray mode = qgetenv("CASE");
  auto key = [&](Qt::Key k, Qt::KeyboardModifiers m = Qt::NoModifier) {
    QTest::keyClick(w, k, m);
  };
  auto type = [&](const QByteArray &value) {
    for (char c : value)
      QTest::keyClick(w, c);
  };
  auto focus = [&] {
    return w->activeFocusItem() ? w->activeFocusItem()->objectName()
                                : QString();
  };
  auto expect = [&](auto condition, const char *label) {
    if (!QTest::qWaitFor(condition, 8000))
      qFatal("ops %s: %s focus=%s location=%s rows=%d", mode.constData(), label,
             qPrintable(focus()),
             qPrintable(model->property("location").toString()),
             model->rowCount());
  };
  auto ready = [&] {
    return view->hasActiveFocus() && !model->property("busy").toBool() &&
           !model->property("refreshing").toBool();
  };
  auto tabTo = [&](const char *name, int limit = 32) {
    for (int i = 0; i < limit && focus() != name; ++i)
      key(Qt::Key_Tab);
    expect([&] { return focus() == name; }, name);
  };
  const bool errorsCase = mode == "errors";
  const auto errorKeys =
      Qt::ControlModifier | Qt::AltModifier | Qt::ShiftModifier;
  if (mode == "partial" || errorsCase) {
    const int failed = errorsCase ? 2 : 1;
    const int copied = 10 - failed;
    expect([&] { return ready() && model->rowCount() == 10; }, "ten sources");
    // A privileged fixture or filesystem ignoring modes would invalidate this
    // case.
    auto *denied = std::fopen("/work/home/05.bin", "rb");
    if (denied || errno != EACCES)
      qFatal("05.bin must be unreadable with EACCES inside the sandbox");
    if (errorsCase &&
        (std::fopen("/work/home/07.bin", "rb") || errno != EACCES))
      qFatal("07.bin must be unreadable with EACCES inside the sandbox");
    key(Qt::Key_Home);
    key(Qt::Key_A, Qt::ControlModifier);
    expect([&] { return view->property("selectionCount").toInt() == 10; },
           "select all");
    key(Qt::Key_C, Qt::ControlModifier);
    expect(
        [&] {
          const auto *mime = QGuiApplication::clipboard()->mimeData();
          return mime && mime->urls().size() == 10;
        },
        "ten clipboard URLs");
    key(Qt::Key_L, Qt::ControlModifier);
    type("/work/dest");
    key(Qt::Key_Return);
    expect(
        [&] {
          return ready() &&
                 model->property("location").toString() == "/work/dest" &&
                 model->rowCount() == 0 &&
                 view->property("pasteEnabled").toBool();
        },
        "empty destination");
    key(Qt::Key_V, Qt::ControlModifier);
    auto *job = w->findChild<QObject *>("copyJob");
    auto *dialog = w->findChild<QObject *>("copyDialog");
    expect(
        [&] {
          if (!job || !dialog || job->property("busy").toBool() ||
              !dialog->property("opened").toBool() ||
              !job->property("hasReport").toBool())
            return false;
          const auto r =
              QJsonDocument::fromJson(job->property("snapshot").toByteArray())
                  .object();
          return r["total"].toInt(-1) == 10 && r["processed"].toInt(-1) == 10 &&
                 r["copied"].toInt(-1) == copied &&
                 r["failed"].toInt(-1) == failed && r["skipped"].toInt(-1) == 0;
        },
        "expected copy and failure counts without skips");
    tabTo("copyCompletedReport");
    key(Qt::Key_Space);
    auto summaryVisible = [&] {
      auto *summary = w->findChild<QQuickItem *>("copyReportSummary");
      if (!summary || !summary->isVisible() ||
          dialog->property("visible").toBool())
        return false;
      const auto text = summary->property("text").toString();
      return text.startsWith(QString("Copied: %1 · Errors: %2 ·")
                                 .arg(copied)
                                 .arg(failed)) &&
             text.endsWith("Not processed: 0");
    };
    expect(summaryVisible, "report after copy dialog closed");
    auto *report = w->findChild<QObject *>("copyReportDialog");
    expect([&] { return report && report->property("opened").toBool(); },
           "report open");
    auto *clipboard = QGuiApplication::clipboard();
    auto checkErrors = [&] {
      const auto *mime = clipboard->mimeData();
      if (!mime || !mime->hasText() || mime->hasUrls() ||
          clipboard->text() != job->property("reportErrors").toString())
        return false;
      int first = 0, second = 0;
      for (const auto &line : clipboard->text().split('\n')) {
        if (!line.startsWith("file:///work/home/"))
          continue;
        const auto uri = line.section(": ", 0, 0);
        const auto reason = line.section(": ", 1).trimmed();
        if (reason.isEmpty() || reason == "[…]")
          return false;
        if (uri == "file:///work/home/05.bin")
          ++first;
        else if (uri == "file:///work/home/07.bin")
          ++second;
        else
          return false;
      }
      return first == 1 && second == failed - 1;
    };
    if (errorsCase) {
      // The first user action in the report is the shortcut, without focusing
      // its button.
      key(Qt::Key_C, errorKeys);
      expect(checkErrors, "two clipboard errors from summary");
      tabTo("viewCopyReportResults");
      key(Qt::Key_Space);
      key(Qt::Key_F, Qt::ControlModifier);
      expect([&] { return focus() == "copyReportSearch"; }, "report search");
      auto filtered = [&](const QString &query) {
        const auto page =
            QJsonDocument::fromJson(job->property("reportPage").toByteArray())
                .object();
        auto *list = w->findChild<QQuickItem *>("copyReportResults");
        const int rows = query.isEmpty() ? 10 : 1;
        return focus() == "copyReportSearch" &&
               w->activeFocusItem()->property("text").toString() == query &&
               !job->property("reportLoading").toBool() &&
               !report->property("searchPending").toBool() &&
               page["query"].toString() == query &&
               page["count"].toInt() == rows && list && list->isVisible() &&
               list->property("count").toInt() == rows &&
               page["rows"].toArray().size() == rows &&
               (query.isEmpty() ||
                page["rows"].toArray().at(0).toObject()["uri"].toString() ==
                    "file:///work/home/05.bin");
      };
      type("05.bin");
      expect([&] { return filtered("05.bin"); },
             "only the first error is visible");
      key(Qt::Key_A, Qt::ControlModifier);
      key(Qt::Key_C, Qt::ControlModifier);
      expect([&] { return clipboard->text() == "05.bin"; },
             "copy filter as control");
      key(Qt::Key_C, errorKeys);
      expect(checkErrors, "full error list despite filter");
      key(Qt::Key_A, Qt::ControlModifier);
      key(Qt::Key_X, Qt::ControlModifier);
      expect([&] { return clipboard->text() == "05.bin" && filtered(""); },
             "cut query restores all ten results");
      key(Qt::Key_V, Qt::ControlModifier);
      expect([&] { return filtered("05.bin"); }, "paste filters the report");
      tabTo("copyReportClearSearch");
      key(Qt::Key_Space);
      expect([&] { return filtered(""); },
             "Clear restores search focus and rows");
      key(Qt::Key_V, Qt::ControlModifier);
      expect([&] { return filtered("05.bin"); }, "paste after Clear");
      fprintf(stderr, "verified report edit cut paste Clear rows=1,10,1,10,1 "
                      "focus=search\n");
      key(Qt::Key_C, errorKeys);
      expect(checkErrors, "full error list after editing");
      key(Qt::Key_Escape);
      expect(
          [&] {
            return focus() == "copyReportSearch" &&
                   w->activeFocusItem()->property("text").toString().isEmpty();
          },
          "Escape clears the filter before closing");
    } else {
      tabTo("copyReportErrors");
      key(Qt::Key_Space);
      expect(checkErrors, "copy the single failed URI and reason");
    }
    key(Qt::Key_Escape);
    expect(
        [&] {
          return ready() && !report->property("visible").toBool() &&
                 model->rowCount() == copied;
        },
        "return to copied files");
    if (errorsCase) {
      QSignalSpy changes(clipboard, &QClipboard::dataChanged);
      key(Qt::Key_C, errorKeys);
      if (!changes.isValid() || !changes.isEmpty() || !checkErrors())
        qFatal("closed report intercepted shortcut");
    } else {
      // Replace the previous export through a real file copy shortcut. A
      // no-op in the reopened report must not pass on stale clipboard data.
      const auto previous = clipboard->text();
      key(Qt::Key_A, Qt::ControlModifier);
      expect([&] { return view->property("selectionCount").toInt() == copied; },
             "select nine destination files");
      key(Qt::Key_C, Qt::ControlModifier);
      expect(
          [&] {
            auto *mime = clipboard->mimeData();
            return mime && mime->urls().size() == copied &&
                   clipboard->text() != previous;
          },
          "replace error export with destination URLs");
      tabTo("recoveryButton", 100);
      key(Qt::Key_Space);
      auto *journal = w->findChild<QObject *>("recoveryDialog");
      expect([&] { return journal && journal->property("opened").toBool(); },
             "open journal after dismissing report");
      tabTo("lastCopyReportButton");
      key(Qt::Key_Space);
      expect(
          [&] {
            return !journal->property("visible").toBool() &&
                   report->property("opened").toBool() && summaryVisible();
          },
          "same summary via journal");
      tabTo("copyReportErrors");
      key(Qt::Key_Space);
      expect([&] { return checkErrors() && clipboard->text() == previous; },
             "same failed URI and reason via journal");
      key(Qt::Key_Escape);
      expect(
          [&] {
            return ready() && !report->property("visible").toBool() &&
                   model->rowCount() == copied;
          },
          "list focus after reopening report");
      fprintf(
          stderr,
          "verified journal reopen copied=9 errors=1 uri=05.bin focus=list\n");
    }
  } else {
    expect(ready, "initial view");
    key(Qt::Key_P, Qt::ControlModifier | Qt::ShiftModifier);
    expect([&] { return focus() == "commandQuery"; }, "palette");
    type("create from template");
    auto *palette = w->findChild<QObject *>("commandPalette");
    expect(
        [&] {
          return palette && palette->property("selectedCode").toString() ==
                                "createTemplate";
        },
        "template action");
    key(Qt::Key_Return);
    expect(
        [&] {
          return focus() == "templateChoice0" &&
                 w->activeFocusItem()->property("text").toString() == "A.txt";
        },
        "first template");
    if (mode == "dismiss") {
      key(Qt::Key_Escape);
    } else {
      key(Qt::Key_Down);
      expect(
          [&] {
            return focus() == "templateChoice1" &&
                   w->activeFocusItem()->property("text").toString() == "B.txt";
          },
          "second template by keyboard");
      key(Qt::Key_Return);
      expect(
          [&] {
            return focus() == "newFolderName" &&
                   w->activeFocusItem()->property("text").toString() == "B.txt";
          },
          "second suggestion");
      key(Qt::Key_A, Qt::ControlModifier);
      type("result.txt");
      expect(
          [&] {
            return focus() == "newFolderName" &&
                   w->activeFocusItem()->property("text").toString() ==
                       "result.txt";
          },
          "edited name");
      if (mode == "cancel-name")
        key(Qt::Key_Escape);
      else if (mode == "second")
        key(Qt::Key_Return);
      else
        qFatal("unknown ops case");
    }
    expect(
        [&] {
          return ready() && !view->property("newFolderEditing").toBool() &&
                 (mode != "second" || QFile::exists("/work/home/result.txt"));
        },
        "template exit and view focus");
  }
  fprintf(stderr, "PASS keyboard ops %s\n", mode.constData());
  qApp->quit();
}

static void setup() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      if (!w || !w->isVisible())
        continue;
      auto *view = w->findChild<QQuickItem *>("folderView");
      auto *model = w->findChild<QAbstractItemModel *>("folderModel");
      if (view && model && view->hasActiveFocus()) {
        timer->stop();
        run(w, view, model);
        return;
      }
    }
  });
  timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(setup)
