// REQ-KBD-001, keyboard table 76. Only real window input drives the operation.
#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <cstdio>
#include <cstdlib>

static void exercise(QQuickWindow *window, QQuickItem *view,
                     QAbstractItemModel *model) {
  auto *job = window->findChild<QObject *>("copyJob");
  auto report = [&] {
    return job ? QJsonDocument::fromJson(
                     job->property("snapshot").toByteArray())
                     .object()
               : QJsonObject{};
  };
  auto wait = [&](auto condition, const char *step) {
    if (QTest::qWaitFor(condition, 15000))
      return;
    auto *focus = window->activeFocusItem();
    auto *dialog = window->findChild<QObject *>("copyDialog");
    fprintf(stderr,
            "FAIL createLink %s focus=%s rows=%d selected=%d linkMode=%d "
            "report=%s\n",
            step, focus ? qPrintable(focus->objectName()) : "-",
            model->rowCount(), view->property("selectionCount").toInt(),
            dialog ? dialog->property("linkMode").toInt() : -1,
            QJsonDocument(report()).toJson(QJsonDocument::Compact).constData());
    if (job)
      fprintf(stderr, "hardlinkReady=%d hardlinkScanned=%s\n",
              job->property("hardlinkReady").toInt(),
              qPrintable(job->property("hardlinkScanned").toString()));
    std::fflush(stderr);
    std::_Exit(EXIT_FAILURE);
  };
  const bool hard = qgetenv("LINK_KIND") == "hard";
  const int count = hard ? 1 : 4;
  wait(
      [&] {
        return job && view->hasActiveFocus() && model->rowCount() == count &&
               !model->property("busy").toBool() &&
               !model->property("refreshing").toBool();
      },
      "private folder");
  QTest::keyClick(window, Qt::Key_A, Qt::ControlModifier);
  wait([&] { return view->property("selectionCount").toInt() == count; },
       "Ctrl+A");
  if (hard) {
    auto item = [&](const char *name) {
      return window->findChild<QQuickItem *>(name);
    };
    auto focused = [&](const char *name) {
      auto *focus = window->activeFocusItem();
      return focus && focus->objectName() == name && focus->isVisible() &&
             focus->isEnabled();
    };
    auto tabTo = [&](const char *name) {
      for (int i = 0; i < 80 && !focused(name); ++i)
        QTest::keyClick(window, Qt::Key_Tab);
      wait([&] { return focused(name); }, name);
    };
    QTest::keyClick(window, Qt::Key_P, Qt::ControlModifier | Qt::ShiftModifier);
    wait([&] { return focused("commandQuery"); }, "palette");
    for (char c : QByteArray("copyto"))
      QTest::keyClick(window, c);
    wait(
        [&] {
          auto *palette = window->findChild<QObject *>("commandPalette");
          return palette &&
                 palette->property("selectedCode").toString() == "copyTo";
        },
        "copyTo");
    QTest::keyClick(window, Qt::Key_Return);
    auto *destination = window->findChild<QObject *>("copyDestinationModel");
    wait(
        [&] {
          auto *dialog = window->findChild<QObject *>("copyDialog");
          return dialog && dialog->property("opened").toBool() && destination &&
                 !destination->property("busy").toBool() &&
                 destination->property("location").toString() == "/work/home";
        },
        "initial folder");
    tabTo("copyDestinationPath");
    QTest::keyClick(window, Qt::Key_A, Qt::ControlModifier);
    for (char c : QByteArray("/work/dest"))
      QTest::keyClick(window, c);
    QTest::keyClick(window, Qt::Key_Return);
    wait(
        [&] {
          auto *button = item("copyHardlinks");
          return button && button->isVisible() && button->isEnabled() &&
                 destination->property("location").toString() == "/work/dest" &&
                 job->property("hardlinkScanned").toString() == "/work/dest" &&
                 job->property("hardlinkReady").toBool();
        },
        "same-volume preflight");
    tabTo("copyHardlinks");
    QTest::keyClick(window, Qt::Key_Space);
  } else {
    wait(
        [&] {
          auto *entry = window->findChild<QObject *>("createLinkAction");
          return entry &&
                 entry->property("actionId").toString() == "createLink" &&
                 entry->property("shortcutLabel").toString() == "Ctrl+Alt+L";
        },
        "symbolic command shortcut");
    QTest::keyClick(window, Qt::Key_L, Qt::ControlModifier | Qt::AltModifier);
  }
  wait(
      [&] {
        const auto result = report();
        return result["phase"].toInt() == 3 &&
               result["symbolicLinks"].toBool(hard) == !hard &&
               result["hardlinks"].toBool(!hard) == hard &&
               result["copied"].toInt() == count &&
               result["failed"].toInt(-1) == 0 &&
               !job->property("busy").toBool();
      },
      hard ? "hard link completion" : "Ctrl+Alt+L symbolic completion");
  std::puts(hard ? "CHECK hard publication" : "CHECK symbolic publication");
  std::fflush(stdout);
  qApp->quit();
}

static void setup() {
  QTimer::singleShot(0, qApp, [] {
    QQuickWindow *window = nullptr;
    QQuickItem *view = nullptr;
    QAbstractItemModel *model = nullptr;
    if (!QTest::qWaitFor(
            [&] {
              for (auto *surface : QGuiApplication::allWindows()) {
                window = qobject_cast<QQuickWindow *>(surface);
                if (!window || !window->isVisible())
                  continue;
                view = window->findChild<QQuickItem *>("folderView");
                model = window->findChild<QAbstractItemModel *>("folderModel");
                if (view && model && view->hasActiveFocus())
                  return true;
              }
              return false;
            },
            10000)) {
      std::fputs("FAIL createLink initial focus\n", stderr);
      std::_Exit(EXIT_FAILURE);
    }
    exercise(window, view, model);
  });
}
Q_COREAPP_STARTUP_FUNCTION(setup)
