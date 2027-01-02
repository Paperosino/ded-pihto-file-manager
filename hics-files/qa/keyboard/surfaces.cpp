// REQ-KBD-092. Each case starts in the main view with a single directory.
#include <QAbstractItemModel>
#include <QFile>
#include <QGuiApplication>
#include <QPointer>
#include <QJSValue>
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
          // A fast popup can open before its metadata-dependent tab stops exist.
          if (step == 1) {
            auto *metadata = w->findChild<QObject *>("propertiesModel");
            if (!metadata || metadata->property("busy").toBool())
              return;
          }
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
        } else if (step == 6) {
          if (!places)
            return;
          // Recent can share its heading, so Home has no fixed row number.
          auto *row = places->property("currentItem").value<QQuickItem *>();
          if (!row) return;
          const auto id = row->property("record").value<QJSValue>().property("id").toString();
          if (id != "home") {
            const int index = places->property("currentIndex").toInt();
            if (index + 1 >= places->property("count").toInt())
              qFatal("Home missing from Places");
            press(Qt::Key_Down);
            return;
          }
          press(Qt::Key_Return);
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
          if (step == 4 && (!w->activeFocusItem() ||
              w->activeFocusItem()->objectName() != "contextMenuTransferAction"))
            qFatal("Expected transfer submenu");
          press(step == 4 ? Qt::Key_Return : Qt::Key_Down);
        } else if (step == 5) {
          auto *action = w->activeFocusItem();
          if (!action || action->property("actionId").toString() != "openWith") {
            press(Qt::Key_Down);
            return;
          }
          press(Qt::Key_Return);
        } else {
          if (!opened("applicationChooser"))
            return;
          return finish(
              "context menu opened application chooser for nested.txt");
        }
      } else if (scenario == 17) {
        auto *editor = w->findChild<QObject *>("annotationEditor");
        auto *metadata = w->findChild<QObject *>("propertiesModel");
        auto *first = w->findChild<QQuickItem *>("annotationFirst");
        auto *save = w->findChild<QQuickItem *>("annotationSave");
        auto focusName = [&] {
          return w->activeFocusItem() ? w->activeFocusItem()->objectName()
                                      : QString();
        };
        if (!step)
          press(Qt::Key_Return);
        else if (step == 1) {
          if (model->property("location").toString() != "/work/home/child" ||
              !view->hasActiveFocus())
            return;
          press(Qt::Key_End);
        } else if (step == 2) {
          if (view->property("currentIndex").toInt() != model->rowCount() - 1)
            return;
          press(Qt::Key_Return, Qt::AltModifier);
        } else if (step == 3) {
          if (!opened("propertiesDialog"))
            return;
          if (focusName() != "editMetadata") {
            press(Qt::Key_Tab);
            return;
          }
          press(Qt::Key_Space);
        } else if (step == 4) {
          if (!editor || !editor->property("opened").toBool() || !first ||
              !first->hasActiveFocus())
            return;
          for (char c : QByteArray("keyboard-tag"))
            QTest::keyClick(w, c);
        } else if (step == 5) {
          if (!first || first->property("text").toString() != "keyboard-tag")
            return;
          if (!save || !save->hasActiveFocus()) {
            press(Qt::Key_Tab);
            return;
          }
          press(Qt::Key_Space);
        } else if (step == 6) {
          const int status =
              metadata ? metadata->property("annotationStatus").toInt() : -1;
          const bool editorOpen =
              editor && editor->property("opened").toBool();
          if (status == 1 || editorOpen)
            return;
          if (status != 0 && status != 2)
            qFatal("annotation save failed with status %d", status);
          press(Qt::Key_Escape);
        } else {
          if (opened("propertiesDialog") || !view->hasActiveFocus())
            return;
          return finish("tag added with keyboard and properties closed");
        }
      } else if (scenario == 18) {
        auto *editor = w->findChild<QObject *>("annotationEditor");
        auto *metadata = w->findChild<QObject *>("propertiesModel");
        auto *first = w->findChild<QQuickItem *>("annotationFirst");
        auto *second = w->findChild<QQuickItem *>("annotationSecond");
        auto focusName = [&] {
          return w->activeFocusItem() ? w->activeFocusItem()->objectName()
                                      : QString();
        };
        if (!step)
          press(Qt::Key_Return);
        else if (step == 1) {
          if (model->property("location").toString() != "/work/home/child" ||
              !view->hasActiveFocus())
            return;
          press(Qt::Key_End);
        } else if (step == 2) {
          if (view->property("currentIndex").toInt() != model->rowCount() - 1)
            return;
          press(Qt::Key_Return, Qt::AltModifier);
        } else if (step == 3) {
          if (!opened("propertiesDialog"))
            return;
          if (focusName() != "editMetadata") {
            press(Qt::Key_Tab);
            return;
          }
          press(Qt::Key_Space);
        } else if (step == 4) {
          if (!editor || !editor->property("opened").toBool())
            return;
          if (focusName() != "annotationGroup1") {
            press(Qt::Key_Backtab);
            return;
          }
          press(Qt::Key_Space);
        } else if (step == 5) {
          if (focusName() != "annotationAction0") {
            press(Qt::Key_Tab);
            return;
          }
          press(Qt::Key_Space);
        } else if (step == 6) {
          if (!second || !second->isVisible())
            return;
          if (focusName() != "annotationFirst") {
            press(Qt::Key_Tab);
            return;
          }
          for (char c : QByteArray("custom"))
            QTest::keyClick(w, c);
        } else if (step == 7) {
          if (!first || first->property("text").toString() != "custom")
            return;
          if (focusName() != "annotationSecond") {
            press(Qt::Key_Tab);
            return;
          }
          QTest::keyClick(w, '5');
        } else if (step == 8) {
          if (!second || second->property("text").toString() != "5")
            return;
          if (focusName() != "annotationSave") {
            press(Qt::Key_Tab);
            return;
          }
          press(Qt::Key_Space);
        } else if (step == 9) {
          const int status =
              metadata ? metadata->property("annotationStatus").toInt() : -1;
          if (status == 1 || (editor && editor->property("opened").toBool()))
            return;
          if (status != 0 && status != 2)
            qFatal("annotation field save failed with status %d", status);
          press(Qt::Key_Escape);
        } else {
          if (opened("propertiesDialog") || !view->hasActiveFocus())
            return;
          return finish("custom field added with keyboard and properties closed");
        }
      } else if (scenario == 19) {
        auto *editor = w->findChild<QObject *>("annotationEditor");
        auto *first = w->findChild<QQuickItem *>("annotationFirst");
        auto *issue = w->findChild<QQuickItem *>("annotationIssue");
        auto *save = w->findChild<QQuickItem *>("annotationSave");
        auto focusName = [&] {
          return w->activeFocusItem() ? w->activeFocusItem()->objectName()
                                      : QString();
        };
        if (!step)
          press(Qt::Key_Return);
        else if (step == 1) {
          if (model->property("location").toString() != "/work/home/child" ||
              !view->hasActiveFocus())
            return;
          press(Qt::Key_End);
        } else if (step == 2) {
          if (view->property("currentIndex").toInt() != model->rowCount() - 1)
            return;
          press(Qt::Key_Return, Qt::AltModifier);
        } else if (step == 3) {
          if (!opened("propertiesDialog"))
            return;
          if (focusName() != "editMetadata") {
            press(Qt::Key_Tab);
            return;
          }
          press(Qt::Key_Space);
        } else if (step == 4) {
          if (!editor || !editor->property("opened").toBool() || !first ||
              !first->hasActiveFocus())
            return;
          for (char c : QByteArray("bad,tag"))
            QTest::keyClick(w, c);
        } else if (step == 5) {
          if (!first || first->property("text").toString() != "bad,tag")
            return;
          if (!save || !save->hasActiveFocus()) {
            press(Qt::Key_Tab);
            return;
          }
          press(Qt::Key_Space);
        } else if (step == 6) {
          if (!issue || !issue->isVisible() ||
              issue->property("text").toString().isEmpty())
            return;
          press(Qt::Key_Escape);
        } else if (step == 7) {
          if (editor && editor->property("opened").toBool())
            return;
          press(Qt::Key_Escape);
        } else {
          if (opened("propertiesDialog") || !view->hasActiveFocus())
            return;
          return finish("invalid tag rejected with keyboard and focus restored");
        }
      } else if (scenario == 20) {
        auto *palette = w->findChild<QObject *>("commandPalette");
        auto *query = w->findChild<QQuickItem *>("commandQuery");
        auto *chooser = w->findChild<QObject *>("propertyChooser");
        auto focusName = [&] {
          return w->activeFocusItem() ? w->activeFocusItem()->objectName()
                                      : QString();
        };
        const QString location = model->property("location").toString();
        if (!step)
          press(Qt::Key_Return);
        else if (step == 1) {
          if (location != "/work/home/child" || !view->hasActiveFocus())
            return;
          press(Qt::Key_2, Qt::ControlModifier);
        } else if (step == 2) {
          if (view->property("mode") != "list")
            return;
          press(Qt::Key_P, Qt::ControlModifier | Qt::ShiftModifier);
        } else if (step == 3) {
          if (!query || !query->hasActiveFocus())
            return;
          for (char c : QByteArray("propertycolumn"))
            QTest::keyClick(w, c);
        } else if (step == 4) {
          if (!palette ||
              palette->property("selectedCode").toString() != "propertyColumn") {
            fprintf(stderr, "20 selected code %s\n",
                    palette ? qPrintable(
                                  palette->property("selectedCode").toString())
                            : "missing");
            return;
          }
          press(Qt::Key_Return);
        } else if (step == 5) {
          if (!chooser || !chooser->property("opened").toBool())
            return;
          if (focusName() != "propertyOption-tags") {
            press(Qt::Key_Backtab);
            return;
          }
          press(Qt::Key_Space);
        } else if (step == 6) {
          if (focusName() != "propertyApply") {
            press(Qt::Key_Tab);
            return;
          }
          press(Qt::Key_Space);
        } else if (step == 7) {
          if ((chooser && chooser->property("opened").toBool()) ||
              view->property("propertyId").toString() != "tags")
            return;
          press(Qt::Key_Up, Qt::AltModifier);
        } else if (step == 8) {
          if (location != "/work/home" || !view->hasActiveFocus())
            return;
          press(Qt::Key_Home);
        } else if (step == 9) {
          if (view->property("currentIndex").toInt() != 0)
            return;
          press(Qt::Key_Down);
        } else if (step == 10) {
          if (view->property("currentIndex").toInt() != 1)
            return;
          press(Qt::Key_Return);
        } else if (step == 11) {
          if (location != "/work/home/second" || !view->hasActiveFocus() ||
              !view->property("propertyId").toString().isEmpty())
            return;
          press(Qt::Key_Up, Qt::AltModifier);
        } else if (step == 12) {
          if (location != "/work/home" || !view->hasActiveFocus())
            return;
          press(Qt::Key_Home);
        } else if (step == 13) {
          if (view->property("currentIndex").toInt() != 0)
            return;
          press(Qt::Key_Return);
        } else {
          if (location != "/work/home/child" || !view->hasActiveFocus() ||
              view->property("propertyId").toString() != "tags" ||
              view->property("mode") != "list")
            return;
          return finish("per-folder property column kept across folders");
        }
      } else if (scenario == 21) {
        static QPointer<QQuickItem> placesList;
        auto *places = w->activeFocusItem();
        while (places && places->objectName() != "placesList")
          places = places->parentItem();
        if (places)
          placesList = places;
        auto visibleText = [&](const QString &needle) {
          for (auto *item : w->findChildren<QQuickItem *>()) {
            if (item->isVisible() &&
                item->property("text").toString().contains(needle))
              return true;
          }
          return false;
        };
        if (!step)
          press(Qt::Key_F6);
        else if (step == 1) {
          if (!places || !places->hasActiveFocus())
            return;
          placesList = places;
          press(Qt::Key_Home);
        } else if (step == 2) {
          if (!placesList)
            return;
          auto *current =
              placesList->property("currentItem").value<QQuickItem *>();
          QString label;
          if (current) {
            for (auto *child : current->findChildren<QQuickItem *>()) {
              const QString name = child->objectName();
              if (name == "recentButton" || name.startsWith("place-")) {
                label = child->property("text").toString();
                break;
              }
            }
          }
          if (label != "Missing") {
            press(Qt::Key_Down);
            return;
          }
          press(Qt::Key_Return);
        } else {
          if (!visibleText("bookmark has been kept"))
            return;
          if (model->property("location").toString() != "/work/home")
            return;
          return finish("unavailable bookmark kept with explicit error");
        }
      } else if (scenario == 22) {
        auto *address = w->findChild<QQuickItem *>("addressField");
        const QString archiveUri = "archive:///work/home/sample.zip!/";
        if (!step)
          press(Qt::Key_L, Qt::ControlModifier);
        else if (step == 1) {
          if (!address || !address->hasActiveFocus())
            return;
          for (char c : QByteArray("archive:///work/home/sample.zip!/"))
            QTest::keyClick(w, c);
        } else if (step == 2) {
          press(Qt::Key_Return);
        } else if (step == 3) {
          if (model->property("location").toString() != archiveUri ||
              model->rowCount() != 1 || !view->hasActiveFocus())
            return;
          press(Qt::Key_D, Qt::ControlModifier);
        } else if (step == 4) {
          if (!w->activeFocusItem() ||
              w->activeFocusItem()->objectName() != "bookmarkName")
            return;
          press(Qt::Key_Return);
        } else {
          QFile file(QString::fromLocal8Bit(qgetenv("XDG_CONFIG_HOME"))
                     + "/hics-fm/bookmarks.toml");
          if (!file.open(QIODevice::ReadOnly))
            return;
          if (!file.readAll().contains("sample.zip"))
            return;
          return finish("archive pinned with keyboard");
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
