if (qgetenv("FOOTER_MODE") == "toolbar" || qgetenv("FOOTER_MODE") == "rtl-toolbar") {
  const bool rtl = qgetenv("FOOTER_MODE") == "rtl-toolbar";
  check((QGuiApplication::layoutDirection() == Qt::RightToLeft) == rtl &&
            w->property("mirrored").toBool() == rtl, "toolbar direction");
  auto logicalX = [&](qreal x) { return rtl ? w->width() - x : x; };
  auto *strip = item("actionToolbar");
  auto *more = item("toolbarMore");
  auto *journal = item("recoveryButton");
  auto *menu = w->findChild<QObject *>("toolbarMoreMenu");
  check(menu, "more menu");
  const QList<QStringList> groups = {
      {"selectionButton", "viewButton", "sortSlot", "openMenuButton"},
      {"copyFilesButton", "copyToButton", "pasteFilesButton", "moveToButton", "renameButton"},
      {"newFolderButton", "newFileButton", "globalSearchButton", "filterButton"},
      {"splitPanelButton", "pairNavigationButton", "copyToOtherPanelButton", "propertiesButton"},
      {"collectionButton", "trashButton", "recoveryButton", "refreshFilesButton"}};
  auto *layer = item("toolbarGroupLines");
  auto checkGroups = [&] {
    QList<qreal> boundaries;
    for (auto *line : layer->childItems()) {
      if (line->objectName() != "toolbarGroupDivider" || !line->isVisible())
        continue;
      check(line->width() == 1 && line->height() > 0 && !line->activeFocusOnTab(),
            "decorative separator");
      boundaries.append(logicalX(rect(line).center().x()));
    }
    const auto actual = boundaries.size();
    qreal previous = -1;
    for (const auto &group : groups) {
      bool first = true;
      for (const auto &key : group) {
        auto *button = strip->findChild<QQuickItem *>(key, Qt::FindDirectChildrenOnly);
        if (!button || !button->isVisible())
          continue;
        const auto bounds = rect(button);
        const auto leading = logicalX(rtl ? bounds.right() : bounds.left());
        check(previous < leading, "toolbar command order");
        if (first && previous >= 0) {
          check(!boundaries.isEmpty() && boundaries.first() > previous &&
                    boundaries.first() < leading, "missing or overlapping separator");
          boundaries.removeFirst();
        }
        first = false;
        previous = logicalX(rtl ? bounds.left() : bounds.right());
      }
    }
    check(boundaries.isEmpty(), "trailing separator or empty group");
    if (w->width() == 2560)
      check(actual == 4, "all five groups");
    fprintf(stderr, "visible separators=%d\n", int(actual));
  };
  for (int width : {1366, 1024, 800, 640, 480, 1100, 1916, 1920, 2560, 1024}) {
    w->resize(width, 760);
    frame();
    auto *path = item("navigationPathBar");
    fprintf(stderr, "window=%d path=%.1f\n", width, path->width());
    if (width >= 1400)
      check(path->width() >= 0.37 * width, "address squeezed by actions");
    checkGroups();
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
