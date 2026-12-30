#include <QAbstractItemModel>
#include <QAccessible>
#include <QFile>
#include <QGuiApplication>
#include <QJSValue>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQmlEngine>
#include <QQmlExpression>
#include <QQuickItem>
#include <QQuickWindow>
#include <QRegularExpression>
#include <QTest>
#include <QTimer>
static void run(QQuickWindow *w, QAbstractItemModel *model) {
  auto *first = w->findChild<QQuickItem *>("firstLocationTab");
  auto *second = w->findChild<QQuickItem *>("addLocationTab");
  auto *bar = w->findChild<QQuickItem *>("addressCrumbs");
  auto *view = w->findChild<QQuickItem *>("folderView");
  auto *registry = w->findChild<QObject *>("actionRegistry");
  if (!first || !second || !view || !bar || !registry)
    std::exit(1);
  auto mode = qgetenv("TAB_MODE");
  auto record = [&](QString code) {
    auto list = registry->property("actions").value<QJSValue>();
    for (int i = 0; i < list.property("length").toInt(); i++)
      if (list.property(i).property("code").toString() == code)
        return list.property(i);
    return QJSValue();
  };
  auto count = [&] {
    return w->property("tabLocations")
        .value<QJSValue>()
        .property("length")
        .toInt();
  };
  auto wait = [&](auto fn, const char *label) {
    if (!QTest::qWaitFor(fn, 4000)) {
      auto item = record("openNewTab");
      fprintf(stderr, "FAIL %s count=%d path=%s title=%s reason=%s focus=%s\n",
              label, count(),
              qPrintable(view->property("activeLocation").toString()),
              qPrintable(item.property("title").toString()),
              qPrintable(item.property("reason").toString()),
              w->activeFocusItem()
                  ? qPrintable(w->activeFocusItem()->objectName())
                  : "-");
      std::exit(1);
    }
  };
  auto key = [&](Qt::Key k, Qt::KeyboardModifiers m = Qt::ControlModifier) {
    QTest::keyClick(w, k, m);
  };
  auto ready = [&] {
    return w->property("canReceiveTab").toBool() && view->hasActiveFocus() &&
           !model->property("busy").toBool();
  };
  auto home = [&] {
    return count() == 1 && first->isVisible() && !second->isVisible() &&
           ready();
  };
  wait(home, "initial");
  auto *edit = w->findChild<QQuickItem *>("editAddressButton");
  w->resize(640, 600);
  wait(
      [&] {
        return edit && edit->mapToScene(QPointF(edit->width(), 0)).x() <= 640 &&
               bar->width() > 1 && first->mapToScene(QPointF()).x() >= 0 &&
               first->mapToScene(QPointF(first->width(), 0)).x() <=
                   bar->mapToScene(QPointF()).x();
      },
      "narrow");
  wait(
      [&] {
        QQmlExpression get(qmlContext(bar), bar, "itemAtIndex(2)");
        auto *segment = qvariant_cast<QQuickItem *>(get.evaluate());
        auto *root =
            segment ? segment->findChild<QQuickItem *>("crumb-2") : nullptr;
        if (!root)
          return false;
        auto bounds = root->mapRectToItem(bar, root->boundingRect());
        return bounds.center().x() >= 0 && bounds.right() <= bar->width() &&
               first->width() >= 44;
      },
      "root glyph and plus");
  fprintf(stderr, "width=%g content=%g\n", bar->width(),
          bar->property("contentWidth").toDouble());
  if (mode == "list") {
    if (!w->grabWindow().save("/work/header.png"))
      std::exit(1);
    for (int i = 0; i < 2; ++i) {
      QTest::mouseClick(
          w, Qt::LeftButton, Qt::NoModifier,
          first->mapToScene(first->boundingRect().center()).toPoint());
      wait(
          [&] {
            return count() == 2 && !first->isVisible() && second->isVisible() &&
                   ready();
          },
          "plus");
      key(Qt::Key_W);
      wait(home, "single");
    }
  }
  QString target = "B", parent = "/work/home";
  if (mode.startsWith("split")) {
    key(Qt::Key_E, Qt::ControlModifier | Qt::AltModifier);
    auto *field = w->findChild<QQuickItem *>("addressField");
    wait(
        [&] {
          auto *other = w->findChild<QQuickItem *>("folderViewSecondary");
          return other && other->hasActiveFocus();
        },
        "split");
    key(Qt::Key_L);
    wait([&] { return field->hasActiveFocus(); }, "address");
    parent += "/B";
    target = "C";
    field->setProperty("text", parent);
    key(Qt::Key_Return, Qt::NoModifier);
    wait(
        [&] {
          auto *other = w->findChild<QQuickItem *>("folderViewSecondary");
          return other && other->hasActiveFocus() &&
                 other->property("activeLocation") == parent &&
                 other->property("entryCount") == 2;
        },
        "split B");
  } else if (mode == "tree") {
    key(Qt::Key_4);
    wait(
        [&] {
          return view->property("treeActive").toBool() &&
                 view->property("entryCount") == 2;
        },
        "tree");
  }
  auto *current = mode.startsWith("split")
                      ? w->findChild<QQuickItem *>("folderViewSecondary")
                      : view;
  auto disabled = [&] {
    return record("openNewTab").property("reason").toString() ==
           "Select exactly one folder";
  };
  auto selected = [&] {
    auto item = record("openNewTab");
    return item.property("reason").toString().isEmpty() &&
           item.property("title")
               .toString()
               .remove(QRegularExpression("[\\x{2066}-\\x{2069}]"))
               .contains("Open selected folder in new tab: " + target);
  };
  auto palette = [&](bool enabled) {
    key(Qt::Key_K);
    auto *query = w->findChild<QQuickItem *>("commandQuery");
    auto *results = w->findChild<QQuickItem *>("commandResults");
    wait([&] { return query && query->hasActiveFocus() && results; },
         "palette");
    query->setProperty("text", "Open selected folder in new tab");
    wait(
        [&] {
          QQmlExpression get(qmlContext(results), results, "itemAtIndex(0)");
          auto *row = qvariant_cast<QQuickItem *>(get.evaluate());
          if (!row || row->objectName() != "command-openNewTab" ||
              row->isEnabled() != enabled)
            return false;
          auto *acc = QAccessible::queryAccessibleInterface(row);
          return acc && (enabled ? acc->text(QAccessible::Name).contains(target)
                                 : acc->text(QAccessible::Description) ==
                                       "Select exactly one folder");
        },
        "palette result");
    key(Qt::Key_Escape, Qt::NoModifier);
    wait([&] { return !query->isVisible(); }, "palette dismissed");
  };
  key(Qt::Key_Space, Qt::ControlModifier | Qt::ShiftModifier);
  wait(
      [&] {
        return disabled() && current->property("selectionCount").toInt() == 0;
      },
      "empty");
  key(Qt::Key_Enter);
  key(Qt::Key_Home, Qt::NoModifier);
  wait(selected, "first");
  key(Qt::Key_Down, Qt::NoModifier);
  wait(
      [&] {
        return disabled() && current->property("selectionCount").toInt() == 1;
      },
      "file");
  if (mode == "list")
    palette(false);
  key(Qt::Key_Enter);
  if (count() != 1)
    std::exit(1);
  key(Qt::Key_Home, Qt::NoModifier);
  wait(selected, "selected");
  if (mode == "list")
    palette(true);
  if (record("newTab").property("title").toString() != "New tab here")
    std::exit(1);
  if (mode != "split") {
    key(Qt::Key_T);
    wait(
        [&] {
          return ready() && count() == 2 &&
                 view->property("activeLocation") == parent;
        },
        "here");
    if (mode == "split-here") {
      fprintf(stderr, "PASS tab actions split-here\n");
      qApp->quit();
      return;
    }
    key(Qt::Key_W);
    wait(home, "single again");
    key(Qt::Key_Home, Qt::NoModifier);
    wait(selected, "selected again");
  }
  key(Qt::Key_Enter);
  wait(
      [&] {
        return ready() && count() == 2 &&
               view->property("activeLocation") == parent + "/" + target;
      },
      "child");
  if (mode == "split") {
    key(Qt::Key_E, Qt::ControlModifier | Qt::AltModifier);
    wait([&] { return !w->property("splitOpen").toBool(); }, "close split");
  }
  fprintf(stderr, "PASS tab actions %s\n", mode.constData());
  qApp->quit();
}
static void start() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      if (!w || !w->isExposed())
        continue;
      auto *model = w->findChild<QAbstractItemModel *>("folderModel");
      if (model && model->rowCount() && !model->property("busy").toBool()) {
        timer->stop();
        run(w, model);
        return;
      }
    }
  });
  timer->start(50);
}
Q_COREAPP_STARTUP_FUNCTION(start)
