if (qgetenv("FOOTER_MODE").startsWith("toolbar-")) {
  w->resize(1366, 760);
  frame();
  auto *editor = w->findChild<QObject *>("toolbarEditor");
  auto *registry = w->findChild<QObject *>("actionRegistry");
  auto *strip = item("actionToolbar");
  auto *select = item("selectionButton");
  auto *view = item("viewButton");
  auto *copy = item("copyFilesButton");
  auto *model = w->findChild<QObject *>("folderModel");
  auto require = [&](bool ok, const char *why) {
    if (!ok) {
      w->grabWindow().save("/work/failure.png");
      qWarning() << why << rect(strip) << rect(select) << rect(view)
                 << rect(copy);
    }
    check(ok, why);
  };
  require(editor && registry && model, "toolbar objects");
  auto saved = [&] {
    QString encoded;
    require(QMetaObject::invokeMethod(model, "toolbarProfile",
                                      Q_RETURN_ARG(QString, encoded)),
            "profile read");
    return QJsonDocument::fromJson(encoded.toUtf8()).object();
  };
  auto open = [&] {
    QVariant result;
    require(QMetaObject::invokeMethod(
                registry, "dispatch", Q_RETURN_ARG(QVariant, result),
                Q_ARG(QVariant, QString("editToolbar"))) &&
                result.toBool(),
            "registry route");
    require(
        QTest::qWaitFor([&] { return editor->property("opened").toBool(); }),
        "editor opened");
    frame();
  };
  auto apply = [&] {
    click(item("toolbarApply"));
    require(
        QTest::qWaitFor([&] { return !editor->property("visible").toBool(); }),
        "apply");
    frame();
  };
  auto find = [&](const QString &name) {
    auto walk = [&](auto &&self, QQuickItem *node) -> QQuickItem * {
      if (node->objectName() == name)
        return node;
      for (auto *child : node->childItems())
        if (auto *result = self(self, child))
          return result;
      return nullptr;
    };
    auto *row = walk(walk, item("toolbarRows"));
    require(row && row->isVisible() &&
                rect(item("toolbarRows")).contains(rect(row).center()),
            qPrintable(name));
    return row;
  };
  auto drag = [&](QString src, QString dst) {
    auto a = rect(find("toolbarDrag-" + src)).center().toPoint();
    auto b = rect(find("toolbarDrag-" + dst)).center().toPoint();
    QTest::mousePress(w, Qt::LeftButton, Qt::NoModifier, a);
    QTest::mouseMove(w, (a + b) / 2);
    QTest::mouseMove(w, b);
    QTest::mouseRelease(w, Qt::LeftButton, Qt::NoModifier, b);
    frame();
  };
  auto verify = [&] {
    // Measure the spring only after all ordered actions fit outside overflow.
    w->resize(3840, 900);
    frame();
    auto profile = saved();
    auto small = profile.value("small").toObject();
    auto full = profile.value("full").toObject();
    auto order = small.value("order").toArray().toVariantList();
    require(
        profile.value("compact").toBool() && order.size() >= 3 &&
            order.at(0) == "#edit" && order.at(1) == "copyFilesButton" &&
            order.at(2) == "copyToButton" &&
            order.indexOf("viewButton") < order.indexOf("selectionButton") &&
            order.indexOf("|1") == order.indexOf("viewButton") + 1 &&
            !small.value("labels").toBool() && full.value("labels").toBool() &&
            full.value("hidden").toArray().contains("#edit"),
        "two saved layouts");
    fprintf(stderr, "strip=%.1f copy=%d/%.1f view=%d/%.1f select=%d/%.1f gap=%.1f\n",
            strip->width(), copy->isVisible(), copy->x(), view->isVisible(), view->x(),
            select->isVisible(), select->x(), select->x() - view->x() - view->width());
    require(copy->isVisible() && select->isVisible() && view->isVisible() &&
                copy->x() < view->x() && view->x() < select->x() &&
                select->x() - view->x() - view->width() > 50,
            "real ordered buttons and flexible space");
  };
  if (qgetenv("FOOTER_MODE").startsWith("toolbar-move")) {
    const bool restart = qgetenv("FOOTER_MODE") == "toolbar-move-restart";
    auto *places = item("placesButton");
    auto *nav = item("navigationToolbar");
    if (!restart) {
      open();
      click(find("toolbarTransfer-viewButton"));
      click(find("toolbarTransfer-placesButton"));
      apply();
    }
    auto verifyParents = [&] {
      require(view->parentItem() == nav && places->parentItem() == strip &&
              view->isVisible() && places->isVisible() &&
              rect(nav).contains(rect(view)) && rect(strip).contains(rect(places)),
              "move between toolbars");
    };
    verifyParents();
    const auto checked = places->property("checked").toBool();
    click(places);
    require(places->property("checked").toBool() != checked, "places action");
    click(places);
    click(view);
    require(view->property("checked").toBool(), "view menu");
    auto *popup = w->findChild<QObject *>("viewMenu");
    require(popup && QTest::qWaitFor([&] { return popup->property("opened").toBool(); }), "menu open");
    QTest::keyClick(w, Qt::Key_Escape);
    frame();
    require(QTest::qWaitFor([&] { return !popup->property("visible").toBool(); }), "menu closes");
    frame();
    require(w->grabWindow().save("/work/moved.png"), "capture");
    w->resize(640, 600);
    frame();
    require(view->parentItem() == strip && view->isVisible() &&
            rect(strip).contains(rect(view)) && item("navigationPathBar")->width() > 200,
            "narrow fallback");
    w->resize(1366, 760);
    frame();
    verifyParents();
    if (restart) {
      open();
      click(find("toolbarTransfer-placesButton"));
      click(find("toolbarTransfer-viewButton"));
      apply();
      require(view->parentItem() == strip && places->parentItem() == nav,
              "reverse transfer");
    }
    fprintf(stderr, "PASS footer transfer restart=%d\n", restart);
    qApp->quit();
    return;
  }
  if (qgetenv("FOOTER_MODE").startsWith("toolbar-preset")) {
    const bool restart = qgetenv("FOOTER_MODE") == "toolbar-preset-restart";
    // Keep the Copy button outside overflow when comparing restored layouts.
    w->resize(2560, 900);
    frame();
    auto presetButton = [&](const QString &key) {
      auto walk = [&](auto &&self, QQuickItem *node) -> QQuickItem * {
        if (node->isVisible() && node->objectName() == key) return node;
        for (auto *child : node->childItems())
          if (auto *result = self(self, child)) return result;
        return nullptr;
      };
      auto *button = walk(walk, w->contentItem());
      require(button, qPrintable(key));
      return button;
    };
    open();
    if (!restart) {
      click(find("toolbarToggle-#edit"));
      click(item("toolbarNavigation"));
      click(find("toolbarToggle-placesButton"));
      click(item("toolbarPresets"));
      auto *field = item("toolbarPresetName");
      auto *save = item("toolbarPresetSave");
      require(!save->isEnabled(), "empty name");
      field->setProperty("text", QString("  Работа  "));
      frame();
      field->forceActiveFocus();
      QTest::keyClick(w, Qt::Key_Enter);
      frame();
      require(field->hasActiveFocus() && field->property("text").toString().isEmpty(),
              "preset saved by keypad");
      field->setProperty("text", QString("Работа"));
      frame();
      require(!save->isEnabled(), "duplicate name");
      require(w->grabWindow().save("/work/presets.png"), "profiles frame");
      click(item("toolbarPresets"));
      click(item("toolbarReset"));
      apply();
      require(copy->isVisible() && item("placesButton")->isVisible(), "default restored");
      require(saved()["presets"].toArray().size() == 1, "saved snapshot");
    } else {
      click(item("toolbarPresets"));
      click(presetButton("toolbarLoad-0"));
      apply();
      require(!copy->isVisible() && !item("placesButton")->isVisible(), "load both panels");
      open();
      click(item("toolbarPresets"));
      click(presetButton("toolbarRemove-0"));
      apply();
      require(saved()["presets"].toArray().isEmpty() && !item("placesButton")->isVisible(),
              "remove without resetting active layout");
    }
    fprintf(stderr, "PASS footer named layouts restart=%d\n", restart);
    qApp->quit();
    return;
  }
  if (qgetenv("FOOTER_MODE").startsWith("toolbar-nav")) {
    w->resize(1920, 900);
    frame();
    const bool restart = qgetenv("FOOTER_MODE") == "toolbar-nav-restart";
    if (!restart) {
      open();
      click(item("toolbarNavigation"));
      click(find("toolbarToggle-placesButton"));
      drag("homeButton", "backButton");
      click(item("toolbarRowsMode"));
      click(item("toolbarPathWidth"));
      drag("navigationPathBar", "forwardButton");
      click(item("toolbarDivider"));
      click(item("toolbarSpace"));
      require(w->grabWindow().save("/work/navigation.png"), "capture");
      apply();
    }
    const auto nav = saved()["small"].toObject()["navigation"].toObject();
    require(nav["percent"].toInt() == 45 && nav["rows"].toInt() == 1 &&
            nav["order"].toArray().size() == 9, "navigation profile");
    require(!item("placesButton")->isVisible() &&
            rect(item("homeButton")).right() < rect(item("backButton")).left(),
            "navigation order and visibility");
    require(rect(item("navigationPathBar")).right() < rect(item("forwardButton")).left(), "address moved");
    require(item("navigationPathBar")->width() > 840, "address reservation");
    require(w->grabWindow().save("/work/navigation-result.png"), "layout");
    if (restart) {
      open();
      click(item("toolbarNavigation"));
      click(item("toolbarRowsMode"));
      apply();
      require(rect(strip).top() >= rect(item("navigationToolbar")).bottom(), "two rows");
      open();
      click(item("toolbarReset"));
      apply();
      require(item("placesButton")->isVisible() &&
              rect(item("backButton")).right() < rect(item("homeButton")).left(),
              "restore navigation defaults");
    }
    fprintf(stderr, "PASS footer navigation restart=%d\n", restart);
    qApp->quit();
    return;
  }
  if (qgetenv("FOOTER_MODE") == "toolbar-edit") {
    open();
    require(w->grabWindow().save("/work/editor.png"), "editor frame");
    auto *preview = item("toolbarLivePreview");
    const int count = preview->property("count").toInt();
    require(count > 0 && preview->isVisible(), "live toolbar preview");
    click(item("toolbarClear"));
    require(preview->property("count").toInt() == 0 && strip->isVisible(), "isolated empty draft");
    click(item("toolbarFull"));
    require(preview->property("count").toInt() == count, "independent full preview");
    click(item("toolbarClear"));
    click(item("toolbarResetSelected"));
    require(preview->property("count").toInt() == count, "reset full layout");
    click(item("toolbarCompact"));
    require(preview->property("count").toInt() == 0, "compact draft preserved");
    click(item("toolbarResetSelected"));
    require(preview->property("count").toInt() == count, "reset compact layout");
    drag("viewButton", "selectionButton");
    click(item("toolbarSpace"));
    drag("|1", "selectionButton");
    drag("selectionButton", "|1");
    drag("#edit", "#view");
    click(item("toolbarFull"));
    click(find("toolbarToggle-#edit"));
    click(item("toolbarLabels"));
    click(item("toolbarLabels"));
    apply();
    require(!copy->isVisible() &&
                !item("newFolderButton")->property("compact").toBool(),
            "group hidden with labels");
    open();
    click(item("toolbarCompact"));
    apply();
    verify();
    require(w->grabWindow().save("/work/ordered.png"), "ordered frame");
    w->resize(640, 600);
    frame();
    require(item("toolbarMore")->isVisible(), "edited overflow");
    require(w->grabWindow().save("/work/narrow.png"), "narrow frame");
  } else {
    verify();
    open();
    click(item("toolbarClear"));
    apply();
    require(!strip->isVisible() && item("applicationMenuButton")->isVisible(),
            "empty toolbar");
    click(item("applicationMenuButton"));
    auto *menu = w->findChild<QObject *>("applicationMenu");
    require(menu && QTest::qWaitFor(
                        [&] { return menu->property("opened").toBool(); }),
            "menu from empty");
    QObject *command = nullptr;
    for (auto *obj : menu->findChildren<QObject *>())
      if (obj->property("actionId").toString() == "editToolbar")
        command = obj;
    require(command && command->property("enabled").toBool() &&
                QMetaObject::invokeMethod(command, "triggered"),
            "customize from menu");
    require(
        QTest::qWaitFor([&] { return editor->property("opened").toBool(); }),
        "reopen empty");
    click(item("toolbarReset"));
    apply();
    require(strip->isVisible() && select->isVisible() &&
                select->x() < view->x() && view->x() < copy->x(),
            "defaults");
    open();
    click(item("toolbarCatalog"));
    frame();
    auto *first =
        item("toolbarRows")->property("currentItem").value<QQuickItem *>();
    require(first, "catalog has commands");
    const auto key = first->property("key").toString();
    require(key.startsWith('@') && key.size() > 1, "catalog command id");
    click(find("toolbarToggle-" + key));
    apply();
    int matches = 0;
    for (auto *button : strip->childItems())
      if (button->objectName() == key &&
          button->property("inContext").toBool() &&
          !button->property("text").toString().isEmpty() &&
          (button->isVisible() || item("toolbarMore")->isVisible()))
        ++matches;
    require(matches == 1, "one registered command");
    open();
    click(item("toolbarReset"));
    apply();
    open();
    click(item("toolbarClear"));
    QTest::keyClick(w, Qt::Key_Escape);
    require(QTest::qWaitFor(
                [&] { return !editor->property("visible").toBool(); }) &&
                strip->isVisible(),
            "cancel draft");
  }
  fprintf(stderr, "PASS footer %s\n", qgetenv("FOOTER_MODE").constData());
  qApp->quit();
  return;
}
