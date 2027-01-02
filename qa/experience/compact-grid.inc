if (qgetenv("FOOTER_MODE") == "compact-grid") {
  auto *view = item("folderView");
  auto *model = w->findChild<QObject *>("folderModel");
  auto require = [&](bool ok, const char *why) {
    if (!ok) {
      fprintf(stderr, "%s mode=%s compact=%d focus=%d index=%d selection=%d stride=%d\n",why,
              qPrintable(view->property("mode").toString()), view->property("compactGrid").toBool(),
              view->hasActiveFocus(),view->property("currentIndex").toInt(),
              view->property("selectionCount").toInt(),view->property("compactRowsPerColumn").toInt());
      w->grabWindow().save("/work/failure.png");
      qWarning() << why << view->property("currentIndex") << view->property("selectionCount")
                 << view->property("compactRowsPerColumn") << w->activeFocusItem();
    }
    check(ok, why);
  };
  w->resize(1440, 800);
  require(model && QTest::qWaitFor([&] {
    return model->property("count").toInt() == 100000 && !model->property("busy").toBool()
           && !model->property("sorting").toBool() && !model->property("refreshing").toBool();
  }, 45000), "100000 entries");
  frame();
  w->resize(2300, 900);
  frame();
  require(item("viewButton")->isVisible(), "view button");
  click(item("viewButton"));
  auto *popup = w->findChild<QObject *>("viewMenu");
  require(popup && QTest::qWaitFor([&]{return popup->property("opened").toBool();}), "view menu");
  frame();
  auto *choice = item("viewMode-compactGrid");
  require(QTest::qWaitFor([&]{return choice->isVisible();}), "visible mode");
  QSignalSpy triggered(choice, SIGNAL(triggered()));
  require(w->grabWindow().save("/work/menu.png"),"menu frame");
  click(choice);
  require(triggered.count()==1,"choice triggered");
  require(QTest::qWaitFor([&] {
    return view->property("compactGrid").toBool() && !view->property("switching").toBool()
           && view->hasActiveFocus();
  }), "compact mode");
  w->resize(1440, 800);
  frame();
  auto *grid = item("gridViewport");
  auto row = [&](int index) -> QQuickItem * {
    for (auto *r : grid->property("contentItem").value<QQuickItem *>()->childItems())
      if (r->isVisible() && r->property("index").isValid() && r->property("index").toInt() == index)
        return r;
    return nullptr;
  };
  auto key = [&](Qt::Key k, Qt::KeyboardModifiers mods = Qt::NoModifier) {
    QTest::keyClick(w, k, mods);
    frame();
  };
  auto position = [&](int i, int count) {
    require(QTest::qWaitFor([&] {
      return view->property("currentIndex").toInt() == i &&
             view->property("selectionCount").toInt() == count && row(i) &&
             rect(grid).contains(rect(row(i)).center());
    }), "cursor and selection");
  };
  const int stride = view->property("compactRowsPerColumn").toInt();
  key(Qt::Key_Home);
  position(0, 1);
  require(stride > 2 && row(1) && row(stride) && rect(row(0)).left() == rect(row(1)).left() &&
          rect(row(0)).bottom() <= rect(row(1)).top() && rect(row(stride)).top() == rect(row(0)).top()
          && rect(row(stride)).left() > rect(row(0)).right(), "column geometry");
  auto *glyph = row(0)->findChild<QQuickItem *>("thumbnailFallbackGlyph");
  QQuickItem *caption = nullptr;
  for (auto *candidate : row(0)->findChildren<QQuickItem *>("cutVisualName"))
    if (candidate->isVisible()) caption = candidate;
  require(glyph && caption && caption->isVisible() && !caption->property("text").toString().isEmpty()
          && rect(glyph).right() <= rect(caption).left(), "name beside icon");
  key(Qt::Key_Down);
  position(1,1);
  key(Qt::Key_Right, Qt::ShiftModifier);
  position(1+stride,stride+1);
  require(w->grabWindow().save("/work/range.png"), "range capture");
  key(Qt::Key_Left);
  position(1,1);
  key(Qt::Key_Up);
  position(0,1);
  QTest::mouseClick(w, Qt::LeftButton, Qt::ControlModifier, rect(row(stride)).center().toPoint());
  frame();
  require(model->property("selectedCount").toInt() == 2, "ctrl click");
  const auto point = rect(grid).center();
  QWheelEvent wheel(point, w->mapToGlobal(point.toPoint()), {}, QPoint(0,-120), Qt::NoButton,
                    Qt::NoModifier, Qt::NoScrollPhase, false);
  QCoreApplication::sendEvent(w, &wheel);
  frame();
  require(grid->property("contentX").toReal() > 0, "horizontal wheel");
  key(Qt::Key_End);
  position(99999,1);
  require(grid->property("contentX").toReal() > 10000 &&
          grid->property("contentItem").value<QQuickItem *>()->childItems().size() < 2000, "virtualized tail");
  require(w->grabWindow().save("/work/end.png"), "tail capture");
  key(Qt::Key_Up, Qt::ShiftModifier);
  position(99998,2);
  key(Qt::Key_Home);
  position(0,1);
  key(Qt::Key_A, Qt::ControlModifier);
  require(QTest::qWaitFor([&] { return model->property("selectedCount").toInt() == 100000; }), "select all");
  key(Qt::Key_1, Qt::ControlModifier);
  require(!view->property("compactGrid").toBool() && view->property("icons").toBool(), "restore icons");
  fprintf(stderr,"PASS footer compact grid count=100000 stride=%d\n",stride);
  qApp->quit();
  return;
}
