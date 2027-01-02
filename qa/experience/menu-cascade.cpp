#include <QCoreApplication>
#include <QGuiApplication>
#include <QQuickItem>
#include <QQuickWindow>
#include <QQmlContext>
#include <QQmlEngine>
#include <QSignalSpy>
#include <QTest>
#include <QTimer>
#include <cmath>
#include <cstdarg>
#include <cstdio>
#include <cstdlib>

static void fail(const char *format, ...) {
  std::fputs("FAIL menu-cascade ", stderr);
  va_list args;
  va_start(args, format);
  std::vfprintf(stderr, format, args);
  va_end(args);
  std::fputc('\n', stderr);
  std::fflush(stderr);
  std::_Exit(91);
}

static QQuickItem *findItem(QQuickItem *root, const QString &name,
                            const QString &text) {
  if (!root)
    return nullptr;
  if ((!name.isEmpty() && root->objectName() == name) ||
      (!text.isEmpty() && root->property("text").toString() == text))
    return root;
  for (auto *child : root->childItems())
    if (auto *found = findItem(child, name, text))
      return found;
  return nullptr;
}

static QQuickItem *menuContent(QObject *menu) {
  if (!menu)
    return nullptr;
  auto *list = menu->property("contentItem").value<QQuickItem *>();
  if (!list)
    return nullptr;
  return list->property("contentItem").value<QQuickItem *>();
}

static QRectF commandArea(QObject *menu) {
  if (!menu || !menu->property("opened").toBool() ||
      !menu->property("enabled").toBool() ||
      menu->property("opacity").toReal() < 0.5)
    return {};
  auto *list = menu->property("contentItem").value<QQuickItem *>();
  if (!list || !list->isVisible())
    return {};
  auto *content = menuContent(menu);
  if (!content)
    return {};
  QRectF area;
  for (auto *child : content->childItems()) {
    if (!child->isVisible() || child->opacity() < 0.5 ||
        child->width() <= 0 || child->height() <= 0)
      continue;
    const QRectF r = child->mapRectToScene(child->boundingRect());
    area = area.isNull() ? r : area.united(r);
  }
  return area;
}

static QRectF plate(QObject *menu) {
  if (!menu)
    return {};
  auto *background = menu->property("background").value<QQuickItem *>();
  return background ? background->mapRectToScene(background->boundingRect())
                    : QRectF();
}

static void exercise(QQmlEngine *engine, QQuickWindow *w, QQuickItem *view) {
  const QString locale = qEnvironmentVariable("TEST_LOCALE");
  const int expectPage = qEnvironmentVariableIntValue("TEST_EXPECT_PAGE");
  const int expectScale = qEnvironmentVariableIntValue("TEST_UI_SCALE");
  if (expectScale > 0) {
    auto *preferences = engine && engine->rootContext()
            ? engine->rootContext()->contextProperty("hicsPreferences")
                  .value<QObject *>()
            : nullptr;
    if (!preferences || preferences->property("uiScale").toInt() != expectScale)
      fail("UI scale not applied: expected=%d actual=%s", expectScale,
           preferences ? qPrintable(preferences->property("uiScale").toString())
                       : "missing preferences");
  }
  const bool diagonal = qEnvironmentVariableIntValue("TEST_DIAGONAL") != 0;
  const int width = qEnvironmentVariableIntValue("TEST_WIDTH");
  const int height = qEnvironmentVariableIntValue("TEST_HEIGHT");
  auto wait = [&](auto fn, const char *label) {
    if (!QTest::qWaitFor(fn, 10000)) {
      w->grabWindow().save("/work/failure.png");
      auto *focus = w->activeFocusItem();
      fail("%s at %s focus=%s class=%s text=%s", label, qPrintable(locale),
           focus ? qPrintable(focus->objectName()) : "-",
           focus ? focus->metaObject()->className() : "-",
           focus ? qPrintable(focus->property("text").toString()) : "-");
    }
  };
  auto capture = [&](const QString &name) {
    QSignalSpy swapped(w, &QQuickWindow::frameSwapped);
    w->update();
    wait([&] { return !swapped.isEmpty(); }, "frame");
    if (!w->grabWindow().save("/work/" + name + ".png"))
      fail("missing frame %s", qPrintable(name));
  };
  auto key = [&](Qt::Key code, Qt::KeyboardModifiers mods = Qt::NoModifier) {
    QTest::keyClick(w, code, mods);
    QCoreApplication::processEvents();
  };
  auto parentMenu = [&]() -> QObject * {
    return w->findChild<QObject *>("backgroundContextMenu");
  };
  auto childMenu = [&]() -> QObject * {
    return w->findChild<QObject *>("backgroundPasteAsMenu");
  };
  auto focusText = [&] {
    auto *focus = w->activeFocusItem();
    return focus ? focus->objectName() : QString();
  };
  auto openSubmenu = [&](QObject *parent) {
    auto *parentList = parent->property("contentItem").value<QQuickItem *>();
    auto *item = findItem(parentList, "backgroundPasteAsAction", "");
    if (!item)
      fail("missing Paste as item");
    key(Qt::Key_Home);
    for (int step = 0;
         step < 20 && focusText() != "backgroundPasteAsAction"; ++step)
      key(Qt::Key_Down);
    wait([&] { return focusText() == "backgroundPasteAsAction"; },
         "Paste as focus");
    key(Qt::Key_Right);
    wait(
        [&] {
          auto *child = childMenu();
          return child && child->property("opened").toBool();
        },
        "submenu open");
    auto *child = childMenu();
    wait([&] { return child->property("scale").toReal() >= 0.999; },
         "submenu settled");
    wait(
        [&] {
          auto *content = child->property("contentItem").value<QQuickItem *>();
          auto *focus = w->activeFocusItem();
          return content && focus && (focus == content ||
                                      content->isAncestorOf(focus));
        },
        "submenu focus");
  };
  auto openSubmenuByMouse = [&](QObject *parent) {
    auto *parentList = parent->property("contentItem").value<QQuickItem *>();
    auto *item = findItem(parentList, "backgroundPasteAsAction", "");
    if (!item)
      fail("mouse-open missing Paste as item");
    const QPointF center =
        item->mapToScene(item->boundingRect().center());
    QTest::mouseMove(w, center.toPoint());
    wait(
        [&] {
          auto *child = childMenu();
          return child && child->property("opened").toBool();
        },
        "hover submenu open");
    auto *child = childMenu();
    wait([&] { return child->property("scale").toReal() >= 0.999; },
         "hover submenu settled");
    wait(
        [&] {
          auto *menu = parentMenu();
          return menu && menu->property("opened").toBool();
        },
        "hover parent open");
  };
  auto closeChild = [&](const char *how) {
    wait(
        [&] {
          auto *child = childMenu();
          auto *parent = parentMenu();
          return (!child || (!child->property("opened").toBool() &&
                             !child->property("visible").toBool())) &&
                 parent && parent->property("opened").toBool();
        },
        how);
    wait(
        [&] {
          auto *parent = parentMenu();
          return parent && parent->property("opacity").toReal() > 0.9 &&
                 parent->property("enabled").toBool();
        },
        "parent restored");
    wait([&] { return focusText() == "backgroundPasteAsAction"; },
         "parent item focus");
  };
  auto closeParent = [&] {
    auto *parent = parentMenu();
    if (!parent || !parent->property("opened").toBool())
      return;
    key(Qt::Key_Escape);
    wait(
        [&] {
          auto *p = parentMenu();
          return !p || (!p->property("opened").toBool() &&
                        !p->property("visible").toBool());
        },
        "parent closed");
  };

  if (width > 0 && height > 0) {
    w->resize(width, height);
    wait([&] { return w->width() == width && w->height() == height; },
         "window size");
    QCoreApplication::processEvents();
  }
  const QRectF vr = view->mapRectToScene(view->boundingRect());
  const QList<QPointF> points = {
      QPointF(vr.left() + 24, vr.top() + 80),
      QPointF(vr.right() - 24, vr.top() + 80),
      QPointF(vr.left() + 24, vr.bottom() - 24),
      QPointF(vr.right() - 24, vr.bottom() - 24),
      QPointF(vr.center())};
  const char *names[] = {"tl", "tr", "bl", "br", "center"};
  for (int i = 0; i < points.size(); ++i) {
    closeParent();
    QTest::mouseClick(w, Qt::RightButton, Qt::NoModifier,
                      points.at(i).toPoint());
    wait(
        [&] {
          auto *parent = parentMenu();
          return parent && parent->property("opened").toBool();
        },
        "background menu");
    auto *parent = parentMenu();
    wait([&] { return parent->property("scale").toReal() >= 0.999; },
         "parent settled");
    openSubmenuByMouse(parent);
    auto *child = childMenu();
    const bool page = child->property("pageMode").toBool();
    if (expectPage == 1 && !page)
      fail("%s expected page, got cascade", names[i]);
    if (expectPage == 0 && page)
      fail("%s expected cascade, got page", names[i]);
    const QRectF modePlate = plate(parent);
    const qreal childWidth = child->property("width").toReal();
    const qreal overlap = parent->property("overlap").toReal();
    const qreal leftRoom = modePlate.left();
    const qreal rightRoom = w->width() - modePlate.right();
    const bool geometryPage = !(leftRoom >= childWidth - overlap
                                || rightRoom >= childWidth - overlap);
    if (geometryPage != page)
      fail("%s geometry=%s left=%.1f right=%.1f child=%.1f overlap=%.1f page=%d",
           names[i], geometryPage ? "page" : "cascade", leftRoom, rightRoom,
           childWidth, overlap, page ? 1 : 0);
    const QRectF parentArea = commandArea(parent);
    const QRectF childArea = commandArea(child);
    if (parentArea.intersects(childArea))
      fail("%s command areas overlap", names[i]);
    if (childArea.width() <= 0 || childArea.height() <= 0)
      fail("%s child command area empty", names[i]);
    if (page) {
      if (!parentArea.isEmpty())
        fail("%s page parent commands visible", names[i]);
    } else if (parentArea.width() <= 0 || parentArea.height() <= 0
               || !parent->property("visible").toBool()
               || parent->property("opacity").toReal() < 0.5) {
      fail("%s cascade parent not visible with commands", names[i]);
    }
    if (!parent->property("opened").toBool())
      fail("%s parent closed", names[i]);
    const QRectF windowRect(0, 0, w->width(), w->height());
    const QRectF childPlate = plate(child);
    if (!windowRect.contains(childPlate))
      fail("%s submenu outside window", names[i]);
    if (page) {
      wait(
          [&] {
            return findItem(menuContent(child), "menuPageBack", "") != nullptr;
          },
          "Back item");
      auto *back = findItem(menuContent(child), "menuPageBack", "");
      const QString expectedBack = qEnvironmentVariable("TEST_EXPECT_BACK");
      const QString wantedBack = !expectedBack.isEmpty() ? expectedBack
          : locale.startsWith("ru", Qt::CaseInsensitive) ? QStringLiteral("Назад")
                                                        : QStringLiteral("Back");
      if (!back || !back->isVisible() || !back->isEnabled() ||
          back->property("text").toString() != wantedBack)
        fail("%s missing localized Back", names[i]);
      const QRectF parentPlate = plate(parent);
      const QPointF delta = childPlate.center() - parentPlate.center();
      if (std::abs(delta.x()) > 2.0 || std::abs(delta.y()) > 2.0)
        fail("%s page not centered", names[i]);
      auto *parentContent = parent->property("contentItem").value<QQuickItem *>();
      if (parent->property("opacity").toReal() > 0.01
          || (parentContent && parentContent->isVisible()))
        fail("%s parent not hidden in page", names[i]);
      int backIndex = -1;
      for (int index = 0; index < child->property("count").toInt(); ++index) {
        QQuickItem *entry = nullptr;
        if (QMetaObject::invokeMethod(child, "itemAt",
                                      Q_RETURN_ARG(QQuickItem *, entry),
                                      Q_ARG(int, index)) && entry == back)
          backIndex = index;
      }
      fprintf(stderr,
              "P %s page back=%s index=%d focusable=%d center-delta=%.1f,%.1f\n",
              names[i], qPrintable(wantedBack), backIndex,
              back->property("activeFocusOnTab").toBool(), delta.x(), delta.y());
    } else {
      fprintf(stderr, "P %s cascade parentArea=%.0fx%.0f childArea=%.0fx%.0f\n",
              names[i], parentArea.width(), parentArea.height(),
              childArea.width(), childArea.height());
    }
    capture(QString("%1-%2").arg(page ? "page" : "cascade").arg(names[i]));

    key(Qt::Key_Escape);
    closeChild("escape one level");
    closeParent();
  }

  // Back and Left are exercised on fresh parent menus, so each check starts
  // from a clean menu state and never depends on a previous submenu exit.
  auto openParentAt = [&](const QPointF &point) {
    closeParent();
    QTest::mouseClick(w, Qt::RightButton, Qt::NoModifier, point.toPoint());
    wait(
        [&] {
          auto *menu = parentMenu();
          return menu && menu->property("opened").toBool();
        },
        "fresh background menu");
    auto *menu = parentMenu();
    wait([&] { return menu->property("scale").toReal() >= 0.999; },
         "fresh parent settled");
    return menu;
  };
  auto hoverParentItem = [&](QObject *parent) {
    auto *list = parent->property("contentItem").value<QQuickItem *>();
    auto *source = findItem(list, "backgroundPasteAsAction", "");
    auto *other = findItem(list, "backgroundCreateFolderAction", "");
    if (!source)
      fail("hover restoration missing source item");
    if (!other)
      other = findItem(list, "", "Create folder");
    if (!other)
      fail("hover restoration missing target item");
    const QPointF from =
        source->mapToScene(source->boundingRect().center());
    const QPointF to =
        other->mapToScene(other->boundingRect().center());
    for (int step = 1; step <= 8; ++step) {
      QTest::mouseMove(w, (from + (to - from) * (step / 8.0)).toPoint());
      QTest::qWait(20);
    }
    wait([&] { return other->property("hovered").toBool(); },
         "hover restored after return");
  };
  if (expectPage == 1) {
    auto *menu = openParentAt(points.at(4));
    openSubmenu(menu);
    auto *page = childMenu();
    if (!page->property("pageMode").toBool())
      fail("fresh page mode missing");
    wait(
        [&] {
          return findItem(menuContent(page), "menuPageBack", "") != nullptr;
        },
        "fresh Back item");
    for (int step = 0; step < 12 && focusText() != "menuPageBack"; ++step)
      key(page->property("currentIndex").toInt() > 1 ? Qt::Key_Up : Qt::Key_Down);
    wait([&] { return focusText() == "menuPageBack"; }, "fresh Back focus");
    key(Qt::Key_Return);
    closeChild("Back activation");
    capture("page-center-back");
    hoverParentItem(menu);
    closeParent();

    menu = openParentAt(points.at(2));
    openSubmenu(menu);
    auto *clickPage = childMenu();
    if (!clickPage->property("pageMode").toBool())
      fail("fresh click page mode missing");
    wait(
        [&] {
          return findItem(menuContent(clickPage), "menuPageBack", "") != nullptr;
        },
        "fresh Back click item");
    auto *backItem = findItem(menuContent(clickPage), "menuPageBack", "");
    const QPointF backCenter =
        backItem->mapToScene(backItem->boundingRect().center());
    QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier,
                      backCenter.toPoint());
    closeChild("Back click");
    closeParent();

    menu = openParentAt(points.at(3));
    openSubmenu(menu);
    key(Qt::Key_Left);
    closeChild("page Left");
    hoverParentItem(menu);
    closeParent();
  } else {
    auto *menu = openParentAt(points.at(4));
    openSubmenu(menu);
    key(Qt::Key_Left);
    closeChild("cascade Left");
    hoverParentItem(menu);
    closeParent();
  }

  if (diagonal) {
    closeParent();
    const QPointF point(vr.right() - 24, vr.top() + 80);
    QTest::mouseClick(w, Qt::RightButton, Qt::NoModifier, point.toPoint());
    wait(
        [&] {
          auto *parent = parentMenu();
          return parent && parent->property("opened").toBool();
        },
        "diagonal parent");
    auto *parent = parentMenu();
    wait([&] { return parent->property("scale").toReal() >= 0.999; },
         "diagonal parent settled");
    auto *parentList = parent->property("contentItem").value<QQuickItem *>();
    auto *source = findItem(parentList, "backgroundPasteAsAction", "");
    if (!source)
      fail("diagonal missing Paste as");
    const QPointF from =
        source->mapToScene(source->boundingRect().center());
    QTest::mouseMove(w, from.toPoint());
    wait(
        [&] {
          auto *child = childMenu();
          return child && child->property("opened").toBool();
        },
        "hover submenu");
    auto *child = childMenu();
    auto *childList = child->property("contentItem").value<QQuickItem *>();
    auto *target = findItem(childList, "", "Link");
    if (!target && child->property("count").toInt() > 2) {
      QQuickItem *third = nullptr;
      if (QMetaObject::invokeMethod(child, "itemAt",
                                    Q_RETURN_ARG(QQuickItem *, third),
                                    Q_ARG(int, 2)))
        target = third;
    }
    if (!target)
      fail("diagonal missing child item");
    const QPointF to =
        target->mapToScene(target->boundingRect().center());
    for (int step = 1; step <= 12; ++step) {
      QTest::mouseMove(w, (from + (to - from) * (step / 12.0)).toPoint());
      QTest::qWait(20);
      if (!child->property("opened").toBool())
        fail("diagonal closed at step %d", step);
    }
    auto *other = findItem(parentList, "backgroundCreateFolderAction", "");
    if (!other)
      other = findItem(parentList, "", "Create folder");
    if (!other)
      fail("diagonal missing other parent item");
    const QPointF away =
        other->mapToScene(other->boundingRect().center());
    for (int step = 1; step <= 8; ++step) {
      QTest::mouseMove(w, (to + (away - to) * (step / 8.0)).toPoint());
      QTest::qWait(20);
    }
    wait([&] { return !child->property("opened").toBool(); },
         "hover switch outside corridor");
    closeParent();
    fprintf(stderr, "P diagonal corridor and hover switch\n");
  }
  fprintf(stderr, "PASS menu-cascade locale=%s page=%d\n", qPrintable(locale),
          expectPage);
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
      if (view && view->hasActiveFocus()) {
        timer->stop();
        exercise(qmlEngine(w), w, view);
        return;
      }
    }
  });
  timer->start(50);
}
Q_COREAPP_STARTUP_FUNCTION(setup)
