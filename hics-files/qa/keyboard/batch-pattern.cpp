// REQ-KBD-131 / REQ-OPS-140. Only window keyboard events drive the application.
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

static bool shows(QQuickItem *item, const QString &before, const QString &after,
                  QQuickItem *viewport = nullptr) {
  if (!viewport)
    viewport = item;
  if (!item->isVisible() || item->opacity() <= 0)
    return false;
  const auto text = item->property("text").toString();
  if (text.contains(before) && text.contains(after) && item->width() > 0 &&
      item->height() > 0 &&
      viewport->boundingRect().intersects(item->mapRectToItem(viewport, item->boundingRect())))
    return true;
  for (auto *child : item->childItems())
    if (shows(child, before, after, viewport))
      return true;
  return false;
}

static void exercise(QQuickWindow *window, QQuickItem *view,
                     QAbstractItemModel *folder) {
  const auto mode = qgetenv("CASE");
  const bool regex = mode == "regex";
  auto *batch = window->findChild<QObject *>("batchRenameModel");
  auto *dialog = window->findChild<QObject *>("batchRenameDialog");
  auto fail = [&](const char *step) {
    auto *focus = window->activeFocusItem();
    std::fprintf(stderr, "FAIL batch-pattern %s %s focus=%s text=%s rows=%d\n",
                 mode.constData(), step,
                 focus ? qPrintable(focus->objectName()) : "-",
                 focus ? qPrintable(focus->property("text").toString()) : "-",
                 folder->rowCount());
    if (batch)
      qCritical() << batch->property("error") << batch->property("previewJson");
    std::_Exit(EXIT_FAILURE);
  };
  if ((!regex && mode != "range") || !batch || !dialog ||
      !batch->property("canRedo").isValid())
    fail("fixture");
  auto wait = [&](auto condition, const char *step) {
    if (!QTest::qWaitFor(condition, 10000))
      fail(step);
  };
  auto key = [&](Qt::Key k, Qt::KeyboardModifiers mods = Qt::NoModifier) {
    QTest::keyClick(window, k, mods);
  };
  auto focus = [&](const char *name) {
    auto *active = window->activeFocusItem();
    return active && active->objectName() == name;
  };
  auto reach = [&](const char *name, bool reverse = false) {
    for (int i = 0; i < 32 && !focus(name); ++i)
      key(reverse ? Qt::Key_Backtab : Qt::Key_Tab,
          reverse ? Qt::ShiftModifier : Qt::NoModifier);
    if (!focus(name))
      fail(name);
  };
  auto idle = [&] { return !batch->property("busy").toBool(); };
  auto type = [&](const QByteArray &value) {
    auto *field = window->activeFocusItem();
    key(Qt::Key_A, Qt::ControlModifier);
    for (const char c : value)
      QTest::keyClick(window, c);
    wait([&] {
      return idle() && window->activeFocusItem() == field &&
             field->property("text").toString() == QString::fromLatin1(value);
    }, "typed text");
  };
  auto checkpoint = [&](const char *stage) {
    std::printf("CHECK %s\n", stage);
    std::fflush(stdout);
    wait([] {
      pollfd input{STDIN_FILENO, POLLIN, 0};
      return poll(&input, 1, 0) == 1;
    }, "disk oracle");
    char ack = 0;
    if (read(STDIN_FILENO, &ack, 1) != 1 || ack != '+')
      fail("disk rejected");
  };
  auto undo = [&] { return batch->property("canUndo").toBool(); };
  auto ready = [&] {
    return view->hasActiveFocus() && folder->rowCount() == 2 &&
           !folder->property("busy").toBool() &&
           !folder->property("refreshing").toBool() && idle();
  };
  wait([&] { return ready() && !undo(); }, "clean history");
  key(Qt::Key_A, Qt::ControlModifier);
  wait([&] { return view->property("selectionCount").toInt() == 2; },
       "select both");
  key(Qt::Key_R, Qt::ControlModifier | Qt::ShiftModifier);
  wait([&] {
    return focus("batchRenamePattern") && idle() &&
           batch->property("canApply").toBool();
  }, "default preview");
  auto *apply = window->findChild<QQuickItem *>("batchRenameApply");
  auto *preview = window->findChild<QQuickItem *>("batchRenamePreview");
  if (!apply || !preview)
    fail("controls");
  if (regex) {
    reach("batchRenameMode", true);
    auto *choice = window->activeFocusItem();
    key(Qt::Key_Down);
    wait([&] { return choice->property("currentIndex").toInt() == 1 && idle(); },
         "find and replace");
    reach("batchRenameFind");
    type("(");
    reach("batchRenameReplacement");
    type("${2}-${1}");
    key(Qt::Key_Tab);
    auto *toggle = window->activeFocusItem();
    if (!toggle || toggle->property("text").toString() != "Regular expression" ||
        !toggle->property("checked").isValid() || toggle->property("checked").toBool())
      fail("regex checkbox");
    key(Qt::Key_Space);
    wait([&] { return toggle->property("checked").toBool() && idle(); },
         "enable regex");
  } else {
    type("{name:6-4}");
  }
  wait([&] {
    return idle() && !apply->isEnabled() && !batch->property("canApply").toBool() &&
           !undo() && (!batch->property("error").toString().isEmpty() ||
                       batch->property("previewJson").toString().contains("rename.invalid_range"));
  }, "invalid expression blocked");
  checkpoint("invalid");
  if (regex) {
    reach("batchRenameFind", true);
    type("([0-9]+)-([a-z]+)");
  } else {
    type("{name:4-6}-{n:03}");
  }
  wait([&] {
    return idle() && !undo() && apply->isEnabled() && apply->isVisible() &&
           batch->property("canApply").toBool() &&
           preview->property("count").toInt() == 2 &&
           shows(preview, "12-alpha.txt", regex ? "alpha-12.txt" : "alp-001.txt") &&
           shows(preview, "34-bravo.bin", regex ? "bravo-34.bin" : "bra-002.bin");
  }, "two visible preview rows");
  checkpoint("preview");
  if (regex) {
    reach("batchRenameApply");
    key(Qt::Key_Space);
  } else {
    key(Qt::Key_Return);
  }
  wait([&] { return idle() && undo() && !batch->property("moveUndo").toBool(); },
       "group receipt");
  if (dialog->property("visible").toBool())
    key(Qt::Key_Escape);
  wait(ready, "folder focus after apply");
  checkpoint("applied");
  key(Qt::Key_Z, Qt::ControlModifier);
  wait([&] {
    return ready() && !undo() && batch->property("canRedo").toBool();
  }, "one grouped undo");
  checkpoint("restored");
  qApp->quit();
}

static void setup() {
  QTimer::singleShot(0, qApp, [] {
    QQuickWindow *window = nullptr;
    QQuickItem *view = nullptr;
    QAbstractItemModel *folder = nullptr;
    if (!QTest::qWaitFor([&] {
          for (auto *surface : QGuiApplication::allWindows()) {
            window = qobject_cast<QQuickWindow *>(surface);
            if (!window || !window->isVisible())
              continue;
            view = window->findChild<QQuickItem *>("folderView");
            folder = window->findChild<QAbstractItemModel *>("folderModel");
            if (view && folder && view->hasActiveFocus())
              return true;
          }
          return false;
        }, 10000)) {
      std::fputs("FAIL batch-pattern initial focus\n", stderr);
      std::_Exit(EXIT_FAILURE);
    }
    exercise(window, view, folder);
  });
}
Q_COREAPP_STARTUP_FUNCTION(setup)
