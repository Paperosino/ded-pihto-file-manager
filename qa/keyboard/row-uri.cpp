// REQ-KBD-001. The expected URI comes from the fixture, never from the cursor.
#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QImage>
#include <QJSValue>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <QUrl>
#include <cstdio>
#include <cstdlib>

static void run(QQuickWindow *w, QAbstractItemModel *model) {
  const auto mode = qEnvironmentVariable("ROW_CASE");
  const bool tree = mode.startsWith("tree-"),
             pointer = mode.endsWith("-pointer");
  const QString home = "/work/home";
  const QString base = tree ? home + "/a" : home;
  const auto uri = [](const QString &path) {
    return QUrl::fromLocalFile(path).toString();
  };
  const auto file = uri(base + "/same.txt"), folder = uri(base + "/box");
  auto *view = w->findChild<QQuickItem *>("folderView");
  auto *preview = w->findChild<QObject *>("quickView");
  const auto role = model->roleNames().key("entryUri", -1);
  if (!view || !preview || role < 0)
    qFatal("Missing row URI controls");
  auto viewport = [&] {
    return view->findChild<QQuickItem *>(tree ? "treeViewport"
                                              : "listViewport");
  };
  auto rowUri = [&](int row) {
    return model->index(row, 0).data(role).toString();
  };
  auto cursor = [&] {
    if (tree)
      return view->property("treeCurrentUri").toString();
    return rowUri(view->property("currentIndex").toInt());
  };
  auto tabs = [&] {
    return w->property("tabLocations")
        .value<QJSValue>()
        .toVariant()
        .toStringList();
  };
  auto active = [&] { return w->property("activeTab").toInt(); };
  auto back = [&] { return w->property("previewReturnTab").toInt(); };
  auto location = [&] { return model->property("location").toString(); };
  auto wait = [&](auto condition, const char *label) {
    if (QTest::qWaitFor(condition, 8000))
      return;
    fprintf(stderr, "FAIL row-uri %s %s location=%s cursor=%s\n", qPrintable(mode), label, qPrintable(location()), qPrintable(cursor()));
    qCritical() << "FAIL row-uri" << mode << label << location() << cursor()
                << tabs() << active() << back() << preview->property("entryUri")
                << w->activeFocusItem();
    w->grabWindow().save("/work/failure.png");
    std::exit(1);
  };
  auto key = [&](Qt::Key code,
                 Qt::KeyboardModifiers modifiers = Qt::NoModifier) {
    QTest::keyClick(w, code, modifiers);
  };
  auto settled = [&] {
    return !model->property("busy").toBool() &&
           !model->property("refreshing").toBool() &&
           !model->property("sorting").toBool() &&
           !view->property("switching").toBool();
  };
  auto ready = [&] {
    return settled() && location() == home && view->hasActiveFocus() &&
           active() == 0 && back() == -1 &&
           !preview->property("visible").toBool();
  };
  const QStringList initial{home};
  wait(
      [&] {
        return ready() && tabs() == initial && model->rowCount() == 3 &&
               rowUri(1) == uri(home + "/box") &&
               rowUri(2) == uri(home + "/same.txt");
      },
      "initial");
  key(tree ? Qt::Key_4 : Qt::Key_2, Qt::ControlModifier);
  wait(
      [&] {
        return ready() &&
               view->property("mode").toString() == (tree ? "tree" : "list") &&
               viewport() && viewport()->isVisible() &&
               viewport()->property("count").toInt() == 3;
      },
      "projection");
  key(Qt::Key_Home);
  wait([&] { return cursor() == uri(home + "/a"); }, "first folder");
  if (tree) {
    key(Qt::Key_Right);
    wait(
        [&] {
          return ready() && viewport() &&
                 viewport()->property("count").toInt() == 5;
        },
        "expanded branch");
  }
  // Both projections have box and same.txt at indices 1 and 2. In the tree
  // these indices refer to children, while the flat model has the root twins.
  auto point = [&](int index, const QString &expected) {
    QQuickItem *item = nullptr;
    wait(
        [&] {
          auto *pane = viewport();
          return pane &&
                 QMetaObject::invokeMethod(pane, "itemAtIndex",
                                           qReturnArg(item),
                                           Q_ARG(int, index)) &&
                 item && item->isVisible() &&
                 item->property("renameAnchorUri").toString() == expected &&
                 item->width() > 160;
        },
        "visible delegate with exact URI");
    return item->mapToScene(QPointF(150, item->height() / 2)).toPoint();
  };
  if (pointer && tree) {
    key(Qt::Key_End);
    wait([&] { return cursor() == uri(home + "/same.txt"); },
         "root decoy cursor");
  } else if (!pointer) {
    key(Qt::Key_Down);
    wait([&] { return cursor() == folder; }, "folder cursor");
    key(Qt::Key_Down);
    wait([&] { return cursor() == file; }, "file cursor");
  }
  const auto before = cursor();
  const auto chord = Qt::ControlModifier | Qt::AltModifier | Qt::ShiftModifier;
  auto checkPreview = [&](bool temporary) {
    const auto expected = temporary ? QStringList{home, file} : initial;
    wait(
        [&] {
          auto *body = w->findChild<QQuickItem *>("quickViewText");
          return location() == home && tabs() == expected &&
                 active() == (temporary ? 1 : 0) &&
                 back() == (temporary ? 0 : -1) &&
                 preview->property("opened").toBool() &&
                 preview->property("modal").toBool() &&
                 preview->property("entryUri").toString() == file && body &&
                 body->isVisible() &&
                 body->property("text").toString() ==
                     (tree ? "nested" : "root");
        },
        temporary ? "temporary tab URI and body"
                  : "Space URI and body without tab");
    qInfo() << "preview" << preview->property("entryUri") << tabs() << active();
    key(Qt::Key_Escape);
    wait([&] { return ready() && tabs() == initial && cursor() == before; },
         "preview return");
  };
  if (pointer) {
    QTest::mouseClick(w, Qt::MiddleButton, Qt::NoModifier, point(2, file));
  } else {
    key(Qt::Key_Space);
    checkPreview(false);
    key(Qt::Key_Enter, chord);
  }
  checkPreview(true);
  auto menu = [&] {
    return w->findChild<QObject *>(tree ? "treeContextMenu"
                                        : "fileContextMenu");
  };
  auto checkMenu = [&] {
    wait(
        [&] {
          auto *m = menu();
          if (!m || !m->property("opened").toBool() || cursor() != file)
            return false;
          return tree ? m->property("targetUri").toString() == file
                      : m->property("targetRow").isValid() &&
                            rowUri(m->property("targetRow").toInt()) == file;
        },
        "menu target");
    qInfo() << "menu" << menu()->objectName() << cursor();
    key(Qt::Key_Escape);
    wait(
        [&] {
          return (!menu() || !menu()->property("visible").toBool()) &&
                 ready() && cursor() == file;
        },
        "menu return");
  };
  if (pointer) {
    QTest::mouseClick(w, Qt::RightButton, Qt::NoModifier, point(2, file));
  } else {
    key(Qt::Key_Menu);
    checkMenu();
    key(Qt::Key_F10, Qt::ShiftModifier);
  }
  checkMenu();
  if (pointer) {
    QTest::mouseClick(w, Qt::MiddleButton, Qt::NoModifier, point(1, folder));
  } else {
    key(Qt::Key_Up);
    wait([&] { return ready() && cursor() == folder; }, "return to folder");
    key(Qt::Key_Return, chord);
  }
  wait(
      [&] {
        return ready() && tabs() == QStringList{home, folder} &&
               cursor() == (pointer ? file : folder);
      },
      "background folder URI and unchanged cursor");
  qInfo() << "background" << tabs() << active() << cursor();
  if (pointer)
    QTest::mouseDClick(w, Qt::LeftButton, Qt::NoModifier, point(1, folder));
  else
    key(Qt::Key_Return);
  const auto marker =
      uri(base + (tree ? "/box/nested-only" : "/box/root-only"));
  wait(
      [&] {
        return settled() && active() == 0 && uri(location()) == folder &&
               model->rowCount() == 1 && rowUri(0) == marker;
      },
      "opened directory and unique marker");
  qInfo() << "opened" << location() << rowUri(0);
  fprintf(stderr, "PASS row-uri %s\n", qPrintable(mode));
  qApp->quit();
}
static void start() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      if (!w || !w->isVisible())
        continue;
      auto *m = w->findChild<QAbstractItemModel *>("folderModel");
      if (!m || m->property("busy").toBool() || !m->rowCount())
        continue;
      timer->stop();
      run(w, m);
      return;
    }
  });
  timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(start)
