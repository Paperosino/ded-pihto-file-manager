if (qgetenv("FOOTER_MODE").startsWith("ux-density")) {
  const auto mode = qgetenv("FOOTER_MODE");
  const auto touch = mode == "ux-density-device";
  const auto scale = qgetenv("FOOTER_SCALE").toInt();
  auto *prefs = qmlEngine(v)
                    ->rootContext()
                    ->contextProperty("hicsPreferences")
                    .value<QObject *>();
  auto *pane = item("folderView");
  check(prefs && prefs->property("density").isValid(), "density policy");
  w->resize(1366, 800);
  frame();
  auto measure = [&](int level) {
    frame();
    int visible = 0;
    const auto viewport = rect(v);
    auto *content = v->property("contentItem").value<QQuickItem *>();
    const int height = pane->property("rowHeight").toInt();
    for (auto *row : content->childItems()) {
      if (!row->property("name").isValid() || !row->isVisible() ||
          !viewport.contains(rect(row)))
        continue;
      check(row->height() == height, "delegate height");
      ++visible;
    }
    auto *header = item("listHeaderHost");
    auto *button = item("viewButton");
    fprintf(stderr,
            "density=%d row=%d count=%d header=%.0f button=%.0f status=%.0f\n",
            level, height, visible, header->height(), button->height(),
            bar->height());
    const int heights[] = {36, 28, 48};
    check(prefs->property("density").toInt() == level &&
              height == qMax(touch ? 44 : 24,
                             qRound(heights[level] * scale / 100.0)) &&
              visible > 0,
          "row density");
    auto *field = item("placesSearch");
    check(field->height() >= (touch ? 44 : 24) && field->width() >= (touch ? 44 : 24),
          "places input target");
    check(button->height() >= (touch ? 44 : 24) &&
              header->height() >= (touch ? 44 : 24),
          "targets");
    check(w->grabWindow().save(QString("/work/density-%1.png").arg(level)),
          "capture density");
    return visible;
  };
  auto change = [&](int n) {
    QTest::keyClick(w, Qt::Key_D, Qt::ControlModifier | Qt::AltModifier);
    check(QTest::qWaitFor([&] {
            return !prefs->property("busy").toBool() &&
                   prefs->property("density").toInt() == n;
          }),
          "cycle density");
    frame();
  };
  if (mode == "ux-density") {
    int normal = measure(0);
    change(1);
    int compact = measure(1);
    change(2);
    int large = measure(2);
    check(compact > normal && normal > large, "density changes capacity");
  } else if (mode == "ux-density-restart") {
    measure(2);
    change(0);
    measure(0);
    QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
    QTest::keyClick(w, Qt::Key_Down);
    frame();
    const auto selected = pane->property("selectionCount").toInt();
    const auto current = v->property("currentIndex").toInt();
    check(QMetaObject::invokeMethod(v, "positionViewAtIndex", Q_ARG(int, 40),
                                    Q_ARG(int, 0)),
          "scroll");
    frame();
    auto first = [&] {
      auto *content = v->property("contentItem").value<QQuickItem *>();
      for (auto *row : content->childItems())
        if (row->property("name").isValid() &&
            rect(row).contains(
                QPointF(rect(v).center().x(), rect(v).top() + 3)))
          return row->property("index").toInt();
      return -1;
    };
    auto *focus = w->activeFocusItem();
    check(first() == 40, "anchor before");
    change(1);
    fprintf(stderr, "first=%d current=%d selected=%d\n", first(), current,
            selected);
    check(first() == 40 && current == v->property("currentIndex").toInt() &&
              focus == w->activeFocusItem() && selected > 0 &&
              selected == pane->property("selectionCount").toInt(),
          "preserve anchor selection focus");
    auto *search = item("placesSearch");
    search->forceActiveFocus();
    QTest::keyClick(w, Qt::Key_A);
    QTest::keyClick(w, Qt::Key_B);
    QTest::keyClick(w, Qt::Key_Left);
    frame();
    check(QMetaObject::invokeMethod(prefs, "requestDensity", Q_ARG(int, 2)) &&
              QTest::qWaitFor([&] {
                return !prefs->property("busy").toBool() &&
                       prefs->property("density").toInt() == 2;
              }),
          "density while editing");
    frame();
    check(search->hasActiveFocus() && search->property("text").toString() == "ab" &&
              search->property("cursorPosition").toInt() == 1,
          "preserve draft and cursor");
  } else
    measure(1);
  fprintf(stderr, "PASS footer ux-density\n");
  qApp->quit();
  return;
}
