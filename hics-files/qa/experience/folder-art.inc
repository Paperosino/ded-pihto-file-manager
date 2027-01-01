if (qgetenv("FOOTER_MODE").startsWith("art")) {
  const auto mode = qgetenv("FOOTER_MODE");
  auto *model = item("folderView")->property("activeDirectoryModel").value<QObject *>();
  check(model, "model");
  w->resize(1366, 768);
  frame();
  auto button = [&](const char *name, int n) {
    auto *menu = w->findChild<QObject *>(name);
    QQuickItem *option = nullptr;
    check(menu && QMetaObject::invokeMethod(menu, "itemAt", Q_RETURN_ARG(QQuickItem *, option),
                                             Q_ARG(int, n)) && option, name);
    check(QMetaObject::invokeMethod(option, "click"), "menu activation");
    frame();
    return option;
  };
  auto current = [&](const char *leaf, bool grid = false) -> QQuickItem * {
    auto *viewport = w->findChild<QQuickItem *>(grid ? "gridViewport" : "listViewport");
    if (!viewport) return nullptr;
    for (auto *r : viewport->property("contentItem").value<QQuickItem *>()->childItems())
      if (r->isVisible() && r->property("entryUri").toString().endsWith(QString("/") + leaf))
        return r;
    return nullptr;
  };
  auto wait = [&](const char *leaf) {
    check(QTest::qWaitFor([&] {
      return !model->property("busy").toBool() && !model->property("refreshing").toBool()
             && current(leaf);
    }), leaf);
    frame();
  };
  auto album = [&] {
    check(QMetaObject::invokeMethod(model, "openRow", Q_ARG(int, 0)), "open");
    wait("image.png");
    struct statvfs fs{};
    check(statvfs("/work/home/album", &fs) == 0 && (fs.f_flag & ST_RDONLY), "read only");
  };
  auto back = [&] {
    check(QMetaObject::invokeMethod(model, "goUp"), "up");
    wait("album");
  };
  auto glyph = [&](QString symbol) {
    auto *i = current("album")->findChild<QQuickItem *>("folderListGlyph");
    check(i && i->isVisible() && i->property("symbol").toString() == symbol, "symbol");
    return i->property("color").value<QColor>();
  };
  auto cover = [&](bool grid) {
    check(QTest::qWaitFor([&] {
      auto *r = current("album", grid);
      auto *i = r ? r->findChild<QQuickItem *>(grid ? "gridCachedThumbnail" : "listCachedThumbnail") : nullptr;
      return i && i->isVisible() && i->opacity() >= 0.999 && i->property("ready").toBool() &&
             i->property("entryId").toString() == "file:///work/home/album/image.png" &&
             rect(r).adjusted(-1,-1,1,1).contains(rect(i)) && i->width() > 0
             && (!grid || i->height() >= item("folderView")->property("iconSize").toInt());
    }, 10000), grid ? "grid cover" : "list cover");
    frame();
  };
  auto capture = [&](QString name) {
    check(QTest::qWaitFor([&] {
      auto running = QQmlProperty::read(item("folderView"), "folderFlight.running");
      return running.isValid() && !running.toBool();
    }), "navigation settled");
    frame();
    check(w->grabWindow().save("/work/" + name + ".png"), "art capture");
  };
  wait("album");
  if (mode == "art") {
    const auto original = glyph("folder");
    album();
    button("folderArtMenu", 2);
    button("folderArtMenu", 5);
    back();
    check(glyph("folder_special") != original, "custom color");
    capture("symbol");
    album();
    check(QMetaObject::invokeMethod(model, "selectRow", Q_ARG(int, 0), Q_ARG(int, 0)), "select");
    frame();
    button("folderArtMenu", 7);
    back();
    cover(false);
    capture("cover");
  } else if (mode == "art-restart") {
    cover(false);
    auto *light = button("colorSchemeMenu", 1);
    check(QTest::qWaitFor([&] { return light->property("checked").toBool(); }), "theme");
    QTest::keyClick(w, Qt::Key_1, Qt::ControlModifier);
    cover(true);
    capture("light");
    QTest::keyClick(w, Qt::Key_2, Qt::ControlModifier);
    wait("album");
    album();
    button("folderArtMenu", 8);
    back();
    glyph("folder");
  } else {
    glyph("folder");
    QString json;
    check(QMetaObject::invokeMethod(model, "folderArt", Q_RETURN_ARG(QString, json)) &&
          json == "{}", "reset persisted");
  }
  fprintf(stderr, "PASS footer %s\n", mode.constData());
  qApp->quit();
  return;
}
