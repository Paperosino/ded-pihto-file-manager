// REQ-KBD-133. Exercise the application exclusively through key events.
#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>

[[noreturn]] static void fail(const QString &reason) {
  fprintf(stderr, "Shortcut probe: %s\n", qPrintable(reason));
  std::exit(1);
}

static bool hasHiddenRow(QAbstractItemModel *model) {
  auto roles = model->roleNames();
  if (!roles.values().contains("entryUri"))
    fail("No entryUri role");
  const auto role = roles.key("entryUri");
  for (int i = 0; i < model->rowCount(); ++i)
    if (model->index(i, 0).data(role).toString().endsWith("/.secret"))
      return true;
  return false;
}

static void probe() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    static int step = 0;
    static bool conflictChecked = false;
    static const auto mode = qEnvironmentVariable("CASE");
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      if (!w || !w->isVisible())
        continue;
      auto *model = w->findChild<QAbstractItemModel *>("folderModel");
      auto *palette = w->findChild<QObject *>("commandPalette");
      auto *query = w->findChild<QQuickItem *>("commandQuery");
      auto *editor = w->findChild<QObject *>("keyEditor");
      auto *rows = w->findChild<QQuickItem *>("shortcutList");
      auto *address = w->findChild<QQuickItem *>("addressField");
      if (!model || !palette || !query || !editor || !rows || !address ||
          model->property("busy").toBool() || !model->rowCount())
        continue;
      auto save = [&](const QString &name) {
        if (!w->grabWindow().save("/work/" + name + ".png"))
          fail("Missing " + name);
      };
      auto press = [&](Qt::Key key,
                       Qt::KeyboardModifiers mods = Qt::NoModifier) {
        QTest::keyClick(w, key, mods);
      };
      const auto shows = [&](bool visible) {
        return model->property("showHidden").toBool() == visible &&
               model->rowCount() == (visible ? 2 : 1) &&
               hasHiddenRow(model) == visible;
      };
      auto checkRow = [&](const QString &binding) {
        auto *current = rows->property("currentItem").value<QQuickItem *>();
        if (!current || current->objectName() != "binding-hidden" ||
            !current->property("text").toString().contains(binding))
          fail("Edited shortcut not selected or binding text lost");
        const auto viewport = rows->mapRectToScene(rows->boundingRect());
        const auto item = current->mapRectToScene(current->boundingRect());
        if (!viewport.adjusted(-1, -1, 1, 1).contains(item))
          fail("Edited shortcut clipped");
      };
      switch (step) {
      case 0:
        if (!shows(false))
          return;
        if (mode == "restart") {
          step = 11;
          return;
        }
        press(Qt::Key_H, Qt::ControlModifier);
        break;
      case 1:
        if (!shows(true))
          return;
        press(Qt::Key_H, Qt::ControlModifier);
        break;
      case 2:
        if (!shows(false))
          return;
        press(Qt::Key_K, Qt::ControlModifier);
        break;
      case 3:
        if (!query->hasActiveFocus())
          return;
        for (const char c : QByteArray("keyboardedit"))
          QTest::keyClick(w, c);
        break;
      case 4:
        if (palette->property("selectedCode").toString() != "keyboardEdit")
          return;
        press(Qt::Key_Return);
        break;
      case 5: {
        if (!rows->hasActiveFocus())
          return;
        auto *current = rows->property("currentItem").value<QQuickItem *>();
        if (!current)
          return;
        if (current->objectName() != "binding-hidden") {
          if (rows->property("currentIndex").toInt() + 1 >=
              rows->property("count").toInt())
            fail("Hidden action not editable");
          press(Qt::Key_Down);
          return;
        }
        press(Qt::Key_Return);
        break;
      }
      case 6:
        if (editor->property("recording").toString().isEmpty())
          fail("Recording not started");
        if (conflictChecked) {
          press(Qt::Key_J, Qt::ControlModifier | Qt::AltModifier);
          step = 9;
          return;
        }
        press(Qt::Key_L, Qt::ControlModifier);
        break;
      case 7: {
        auto *status = w->findChild<QQuickItem *>("shortcutStatus");
        auto *replace = w->findChild<QQuickItem *>("replaceShortcut");
        if (!status || !status->isVisible() || !replace ||
            !replace->hasActiveFocus() ||
            editor->property("conflict").toString() != "address" ||
            !status->property("text").toString().contains("Ctrl+L"))
          fail("Ctrl+L conflict not presented");
        auto bounds = [](QQuickItem *item) {
          return item->mapRectToScene(item->boundingRect());
        };
        auto *content = editor->property("contentItem").value<QQuickItem *>();
        if (!content ||
            !bounds(content).adjusted(-1, -1, 1, 1).contains(bounds(status)) ||
            !bounds(content).adjusted(-1, -1, 1, 1).contains(bounds(replace)) ||
            bounds(status).intersects(bounds(replace)) ||
            status->property("truncated").toBool())
          fail("Conflict text or action clipped");
        save("conflict");
        checkRow("Ctrl+H");
        // Cancel the attempted takeover and re-enter through the same command
        // palette.
        press(Qt::Key_Escape);
        break;
      }
      case 8:
        if (editor->property("visible").toBool())
          return;
        conflictChecked = true;
        step = 2;
        return;
      case 9: {
        auto *current = rows->property("currentItem").value<QQuickItem *>();
        if (!current || editor->property("message").toString().isEmpty())
          return;
        save("saved");
        checkRow("Ctrl+Alt+J");
        if (editor->property("message").toString() != "Saved")
          fail("Unexpected shortcut state: " +
               editor->property("message").toString());
        press(Qt::Key_Escape);
        break;
      }
      case 10:
        if (editor->property("visible").toBool())
          return;
        step = 11;
        return;
      case 11:
        if (!shows(false))
          fail("Unexpected hidden state before old binding");
        press(Qt::Key_H, Qt::ControlModifier);
        break;
      case 12:
        if (!shows(false))
          fail("Retired Ctrl+H still active");
        press(Qt::Key_H, Qt::ControlModifier | Qt::ShiftModifier);
        break;
      case 13:
        if (!shows(false))
          fail("Retired Ctrl+Shift+H still active");
        press(Qt::Key_J, Qt::ControlModifier | Qt::AltModifier);
        break;
      case 14:
        if (!shows(true))
          return;
        save(mode + "-visible");
        press(Qt::Key_J, Qt::ControlModifier | Qt::AltModifier);
        break;
      case 15:
        if (!shows(false))
          return;
        save(mode + "-hidden");
        press(Qt::Key_L, Qt::ControlModifier);
        break;
      case 16:
        if (!address->hasActiveFocus())
          return;
        timer->stop();
        fprintf(stderr, "remap complete %s\n", qPrintable(mode));
        qApp->quit();
        return;
      }
      fprintf(stderr, "remap stage %d\n", ++step);
      return;
    }
  });
  timer->start(125);
}
Q_COREAPP_STARTUP_FUNCTION(probe)
