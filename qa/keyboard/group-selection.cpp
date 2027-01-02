// REQ-KBD-131 / REQ-OPS-145. Only window key events change application state.
#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <cstdio>
#include <cstdlib>
#include <poll.h>
#include <unistd.h>

static void exercise(QQuickWindow *window, QQuickItem *view,
                     QAbstractItemModel *model) {
  auto *journal = window->findChild<QObject *>("batchRenameModel");
  auto *palette = window->findChild<QObject *>("commandPalette");
  auto focus = [&] {
    auto *item = window->activeFocusItem();
    return item ? item->objectName() : QString();
  };
  auto fail = [&](const char *step) {
    fprintf(stderr,
            "FAIL group-selection %s focus=%s rows=%d selected=%d command=%s "
            "undo=%d error=%s\n",
            step, qPrintable(focus()), model->rowCount(),
            model->property("selectedCount").toInt(),
            palette ? qPrintable(palette->property("selectedCode").toString())
                    : "-",
            journal ? journal->property("canUndo").toInt() : -1,
            qPrintable(model->property("creationError").toString()));
    std::fflush(stderr);
    std::_Exit(EXIT_FAILURE);
  };
  if (!journal || !journal->property("canRedo").isValid() || !palette)
    fail("missing journal or palette");
  auto wait = [&](auto condition, const char *step) {
    if (!QTest::qWaitFor(condition, 10000))
      fail(step);
  };
  auto ready = [&] {
    return view->hasActiveFocus() && !model->property("busy").toBool() &&
           !model->property("refreshing").toBool() &&
           !model->property("trashing").toBool() &&
           !model->property("creatingDirectory").toBool() &&
           !journal->property("busy").toBool();
  };
  auto ctrl = [&](Qt::Key key) {
    QTest::keyClick(window, key, Qt::ControlModifier);
  };
  auto type = [&](const QByteArray &text) {
    for (char byte : text)
      QTest::keyClick(window, byte);
  };
  wait(
      [&] {
        return ready() && model->rowCount() == 5 &&
               !journal->property("canUndo").toBool();
      },
      "fresh five-file profile");
  ctrl(Qt::Key_A);
  wait(
      [&] {
        return model->property("selectedCount").toInt() == 5 &&
               view->property("canGroupSelection").toBool();
      },
      "Ctrl+A");
  QTest::keyClick(window, Qt::Key_P, Qt::ControlModifier | Qt::ShiftModifier);
  wait([&] { return focus() == "commandQuery"; }, "palette focus");
  type("new folder with selection");
  wait(
      [&] {
        return palette->property("selectedCode").toString() == "groupSelection";
      },
      "groupSelection command");
  QTest::keyClick(window, Qt::Key_Return);
  wait(
      [&] {
        return focus() == "newFolderName" &&
               !view->property("groupingSnapshot").toString().isEmpty();
      },
      "selection folder editor");
  ctrl(Qt::Key_A);
  type("bundle");
  wait(
      [&] {
        return focus() == "newFolderName" &&
               window->activeFocusItem()->property("text").toString() ==
                   "bundle";
      },
      "folder name");
  QTest::keyClick(window, Qt::Key_Return);
  wait(
      [&] {
        return ready() && model->rowCount() == 1 &&
               journal->property("canUndo").toBool() &&
               journal->property("moveUndo").toBool() &&
               journal->property("groupedMove").toBool();
      },
      "grouped move and focus");
  // The parent verifies the intermediate disk state before releasing Ctrl+Z.
  std::puts("CHECK grouped");
  std::fflush(stdout);
  wait(
      [] {
        pollfd input{STDIN_FILENO, POLLIN, 0};
        return poll(&input, 1, 0) == 1;
      },
      "disk check");
  char ack = 0;
  if (read(STDIN_FILENO, &ack, 1) != 1 || ack != 'Z' || !ready())
    fail("group not verified");
  ctrl(Qt::Key_Z);
  wait(
      [&] {
        return ready() && model->rowCount() == 5 &&
               !journal->property("canUndo").toBool() &&
               !journal->property("canRedo").toBool();
      },
      "single undo restored view");
  std::puts("CHECK restored");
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
      std::fputs("FAIL group-selection initial focus\n", stderr);
      std::_Exit(EXIT_FAILURE);
    }
    exercise(window, view, model);
  });
}
Q_COREAPP_STARTUP_FUNCTION(setup)
