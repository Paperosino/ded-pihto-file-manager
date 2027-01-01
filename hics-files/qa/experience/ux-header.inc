if (qgetenv("FOOTER_MODE") == "ux-header") {
  w->resize(1366, 780);
  frame();
  auto *pane = item("folderView");
  auto *nav = item("navigationToolbar");
  auto *tools = item("actionToolbar");
  auto *path = item("navigationPathBar");
  auto *copy = item("copyFilesButton");
  auto *places = item("widePlacesSidebar");
  auto find = [](auto self, QQuickItem *node, QString name) -> QQuickItem * {
    if (!node->isVisible())
      return nullptr;
    if (node->objectName() == name)
      return node;
    for (auto *child : node->childItems())
      if (auto *hit = self(self, child, name))
        return hit;
    return nullptr;
  };
  auto *recent = find(find, places, "recentButton");
  auto *arrow = find(find, places, "place-section/recent");
  check(w->grabWindow().save("/work/header.png"), "capture");
  check(recent && arrow && recent->isVisible() && arrow->isVisible() &&
            qAbs(rect(recent).center().y() - rect(arrow).center().y()) < 1 &&
            !rect(recent).intersects(rect(arrow)),
        "combined recent row");
  check(rect(nav).intersects(
            QRectF(0, rect(tools).center().y(), w->width(), 1)) &&
            path->width() >= 450 && item("globalSearchButton")->isVisible() &&
            item("viewButton")->isVisible() && item("sortSlot")->isVisible() &&
            item("openMenuButton")->isVisible() &&
            item("toolbarMore")->isVisible(),
        "one row and primary commands");
  w->resize(1536, 780);
  frame();
  check(!copy->isVisible(), "copy in overflow");
  const auto top = rect(v).top();
  check(QMetaObject::invokeMethod(pane, "focusContent"), "focus");
  QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
  frame();
  check(w->grabWindow().save("/work/selected.png"), "capture selected");
  check(pane->property("selectionCount").toInt() == 80 && copy->isVisible() &&
            copy->isEnabled() && rect(v).top() == top,
        "selection promotes copy without moving list");
  check(item("collectionButton")->isVisible() &&
            item("trashButton")->isVisible(),
        "both drop targets");
  QTest::keyClick(w, Qt::Key_T, Qt::ControlModifier);
  frame();
  auto *tabs = item("locationTabBar");
  auto *add = item("addLocationTab");
  check(tabs->isVisible() && add->isVisible() &&
            !item("firstLocationTab")->isVisible() &&
            qAbs(rect(tabs).center().y() - rect(add).center().y()) <= 1,
        "new tab next to tab strip");
  click(arrow);
  check(QTest::qWaitFor([&] { return !find(find, places, "recentButton"); }),
        "collapse single recent");
  click(arrow);
  check(QTest::qWaitFor(
            [&] { return find(find, places, "recentButton") != nullptr; }),
        "expand single recent");
  fprintf(stderr, "PASS footer ux-header\n");
  qApp->quit();
  return;
}
