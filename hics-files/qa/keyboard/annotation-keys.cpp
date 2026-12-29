// REQ-KBD-131 / META-141,142. Only the application window receives key events.
#include <QAbstractItemModel>
#include <QColor>
#include <QGuiApplication>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <cstdio>
#include <cstdlib>

static QQuickItem *visual(QQuickItem *parent, const QString &name) {
  if (!parent || !parent->isVisible())
    return nullptr;
  if (parent->objectName() == name)
    return parent;
  for (auto *child : parent->childItems())
    if (auto *found = visual(child, name))
      return found;
  return nullptr;
}

static void exercise(QQuickWindow *w, QQuickItem *view,
                     QAbstractItemModel *model) {
  const auto stage = qgetenv("STAGE");
  auto object = [&](const QString &name) {
    return w->findChild<QObject *>(name);
  };
  auto opened = [&](const QString &name) {
    auto *popup = object(name);
    return popup && popup->property("opened").toBool();
  };
  auto focus = [&] {
    return w->activeFocusItem() ? w->activeFocusItem()->objectName()
                                : QString();
  };
  auto fail = [&](const QString &label) {
    auto *meta = object("propertiesModel");
    auto *cell = visual(view, "detailproperty");
    fprintf(stderr,
            "FAIL annotation %s %s focus=%s status=%d property=%s cell=%s\n",
            stage.constData(), qPrintable(label), qPrintable(focus()),
            meta ? meta->property("annotationStatus").toInt() : -1,
            qPrintable(view->property("propertyId").toString()),
            cell ? qPrintable(cell->property("text").toString()) : "-");
    for (const auto *name :
         {"headingproperty", "detailproperty", "listViewport"}) {
      auto *item = visual(view, name);
      if (!item) {
        fprintf(stderr, "%s missing\n", name);
        continue;
      }
      const auto pos = item->mapToScene(QPointF());
      const auto ink = item->mapRectToScene(item->boundingRect());
      fprintf(stderr, "%s text=%s slot=(%g,%g %gx%g) bounds=(%g,%g %gx%g)\n",
              name, qPrintable(item->property("text").toString()), pos.x(),
              pos.y(), item->width(), item->height(), ink.x(), ink.y(),
              ink.width(), ink.height());
    }
    std::fflush(stderr);
    std::_Exit(EXIT_FAILURE);
  };
  auto wait = [&](auto condition, const QString &label) {
    if (!QTest::qWaitFor(condition, 8000))
      fail(label);
  };
  auto key = [&](Qt::Key k, Qt::KeyboardModifiers m = Qt::NoModifier) {
    QTest::keyClick(w, k, m);
  };
  auto seek = [&](const QString &name, Qt::Key direction = Qt::Key_Tab) {
    for (int i = 0; i < 80; i++) {
      if (focus() == name && w->activeFocusItem()->isEnabled() &&
          w->activeFocusItem()->isVisible())
        return;
      key(direction);
    }
    fail("unreachable " + name);
  };
  auto type = [&](const QByteArray &text) {
    for (char c : text)
      QTest::keyClick(w, c);
    if (!w->activeFocusItem() ||
        w->activeFocusItem()->property("text").toString() !=
            QString::fromLatin1(text))
      fail("input " + QString::fromLatin1(text));
  };
  auto ready = [&] {
    return view->hasActiveFocus() && model->rowCount() == 1 &&
           !model->property("busy").toBool() &&
           !model->property("refreshing").toBool();
  };
  auto properties = [&] {
    wait(ready, "file view");
    key(Qt::Key_Home);
    wait([&] { return view->property("selectionCount").toInt() == 1; },
         "selected file");
    key(Qt::Key_Return, Qt::AltModifier);
    wait([&] { return opened("propertiesDialog"); }, "properties");
  };
  auto closeProperties = [&] {
    key(Qt::Key_Escape);
    wait([&] { return !opened("propertiesDialog") && ready(); },
         "close properties");
  };
  auto edit = [&](int group, int action, const QByteArray &first,
                  const QByteArray &second) {
    properties();
    wait(
        [&] {
          auto *edit = w->findChild<QQuickItem *>("editMetadata");
          return edit && edit->isVisible() && edit->isEnabled();
        },
        "editable metadata loaded");
    seek("editMetadata");
    key(Qt::Key_Space);
    wait(
        [&] {
          return opened("annotationEditor") && focus() == "annotationFirst";
        },
        "metadata editor");
    if (group) {
      seek("annotationGroup" + QString::number(group), Qt::Key_Backtab);
      key(Qt::Key_Space);
      seek("annotationAction" + QString::number(action));
      key(Qt::Key_Space);
      seek("annotationFirst");
    }
    const QString expected = group == 0   ? "tag-add"
                             : group == 1 ? "field-create"
                                          : "xdg-rating";
    wait(
        [&] {
          auto *editor = object("annotationEditor");
          return editor && editor->property("action").toString() == expected;
        },
        expected);
    key(Qt::Key_A, Qt::ControlModifier);
    type(first);
    if (!second.isEmpty()) {
      seek("annotationSecond");
      type(second);
    }
    wait(
        [&] {
          auto *save = w->findChild<QQuickItem *>("annotationSave");
          return save && save->isEnabled();
        },
        "valid edit");
    seek("annotationSave");
    key(Qt::Key_Space);
    wait(
        [&] {
          return !opened("annotationEditor") && opened("propertiesDialog") &&
                 focus() == "editMetadata";
        },
        "save " + QString::fromLatin1(first));
    closeProperties();
  };
  auto displayed = [&](const QString &id, const QString &value) {
    wait(
        [&] {
          auto *cell = visual(view, "detailproperty");
          auto *header = visual(view, "headingproperty");
          auto *list = visual(view, "listViewport");
          if (!ready() || view->property("propertyId").toString() != id ||
              !cell || !header || !list ||
              cell->property("text").toString() != value ||
              header->property("text").toString() !=
                  (id == "field:ticket" ? "ticket" : "XDG rating") ||
              cell->width() <= 0 || cell->height() <= 0)
            return false;
          // Label inherits QQuickText. Its ink bounds depend on the string,
          // while the column is the full layout slot even for a short number.
          auto slot = [](QQuickItem *item) {
            return item->mapRectToScene(
                QRectF(0, 0, item->width(), item->height()));
          };
          const auto rect = slot(cell);
          const auto title = slot(header);
          const auto viewport = slot(list).adjusted(-1, -1, 1, 1);
          const auto ink = cell->mapRectToScene(cell->boundingRect());
          return title.isValid() && ink.isValid() &&
                 qAbs(rect.x() - title.x()) <= 1 &&
                 qAbs(rect.width() - title.width()) <= 1 &&
                 viewport.contains(rect) && viewport.contains(ink);
        },
        "visible column " + id);
  };
  auto command = [&](const QByteArray &query, const QString &code) {
    key(Qt::Key_P, Qt::ControlModifier | Qt::ShiftModifier);
    wait([&] { return focus() == "commandQuery"; }, "palette");
    type(query);
    wait(
        [&] {
          auto *p = object("commandPalette");
          return p && p->property("selectedCode").toString() == code;
        },
        "command " + code);
    key(Qt::Key_Return);
  };
  auto column = [&](const QString &option, const QByteArray &custom) {
    command("propertycolumn", "propertyColumn");
    wait([&] { return opened("propertyChooser"); }, "column chooser");
    seek("propertyOption-" + option, Qt::Key_Backtab);
    key(Qt::Key_Space);
    if (!custom.isEmpty()) {
      wait([&] { return focus() == "propertyKey"; }, "custom key");
      type(custom);
    }
    seek("propertyApply");
    key(Qt::Key_Space);
    wait([&] { return !opened("propertyChooser") && ready(); },
         "return from column chooser");
  };
  wait(ready, "initial view");
  if (stage == "edit") {
    edit(0, 0, "orchid", {});
    edit(1, 0, "ticket", "7319");
    edit(2, 1, "5", {});
    key(Qt::Key_2, Qt::ControlModifier);
    wait([&] { return ready() && view->property("mode").toString() == "list"; },
         "details");
    // Ctrl+2 is transient. Persist the folder mode separately from its column.
    command("rememberview", "rememberView");
    wait([&] { return !opened("commandPalette") && ready(); },
         "remember details");
    column("field:", "ticket");
    displayed("field:ticket", "7319");
  } else if (stage == "reopen") {
    displayed("field:ticket", "7319");
    properties();
    wait(
        [&] {
          auto *flow = w->findChild<QQuickItem *>("propertiesTagFlow");
          if (!flow || !flow->isVisible())
            return false;
          for (auto *chip : flow->childItems()) {
            if (chip->property("modelData").toString() != "orchid" ||
                chip->property("tone").toString() != "purple")
              continue;
            for (auto *dot : chip->childItems())
              if (dot->isVisible() && dot->width() > 0 &&
                  dot->property("color").value<QColor>() == QColor("purple"))
                return true;
          }
          return false;
        },
        "tag readback from seeded palette");
    closeProperties();
    column("xdg-rating", {});
    displayed("xdg-rating", "5");
  } else
    fail("unknown stage");
  fprintf(stderr, "PASS keyboard annotation %s\n", stage.constData());
  qApp->quit();
}
static void setup() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *surface : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(surface);
      if (!w || !w->isVisible())
        continue;
      auto *view = w->findChild<QQuickItem *>("folderView");
      auto *model = w->findChild<QAbstractItemModel *>("folderModel");
      if (view && model && view->hasActiveFocus()) {
        timer->stop();
        exercise(w, view, model);
        return;
      }
    }
  });
  timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(setup)
