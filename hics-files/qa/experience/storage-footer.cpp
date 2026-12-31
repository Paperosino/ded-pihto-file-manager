#include <QAbstractItemModel>
#include <QAccessible>
#include <QGuiApplication>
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
  std::fputs("FAIL footer ", stderr);
  va_list args;
  va_start(args, format);
  std::vfprintf(stderr, format, args);
  va_end(args);
  std::fputc('\n', stderr);
  std::fflush(stderr);
  std::_Exit(91);
}

static void probe(QQuickWindow *w, QQmlEngine *) {
  auto *view = w->findChild<QQuickItem *>("folderView");
  auto *places = w->findChild<QObject *>("placesModel");
  if (!view || !places)
    fail("missing window content");
  const int expected = qEnvironmentVariableIntValue("TEST_BOOKMARKS");
  const QString locale = qEnvironmentVariable("TEST_LOCALE");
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
    settle(qPrintable("frame " + name));
    if (!w->grabWindow().save("/work/" + name + ".png"))
      fail("missing frame %s", qPrintable(name));
  };
  auto key = [&](Qt::Key code, Qt::KeyboardModifiers mods = Qt::NoModifier) {
    QTest::keyClick(w, code, mods);
    QCoreApplication::processEvents();
  };
  auto clicked = [&](QQuickItem *item) {
    const auto point =
        item->mapToScene(item->boundingRect().center()).toPoint();
    if (!item->isVisible() || !item->isEnabled() || item->width() <= 0 ||
        item->height() <= 0 || !w->contentItem()->contains(point))
      fail("unreachable pointer target");
    QTest::mouseClick(w, Qt::LeftButton, {}, point);
  };
  auto sidebar = [&](bool narrow) -> QQuickItem * {
    auto *bar =
        w->findChild<QQuickItem *>(narrow ? "narrowPlacesSidebar"
                                          : "widePlacesSidebar");
    if (!bar || !bar->isVisible())
      fail("missing %s sidebar", narrow ? "narrow" : "wide");
    return bar;
  };
  auto child = [&](QQuickItem *bar, const char *name) {
    auto *item = bar->findChild<QQuickItem *>(name);
    if (!item)
      fail("missing %s", name);
    return item;
  };
  auto listFor = [&](QQuickItem *bar) { return child(bar, "placesList"); };
  auto buttonFor = [&](QQuickItem *bar) {
    return child(bar, "storageButton");
  };
  auto modelFor = [&](QQuickItem *list) {
    auto *model = qobject_cast<QAbstractItemModel *>(
        list->property("model").value<QObject *>());
    if (!model)
      fail("missing places model");
    return model;
  };
  auto bookmarks = [&](QAbstractItemModel *model, int role) {
    int count = 0;
    for (int row = 0; row < model->rowCount(); ++row)
      if (!model->index(row, 0).data(role).toString().isEmpty())
        ++count;
    return count;
  };
  auto focusList = [&](bool narrow, QQuickItem *list) {
    if (narrow) {
      key(Qt::Key_F9);
      wait(
          [&] {
            auto *drawer = w->findChild<QObject *>("placesDrawer");
            return drawer && drawer->property("visible").toBool() &&
                   list->isVisible() && list->hasActiveFocus();
          },
          "F9 places drawer");
    } else {
      key(Qt::Key_F6);
      wait([&] { return list->isVisible() && list->hasActiveFocus(); },
           "F6 places list");
    }
  };
  auto checkFooter = [&](const char *phase, QQuickItem *bar,
                         bool requireBookmarks) {
    auto *list = listFor(bar);
    auto *button = buttonFor(bar);
    auto *divider = bar->findChild<QQuickItem *>("storageFooterDivider");
    if (!divider || !divider->isVisible() || divider->height() <= 0)
      fail("%s footer divider", phase);
    if (!list->isVisible() || list->height() <= 0 || list->width() <= 0)
      fail("%s list hidden", phase);
    if (!button->isVisible() || !button->isEnabled() || button->height() <= 0 ||
        button->width() <= 0)
      fail("%s button unavailable", phase);
    if (list->isAncestorOf(button))
      fail("%s button inside scrollable list", phase);
    const QRectF listRect = list->mapRectToItem(bar, list->boundingRect());
    const QRectF dividerRect =
        divider->mapRectToItem(bar, divider->boundingRect());
    const QRectF buttonRect = button->mapRectToItem(bar, button->boundingRect());
    if (dividerRect.top() + 0.5 < listRect.bottom())
      fail("%s divider overlaps list", phase);
    if (buttonRect.top() + 0.5 < dividerRect.bottom())
      fail("%s button overlaps divider", phase);
    if (buttonRect.top() + 0.5 < listRect.bottom())
      fail("%s button overlaps list", phase);
    const QRectF scene = button->mapRectToScene(button->boundingRect());
    if (scene.left() < -0.5 || scene.top() < -0.5 ||
        scene.right() > w->width() + 0.5 ||
        scene.bottom() > w->height() + 0.5)
      fail("%s button outside window", phase);
    const QRectF barScene = bar->mapRectToScene(bar->boundingRect());
    if (scene.top() < barScene.top() - 0.5 ||
        scene.bottom() > barScene.bottom() + 0.5)
      fail("%s button outside sidebar", phase);
    auto *model = modelFor(list);
    const int idRole = model->roleNames().key("id", -1);
    const int bookmarkRole = model->roleNames().key("bookmarkId", -1);
    if (idRole < 0 || bookmarkRole < 0)
      fail("%s missing row roles", phase);
    if (bookmarks(model, bookmarkRole) != expected)
      fail("%s bookmark count", phase);
    auto *accessible = QAccessible::queryAccessibleInterface(button);
    if (!accessible ||
        accessible->text(QAccessible::Name) !=
            button->property("text").toString() ||
        accessible->role() != QAccessible::Button)
      fail("%s accessible button", phase);
    const QString text = button->property("text").toString();
    const QString wanted =
        locale.startsWith("ru", Qt::CaseInsensitive) ? QStringLiteral("Сеть и диски")
                                                     : QStringLiteral("Network and drives");
    if (text != wanted)
      fail("%s localized button text %s", phase, qPrintable(text));
    fprintf(stderr, "M %s locale=%s rows=%d list=%.1f button=%.1f\n", phase,
            qPrintable(locale), model->rowCount(), list->height(),
            button->height());
    const double before = button->mapToScene(QPointF()).y();
    key(Qt::Key_End);
    const int last = model->rowCount() - 1;
    wait(
        [&] {
          return list->property("currentIndex").toInt() == last &&
                 list->property("currentItem").value<QQuickItem *>() != nullptr;
        },
        "End last row");
    auto *lastItem = list->property("currentItem").value<QQuickItem *>();
    wait(
        [&] {
          const QRectF item =
              lastItem->mapRectToItem(list, lastItem->boundingRect());
          return item.top() >= -0.5 && item.bottom() <= list->height() + 0.5;
        },
        "last row visible");
    if (requireBookmarks) {
      int bookmarkRow = -1;
      for (int row = 0; row < model->rowCount(); ++row)
        if (!model->index(row, 0).data(bookmarkRole).toString().isEmpty())
          bookmarkRow = row;
      if (bookmarkRow < 0)
        fail("%s no bookmark row", phase);
      const QString id = model->index(bookmarkRow, 0).data(idRole).toString();
      auto *content = list->property("contentItem").value<QQuickItem *>();
      QQuickItem *item = nullptr;
      if (content)
        for (auto *child : content->childItems()) {
          if (child->objectName() == "place-" + id) {
            item = child;
            break;
          }
          item = child->findChild<QQuickItem *>("place-" + id);
          if (item)
            break;
        }
      if (!item || !item->isVisible())
        fail("%s last bookmark not rendered", phase);
      const QRectF bookmarkRect =
          item->mapRectToItem(list, item->boundingRect());
      if (bookmarkRect.top() < -0.5 ||
          bookmarkRect.bottom() > list->height() + 0.5)
        fail("%s last bookmark overlapped", phase);
    }
    if (std::abs(button->mapToScene(QPointF()).y() - before) > 0.51)
      fail("%s footer moved with list", phase);
    capture(QString(phase) + "-end");
    key(Qt::Key_Tab);
    wait([&] { return button->hasActiveFocus(); }, "Tab to footer button");
    capture(QString(phase) + "-focus");
    key(Qt::Key_Backtab, Qt::ShiftModifier);
    wait([&] { return list->hasActiveFocus(); }, "Shift+Tab back to list");
    key(Qt::Key_Backtab, Qt::ShiftModifier);
    wait(
        [&] {
          auto *field = bar->findChild<QQuickItem *>("placesSearch");
          return field && field->hasActiveFocus();
        },
        "Shift+Tab to places search");
    key(Qt::Key_Tab);
    wait([&] { return list->hasActiveFocus(); }, "Tab from search to list");
    key(Qt::Key_Tab);
    wait([&] { return button->hasActiveFocus(); }, "Tab to footer again");
  };
  auto openDialog = [&](const char *phase, bool pointer) {
    if (pointer)
      clicked(buttonFor(sidebar(w->property("narrowPlaces").toBool())));
    else
      key(Qt::Key_Space);
    wait(
        [&] {
          auto *dialog = w->findChild<QObject *>("storageDialog");
          return dialog && dialog->property("opened").toBool() &&
                 dialog->property("visible").toBool();
        },
        "storage dialog");
    capture(QString("%1-dialog").arg(phase));
    key(Qt::Key_Escape);
    wait(
        [&] {
          auto *dialog = w->findChild<QObject *>("storageDialog");
          return !dialog || !dialog->property("opened").toBool();
        },
        "dialog closed");
    wait([&] { return view->hasActiveFocus(); }, "focus after dialog");
  };

  w->resize(1100, 760);
  wait([&] { return !w->property("narrowPlaces").toBool(); }, "wide startup");
  wait(
      [&] {
        return places->property("ready").toBool() &&
               !places->property("busy").toBool();
      },
      "places ready");
  auto *block = sidebar(false);
  auto *wideList = listFor(block);
  auto *wideModel = modelFor(wideList);
  const int wideBookmarkRole = wideModel->roleNames().key("bookmarkId", -1);
  if (wideBookmarkRole < 0)
    fail("missing bookmark role");
  wait([&] { return bookmarks(wideModel, wideBookmarkRole) == expected; },
       "bookmark fixture");
  capture(QString("wide-%1-start").arg(expected));
  focusList(false, wideList);
  checkFooter("wide", block, expected > 0);
  openDialog("wide", true);

  w->resize(1024, 600);
  wait([&] { return !w->property("narrowPlaces").toBool(); }, "low wide");
  auto *lowBlock = sidebar(false);
  auto *lowList = listFor(lowBlock);
  wait([&] { return view->hasActiveFocus(); }, "low view focus");
  focusList(false, lowList);
  checkFooter("low", lowBlock, expected > 0);
  openDialog("low", false);

  w->resize(640, 480);
  wait([&] { return w->property("narrowPlaces").toBool(); }, "narrow");
  wait([&] { return view->hasActiveFocus(); }, "narrow view focus");
  key(Qt::Key_F9);
  wait(
      [&] {
        auto *drawer = w->findChild<QObject *>("placesDrawer");
        auto *raw = w->findChild<QQuickItem *>("narrowPlacesSidebar");
        return drawer && drawer->property("visible").toBool() && raw &&
               raw->isVisible();
      },
      "narrow drawer");
  auto *narrowBlock = sidebar(true);
  auto *narrowList = listFor(narrowBlock);
  wait([&] { return narrowList->hasActiveFocus(); }, "narrow list focus");
  wait(
      [&] {
        auto *model = modelFor(narrowList);
        return bookmarks(model, model->roleNames().key("bookmarkId", -1)) ==
               expected;
      },
      "narrow fixture");
  capture(QString("narrow-%1-%2").arg(expected).arg(locale));
  checkFooter("narrow", narrowBlock, expected > 0);
  openDialog("narrow", false);
  fprintf(stderr, "PASS footer bookmarks=%d locale=%s\n", expected,
          qPrintable(locale));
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
