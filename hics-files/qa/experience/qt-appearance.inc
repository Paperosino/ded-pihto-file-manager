if (qgetenv("FOOTER_MODE").startsWith("qt-")) {
  const auto mode = qgetenv("FOOTER_MODE");
  const bool restart = mode.endsWith("-restart");
  const auto platform = QGuiApplication::platformName();
  fprintf(stderr, "platform=%s icons=%s\n", qPrintable(platform), qPrintable(QIcon::themeName()));
  check(platform == "wayland", "native platform");
  auto *action = item("qtAppearanceAction");
  auto *contrast = item("highContrastAction");
  auto toggle = [&](QQuickItem *option) {
    const bool old = option->property("checked").toBool();
    check(QMetaObject::invokeMethod(option, "click"), "toggle setting");
    check(QTest::qWaitFor([&] { return option->property("checked").toBool() != old &&
                                        option->isEnabled(); }), "setting applied");
    frame();
  };
  auto *view = item("folderView");
  const int height = view->property("rowHeight").toInt();
  check(action->property("checked").toBool() == restart, "saved appearance");
  if (!restart) toggle(action);
  check(height == view->property("rowHeight").toInt(), "stable geometry");
  auto glyph = [&]() -> QQuickItem * {
    for (auto *r : v->property("contentItem").value<QQuickItem *>()->childItems())
      if (r->property("isDirectory").toBool())
        return r->findChild<QQuickItem *>("folderListGlyph");
    return nullptr;
  };
  check(QTest::qWaitFor([&] {
    auto *icon = glyph() ? glyph()->findChild<QQuickItem *>("qtSystemIcon") : nullptr;
    return icon && icon->isVisible() && icon->width() > 0 &&
           icon->property("name").toString() == "folder-symbolic";
  }), "visible system folder");
  auto capture = [&](QString name) {
    frame();
    check(w->grabWindow().save("/work/" + name + ".png"), "capture");
  };
  if (restart) {
    check(contrast->property("checked").toBool(), "contrast persisted");
    toggle(contrast);
    toggle(action);
    check(!action->property("checked").toBool(), "back to HICS");
    capture("restored");
  } else {
    check(glyph()->property("color").value<QColor>() == QGuiApplication::palette().highlight().color(),
          "system highlight");
    capture("native");
    auto *menu = w->findChild<QObject *>("sortMenu");
    check(QMetaObject::invokeMethod(w, "openSortMenu"), "open menu");
    menu = w->findChild<QObject *>("sortMenu");
    check(menu && QTest::qWaitFor([&] { return menu->property("opened").toBool(); }), "sort menu");
    QTest::keyClick(w, Qt::Key_Down);
    capture("menu");
    QTest::keyClick(w, Qt::Key_Escape);
    check(QTest::qWaitFor([&] { return !menu->property("visible").toBool(); }), "dismiss");
    toggle(contrast);
    auto *header = item("headerName");
    header->forceActiveFocus();
    check(header->hasActiveFocus(), "keyboard focus");
    capture("focus");
    check(QMetaObject::invokeMethod(view, "focusContent"), "focus list");
    frame();
    auto *model = view->property("activeDirectoryModel").value<QObject *>();
    check(model && QMetaObject::invokeMethod(model, "selectRow", Q_ARG(int, 1), Q_ARG(int, 0)),
          "selection");
    QTest::keyClick(w, Qt::Key_Delete, Qt::ShiftModifier);
    check(QTest::qWaitFor([&] {
      auto *cancel = w->findChild<QQuickItem *>("permanentDeleteCancel");
      return cancel && cancel->hasActiveFocus() && cancel->isVisible();
    }), "modal cancel focus");
    capture("modal");
    QTest::keyClick(w, Qt::Key_Escape);
    check(QTest::qWaitFor([&] { return !w->property("anyModalOpen").toBool() && view->hasActiveFocus(); }),
          "modal focus restored");
    check(QFile::exists("/work/home/keep.txt"), "file preserved");
  }
  fprintf(stderr, "PASS footer %s\n", mode.constData());
  qApp->quit();
  return;
}
