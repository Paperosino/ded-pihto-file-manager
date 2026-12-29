// REQ-KBD-131 §8.2.3. Only keyboard input drives the application.
#include <QAbstractItemModel>
#include <QClipboard>
#include <QFile>
#include <QGuiApplication>
#include <QJsonDocument>
#include <QJsonObject>
#include <QMimeData>
#include <QQuickItem>
#include <QQuickWindow>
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
  auto tabTo = [&](const char *name) {
    for (int i = 0; i < 32 && focus() != name; ++i)
      key(Qt::Key_Tab);
    expect([&] { return focus() == name; }, name);
  };
  if (mode == "partial") {
    expect([&] { return ready() && model->rowCount() == 10; }, "ten sources");
    // A privileged fixture or filesystem ignoring modes would invalidate this
    // case.
    auto *denied = std::fopen("/work/home/05.bin", "rb");
    if (denied || errno != EACCES)
      qFatal("05.bin must be unreadable with EACCES inside the sandbox");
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
                 r["copied"].toInt(-1) == 9 && r["failed"].toInt(-1) == 1 &&
                 r["skipped"].toInt(-1) == 0;
        },
        "nine copies, one failure, no skip");
    tabTo("copyCompletedReport");
    key(Qt::Key_Space);
    expect(
        [&] {
          auto *summary = w->findChild<QQuickItem *>("copyReportSummary");
          if (!summary || !summary->isVisible() ||
              dialog->property("visible").toBool())
            return false;
          const auto text = summary->property("text").toString();
          return text.startsWith("Copied: 9 · Errors: 1 ·") &&
                 text.endsWith("Not processed: 0");
        },
        "report after copy dialog closed");
    tabTo("copyReportErrors");
    key(Qt::Key_Space);
    expect(
        [&] {
          const auto errors = QGuiApplication::clipboard()->text();
          const QString marker = "file:///work/home/05.bin: ";
          if (errors != job->property("reportErrors").toString())
            return false;
          int rows = 0;
          for (const auto &line : errors.split('\n')) {
            if (!line.startsWith("file:///work/home/"))
              continue;
            if (!line.startsWith(marker) ||
                line.mid(marker.size()).trimmed().isEmpty())
              return false;
            ++rows;
          }
          return rows == 1;
        },
        "copy the single failed URI and reason");
    key(Qt::Key_Escape);
    expect([&] { return ready() && model->rowCount() == 9; },
           "return to nine files");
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
