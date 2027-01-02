if (qgetenv("FOOTER_MODE").startsWith("caption")) {
  const bool restart = qgetenv("FOOTER_MODE") == "caption-restart";
  auto *menu = w->findChild<QObject *>("iconCaptionMenu");
  check(menu, "caption menu");
  w->resize(1366, 768);
  frame();
  QTest::keyClick(w, Qt::Key_1, Qt::ControlModifier);
  auto rowFor = [&](QString part) -> QQuickItem * {
    auto *grid = w->findChild<QQuickItem *>("gridViewport");
    if (!grid) return nullptr;
    for (auto *r : grid->property("contentItem").value<QQuickItem *>()->childItems())
      if (r->property("entryUri").toString().contains(part) && r->isVisible()) return r;
    return nullptr;
  };
  check(QTest::qWaitFor([&] { return rowFor("very-long") && rowFor("broken") &&
                                         rowFor("note.txt") && rowFor("/folder"); }), "grid");
  frame();
  auto labelFor = [&](QQuickItem *r, const char *name) -> QQuickItem * {
    for (auto *i : r->findChildren<QQuickItem *>(name))
      if (i->isVisible()) return i;
    check(false, name);
    return nullptr;
  };
  auto caption = [&](QString part) {
    return labelFor(rowFor(part), "cutVisualBadge")->property("text").toString();
  };
  auto *photo = rowFor("very-long");
  auto *title = labelFor(photo, "cutVisualName");
  auto *line = labelFor(photo, "cutVisualBadge");
  const auto cell = rect(photo);
  const auto titleRect = rect(title);
  auto bounds = [&] {
    fprintf(stderr, "cell %g %g %g %g titleBottom %g line %g %g %g %g\n",cell.x(),cell.y(),cell.width(),cell.height(),rect(title).bottom(),rect(line).x(),rect(line).y(),rect(line).width(),rect(line).height());
    check(rect(photo) == cell && rect(title) == titleRect, "stable cell and name");
    const auto box = rect(line);
    // QRectF::contains(rect) rejects an empty rectangle even when both endpoints
    // are inside. An explicitly disabled caption has zero width.
    check(cell.contains(box.topLeft()) && cell.contains(box.bottomRight()) &&
          box.top() >= rect(title).bottom() && box.height() > 0 &&
          (box.width() > 0 || line->property("text").toString().isEmpty()), "caption bounds");
    check(title->property("text").toString().size() < 120, "long name elided");
  };
  auto option = [&](int n) {
    QQuickItem *choice = nullptr;
    check(QMetaObject::invokeMethod(menu, "itemAt", Q_RETURN_ARG(QQuickItem *, choice),
                                     Q_ARG(int, n)) && choice, "menu item");
    return choice;
  };
  auto choose = [&](int n) {
    auto *choice = option(n);
    check(QMetaObject::invokeMethod(choice, "click"), "select caption");
    check(QTest::qWaitFor([&] { return choice->property("checked").toBool() &&
                                       menu->property("enabled").toBool(); }), "choice saved");
    frame();
    fprintf(stderr, "choice=%d text=%s\n", n, qPrintable(caption("very-long")));
    bounds();
  };
  if (!restart) {
    check(option(5)->property("checked").toBool() && caption("/folder").isEmpty() &&
          caption("note.txt").isEmpty(), "clean profile hides redundant captions");
    choose(0);
    check(option(0)->property("checked").toBool() && caption("/folder") != caption("note.txt"),
          "explicit kind");
    choose(1);
    check(caption("/folder") == "—" && caption("note.txt").contains("4"), "size");
    choose(2);
    check(!caption("note.txt").isEmpty() && caption("note.txt") != "—", "modified");
    choose(3);
    check(caption("note.txt") != caption("very-long"), "file type");
    choose(5);
    check(caption("very-long").isEmpty(), "disabled");
  }
  QSignalSpy xs(photo, &QQuickItem::xChanged), ys(photo, &QQuickItem::yChanged),
             widths(photo, &QQuickItem::widthChanged), heights(photo, &QQuickItem::heightChanged),
             names(title, &QQuickItem::yChanged);
  if (!restart) choose(4);
  check(option(4)->property("checked").toBool(), "resolution selected");
  check(QTest::qWaitFor([&] { return caption("very-long") == "731 × 219"; }), "source pixels");
  frame();
  bounds();
  check(xs.isEmpty() && ys.isEmpty() && widths.isEmpty() && heights.isEmpty() && names.isEmpty(),
        "no geometry change during delivery");
  check(caption("broken") == "—" && caption("note.txt") == "—" && caption("/folder") == "—",
        "unavailable");
  check(photo->property("accessibilityItemDescription").toString().contains("731 × 219"),
        "accessible pixels");
  check(QTest::qWaitFor([&] {
    auto *preview = photo->findChild<QQuickItem *>("gridCachedThumbnail");
    return preview && preview->property("ready").toBool() && preview->opacity() >= 0.999;
  }, 10000), "thumbnail settled");
  frame();
  bounds();
  check(w->grabWindow().save(restart ? "/work/reloaded.png" : "/work/pixels.png"), "capture");
  QTest::keyClick(w, Qt::Key_2, Qt::ControlModifier);
  frame();
  fprintf(stderr, "PASS footer caption restart=%d\n", restart);
  qApp->quit();
  return;
}
