if (qgetenv("FOOTER_MODE") == "ux-contexts") {
  w->resize(1366, 760);
  frame();
  auto find = [&](auto &&self, QQuickItem *node, const QString &name) -> QQuickItem * {
    if (!node->isVisible()) return nullptr;
    if (node->objectName() == name) return node;
    for (auto *child : node->childItems())
      if (auto *result = self(self, child, name)) return result;
    return nullptr;
  };
  auto visible = [&](const char *name) {
    auto *node = find(find, w->contentItem(), name);
    check(node && node->isEnabled(), name);
    return node;
  };
  auto launch = [&](QQuickItem *source, const char *name, bool keyboard = false) {
    fprintf(stderr, "open %s %d\n", name, keyboard);
    if (keyboard) {
      source->forceActiveFocus();
      QTest::keyClick(w, Qt::Key_Menu);
    } else {
      auto point = rect(source).center().toPoint();
      check(QRect({}, w->size()).contains(point), "source in window");
      QTest::mouseMove(w, point);
      QTest::mouseClick(w, Qt::RightButton, Qt::NoModifier, point);
    }
    QObject *popup = nullptr;
    check(QTest::qWaitFor([&] {
      for (auto *obj : w->findChildren<QObject *>(name))
        if (obj->property("opened").toBool()) {
          popup = obj;
          return true;
        }
      return false;
    }), name);
    frame();
    if (popup->objectName() == "placeMenu") {
      check(!find(find, w->contentItem(), "moveBookmarkDown"), "home is not a bookmark");
      check(popup->property("height").toReal() < w->height() / 2, "no empty bookmark rows");
    }
    if (popup->objectName() == "headerColumnsMenu")
      check(item("folderView")->property("contextMenuShowing").toBool(), "pane menu guard");
    auto *plate = popup->property("background").value<QQuickItem *>();
    check(plate && QRectF({}, w->size()).adjusted(-1,-1,1,1).contains(rect(plate)),
          "menu fits");
    if (popup->objectName() == "placeMenu")
      check(rect(plate).adjusted(-12,-12,12,12).contains(rect(source).center()),
            "place popup anchored to click");
    check(w->grabWindow().save(QString("/work/%1-%2.png").arg(name).arg(keyboard)),
          "context frame");
    return popup;
  };
  auto closed = [&](QObject *popup, QQuickItem *owner) {
    check(QTest::qWaitFor([&] { return !popup->property("visible").toBool(); }), "closed");
    frame();
    if (!owner->hasActiveFocus())
      fprintf(stderr, "wanted %s got %s\n", qPrintable(owner->objectName()),
              w->activeFocusItem() ? qPrintable(w->activeFocusItem()->objectName()) : "-");
    check(owner->hasActiveFocus(), "focus returned");
  };
  auto escape = [&](const char *source, const char *name, const char *owner) {
    auto *popup = launch(visible(source), name);
    QTest::keyClick(w, Qt::Key_Escape);
    closed(popup, visible(owner));
  };
  escape("headerName", "headerColumnsMenu", "headerName");
  auto *pane = item("folderView");
  const auto before = pane->property("showOwners").toBool();
  for (int step = 0; step < 2; ++step) {
    auto *heading = visible("headerName");
    auto *menu = launch(heading, "headerColumnsMenu", step == 0);
    auto *toggle = visible("headerOwners");
    check(toggle->property("checked").toBool() == pane->property("showOwners").toBool(),
          "column state");
    click(toggle);
    closed(menu, heading);
    check(pane->property("showOwners").toBool() == (step ? before : !before),
          "owner column toggled");
  }
  escape("place-home", "placeMenu", "placesList");
  escape("placesSearch", "placesSearchTextMenu", "placesSearch");
  pane->forceActiveFocus();
  QTest::keyClick(w, Qt::Key_T, Qt::ControlModifier);
  check(QTest::qWaitFor([&] { return find(find, w->contentItem(), "locationTab1") != nullptr; }),
        "new tab");
  frame();
  escape("locationTab0", "locationTabMenu", "locationTab0");
  fprintf(stderr, "PASS footer ux-contexts\n");
  qApp->quit();
  return;
}
