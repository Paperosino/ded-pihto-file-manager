if (phase == "reorder") {
  w->resize(1024, 1600);
  frame();
  auto list = item("placesList");
  auto row = [&](QString id) {
    auto r = lookup(side, "place-" + id);
    if (!r || !rect(list).contains(rect(r).center()))
      w->grabWindow().save("/work/failure.png");
    check(r && rect(list).contains(rect(r).center()), qPrintable(id));
    return r;
  };
  auto menu = [&](QString id, bool up, bool down, bool move = false) {
    fprintf(stderr, "checking %s\n", qPrintable(id));
    QTest::mouseClick(w, Qt::RightButton, Qt::NoModifier,
                      rect(row(id)).center().toPoint());
    auto root = w->contentItem();
    wait([&] { return lookup(root, "moveBookmarkDown"); }, "context");
    for (bool top : {true, false}) {
      auto action = lookup(root, top ? "moveBookmarkUp" : "moveBookmarkDown");
      check(action && action->isEnabled() == (top ? up : down),
            qPrintable(id + " boundary"));
      if (!action->isEnabled()) {
        auto why = action->property("disabledReason").toString();
        check(!why.isEmpty() &&
                  (!side->property("filterText").toString().size() ||
                   why.contains("фильтр")),
              "reason");
      }
    }
    if (move)
      click(lookup(root, "moveBookmarkDown"));
    else
      QTest::keyClick(w, Qt::Key_Escape);
    wait([&] { return !lookup(root, "moveBookmarkDown") && ready(); },
         "dismiss");
  };
  auto drag = [&](QString from, QString to, bool allowed) {
    auto a = rect(row(from)).center().toPoint(),
         b = rect(row(to)).center().toPoint();
    QTest::mousePress(w, Qt::LeftButton, Qt::NoModifier, a);
    for (int i = 1; i <= 8; ++i)
      QTest::mouseMove(w, a + (b - a) * i / 8);
    frame();
    check(side->property("reorderActive").toBool() == allowed,
          "drag eligibility");
    QTest::mouseRelease(w, Qt::LeftButton, Qt::NoModifier, b);
    frame();
    wait([&] { return ready() && !side->property("reorderActive").toBool(); },
         "release");
  };
  menu("absent", false, false);
  menu("alpha", false, true);
  menu("beta", true, true);
  menu("gamma", true, false);
  auto search = item("placesSearch");
  search->setProperty("text", "mm");
  frame();
  check(!lookup(side, "place-alpha") && !lookup(side, "place-beta"),
        "hidden neighbours");
  menu("gamma", false, false);
  list->forceActiveFocus();
  QTest::keyClick(w, Qt::Key_Up, Qt::AltModifier);
  frame();
  search->setProperty("text", "a");
  frame();
  drag("alpha", "beta", false);
  search->setProperty("text", "");
  frame();
  check(rect(row("alpha")).y() < rect(row("beta")).y() &&
            rect(row("beta")).y() < rect(row("gamma")).y(),
        "filtered mutation");
  drag("absent", "alpha", false);
  menu("alpha", false, true, true);
  wait([&] { return rect(row("beta")).y() < rect(row("alpha")).y(); }, "down");
  drag("alpha", "gamma", true);
  wait([&] { return rect(row("gamma")).y() < rect(row("alpha")).y(); },
       "drag down");
  menu("alpha", true, false);
  list->forceActiveFocus();
  QTest::keyClick(w, Qt::Key_Up, Qt::AltModifier);
  wait(
      [&] {
        return ready() && rect(row("alpha")).y() < rect(row("gamma")).y();
      },
      "keyboard up");
  menu("alpha", true, true);
  list->forceActiveFocus();
  QTest::keyClick(w, Qt::Key_Down, Qt::AltModifier);
  wait(
      [&] {
        return ready() && rect(row("gamma")).y() < rect(row("alpha")).y();
      },
      "keyboard down");
  fprintf(stderr, "PASS bookmarks reorder boundaries filter group menu drag\n");
  qApp->quit();
  return;
}
