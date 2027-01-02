// REQ-KBD-131 / REQ-OPS-140. Only window keyboard events drive the application.
#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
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
  const bool effect = mode == "scope" || mode == "case" ||
                      mode == "translit" || mode == "conflicts";
  auto *batch = window->findChild<QObject *>("batchRenameModel");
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
  if ((!effect && !regex && mode != "range") || !batch ||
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
  auto *dialog = window->findChild<QObject *>("batchRenameDialog");
  if (!dialog || !apply || !preview)
    fail("controls");
  const QString first = mode == "translit" ? "12-еж.txt" : "12-alpha.txt";
  const QString second = mode == "translit" ? "34-щука.bin" : "34-bravo.bin";
  auto plan = [&](const QString &one, const QString &two,
                  const QString &verdict) {
    const bool valid = verdict == "Changed";
    wait(
        [&] {
          if (!idle() || undo() || !apply->isVisible() ||
              apply->isEnabled() != valid ||
              batch->property("canApply").toBool() != valid ||
              preview->property("count").toInt() != 2)
            return false;
          const auto rows =
              QJsonDocument::fromJson(
                  batch->property("previewJson").toString().toUtf8())
                  .object()
                  .value("rows")
                  .toArray();
          if (rows.size() != 2)
            return false;
          for (int i = 0; i < 2; ++i) {
            const auto row = rows.at(i).toObject();
            const auto &oldName = i ? second : first;
            const auto &newName = i ? two : one;
            if (row.value("old").toString() != oldName ||
                row.value("new").toString() != newName ||
                row.value("verdict").toString() != verdict ||
                (valid && !shows(preview, oldName, newName)))
              return false;
          }
          return true;
        },
        "two exact preview rows and Apply state");
    qInfo() << mode << verdict << one << two;
  };
  if (effect) {
    auto choose = [&](const char *name, int index, bool back = false) {
      reach(name, back);
      auto *choice = window->activeFocusItem();
      key(Qt::Key_Space);
      key(Qt::Key_Home);
      for (int i = 0; i < index; ++i)
        key(Qt::Key_Down);
      wait(
          [&] { return choice->property("highlightedIndex").toInt() == index; },
          "highlight option");
      key(Qt::Key_Return);
      wait(
          [&] {
            return idle() && choice->property("currentIndex").toInt() == index;
          },
          name);
    };
    if (mode == "scope") {
      type("new");
      plan("new.txt", "new.bin", "Changed");
      checkpoint("baseline");
      choose("batchRenameScope", 1, true);
      plan("12-alpha.new", "34-bravo.new", "Changed");
    } else if (mode == "conflicts") {
      type("joined");
      choose("batchRenameScope", 2, true);
      plan("joined", "joined", "Conflict");
      checkpoint("blocked");
      choose("batchRenameConflicts", 2);
      plan("joined", "joined", "Excluded");
      checkpoint("excluded");
      choose("batchRenameConflicts", 1);
      plan("joined", "joined (2)", "Changed");
    } else {
      choose("batchRenameMode", 3, true);
      plan(first, second, "Unchanged");
      checkpoint("baseline");
      if (mode == "case") {
        choose("batchRenameCase", 1);
        plan("12-ALPHA.txt", "34-BRAVO.bin", "Changed");
      } else {
        auto translit = [&] {
          auto *active = window->activeFocusItem();
          return active && active->property("checked").isValid() &&
                 active->property("text").toString() == "Transliterate";
        };
        for (int i = 0; i < 32 && !translit(); ++i)
          key(Qt::Key_Tab);
        if (!translit() ||
            window->activeFocusItem()->property("checked").toBool())
          fail("initial Transliterate toggle");
        key(Qt::Key_Space);
        wait(
            [&] {
              return translit() &&
                     window->activeFocusItem()->property("checked").toBool();
            },
            "enable Transliterate");
        plan("12-ezh.txt", "34-shchuka.bin", "Changed");
      }
    }
  } else {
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
    plan(regex ? "alpha-12.txt" : "alp-001.txt",
         regex ? "bravo-34.bin" : "bra-002.bin", "Changed");
  }
  checkpoint("preview");
  if (regex || effect) {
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
