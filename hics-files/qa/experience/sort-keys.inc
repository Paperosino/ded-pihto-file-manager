if (qgetenv("FOOTER_MODE").startsWith("sortkeys")) {
  const bool restart = qgetenv("FOOTER_MODE") == "sortkeys-restart";
  auto *model = item("folderView")->property("activeDirectoryModel").value<QObject *>();
  check(model, "folder");
  w->resize(1600, 900);
  frame();
  auto rowAt = [&](int n) -> QQuickItem * {
    for (auto *r : v->property("contentItem").value<QQuickItem *>()->childItems())
      if (r->property("entryUri").isValid() && r->property("index").toInt() == n) return r;
    return nullptr;
  };
  auto idle = [&] {
    check(QTest::qWaitFor([&] {
      return !model->property("sorting").toBool() && !model->property("refreshing").toBool()
             && !model->property("busy").toBool() && rowAt(3);
    }), "listed");
    frame();
  };
  auto name = [&](int n) {
    auto *r = rowAt(n);
    check(r, "visible row");
    return r->property("entryUri").toString().section('/', -1);
  };
  auto selection = [&] {
    QSet<QString> result;
    for (int n = 0; n < 4; ++n)
      if (rowAt(n) && rowAt(n)->property("isSelected").toBool()) result.insert(name(n));
    return result;
  };
  idle();
  const QSet<QString> expected{"a.txt", "image.png"};
  if (!restart) {
    check(QMetaObject::invokeMethod(model, "sortBy", Q_ARG(int, 0), Q_ARG(bool, false)), "name");
    idle();
    for (int n : {0, 2}) {
      QTest::mouseClick(w, Qt::LeftButton, n ? Qt::ControlModifier : Qt::NoModifier,
                        rect(rowAt(n)).center().toPoint());
      frame();
    }
    check(selection() == expected, "initial selection");
    click(item("headerType"));
    idle();
    check(selection() == expected, "selection after reorder");
  }
  auto verify = [&] {
    fprintf(stderr, "group=%d key=%d next=%d\n", model->property("groupField").toInt(),
            model->property("sortField").toInt(), model->property("secondarySort").toInt());
    const QStringList names{"image.png", "z.txt", "a.txt", "b.txt"};
    for (int n = 0; n < 4; ++n) {
      fprintf(stderr, "row %d %s\n", n, qPrintable(name(n)));
      check(name(n) == names.at(n), "type date name");
    }
    int rank = 0;
    for (auto *header : {item("headerType"), item("headerModified"), item("headerName")}) {
      check(header->property("rank").toInt() == ++rank, "rank");
      const auto key = header->property("field").toString();
      auto *number = header->findChild<QQuickItem *>("sortRank-" + key);
      auto *arrow = header->findChild<QQuickItem *>("sortIndicator-" + key);
      check(number && arrow && number->isVisible() && arrow->isVisible() &&
            rect(header).contains(rect(number)) && rect(header).contains(rect(arrow)), "badge bounds");
      check(header->property("descending").toBool() == (rank == 2), "direction");
    }
  };
  verify();
  check(w->grabWindow().save(restart ? "/work/restart.png" : "/work/order.png"), "capture");
  if (!restart) {
    auto toggle = [&] {
      check(QMetaObject::invokeMethod(w, "openSortMenu"), "open menu");
      auto *menu = w->findChild<QObject *>("sortMenu");
      check(menu && QTest::qWaitFor([&] { return menu->property("opened").toBool(); }), "menu ready");
      auto *action = w->findChild<QQuickItem *>("sortTypeDateName");
      check(action && action->isVisible() && action->isEnabled(), "type command");
      click(action);
      check(QTest::qWaitFor([&] { return !menu->property("visible").toBool(); }), "closed");
      idle();
    };
    toggle();
    check(name(0) == "z.txt" && selection() == expected, "date first");
    toggle();
    verify();
    check(selection() == expected, "selection after menu");
  }
  fprintf(stderr, "PASS footer sortkeys restart=%d\n", restart);
  qApp->quit();
  return;
}
