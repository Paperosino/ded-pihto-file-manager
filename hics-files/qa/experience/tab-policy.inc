{
  auto action = [&](int row, const QString &title) {
    click(tabAt(row), Qt::RightButton);
    wait([&] { return menu->property("opened").toBool(); }, title);
    chooseTabAction(title);
  };
  action(1, "Pin tab");
  action(1, "Lock tab path");
  check(1, "/work/home", "Pinned and locked: Home");
  click(tabAt(1), Qt::MiddleButton);
  key(Qt::Key_W);
  check(1, "/work/home", "Pinned and locked: Home");
  if (count() != 2 || closeButton(1)->isEnabled())
    std::exit(1);
  go("Ёж");
  check(2, "/work/home/Ёж", "Ёж");
  action(2, "Close other tabs");
  check(1, "/work/home/Ёж", "Ёж");
  if (count() != 2 || clean(tabAt(0)->property("text").toString()) !=
                          "Pinned and locked: Home")
    std::exit(1);
  key(Qt::Key_T, Qt::ControlModifier | Qt::ShiftModifier);
  check(2, "/work/home/Ёж", "Ёж");
  key(Qt::Key_W);
  check(1, "/work/home", "Pinned and locked: Home");
  eval("tabMenu.row = 1; tabMenu.togglePolicy(1)");
  click(tabAt(1), Qt::MiddleButton);
  wait([&] { return count() == 1; }, "unpin and close locked tab");
  key(Qt::Key_T, Qt::ControlModifier | Qt::ShiftModifier);
  check(1, "/work/home", "Locked: Home");
  eval("tabMenu.row = 1; tabMenu.togglePolicy(2)");
  check(1, "/work/home", "Home");
  fprintf(stderr, "PASS pin middle others reopen locked redirect\n");
}
