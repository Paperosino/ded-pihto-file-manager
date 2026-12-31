if (phase == "anchor") {
  w->resize(1024, 720);
  auto field = item("placesSearch"), list = item("placesList");
  auto mask = [&] { return m->property("collapsed").toInt(); };
  for (int bit : {1, 4}) {
    if (!(mask() & bit)) {
      check(QMetaObject::invokeMethod(m, "toggleSection", Q_ARG(int, bit)),
            "section");
      wait([&] { return ready() && (mask() & bit); }, "collapse");
    }
  }
  auto original = mask();
  auto current = [&] {
    return list->property("currentItem").value<QQuickItem *>();
  };
  auto row = [&](QString name) { return lookup(list, "place-" + name); };
  auto heading = [&] {
    return !row("home") && !lookup(list, "recentButton") && mask() == original;
  };
  auto clear = [&] { return lookup(side, "clearPlaceFilter"); };
  auto query = [&](QString value, int count) {
    field->forceActiveFocus();
    check(field->setProperty("text", value), "filter text");
    wait(
        [&] {
          return field->hasActiveFocus() && clear() &&
                 list->property("count").toInt() == count;
        },
        "query");
  };
  auto count = list->property("count").toInt();
  check(count >= 100 && heading(), "initial groups");
  list->forceActiveFocus();
  QTest::keyClick(w, Qt::Key_Home);
  for (int i = 0; i < 55; i++)
    QTest::keyClick(w, Qt::Key_Down);
  frame();
  wait(
      [&] {
        return current() && !list->property("moving").toBool() &&
               rect(list).contains(rect(current()));
      },
      "middle current");
  auto index = list->property("currentIndex").toInt();
  auto visible = [&] {
    QMap<QString, int> positions;
    for (int n = 1; n < 100; n++) {
      auto id = QString("mark%1").arg(n);
      auto r = row(id);
      if (r && rect(list).contains(rect(r).center()))
        positions.insert(id, qRound(rect(r).top()));
    }
    return positions;
  };
  auto before = visible();
  check(before.size() >= 4 && row("mark50"), "middle viewport");
  check(w->grabWindow().save("/work/before.png"), "before");
  for (bool escape : {false, true}) {
    query("Target 99", 1);
    query("no-row-here", 0);
    w->grabWindow().save("/work/empty.png");
    check(field->mapRectToScene(QRectF(0, 0, field->width(), field->height()))
                  .contains(rect(clear())) &&
              clear()->width() >= 44 && clear()->height() >= 44,
          "clear bounds");
    if (escape)
      QTest::keyClick(w, Qt::Key_Escape);
    else
      click(clear());
    wait(
        [&] {
          return !clear() && field->hasActiveFocus() &&
                 list->property("count").toInt() == count;
        },
        "cleared");
    check(w->grabWindow().save(escape ? "/work/escape.png" : "/work/click.png"),
          "restored frame");
    check(heading() && visible() == before &&
              list->property("currentIndex").toInt() == index,
          "anchor and groups");
  }
  query("Target 99", 1);
  QTest::keyClick(w, Qt::Key_Return);
  wait(
      [&] {
        return side->property("currentUri") == "file:///work/home/target99" &&
               !clear() && row("mark99") &&
               rect(list).contains(rect(row("mark99")).center());
      },
      "opened result");
  check(heading() && current() && lookup(current(), "place-mark99"),
        "chosen destination");
  fprintf(stderr,
          "PASS bookmarks anchor click escape current group destination\n");
  qApp->quit();
  return;
}
