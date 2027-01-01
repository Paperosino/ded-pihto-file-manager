if (qgetenv("FOOTER_MODE") == "toolbar") {
  auto *strip = item("actionToolbar");
  auto *more = item("toolbarMore");
  auto *journal = item("recoveryButton");
  auto *menu = w->findChild<QObject *>("toolbarMoreMenu");
  check(menu, "more menu");
  for (int width : {1366, 1024, 800, 640, 480, 1100, 1916, 1920, 2560, 1024}) {
    w->resize(width, 760);
    frame();
    auto *path = item("navigationPathBar");
    fprintf(stderr, "window=%d path=%.1f\n", width, path->width());
    if (width >= 1400)
      check(path->width() >= 0.37 * width, "address squeezed by actions");
    int hidden = 0;
    for (auto *button : strip->childItems()) {
      // Delegates are siblings of the non-rendering repeater.
      if (button->inherits("QQuickRepeater") && button->width() == 0 &&
          button->height() == 0 && button->childItems().isEmpty())
        continue;
      if (!button->isVisible()) {
        if (button->property("collapseOrder").isValid() &&
            button->property("inContext").toBool())
          ++hidden;
        continue;
      }
      if (!rect(strip).adjusted(-1, -1, 1, 1).contains(rect(button))) {
        fprintf(stderr,
                "child %s %s %.1f,%.1f %.1fx%.1f strip %.1f,%.1f %.1fx%.1f\n",
                button->metaObject()->className(),
                qPrintable(button->objectName()), rect(button).x(),
                rect(button).y(), button->width(), button->height(),
                rect(strip).x(), rect(strip).y(), strip->width(),
                strip->height());
        w->grabWindow().save("/work/clipped.png");
      }
      check(rect(strip).adjusted(-1, -1, 1, 1).contains(rect(button)),
            "toolbar clipping");
      check(qAbs(rect(button).top() - rect(strip).top()) < 1, "extra row");
    }
    fprintf(stderr, "width=%d strip=%.1f hidden=%d menu=%d\n", width,
            strip->width(), hidden, menu->property("count").toInt());
    check((hidden > 0) == more->isVisible() &&
              menu->property("count").toInt() == hidden,
          "menu membership");
    check(w->grabWindow().save(QString("/work/bar-%1.png").arg(width)),
          "frame");
    if (width == 800) {
      check(more->isVisible() && !journal->isVisible(), "journal overflow");
      click(more);
      check(QTest::qWaitFor([&] { return menu->property("opened").toBool(); }),
            "open more");
      frame();
      check(w->grabWindow().save("/work/more.png"), "more frame");
      auto *surface = menu->property("contentItem").value<QQuickItem *>();
      check(surface && rect(surface).right() >= rect(more).left() &&
                rect(surface).top() >= rect(more).bottom() - 1,
            "overflow anchor");
      auto journalSelected = [&] {
        auto *list = menu->property("contentItem").value<QQuickItem *>();
        auto *current =
            list ? list->property("currentItem").value<QQuickItem *>()
                 : nullptr;
        return current &&
               current->property("text") == journal->property("text");
      };
      for (int n = 0; n <= hidden && !journalSelected(); ++n)
        QTest::keyClick(w, Qt::Key_Down);
      check(journalSelected(), "keyboard reachability");
      QTest::keyClick(w, Qt::Key_Return);
      auto *dialog = w->findChild<QObject *>("recoveryDialog");
      check(dialog && QTest::qWaitFor(
                          [&] { return dialog->property("opened").toBool(); }),
            "journal");
      check(
          QTest::qWaitFor([&] { return !menu->property("visible").toBool(); }),
          "overflow closed");
      QTest::keyClick(w, Qt::Key_Escape);
      check(QTest::qWaitFor(
                [&] { return !dialog->property("visible").toBool(); }),
            "close");
    }
  }
  fprintf(stderr, "PASS footer toolbar\n");
  qApp->quit();
  return;
}
