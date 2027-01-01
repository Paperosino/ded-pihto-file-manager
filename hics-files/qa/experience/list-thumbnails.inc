if (qgetenv("FOOTER_MODE").startsWith("thumbs")) {
  const bool restart = qgetenv("FOOTER_MODE") == "thumbs-restart";
  auto *view = item("folderView");
  auto *menu = w->findChild<QObject *>("listThumbnailMenu");
  check(menu, "thumbnail size menu");
  auto size = [&] { return view->property("listThumbnailSize").toInt(); };
  auto height = [&] { return view->property("rowHeight").toInt(); };
  auto grid = view->property("iconSize").toInt();
  const auto scale = qgetenv("FOOTER_SCALE").toInt();
  auto ready = [&](int pixels) {
    const int expected = pixels * scale / 100;
    return QTest::qWaitFor([&] {
      auto *content = v->property("contentItem").value<QQuickItem *>();
      QQuickItem *img = nullptr;
      for (auto *r : content->childItems())
        if ((img = r->findChild<QQuickItem *>("listCachedThumbnail"))) break;
      return img && img->property("ready").toBool() && img->isVisible() &&
             size() == expected && (!expected || (img->width() == expected &&
                                                  img->height() == expected)) &&
             view->property("iconSize").toInt() == grid && height() >= expected;
    });
  };
  auto choose = [&](int pixels) {
    QQuickItem *choice = nullptr;
    for (int i = 0; i < menu->property("count").toInt(); ++i) {
      QQuickItem *entry = nullptr;
      if (QMetaObject::invokeMethod(menu, "itemAt", Q_RETURN_ARG(QQuickItem *, entry), Q_ARG(int, i)) &&
          entry && entry->objectName() == QString("listThumbnail%1").arg(pixels)) {
        choice = entry;
        break;
      }
    }
    check(choice, "menu item");
    check(QMetaObject::invokeMethod(choice, "click"), "choose size");
    check(ready(pixels), "live thumbnail geometry");
    frame();
  };
  if (!restart) {
    check(ready(0), "initial thumbnail");
    const auto normal = height();
    QTest::keyClick(w, Qt::Key_D, Qt::ControlModifier | Qt::AltModifier);
    check(QTest::qWaitFor([&] { return height() < normal; }), "compact rows");
    fprintf(stderr, "normal=%d compact=%d grid=%d\n", normal, height(), grid);
    for (int pixels : {32, 48, 64}) choose(pixels);
  } else {
    check(ready(64), "restored thumbnail");
    frame();
    check(w->grabWindow().save("/work/large.png"), "large capture");
    choose(0);
    check(height() < 48 * scale / 100, "restored compact rows");
    auto *grip = item("typeResizeHandle");
    auto *divider = grip->findChild<QQuickItem *>("columnDivider");
    check(divider && rect(divider).left() >= rect(item("headerTypeSlot")).right(),
          "type divider outside text");
    check(w->grabWindow().save("/work/compact.png"), "compact capture");
  }
  fprintf(stderr, "PASS footer thumbs restart=%d\n", restart);
  qApp->quit();
  return;
}
