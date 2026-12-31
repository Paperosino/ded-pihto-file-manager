if (phase.startsWith("matches-")) {
  w->resize(1024, 840);
  frame();
  auto search = item("placesSearch"), list = item("placesList");
  auto filter = [&](QString text, int n) {
    search->forceActiveFocus();
    check(search->setProperty("text", text), "search text");
    wait(
        [&] {
          return search->hasActiveFocus() &&
                 list->property("count").toInt() == n;
        },
        "filtered count");
  };
  auto current = [&](QString id) {
    auto row = lookup(side, "place-" + id);
    check(row && rect(list).contains(rect(row).center()), "row on screen");
    auto outline = lookup(row, "placeCurrentOutline");
    check(outline && outline->property("border").value<QObject *>() &&
              outline->property("border")
                      .value<QObject *>()
                      ->property("width")
                      .toInt() > 0,
          "highlight");
  };
  auto keyPress = [&](Qt::Key k) {
    QTest::keyClick(w, k);
    frame();
  };
  auto location = [&] { return side->property("currentUri").toString(); };
  if (phase == "matches-kinds") {
    if (!(m->property("collapsed").toInt() & 8))
      check(QMetaObject::invokeMethod(m, "toggleSection", Q_ARG(int, 8)),
            "enable folder tags");
    wait(
        [&] {
          return ready() && m->property("tagSnapshot")
                                .toByteArray()
                                .contains("ArchiveCategory");
        },
        "lazy tag scan");
    filter("недавние", 1);
    auto recent = lookup(side, "recentButton");
    check(recent && recent->property("text").toString().contains("Действие"),
          "action kind");
    filter("ArchiveCategory", 1);
    auto tags =
        QJsonDocument::fromJson(m->property("tagSnapshot").toByteArray())
            .object()["tags"]
            .toArray();
    check(tags.size() == 1, "tag observation");
    auto tag =
        lookup(side, "place-tag/" + tags.first().toObject()["key"].toString());
    check(tag && tag->property("text").toString().contains("Теги папки"),
          "tag kind");
    fprintf(stderr, "PASS bookmarks matches-kinds\n");
    qApp->quit();
    return;
  }
  check(location() == "file:///work/home", "fresh location");
  filter("фОТО", 5);
  auto first = lookup(side, "place-one"), second = lookup(side, "place-two"),
       archive = lookup(side, "place-prefix"),
       path = lookup(side, "place-path");
  check(first && second && archive && path &&
            rect(first).bottom() <= rect(second).top() &&
            rect(second).bottom() <= rect(archive).top() &&
            rect(archive).bottom() <= rect(path).top(),
        "rank");
  check(first->property("text").toString().contains("Family") &&
            second->property("text").toString().contains("Office") &&
            path->property("text").toString().contains("Фото"),
        "disambiguation");
  current("one");
  keyPress(Qt::Key_Down);
  current("two");
  check(w->grabWindow().save("/work/" + phase + ".png"), "matches capture");
  QString expected = "file:///work/home/Office/Pics";
  if (phase == "matches-change") {
    filter("фотоальбом", 1);
    current("offline");
    keyPress(Qt::Key_Return);
    wait(
        [&] {
          return lookup(side, "unavailablePlaceName") &&
                 location() == "file:///work/home";
        },
        "unavailable");
    filter("фото", 5);
    current("one");
    filter("фотоарх", 1);
    current("prefix");
    expected = "file:///work/home/archive";
    keyPress(Qt::Key_Return);
  } else if (phase == "matches-click") {
    click(second);
  } else {
    if (phase == "matches-tab") {
      keyPress(Qt::Key_Tab);
      check(list->hasActiveFocus(), "Tab");
      current("two");
    }
    keyPress(Qt::Key_Return);
  }
  wait([&] { return location() == expected; }, "target");
  fprintf(stderr, "PASS bookmarks %s\n", phase.constData());
  qApp->quit();
  return;
}
