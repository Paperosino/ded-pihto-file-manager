if (qgetenv("FOOTER_MODE") == "ux-position") {
  w->resize(900, 650);
  frame();
  auto *pane = item("folderView");
  auto *places = item("placesDivider");
  auto tabs = [&] {
    return w->property("tabLocations").value<QJSValue>().toVariant().toList();
  };
  check(QMetaObject::invokeMethod(pane, "focusContent"), "focus files");
  QTest::keyClick(w, Qt::Key_T, Qt::ControlModifier);
  check(QTest::qWaitFor([&] {
          return tabs().size() == 2 && v->property("count").toInt() == 80;
        }),
        "two tabs");
  frame();
  const auto locations = tabs();
  const auto active = w->property("activeTab").toInt();
  check(active == 1, "second tab active");
  for (bool visible : {true, false}) {
    check(w->setProperty("placesVisible", visible), "set sidebar");
    frame();
    const auto width = places->x();
    check(places->isVisible() == visible, "sidebar before");
    check(QMetaObject::invokeMethod(pane, "focusContent"), "focus files");
    QTest::keyClick(w, Qt::Key_Home);
    for (int n = 0; n < 41; n++)
      QTest::keyClick(w, Qt::Key_Down);
    check(QTest::qWaitFor([&] {
            return v->property("currentIndex").toInt() == 41 &&
                   v->property("contentY").toReal() > 0;
          }),
          "scroll down");
    check(QMetaObject::invokeMethod(v, "positionViewAtIndex", Q_ARG(int, 41),
                                    Q_ARG(int, 1)),
          "center row");
    frame();
    auto position = [&] {
      return v->property("contentY").toReal() - v->property("originY").toReal();
    };
    const auto y = position();
    check(QMetaObject::invokeMethod(w, "toggleSplit"), "open split");
    check(QTest::qWaitFor([&] {
            return w->findChild<QQuickItem *>("folderViewSecondary") &&
                   !places->isVisible();
          }),
          "split ready");
    frame();
    check(QMetaObject::invokeMethod(pane, "focusContent"),
          "return focus to primary");
    frame();
    check(QMetaObject::invokeMethod(w, "toggleSplit"), "close split");
    frame();
    check(pane->isVisible() && tabs() == locations &&
              w->property("activeTab").toInt() == active,
          "same tabs");
    check(places->isVisible() == visible && (!visible || places->x() == width),
          "same places");
    fprintf(stderr, "position %.1f -> %.1f, row %d\n", y, position(),
            v->property("currentIndex").toInt());
    check(v->property("currentIndex").toInt() == 41 && qAbs(y - position()) < 1,
          "same row and offset");
  }
  fprintf(stderr, "PASS footer ux-position\n");
  qApp->quit();
  return;
}
