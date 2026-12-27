#include <QAbstractItemModel>
#include <QAccessible>
#include <QDir>
#include <QFile>
#include <QGuiApplication>
#include <QInputMethodEvent>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>

static void dump(QAccessibleInterface *node, QTextStream &out, int depth = 0) {
  if (!node || !node->isValid() || depth > 16)
    return;
  out << QString(depth, ' ') << int(node->role()) << " "
      << node->text(QAccessible::Name) << "\n";
  for (int i = 0; i < node->childCount(); ++i)
    dump(node->child(i), out, depth + 1);
}
static void run() {
  QTest::createTouchDevice();
  auto timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    static int step = 0, ticks = 0;
    const QString channel = qEnvironmentVariable("CHANNEL"),
                  base = qEnvironmentVariable("ARTIFACT") + "/";
    const bool mouse = channel == "mouse";
    const int rtl = qEnvironmentVariableIntValue("HICS_FM_FORCE_RTL");
    for (auto win : QGuiApplication::allWindows()) {
      auto w = qobject_cast<QQuickWindow *>(win);
      if (!w || !w->isVisible())
        continue;
      auto model = w->findChild<QAbstractItemModel *>("folderModel");
      auto list = w->findChild<QQuickItem *>("listViewport");
      if (!model || !list)
        continue;
      auto fail = [&](const char *reason) {
        timer->stop();
        w->grabWindow().save(base + "failure.png");
        QFile f(base + "accessible.txt");
        if (f.open(QIODevice::WriteOnly)) {
          QTextStream out(&f);
          dump(QAccessible::queryAccessibleInterface(w), out);
        }
        fprintf(stderr, "FAIL step=%d %s focus=%s rows=%d\n", step, reason,
                w->activeFocusItem()
                    ? qPrintable(w->activeFocusItem()->objectName())
                    : "-",
                model->rowCount());
        QCoreApplication::exit(2);
      };
      if (++ticks > 60) {
        fail("timeout");
        return;
      }
      if (model->property("busy").toBool() ||
          model->property("refreshing").toBool())
        return;
      auto role = [&](const char *name) {
        int k = model->roleNames().key(name, -1);
        return model->index(0, 0).data(k);
      };
      auto next = []() {
        fprintf(stderr, "stage %d done\n", step);
        ++step;
        ticks = 0;
      };
      auto click = [&](QQuickItem *item,
                       Qt::MouseButton button = Qt::LeftButton) {
        if (!item || !item->isEnabled() || !item->isVisible() ||
            !item->window())
          return false;
        auto point = item->mapToScene(item->boundingRect().center()).toPoint();
        if (!QRect(QPoint(), item->window()->size()).contains(point)) {
          fail("outside");
          return false;
        }
        QTest::mouseMove(item->window(), point);
        QTest::mouseClick(item->window(), button, Qt::NoModifier, point);
        return true;
      };
      auto item = [&](const char *name) {
        return w->findChild<QQuickItem *>(name);
      };
      auto select = [&](Qt::MouseButton button) {
        QQuickItem *row = nullptr;
        return QMetaObject::invokeMethod(list, "itemAtIndex",
                                         Q_RETURN_ARG(QQuickItem *, row),
                                         Q_ARG(int, 0)) &&
               click(row, button);
      };
      auto dialog = w->findChild<QObject *>("propertiesDialog");
      auto key = [&](Qt::Key k, Qt::KeyboardModifiers mod = Qt::NoModifier) {
        QTest::keyClick(w, k, mod);
      };
      // A fresh profile offers telemetry before shortcuts reach the view.
      // Dismiss without recording consent, including after a restart.
      auto consent = w->findChild<QObject *>("telemetryDialog");
      if (!consent || !consent->property("offered").toBool())
        return;
      if (consent->property("visible").toBool()) {
        if (consent->property("opened").toBool()) {
          if (mouse)
            click(item("cancelTelemetry"));
          else
            key(Qt::Key_Escape);
        }
        return;
      }
      const auto phase = qEnvironmentVariable("PHASE");
      const bool resumed = phase == "resumed";
      if (resumed && step == 0) {
        w->setGeometry(rtl ? 47 : 23, rtl ? 31 : 17, rtl ? 1040 : 1280, 760);
        step = 9;
        return;
      }
      switch (step) {
      case 0:
        if (model->rowCount() != 1)
          return;
        w->setGeometry(rtl ? 47 : 23, rtl ? 31 : 17, rtl ? 1040 : 1280, 760);
        next();
        return;
      case 1:
        if (w->size() != QSize(rtl ? 1040 : 1280, 760)) {
          fail("window size");
          return;
        }
        if (mouse) {
          if (!select(Qt::LeftButton))
            return;
        } else
          key(Qt::Key_Home);
        next();
        return;
      case 2:
        if (!role("isSelected").toBool())
          return;
        if (mouse) {
          if (!click(item("propertiesButton")))
            return;
        } else
          key(Qt::Key_Return, Qt::AltModifier);
        next();
        return;
      case 3: {
        if (!dialog || !dialog->property("opened").toBool())
          return;
        auto label = item("propertiesDisplayName");
        if (!label || !label->isVisible() ||
            !label->property("text").toString().contains("original.txt"))
          return;
        if (!w->grabWindow().save(base + "properties.png")) {
          fail("frame");
          return;
        }
        auto left = item("showExtensions"), middle = item("editMetadata"),
             right = item("propertiesClose");
        if (!left || !right || !middle || !middle->isVisible()) {
          fail("missing footer");
          return;
        }
        if ((QGuiApplication::layoutDirection() == Qt::RightToLeft) !=
            bool(rtl)) {
          fail("direction");
          return;
        }
        auto rect = [](QQuickItem *button) {
          return button->mapRectToScene(button->boundingRect());
        };
        auto previous = QRectF();
        for (auto button : {left, middle, right}) {
          auto box = rect(button);
          auto parent = rect(button->parentItem());
          auto iface = QAccessible::queryAccessibleInterface(button);
          if (!button->isVisible() ||
              !parent.adjusted(-1, -1, 1, 1).contains(box) ||
              box.width() < 44 || box.height() < 44 || !iface ||
              iface->role() != QAccessible::Button ||
              iface->text(QAccessible::Name).trimmed().isEmpty()) {
            fprintf(stderr, "bad footer %s %.1fx%.1f\n",
                    qPrintable(button->objectName()), box.width(),
                    box.height());
            fail("footer bounds or role");
            return;
          }
          if (!previous.isNull() && (rtl ? previous.left() <= box.right()
                                         : previous.right() >= box.left())) {
            fail("footer overlap or order");
            return;
          }
          previous = box;
        }
        if (mouse) {
          if (!click(right))
            return;
        } else
          key(Qt::Key_Escape);
        next();
        return;
      }
      case 4:
        if (dialog && dialog->property("visible").toBool())
          return;
        if (mouse) {
          if (!click(item("renameButton")))
            return;
        } else
          key(Qt::Key_F2);
        next();
        return;
      case 5: {
        auto field = item("newFolderName");
        if (!field || !field->hasActiveFocus())
          return;
        if (mouse) {
          // Simulate text committed by an on-screen input method. No shortcut
          // or physical key is sent to the pointer-only session.
          const auto selection = field->property("selectedText").toString();
          if (selection != "original" && selection != "original.txt")
            return;
          QInputMethodEvent commit;
          commit.setCommitString(selection == "original" ? "done" : "done.txt");
          QCoreApplication::sendEvent(field, &commit);
        } else {
          key(Qt::Key_A, Qt::ControlModifier);
          for (auto c : QByteArray("done.txt"))
            QTest::keyClick(w, c);
        }
        next();
        return;
      }
      case 6:
        if (!item("newFolderName") ||
            item("newFolderName")->property("text").toString() != "done.txt")
          return;
        if (mouse) {
          if (!click(item("createFolderConfirm")))
            return;
        } else
          key(Qt::Key_Return);
        next();
        return;
      case 7:
        if (!QFile::exists("done.txt") || QFile::exists("original.txt") ||
            !role("isSelected").toBool() ||
            !role("name").toString().contains("done.txt"))
          return;
        if (mouse) {
          if (!select(Qt::RightButton))
            return;
        } else
          key(Qt::Key_Delete);
        next();
        return;
      case 8:
        if (mouse && !click(item("trashAction")))
          return;
        next();
        return;
      case 9: {
        if (model->rowCount() != 0 || QFile::exists("done.txt"))
          return;
        QFile trashed(qEnvironmentVariable("XDG_DATA_HOME") +
                      "/Trash/files/done.txt");
        if (!trashed.open(QIODevice::ReadOnly) ||
            trashed.readAll() != "fixture-193")
          return;
        QFile info(qEnvironmentVariable("XDG_DATA_HOME") +
                   "/Trash/info/done.txt.trashinfo");
        QByteArray source;
        if (info.open(QIODevice::ReadOnly)) {
          for (const auto &line : info.readAll().split('\n')) {
            if (line.startsWith("Path="))
              source = QByteArray::fromPercentEncoding(line.mid(5));
          }
        }
        if (source != QFile::encodeName(QDir::current().filePath("done.txt"))) {
          fail("unexpected trash receipt");
          return;
        }
        if (!item("batchUndoAction") || !item("batchUndoAction")->isVisible() ||
            !item("batchUndoAction")->isEnabled())
          return;
        auto action = item("batchUndoAction");
        auto caption = item("batchUndoMessage");
        auto iface = QAccessible::queryAccessibleInterface(action);
        const auto expected = resumed
                                  ? QStringLiteral("Восстановить из корзины")
                                  : QStringLiteral("Restore from Trash");
        const auto message = resumed ? QStringLiteral("Перемещено в корзину.")
                                     : QStringLiteral("Moved to Trash.");
        // A previous offer may remain visible until the journal reply arrives.
        if (!caption || caption->property("text").toString() != message ||
            action->property("text").toString() != expected || !iface ||
            iface->text(QAccessible::Name) != expected) {
          if (ticks > 50)
            fail("wrong trash undo label");
          return;
        }
        const auto box = action->mapRectToScene(action->boundingRect());
        const auto bar = item("batchUndoBar");
        if (!bar ||
            !bar->mapRectToScene(bar->boundingRect())
                 .adjusted(-1, -1, 1, 1)
                 .contains(box) ||
            box.width() < 44 || box.height() < 44) {
          fail("undo outside bar");
          return;
        }
        if (phase == "checkpoint") {
          puts("PASS trash offer before restart");
          timer->stop();
          QCoreApplication::quit();
          return;
        }
        if (!w->grabWindow().save(base + "undo.png")) {
          fail("undo frame");
          return;
        }
        if (mouse) {
          if (!click(item("batchUndoAction")))
            return;
        } else
          key(Qt::Key_Z, Qt::ControlModifier);
        next();
        return;
      }
      case 10:
        if (model->rowCount() != 1 || !QFile::exists("done.txt") ||
            QFile::exists(qEnvironmentVariable("XDG_DATA_HOME") +
                          "/Trash/files/done.txt"))
          return;
        if (QFile::exists(qEnvironmentVariable("XDG_DATA_HOME") +
                          "/Trash/info/done.txt.trashinfo"))
          return;
        if (resumed)
          printf("PASS restored trash offer %s rtl=%d ru\n",
                 qPrintable(channel), rtl);
        else
          printf("PASS lifecycle %s rtl=%d properties rename trash undo\n",
                 qPrintable(channel), rtl);
        timer->stop();
        QCoreApplication::quit();
        return;
      }
    }
  });
  timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(run)
