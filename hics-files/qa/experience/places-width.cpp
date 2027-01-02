#include <QAbstractItemModel>
#include <QAccessible>
#include <QCoreApplication>
#include <QFile>
#include <QGuiApplication>
#include <QJsonDocument>
#include <QJsonObject>
#include <QJSValue>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTest>
#include <QTimer>
#include <cmath>
#include <cstdarg>
#include <cstdio>
#include <cstdlib>

static void fail(const char *format, ...) {
  std::fputs("FAIL places-width ", stderr);
  va_list args;
  va_start(args, format);
  std::vfprintf(stderr, format, args);
  va_end(args);
  std::fputc('\n', stderr);
  std::fflush(stderr);
  std::_Exit(91);
}

static QQuickItem *findEntry(QQuickItem *root, const QString &uri) {
  if (root->property("entryUri").toString() == uri)
    return root;
  for (auto *child : root->childItems())
    if (auto *found = findEntry(child, uri))
      return found;
  return nullptr;
}

static void probe(QQuickWindow *w, QQmlEngine *) {
  const QString phase = qEnvironmentVariable("TEST_PHASE");
  const QString locale = qEnvironmentVariable("TEST_LOCALE");
  const int expectedStored = qEnvironmentVariableIntValue("TEST_EXPECT_WIDTH");
  auto *view = w->findChild<QQuickItem *>("folderView");
  auto *places = w->findChild<QObject *>("placesModel");
  auto *sidebar = w->findChild<QQuickItem *>("widePlacesSidebar");
  auto *handle = w->findChild<QQuickItem *>("placesDivider");
  auto *panelDivider = w->findChild<QQuickItem *>("panelDivider");
  auto *drawer = w->findChild<QObject *>("placesDrawer");
  if (!view || !places || !sidebar || !handle || !panelDivider || !drawer)
    fail("missing window controls");
  auto *list = sidebar->findChild<QQuickItem *>("placesList");
  auto *handleIndicator =
      handle->findChild<QQuickItem *>("placesDividerHandle");
  if (!list || !handleIndicator)
    fail("missing places list or width indicator");
  auto wait = [&](auto fn, const char *label) {
    if (!QTest::qWaitFor(fn, 10000)) {
      w->grabWindow().save("/work/failure.png");
      auto *focus = w->activeFocusItem();
      fail("%s at %s focus=%s", label, qPrintable(locale),
           focus ? qPrintable(focus->objectName()) : "-");
    }
  };
  auto settle = [&](const char *label) {
    QSignalSpy swapped(w, &QQuickWindow::frameSwapped);
    w->update();
    wait([&] { return !swapped.isEmpty(); }, label);
  };
  auto capture = [&](const QString &name) {
    QTest::mouseMove(w, QPoint(4, w->height() - 4));
    QCoreApplication::processEvents();
    settle(qPrintable("frame " + name));
    if (!w->grabWindow().save("/work/" + name + ".png"))
      fail("missing frame %s", qPrintable(name));
  };
  auto key = [&](Qt::Key code, Qt::KeyboardModifiers mods = Qt::NoModifier) {
    QTest::keyClick(w, code, mods);
    QCoreApplication::processEvents();
  };
  auto viewFocused = [&] {
    auto *focus = w->activeFocusItem();
    return focus && (focus == view || view->isAncestorOf(focus));
  };
  auto focusFileView = [&] {
    for (int step = 0; step < 8 && !viewFocused(); ++step)
      key(Qt::Key_F6);
    wait([&] { return viewFocused(); }, "view focus by keyboard");
  };
  auto scenePoint = [](QQuickItem *item) {
    return item->mapToScene(item->boundingRect().center()).toPoint();
  };
  auto click = [&](QQuickItem *item) {
    const auto point = scenePoint(item);
    if (!item->isVisible() || !item->isEnabled() || item->width() <= 0 ||
        item->height() <= 0 || !w->contentItem()->contains(point))
      fail("unreachable pointer target");
    QTest::mouseClick(w, Qt::LeftButton, {}, point);
  };
  auto fileDragging = [&] {
    const QVariant value = w->property("draggingUris");
    if (!value.isValid() || value.isNull())
      return false;
    const QJSValue js = value.value<QJSValue>();
    return !js.isNull() && !js.isUndefined();
  };
  const bool rtl = locale.startsWith("ar", Qt::CaseInsensitive);
  if ((qGuiApp->layoutDirection() == Qt::RightToLeft) != rtl)
    fail("unexpected layout direction");
  auto drag = [&](QQuickItem *item, int dx) {
    if (rtl)
      dx = -dx;
    const auto start = scenePoint(item);
    const auto end = start + QPoint(dx, 0);
    QTest::mouseMove(w, start);
    QTest::mousePress(w, Qt::LeftButton, Qt::NoModifier, start);
    QTest::mouseMove(w, start + QPoint(dx / 2, 0));
    QTest::mouseMove(w, end);
    QCoreApplication::processEvents();
    if (fileDragging())
      fail("file drag started from %s", qPrintable(item->objectName()));
    QTest::mouseRelease(w, Qt::LeftButton, Qt::NoModifier, end);
    QCoreApplication::processEvents();
  };
  auto selection = [&] {
    auto *model = view->property("activeDirectoryModel").value<QObject *>();
    QString uris;
    if (!model ||
        !QMetaObject::invokeMethod(model, "selectedUrisJson",
                                   Q_RETURN_ARG(QString, uris)))
      fail("missing file selection model");
    return QString::number(model->property("selectedCount").toInt()) + "|" +
           uris;
  };
  auto listState = [&] {
    auto *model = qobject_cast<QAbstractItemModel *>(
        list->property("model").value<QObject *>());
    if (!model)
      fail("missing places model");
    const int index = list->property("currentIndex").toInt();
    const int idRole = model->roleNames().key("id", -1);
    const QString id =
        index >= 0 && idRole >= 0
            ? model->index(index, 0).data(idRole).toString()
            : QStringLiteral("-");
    return QString::number(list->property("contentY").toDouble(), 'f', 2) +
           "|" + QString::number(index) + "|" + id;
  };
  auto listIdentity = [&] {
    const QStringList parts = listState().split('|');
    return parts.size() == 3 ? parts.at(1) + "|" + parts.at(2) : QString();
  };
  auto storedWidth = [&] {
    const QString path =
        qEnvironmentVariable("XDG_CONFIG_HOME") + "/hics-fm/views.json";
    QFile file(path);
    if (!file.open(QIODevice::ReadOnly))
      return -1;
    const auto document = QJsonDocument::fromJson(file.readAll());
    if (!document.isObject())
      return -1;
    const auto width =
        document.object().value("paneSession").toObject().value("places_width");
    return width.isDouble() ? width.toInt() : -1;
  };
  auto selectionNow = selection();
  auto listNow = listState();
  auto stable = [&](const char *label) {
    if (selection() != selectionNow)
      fail("file selection changed after %s: before=%s after=%s", label,
           qPrintable(selectionNow), qPrintable(selection()));
    if (listState() != listNow)
      fail("places list changed after %s: before=%s after=%s", label,
           qPrintable(listNow), qPrintable(listState()));
    if (fileDragging())
      fail("file drag active after %s", label);
    if (view->property("newFolderEditing").toBool())
      fail("inline editor active after %s", label);
  };

  w->resize(1100, 760);
  wait([&] { return !w->property("narrowPlaces").toBool(); }, "wide startup");
  wait(
      [&] {
        return places->property("ready").toBool() &&
               !places->property("busy").toBool() &&
               list->property("count").toInt() > 100;
      },
      "places ready");
  wait([&] { return viewFocused(); }, "view focus");
  const QString home = "file:///work/home/";
  const QString selected = home + "folder1";
  auto visibleEntry = [&]() -> QQuickItem * {
    auto *listView = view->findChild<QQuickItem *>("listViewport");
    if (!listView || !listView->isVisible() || !listView->isEnabled())
      return nullptr;
    auto *content = listView->property("contentItem").value<QQuickItem *>();
    if (!content)
      return nullptr;
    auto *row = findEntry(content, selected);
    if (!row || !row->isVisible())
      return nullptr;
    const QRectF viewport =
        listView->mapRectToScene(listView->boundingRect());
    const QRectF bounds = row->mapRectToScene(row->boundingRect());
    return bounds.top() >= viewport.top() - 0.5 &&
                   bounds.bottom() <= viewport.bottom() + 0.5
               ? row
               : nullptr;
  };
  auto selectFile = [&] {
    wait([&] { return visibleEntry() != nullptr; }, "selected row");
    auto *row = visibleEntry();
    auto *name = row->findChild<QQuickItem *>("rowNameSlot");
    click(name ? name : row);
  };
  selectFile();
  wait([&] { return selection().contains(selected); }, "file selection");
  wait([&] { return !view->property("newFolderEditing").toBool(); },
       "new folder not active");
  selectionNow = selection();
  key(Qt::Key_F6);
  wait([&] { return list->hasActiveFocus(); }, "places focus");
  key(Qt::Key_End);
  key(Qt::Key_Up);
  key(Qt::Key_Up);
  wait(
      [&] {
        return list->property("currentIndex").toInt() >= 0 &&
               list->property("contentY").toDouble() > 100;
      },
      "places scrolled");
  listNow = listState();
  const QString listIdentityNow = listIdentity();
  focusFileView();
  stable("initial");
  const double initialWidth = sidebar->width();
  const int initialBase = handle->property("preferredBase").toInt();
  if (!handle->isVisible() || !sidebar->isVisible() ||
      !list->isVisible() || !handleIndicator->isVisible() ||
      handleIndicator->height() < handle->height() - 0.5)
    fail("width controls hidden at startup");
  if (!std::isfinite(initialWidth) || initialWidth <= 0)
    fail("initial sidebar width");
  if (handle->cursor().shape() != Qt::SplitHCursor)
    fail("width divider cursor");
  auto *accessible = QAccessible::queryAccessibleInterface(handle);
  const QString expectedName =
      locale.startsWith("ru", Qt::CaseInsensitive)
          ? QStringLiteral("Изменить ширину боковой панели")
          : QStringLiteral("Resize sidebar");
  const QString expectedDescription =
      locale.startsWith("ru", Qt::CaseInsensitive)
          ? QStringLiteral("Меняйте ширину перетаскиванием или стрелками. "
                           "Двойной щелчок вернёт исходную ширину.")
          : QStringLiteral("Drag or use the arrow keys to change the width. "
                           "Double-click to reset.");
  if (!accessible || accessible->role() != QAccessible::Button ||
      accessible->text(QAccessible::Name) != expectedName ||
      accessible->text(QAccessible::Description) != expectedDescription)
    fail("accessible width divider");
  const QRectF side = sidebar->mapRectToScene(sidebar->boundingRect());
  const QRectF rail = handle->mapRectToScene(handle->boundingRect());
  const QRectF pane = view->mapRectToScene(view->boundingRect());
  const auto &before = rtl ? pane : side;
  const auto &after = rtl ? side : pane;
  if (before.right() > rail.left() + 0.5 || rail.right() > after.left() + 0.5)
    fail("width divider is not between Places and the file view");
  fprintf(stderr, "M %s locale=%s width=%.1f base=%d\n", qPrintable(phase),
          qPrintable(locale), initialWidth, initialBase);
  capture(phase == "restart" ? "restart" : "resize-initial");

  if (phase == "restart") {
    if (expectedStored <= 0 || initialBase != expectedStored ||
        std::abs(initialWidth - expectedStored) > 1.0 ||
        storedWidth() != expectedStored)
      fail("restored width expected=%d base=%d width=%.1f stored=%d",
           expectedStored, initialBase, initialWidth, storedWidth());
    fprintf(stderr, "PASS places-width restart base=%d width=%.1f stored=%d\n",
            initialBase, initialWidth, storedWidth());
    qApp->quit();
    return;
  }

  // Keyboard route from the file view through Places to the divider.
  key(Qt::Key_F6);
  wait([&] { return list->hasActiveFocus(); }, "keyboard places");
  for (int step = 0; step < 20 && !handle->hasActiveFocus(); ++step)
    key(Qt::Key_Tab);
  wait([&] { return handle->hasActiveFocus(); }, "keyboard divider focus");
  capture("resize-focus");
  key(rtl ? Qt::Key_Left : Qt::Key_Right);
  key(rtl ? Qt::Key_Left : Qt::Key_Right);
  wait([&] { return handle->property("preferredBase").toInt() == initialBase + 32; },
       "keyboard grow");
  key(rtl ? Qt::Key_Right : Qt::Key_Left);
  wait([&] { return handle->property("preferredBase").toInt() == initialBase + 16; },
       "keyboard shrink");
  stable("keyboard resize");
  key(Qt::Key_Space);
  wait([&] { return std::abs(sidebar->width() - initialWidth) <= 1.0; },
       "keyboard reset");
  stable("keyboard reset");

  drag(handle, 300);
  wait([&] { return handle->property("preferredBase").toInt() == 480 &&
                    std::abs(sidebar->width() - 480) <= 1.0; },
       "drag to maximum");
  stable("drag to maximum");
  capture("resize-wide");
  const auto handlePoint = scenePoint(handle);
  QTest::mouseDClick(w, Qt::LeftButton, Qt::NoModifier, handlePoint);
  QCoreApplication::processEvents();
  wait([&] { return std::abs(sidebar->width() - initialWidth) <= 1.0 &&
                    handle->property("preferredBase").toInt() == initialBase; },
       "double click reset");
  stable("double click reset");
  drag(handle, 300);
  wait([&] { return std::abs(sidebar->width() - 480) <= 1.0 &&
                    storedWidth() == 480; },
       "persist maximum");

  w->resize(700, 760);
  wait([&] { return w->width() == 700 && !w->property("narrowPlaces").toBool(); },
       "700 window");
  wait(
      [&] {
        return sidebar->width() > 0 && sidebar->width() < 479 &&
               sidebar->width() <=
                   handle->property("maximumWidth").toDouble() + 1.0;
      },
      "temporary limit");
  if (sidebar->width() >= 480 ||
      handle->property("preferredBase").toInt() != 480 || storedWidth() != 480)
    fail("preference lost at 700: window=%d panel=%.1f width=%.1f max=%.1f "
         "base=%d stored=%d",
         w->width(), sidebar->parentItem()->width(), sidebar->width(),
         handle->property("maximumWidth").toDouble(),
         handle->property("preferredBase").toInt(), storedWidth());
  fprintf(stderr, "M clamped window=%d width=%.1f base=%d stored=%d\n", w->width(),
          sidebar->width(), handle->property("preferredBase").toInt(), storedWidth());
  stable("temporary limit");
  capture("resize-clamped");

  w->resize(640, 480);
  wait([&] { return w->width() == 640 && w->property("narrowPlaces").toBool(); },
       "narrow mode");
  wait([&] { return !sidebar->isVisible() && !handle->isVisible(); },
       "narrow controls hidden");
  key(Qt::Key_F9);
  wait(
      [&] {
        return drawer && drawer->property("opened").toBool() &&
               drawer->property("visible").toBool();
      },
      "narrow drawer");
  capture("resize-narrow");
  key(Qt::Key_F9);
  wait(
      [&] {
        return !drawer->property("opened").toBool() &&
               !drawer->property("visible").toBool();
      },
      "narrow drawer closed");
  w->resize(1100, 760);
  wait([&] { return w->width() == 1100 && !w->property("narrowPlaces").toBool(); },
       "wide return");
  wait([&] { return std::abs(sidebar->width() - 480) <= 1.0; },
       "preference restored");
  wait([&] { return handle->isVisible(); }, "divider restored");
  stable("wide return");
  capture("resize-returned");
  focusFileView();
  if (view->property("newFolderEditing").toBool())
    fail("inline editor active before split");
  key(Qt::Key_E, Qt::ControlModifier | Qt::AltModifier);
  wait(
      [&] {
        auto *loader = w->findChild<QObject *>("secondaryPanelLoader");
        return w->property("splitOpen").toBool() && panelDivider->isVisible() &&
               loader && loader->property("active").toBool();
      },
      "split open");
  if (selection() != selectionNow || listIdentity() != listIdentityNow ||
      fileDragging() || view->property("newFolderEditing").toBool())
    fail("split open changed the primary selection or places row");
  // At 1100 the split view deliberately moves Places into a drawer.
  wait([&] { return w->property("narrowPlaces").toBool() && !handle->isVisible(); },
       "split drawer at 1100");
  capture("resize-split-drawer");
  w->resize(1760, 760);
  wait([&] {
    return !w->property("narrowPlaces").toBool() && handle->isVisible() &&
           sidebar->isVisible() && std::abs(sidebar->width() - 480) <= 1.0;
  }, "split restores wide Places");
  if (listIdentity() != listIdentityNow || selection() != selectionNow)
    fail("wide split changed selected items");
  // The active-pane selection footer changes panel height; keep its current scroll
  // position as the baseline for divider drags, but retain the same places row.
  listNow = listState();
  const int percent = panelDivider->property("percent").toInt();
  capture("resize-split");
  drag(handle, -80);
  wait([&] { return std::abs(sidebar->width() - 400) <= 1.5; },
       "sidebar drag in split");
  if (panelDivider->property("percent").toInt() != percent)
    fail("sidebar drag moved panel divider");
  stable("sidebar drag in split");
  drag(panelDivider, 60);
  wait([&] { return panelDivider->property("percent").toInt() != percent; },
       "panel divider drag");
  if (std::abs(sidebar->width() - 400) > 1.5)
    fail("panel divider drag moved sidebar");
  stable("panel divider drag");
  drag(handle, 80);
  wait([&] { return std::abs(sidebar->width() - 480) <= 1.0; },
       "sidebar drag restored");
  if (panelDivider->property("percent").toInt() == percent)
    fail("sidebar drag restored panel percent");
  stable("sidebar drag restored");
  capture("resize-split-moved");
  focusFileView();
  key(Qt::Key_E, Qt::ControlModifier | Qt::AltModifier);
  wait([&] { return !w->property("splitOpen").toBool(); }, "split closed");
  wait([&] { return storedWidth() == 480; }, "final persisted width");
  if (selection() != selectionNow || listIdentity() != listIdentityNow ||
      fileDragging() || view->property("newFolderEditing").toBool())
    fail("split close changed the primary selection or places row");
  fprintf(stderr,
          "PASS places-width resize initial=%.1f final=%.1f stored=%d\n",
          initialWidth, sidebar->width(), storedWidth());
  qApp->quit();
}

static void setup() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      if (!w || !w->isVisible())
        continue;
      auto *view = w->findChild<QQuickItem *>("folderView");
      if (view && view->hasActiveFocus() && qmlEngine(view)) {
        timer->stop();
        probe(w, qmlEngine(view));
        return;
      }
    }
  });
  timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(setup)
