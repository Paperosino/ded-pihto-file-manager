// REQ-API-121. Exercise the live menu, the rendered table and the original list.
#include <QGuiApplication>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>

static QQuickItem *visibleItem(QQuickItem *root, const QString &name) {
  if (!root->isVisible() || root->opacity() <= 0)
    return nullptr;
  if (root->objectName() == name)
    return root;
  for (auto *child : root->childItems())
    if (auto *item = visibleItem(child, name))
      return item;
  return nullptr;
}

[[noreturn]] static void fail(const QString &reason) {
  fprintf(stderr, "Table probe failure: %s\n", qPrintable(reason));
  std::exit(1);
}

static void probe() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    static const bool keyboard = qEnvironmentVariable("CASE") == "keyboard";
    static const bool supported = keyboard || qEnvironmentVariable("CASE") == "supported";
    static int stage = 0;
    for (auto *win : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(win);
      if (!w || !w->isVisible())
        continue;
      auto *m = w->findChild<QObject *>("folderModel");
      auto *view = w->findChild<QQuickItem *>("folderView");
      auto *menu = w->findChild<QObject *>("viewMenu");
      if (!view || !menu || !m || m->property("busy").toBool() ||
          m->property("totalCount").toInt() != 1 || view->property("switching").toBool())
        continue;
      auto find = [w](const QString &name) {
        return visibleItem(w->contentItem(), name);
      };
      auto bounds = [w](QQuickItem *item) {
        auto rect = item->mapRectToScene(item->boundingRect());
        if (rect.isEmpty() || !QRectF(0, 0, w->width(), w->height()).contains(rect))
          fail("Outside viewport: " + item->objectName());
        return rect;
      };
      auto click = [&](QQuickItem *item) {
        if (!item || !item->isEnabled())
          fail("Missing or disabled menu action");
        if (keyboard) {
          const bool button = item->objectName() == "viewButton";
          for (int i = 0; i < (button ? 80 : 16) && !item->hasActiveFocus(); ++i)
            QTest::keyClick(w, button ? Qt::Key_Tab : Qt::Key_Down);
          if (!item->hasActiveFocus())
            fail("Unreachable " + item->objectName());
          bounds(item);
          QTest::keyClick(w, button ? Qt::Key_Space : Qt::Key_Return);
          return;
        }
        auto point = bounds(item).center().toPoint();
        QTest::mouseMove(w, point);
        QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier, point);
      };
      auto save = [w](const QString &name) {
        if (!w->grabWindow().save("/work/" + name + ".png"))
          fail("Cannot save screenshot");
      };
      const bool opened = menu->property("opened").toBool();
      if (stage == 0) {
        click(find("viewButton"));
        stage = 1;
      } else if (stage == 1) {
        if (!opened)
          return;
        auto *action = find("viewMode-provider");
        save("menu");
        if (supported) {
          if (!action || action->property("text").toString() != "My table")
            fail("Missing custom title");
          click(action);
          stage = 2;
        } else {
          if (action)
            fail("Incompatible provider offered");
          auto *list = find("viewMode-list");
          auto *columns = find("viewMode-columns");
          if (!list || !columns ||
              bounds(columns).top() - bounds(list).bottom() > bounds(list).height() / 2)
            fail("Missing built-in views or empty menu slot");
          click(list);
          stage = 5;
        }
      } else if (stage == 2) {
        if (menu->property("visible").toBool())
          return;
        auto *heading = find("providerHeader-extension");
        auto *cell = find("providerCell-extension");
        if (!heading || !cell)
          return;
        save("unselected");
        // A name in the model is wrapped in FSI/PDI. A substring must
        // never retain a dangling PDI when projected into its own cell.
        const auto suffix = cell->property("text").toString();
        if (heading->property("text").toString() != "Suffix" ||
            (suffix != "txt" && suffix != QStringLiteral("\u2068txt\u2069")) ||
            bounds(heading).bottom() > bounds(cell).top() ||
            bounds(heading).right() < bounds(cell).left() ||
            bounds(heading).left() > bounds(cell).right())
          fail("Extension column text or alignment mismatch");
        if (m->property("selectedCount").toInt() != 0)
          fail("Expected an unselected file before Ctrl+A");
        QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
        stage = 3;
      } else if (stage == 3) {
        if (m->property("selectedCount").toInt() != 1)
          return;
        save("table");
        click(find("viewButton"));
        stage = 4;
      } else if (stage == 4) {
        if (!opened)
          return;
        auto *action = find("viewMode-provider");
        auto *list = find("viewMode-list");
        if (!action || !action->property("checked").toBool() || !list ||
            list->property("checked").toBool())
          fail("Expected exclusive provider selection");
        click(list);
        stage = 5;
      } else {
        if (menu->property("visible").toBool() || !find("headerName") ||
            !find("listViewport") || find("providerHeader-extension") ||
            find("providerCell-extension"))
          return;
        if (keyboard) {
          if (!view->hasActiveFocus() || m->property("selectedCount").toInt() != 1)
            return;
          fprintf(stderr, "PASS keyboard external table menu selection and focus\n");
        }
        save("list");
        timer->stop();
        qApp->quit();
      }
      fprintf(stderr, "Table probe stage %d\n", stage);
      return;
    }
  });
  timer->start(250);
}
Q_COREAPP_STARTUP_FUNCTION(probe)
