if (qgetenv("FOOTER_MODE").startsWith("rules")) {
  const bool restart = qgetenv("FOOTER_MODE") == "rules-restart";
  auto *menu = w->findChild<QObject *>("rowRulesMenu");
  check(menu, "rules menu");
  w->resize(1366, 768);
  frame();
  check(QTest::qWaitFor([&] { return v->property("count").toInt() == 7; }), "fixture");
  auto entry = [&](int index) {
    QQuickItem *option = nullptr;
    check(QMetaObject::invokeMethod(menu, "itemAt", Q_RETURN_ARG(QQuickItem *, option),
                                    Q_ARG(int, index)) && option, "rule option");
    return option;
  };
  auto toggle = [&](int index) {
    auto *option = entry(index);
    const bool before = option->property("checked").toBool();
    check(QMetaObject::invokeMethod(option, "click"), "toggle");
    check(QTest::qWaitFor([&] { return menu->property("enabled").toBool() &&
        option->property("checked").toBool() != before; }), "saved");
    frame();
  };
  auto inspect = [&](const char *name, int count) {
    for (auto *r : v->property("contentItem").value<QQuickItem *>()->childItems()) {
      if (!r->property("entryUri").toString().endsWith(QString("/") + name)) continue;
      auto *tag = r->findChild<QQuickItem *>("rowRuleLabel");
      check(tag, "rule label");
      const auto text = tag->property("text").toString();
      fprintf(stderr, "%s bits=%d modified=%lld size=%s tag=%s\n", name,
              r->property("executeBits").toBool(), r->property("modified").toLongLong(),
              qPrintable(r->property("sizeBytes").toString()), qPrintable(text));
      check(tag->isVisible() == (count > 0) &&
            (text.isEmpty() ? 0 : text.count(" · ") + 1) == count, name);
      if (count) check(r->property("accessibilityItemDescription").toString().contains(text),
                       "accessible rule");
      if (QString(name) == "broken")
        check(r->property("iconSymbol").toString() == "warning", "broken link");
      return;
    }
    check(false, name);
  };
  if (!restart) {
    inspect("all.pdf", 0);
    toggle(0);
    toggle(3);
    toggle(6);
  }
  inspect("old.txt", 1);
  inspect("fresh.txt", 0);
  inspect("big", 1);
  inspect("small", 0);
  inspect("tool", 1);
  inspect("all.pdf", 3);
  inspect("broken", 0);
  check(w->grabWindow().save(restart ? "/work/restart.png" : "/work/rules.png"), "capture");
  if (restart) {
    toggle(1);
    toggle(4);
    inspect("all.pdf", 1);
    toggle(6);
    inspect("all.pdf", 0);
  }
  fprintf(stderr, "PASS footer rules restart=%d\n", restart);
  qApp->quit();
  return;
}
