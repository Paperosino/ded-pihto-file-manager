if (qgetenv("FOOTER_MODE").startsWith("center")) {
  const bool restart = qgetenv("FOOTER_MODE").endsWith("-restart");
  w->resize(1230, 880);
  frame();
  auto require = [&](bool ok, const char *why) {
    if (!ok) {
      w->grabWindow().save("/work/failure.png");
      qWarning() << why << w->activeFocusItem();
    }
    check(ok, why);
  };
  auto opened = [&](const char *name, bool visible = true) {
    auto *dialog = w->findChild<QObject *>(name);
    require(dialog && QTest::qWaitFor([&] {
      return dialog->property(visible ? "opened" : "visible").toBool() == visible;
    }), name);
    frame();
  };
  auto findControl = [&](const QString &name) {
    auto walk = [&](auto &&self, QQuickItem *node) -> QQuickItem * {
      if (!node->isVisible()) return nullptr;
      if (node->objectName() == name) return node;
      for (auto *child : node->childItems())
        if (auto *result = self(self, child)) return result;
      return nullptr;
    };
    QQuickItem *result = nullptr;
    require(QTest::qWaitFor([&] {
      result = walk(walk, item("settingsList"));
      return result && result->isEnabled() && rect(item("settingsList")).contains(rect(result).center());
    }), qPrintable(name));
    frame();
    return result;
  };
  auto searchFor = [&](QString text) {
    auto *query = item("settingsSearch");
    query->forceActiveFocus();
    require(query->setProperty("text", text), "settings query");
    frame();
  };
  auto single = item("singleClickOpenAction");
  auto boxes = item("selectionBoxesAction");
  auto hotkey = [&] {
    QTest::keyClick(w, Qt::Key_Comma, Qt::ControlModifier);
    opened("settingsCenter");
    require(item("settingsSearch")->hasActiveFocus(), "search focus");
  };
  auto dismiss = [&] {
    QTest::keyClick(w, Qt::Key_Escape);
    opened("settingsCenter", false);
  };
  require(v->property("count").toInt() == 0, "empty home");
  if (!restart) {
    auto *registry = w->findChild<QObject *>("actionRegistry");
    require(registry && QMetaObject::invokeMethod(registry, "dispatch", Q_ARG(QVariant, QString("editToolbar"))), "C01");
    opened("toolbarEditor");
    click(item("toolbarClear"));
    click(item("toolbarApply"));
    opened("toolbarEditor", false);
  }
  require(!item("actionToolbar")->isVisible(), "hidden toolbar");
  click(item("applicationMenuButton"));
  opened("applicationMenu");
  click(item("settingsMenuEntry"));
  opened("settingsCenter");
  require(w->grabWindow().save("/work/center.png"), "capture");
  searchFor("density");
  auto *field = item("settingsSearch");
  item("settingsChangedOnly")->forceActiveFocus();
  QTest::keyClick(w, Qt::Key_F, Qt::ControlModifier);
  require(field->hasActiveFocus() && field->property("selectedText") == "density",
          "refocus and select settings query");
  click(item("settingsSearchReset"));
  require(field->hasActiveFocus() && field->property("text").toString().isEmpty()
              && !item("settingsSearchReset")->isVisible(), "clear and keep focus");
  if (!restart) {
    w->resize(640, 620);
    frame();
    click(item("settingsSection"));
    auto locate = [&](auto &&self, QQuickItem *node) -> QQuickItem * {
      if (node->objectName() == "category_6") return node;
      for (auto *child : node->childItems())
        if (auto *hit = self(self, child)) return hit;
      return nullptr;
    };
    auto *last = locate(locate, w->contentItem());
    require(last, "category delegate");
    require(QTest::qWaitFor([&] { return last->isVisible(); }), "privacy choice");
    frame();
    click(last);
    frame();
    require(item("settingsList")->property("count").toInt() == 2, "privacy group");
    auto *mount = findControl("setting_autoMountRemovable");
    require(!mount->property("checked").toBool(), "mount off");
    auto *telemetry = findControl("setting_telemetryEnabled");
    require(!telemetry->property("checked").toBool(), "telemetry disabled");
    const auto disclosure = w->findChild<QObject *>("settingsCenter")->property("telemetryDisclosure").toString();
    require(disclosure.contains("hics-fm/crashes"), "report location");
    auto explained = [&](auto &&self, QQuickItem *node) -> bool {
      if (!node->isVisible()) return false;
      if (node->property("text").toString() == disclosure &&
          !node->property("truncated").toBool() &&
          rect(item("settingsList")).contains(rect(node))) return true;
      for (auto *child : node->childItems())
        if (self(self, child)) return true;
      return false;
    };
    require(explained(explained, item("settingsList")), "local reporting disclosure");
    require(w->grabWindow().save("/work/narrow.png"), "narrow frame");
    w->resize(1230, 880);
    frame();
    searchFor("density");
    auto *model = qmlEngine(v)->rootContext()->contextProperty("hicsPreferences").value<QObject *>();
    require(model && QMetaObject::invokeMethod(model, "requestDensity", Q_ARG(int, 1)) &&
            QTest::qWaitFor([&] { return !model->property("busy").toBool() &&
                                        model->property("density").toInt() == 1; }), "compact setting");
    frame();
    click(findControl("reset_density"));
    require(QTest::qWaitFor([&] { return !model->property("busy").toBool() &&
                                        model->property("density").toInt() == 0; }), "density reset");
    searchFor("highContrast");
    require(!findControl("setting_highContrast")->property("checked").toBool(), "contrast off");
    searchFor("showHidden");
    require(!findControl("setting_showHidden")->property("checked").toBool(), "hidden off");
  }
  searchFor("один клик");
  auto *toggle = findControl("setting_singleClickOpen");
  require(item("settingsList")->property("count").toInt() == 1 && !toggle->property("checked").toBool(), "synonym");
  if (!restart) {
    QTest::keyClick(w, Qt::Key_Return);
    require(toggle->hasActiveFocus(), "focused setting");
    QTest::keyClick(w, Qt::Key_Space);
    require(QTest::qWaitFor([&] { return single->property("checked").toBool() && single->isEnabled(); }), "local sync");
    click(item("settingsChangedOnly"));
    frame();
    require(item("settingsList")->property("count").toInt() == 1, "changed");
    require(w->grabWindow().save("/work/changed.png"), "changed frame");
    dismiss();
    require(QMetaObject::invokeMethod(single, "click"), "local toggle");
    require(QTest::qWaitFor([&] { return !single->property("checked").toBool() && single->isEnabled(); }), "local save");
    hotkey();
    searchFor("один клик");
    require(!findControl("setting_singleClickOpen")->property("checked").toBool(), "reverse sync");
    searchFor("галочки");
    click(findControl("setting_selectionBoxes"));
    require(QTest::qWaitFor([&] { return boxes->property("checked").toBool() && boxes->isEnabled(); }), "boxes");
    searchFor("один клик");
    click(findControl("setting_singleClickOpen"));
    click(findControl("reset_singleClickOpen"));
    require(QTest::qWaitFor([&] { return !single->property("checked").toBool() && single->isEnabled(); }) &&
            boxes->property("checked").toBool(), "isolated reset");
    click(item("settingsChangedOnly"));
    frame();
    require(item("settingsList")->property("count").toInt() == 0, "changed filter");
    dismiss();
    QTest::keyClick(w, Qt::Key_K, Qt::ControlModifier);
    require(QTest::qWaitFor([&] { return item("commandQuery")->hasActiveFocus(); }), "palette");
    item("commandQuery")->setProperty("text", "Настройки…");
    frame();
    QTest::keyClick(w, Qt::Key_Return);
    opened("settingsCenter");
    auto verifyIndex = [&] {
      opened("searchDialog");
      auto *usage = item("indexUsage");
      require(QTest::qWaitFor([&] {
        return usage->isVisible() && usage->property("text").toString().contains(".hics-noindex");
      }), "index settings explain exclusions");
      click(item("closeSearchDialog"));
      opened("searchDialog", false);
    };
    searchFor("исключения");
    click(findControl("setting_indexSettings"));
    verifyIndex();
    QTest::keyClick(w, Qt::Key_K, Qt::ControlModifier);
    require(QTest::qWaitFor([&] { return item("commandQuery")->hasActiveFocus(); }), "index palette");
    item("commandQuery")->setProperty("text", QCoreApplication::translate("SearchDialog", "Index settings"));
    frame();
    QTest::keyClick(w, Qt::Key_Return);
    verifyIndex();
    hotkey();
    searchFor("панель");
    click(findControl("setting_editToolbar"));
    opened("toolbarEditor");
    QTest::keyClick(w, Qt::Key_Escape);
    opened("toolbarEditor", false);
    hotkey();
    searchFor("контекст");
    click(findControl("setting_editContextMenus"));
    opened("contextEditor");
  } else {
    require(boxes->property("checked").toBool() && !single->property("checked").toBool(), "restart settings");
    searchFor("highContrast");
    require(!findControl("setting_highContrast")->property("checked").toBool(), "contrast preserved");
    searchFor("showHidden");
    require(!findControl("setting_showHidden")->property("checked").toBool(), "folder scope preserved");
    dismiss();
  }
  fprintf(stderr,"PASS footer center restart=%d\n",restart);
  qApp->quit();
  return;
}
