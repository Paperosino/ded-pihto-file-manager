// REQ-KBD-092. Each case starts in the main view with a single directory.
#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QPointer>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>

static void probe() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    static int step = 0;
    static const int scenario = qEnvironmentVariableIntValue("CASE");
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      if (!w || !w->isVisible())
        continue;
      auto *model = w->findChild<QAbstractItemModel *>("folderModel");
      auto *view = w->findChild<QQuickItem *>("folderView");
      if (!view || !model || model->property("busy").toBool() ||
          !model->rowCount() || (!step && !view->hasActiveFocus()))
        continue;
      auto press = [&](Qt::Key key,
                       Qt::KeyboardModifiers mods = Qt::NoModifier) {
        QTest::keyClick(w, key, mods);
      };
      auto opened = [&](const char *name) {
        auto *item = w->findChild<QObject *>(name);
        return item && item->property("opened").toBool();
      };
      auto finish = [&](const char *result) {
        timer->stop();
        fprintf(stderr, "PASS %d %s\n", scenario, result);
        qApp->quit();
      };
      static int pixels;
      static int initial;
      if (scenario == 12) {
        if (!step)
          press(Qt::Key_Return, Qt::AltModifier);
        else if (step <= 4) {
          if (!opened("propertiesDialog"))
            return;
          static QPointer<QQuickItem> previous;
          auto *focus = w->activeFocusItem();
          if (!focus || !focus->isVisible() || !focus->isEnabled())
            return;
          if (step > 1) {
            auto *dialog = w->findChild<QObject *>("propertiesDialog");
            auto *body = dialog->property("contentItem").value<QQuickItem *>();
            auto *popup = body ? body->parentItem() : nullptr;
            if (!popup || !popup->isAncestorOf(focus) || focus == previous)
              return;
            fprintf(stderr, "PASS properties Tab %d moved inside dialog\n", step - 1);
          }
          previous = focus;
          press(step == 4 ? Qt::Key_Escape : Qt::Key_Tab);
        } else {
          if (opened("propertiesDialog") || !view->hasActiveFocus())
            return;
          return finish("properties closed after three Tabs, view focused");
        }
      } else if (scenario == 13) {
        auto mode = view->property("mode").toString();
        int size = view->property("iconSize").toInt();
        if (!step)
          press(Qt::Key_1, Qt::ControlModifier);
        else if (step == 1) {
          if (mode != "icons")
            return;
          press(Qt::Key_2, Qt::ControlModifier);
        } else {
          if (mode != "list")
            return;
          if (step == 2) {
            initial = size;
            press(Qt::Key_Equal, Qt::ControlModifier);
          } else if (step == 3) {
            if (size <= initial)
              return;
            pixels = size;
            press(Qt::Key_0, Qt::ControlModifier);
          } else {
            if (size != initial || initial != 32)
              return;
            if (pixels == 40)
              return finish("Details 125% then 100%");
            qFatal("Unexpected zoom %d", pixels);
          }
        }
      } else if (scenario == 14) {
        if (!step)
          press(Qt::Key_P, Qt::ControlModifier | Qt::ShiftModifier);
        else if (step == 1) {
          auto *query = w->findChild<QQuickItem *>("commandQuery");
          if (!query || !query->hasActiveFocus())
            return;
          for (char c : QByteArray("split"))
            QTest::keyClick(w, c);
        } else if (step == 2) {
          auto *palette = w->findChild<QObject *>("commandPalette");
          if (!palette ||
              palette->property("selectedCode").toString() != "split")
            return;
          press(Qt::Key_Return);
        } else {
          auto *other = w->findChild<QQuickItem *>("folderViewSecondary");
          if (!other || !other->isVisible() || !view->isVisible() ||
              !w->property("splitOpen").toBool())
            return;
          return finish("split command displayed both panes");
        }
      } else if (scenario == 15) {
        auto path = model->property("location").toString();
        auto *places = w->activeFocusItem();
        while (places && places->objectName() != "placesList")
          places = places->parentItem();
        if (!step)
          press(Qt::Key_Return);
        else if (step == 1) {
          if (!path.endsWith("/child") || !view->hasActiveFocus())
            return;
          press(Qt::Key_F6);
        } else if (step <= 4) {
          // Prepare the Locations heading below Recent using only keys.
          if (!places)
            return;
          if (step == 2)
            press(Qt::Key_Home);
          press(step == 4 ? Qt::Key_Escape : Qt::Key_Down);
        } else if (step == 5) {
          if (!view->hasActiveFocus())
            return;
          press(Qt::Key_F6);
        } else if (step <= 7) {
          if (!places)
            return;
          fprintf(stderr, "index %d\n",
                  places->property("currentIndex").toInt());
          press(step == 6 ? Qt::Key_Down : Qt::Key_Return);
        } else {
          if (path != "/work/home")
            return;
          return finish("Places opened Home from child");
        }
      } else if (scenario == 16) {
        if (!step)
          press(Qt::Key_Return);
        else if (step == 1) {
          if (model->property("location").toString() != "/work/home/child" ||
              !view->hasActiveFocus())
            return;
          press(Qt::Key_F10, Qt::ShiftModifier);
        } else if (step <= 4) {
          if (!opened("fileContextMenu"))
            return;
          press(step == 4 ? Qt::Key_Return : Qt::Key_Down);
        } else {
          if (!opened("applicationChooser"))
            return;
          return finish(
              "context menu opened application chooser for nested.txt");
        }
      }
      fprintf(stderr, "stage %d focus %s location %s\n", ++step,
              qPrintable(w->activeFocusItem()
                             ? w->activeFocusItem()->objectName()
                             : QString()),
              qPrintable(model->property("location").toString()));
      return;
    }
  });
  timer->start(125);
}
Q_COREAPP_STARTUP_FUNCTION(probe)
