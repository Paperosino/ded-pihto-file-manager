// Exercise the packaged tab bar. Start and finish with two Home tabs.
auto key = [&](Qt::Key k, Qt::KeyboardModifiers m = Qt::ControlModifier) {
  QTest::keyClick(w, k, m);
};
auto click = [&](QQuickItem *control, Qt::MouseButton button = Qt::LeftButton) {
  if (!control || !control->isVisible())
    std::exit(1);
  QTest::mouseClick(
      w, button, Qt::NoModifier,
      control->mapToScene(control->boundingRect().center()).toPoint());
};
auto closeButton = [&](int i) {
  auto *tab = tabAt(i);
  return tab ? tab->findChild<QQuickItem *>("closeLocationTab" +
                                            QString::number(i))
             : nullptr;
};
auto count = [&] {
  return w->property("tabLocations")
      .value<QJSValue>()
      .property("length")
      .toInt();
};
go("Ёж");
check(1, "/work/home/Ёж", "Ёж");
key(Qt::Key_T);
check(2, "/work/home/Ёж", "Ёж");
go("50%");
check(2, "/work/home/50%", "50%");
key(Qt::Key_2, Qt::AltModifier);
check(1, "/work/home/Ёж", "Ёж");
for (int i = 0; i < 3; i++) {
  auto *button = closeButton(i);
  auto *acc = button ? QAccessible::queryAccessibleInterface(button) : nullptr;
  if (!button || !button->isVisible() || !button->isEnabled() || !acc ||
      acc->role() != QAccessible::Button ||
      !acc->text(QAccessible::Name).contains("Close") ||
      !acc->text(QAccessible::Name)
           .contains(tabAt(i)->property("text").toString())) {
    fprintf(stderr, "FAIL accessible close %d\n", i);
    std::exit(1);
  }
}
if (!w->grabWindow().save("/work/three.png"))
  std::exit(1);
auto center = [](QQuickItem *item) {
  return item->mapToScene(item->boundingRect().center()).toPoint();
};
const auto start = center(closeButton(0));
const auto end = center(tabAt(2));
QTest::mousePress(w, Qt::LeftButton, Qt::NoModifier, start);
QTest::mouseMove(w, (start + end) / 2);
QTest::mouseMove(w, end);
QTest::mouseRelease(w, Qt::LeftButton, Qt::NoModifier, end);
QCoreApplication::processEvents();
check(1, "/work/home/Ёж", "Ёж");
if (count() != 3 || clean(tabAt(0)->property("text").toString()) != "Home")
  std::exit(1);
for (int from : {0, 2}) {
  wait(
      [&] {
        return center(tabAt(2)) == end &&
               center(tabAt(0)).x() < center(tabAt(1)).x();
      },
      "tab geometry");
  fprintf(stderr, "drag %d x=%d to %d\n", from, center(tabAt(from)).x(),
          center(tabAt(2 - from)).x());
  auto a = center(tabAt(from)), b = center(tabAt(2 - from));
  QTest::mousePress(w, Qt::LeftButton, Qt::NoModifier, a);
  QTest::mouseMove(w, (a + b) / 2);
  QTest::mouseMove(w, b);
  QTest::mouseRelease(w, Qt::LeftButton, Qt::NoModifier, b);
  wait(
      [&] {
        return clean(tabAt(2 - from)->property("text").toString()) == "Home";
      },
      "title drag");
}
check(1, "/work/home/Ёж", "Ёж");
click(closeButton(0));
check(0, "/work/home/Ёж", "Ёж");
if (count() != 2)
  std::exit(1);
click(closeButton(0));
wait(
    [&] {
      return count() == 1 &&
             view->property("activeLocation") == "/work/home/50%" &&
             !model->property("busy").toBool();
    },
    "close active");
wait([&] { return w->property("canReceiveTab").toBool(); },
     "restore available");
fprintf(stderr, "closed A and B\n");
key(Qt::Key_T, Qt::ControlModifier | Qt::ShiftModifier);
check(0, "/work/home/Ёж", "Ёж");
click(tabAt(1), Qt::MiddleButton);
wait(
    [&] {
      return count() == 1 &&
             view->property("activeLocation") == "/work/home/Ёж";
    },
    "middle");
go("");
wait(
    [&] {
      return view->property("activeLocation") == "/work/home" &&
             w->property("canReceiveTab").toBool();
    },
    "home");
key(Qt::Key_T);
check(1, "/work/home", "Home");
go("slow");
auto *reason = w->findChild<QQuickItem *>("locationTabBlockReason");
wait(
    [&] {
      return QFile::exists("/work/blocked") && reason && reason->isVisible() &&
             !reason->property("text").toString().isEmpty() &&
             model->property("busy").toBool();
    },
    "held listing");
auto *duplicate = w->findChild<QObject *>("duplicateLocationTab");
if (!duplicate || duplicate->property("enabled").toBool() ||
    tabAt(0)->isEnabled() || closeButton(1)->isEnabled()) {
  fprintf(stderr, "FAIL busy enabled\n");
  std::exit(1);
}
click(tabAt(0));
click(closeButton(1));
click(tabAt(1), Qt::MiddleButton);
key(Qt::Key_W);
key(Qt::Key_Tab);
key(Qt::Key_D, Qt::ControlModifier | Qt::ShiftModifier);
eval("window.arrangeTabs('move',1,0)");
if (count() != 2 || w->property("activeTab").toInt() != 1 ||
    !tabAt(1)->property("checked").toBool())
  std::exit(1);
QFile gate("/work/release");
if (!gate.open(QIODevice::WriteOnly | QIODevice::NewOnly))
  std::exit(1);
gate.close();
wait(
    [&] {
      return QFile::exists("/work/released") && !reason->isVisible() &&
             count() == 2 &&
             view->property("activeLocation") == "/work/home/slow" &&
             model->rowCount() == 1 && tabAt(1)->property("checked").toBool() &&
             closeButton(1)->isEnabled();
    },
    "release");
auto *up = w->findChild<QQuickItem *>("upButton");
wait(
    [&] {
      return up && up->isEnabled() &&
             clean(up->property("toolTipText").toString())
                 .endsWith(": /work/home") &&
             view->property("parentTarget").toString() == "file:///work/home";
    },
    "parent of slow directory");
key(Qt::Key_Up, Qt::AltModifier);
wait(
    [&] {
      return view->property("activeLocation") == "/work/home" &&
             w->property("canReceiveTab").toBool();
    },
    "leave slow directory");
key(Qt::Key_Left, Qt::AltModifier);
wait(
    [&] {
      return view->property("activeLocation") == "/work/home/slow" &&
             model->rowCount() == 1 && w->property("canReceiveTab").toBool();
    },
    "return to slow directory");
fprintf(stderr, "PASS parent of slow directory and return\n");
click(tabAt(1), Qt::RightButton);
auto *menu = w->findChild<QObject *>("locationTabMenu");
wait([&] { return menu && menu->property("opened").toBool(); }, "tab menu");
auto chooseTabAction = [&](const QString &title) {
  QQuickItem *found = nullptr;
  for (int i = 0; i < menu->property("count").toInt(); ++i) {
    QQmlExpression entry(qmlContext(menu), menu, QString("itemAt(%1)").arg(i));
    auto *item = qvariant_cast<QQuickItem *>(entry.evaluate());
    if (item && item->property("text").toString() == title) {
      if (found)
        std::exit(1);
      found = item;
    }
  }
  if (!found || !found->isEnabled()) {
    fprintf(stderr, "FAIL menu item %s\n", qPrintable(title));
    std::exit(1);
  }
  click(found);
  wait([&] { return !menu->property("visible").toBool(); }, "dismiss tab menu");
};
chooseTabAction("Close");
wait(
    [&] {
      return count() == 1 && view->property("activeLocation") == "/work/home" &&
             w->property("canReceiveTab").toBool() &&
             !menu->property("visible").toBool();
    },
    "menu close");
key(Qt::Key_T);
check(1, "/work/home", "Home");
fprintf(stderr, "PASS close active inactive middle restore and held listing\n");
