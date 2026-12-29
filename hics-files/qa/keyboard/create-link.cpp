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
    std::fflush(stderr);
    std::_Exit(EXIT_FAILURE);
  };
  wait(
      [&] {
        return job && view->hasActiveFocus() && model->rowCount() == 4 &&
               !model->property("busy").toBool() &&
               !model->property("refreshing").toBool();
      },
      "private folder");
  QTest::keyClick(window, Qt::Key_A, Qt::ControlModifier);
  wait([&] { return view->property("selectionCount").toInt() == 4; }, "Ctrl+A");
  QTest::keyClick(window, Qt::Key_L, Qt::ControlModifier | Qt::AltModifier);
  wait(
      [&] {
        const auto result = report();
        return result["phase"].toInt() == 3 &&
               result["symbolicLinks"].toBool() &&
               !result["hardlinks"].toBool() && result["copied"].toInt() == 4 &&
               result["failed"].toInt(-1) == 0 &&
               !job->property("busy").toBool();
      },
      "Ctrl+Alt+L symbolic completion");
  std::puts("CHECK symbolic publication");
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
