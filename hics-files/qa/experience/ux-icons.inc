if (qgetenv("FOOTER_MODE") == "ux-icons") {
  QIcon::setThemeSearchPaths({"/work/data/icons"});
  QIcon::setThemeName("UXFixture");
  check(QIcon::hasThemeIcon("text-plain") && !QIcon::hasThemeIcon("application-pdf"), "test icon theme");
  w->resize(1366,800);
  frame();
  QTest::keyClick(w, Qt::Key_1, Qt::ControlModifier);
  auto *grid = item("gridViewport");
  auto row = [&](QString name) -> QQuickItem * {
    for (auto *r : grid->property("contentItem").value<QQuickItem *>()->childItems())
      if (r->isVisible() && r->property("entryUri").toString().endsWith("/" + name)) return r;
    return nullptr;
  };
  check(QTest::qWaitFor([&] { return row("album") && row("note.txt") && row("paper.pdf") &&
                                   row("shortcut") && row("photo.png"); }), "grid fixture");
  frame();
  auto glyph = [&](QString name) {
    auto *i = row(name)->findChild<QQuickItem *>("thumbnailFallbackGlyph");
    check(i, "fallback glyph");
    return i;
  };
  QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
  frame();
  auto *pane = item("folderView");
  const int cursor = grid->property("currentIndex").toInt();
  const auto initial = rect(row("photo.png"));
  check(pane->property("selectionCount").toInt() == 5, "select all before thumbnail");
  auto *file = glyph("note.txt");
  auto themed = [&] {
    auto *i = file->findChild<QQuickItem *>("qtSystemIcon");
    return i && i->isVisible() && i->property("name").toString() == "text-plain";
  };
  const bool ready = QTest::qWaitFor(themed);
  qWarning() << "mime icon" << file->property("documentIcon") << row("note.txt")->property("mime");
  check(ready, "theme supplies text icon");
  check(glyph("album")->property("filled").toBool() && !file->property("filled").toBool(),
        "folder fill differs from document");
  auto *fallback = glyph("paper.pdf");
  check(fallback->isVisible() && fallback->property("text").toString() ==
        fallback->property("symbol").toString(), "missing theme fallback");
  auto *link = row("shortcut")->findChild<QQuickItem *>("symbolicLinkBadge");
  check(link && link->isVisible() && rect(row("shortcut")).contains(rect(link).center()), "link badge");
  QQuickItem *photo = nullptr;
  check(QTest::qWaitFor([&] {
    photo = row("photo.png")->findChild<QQuickItem *>("gridCachedThumbnail");
    return photo && photo->property("ready").toBool() && photo->opacity() > 0.99;
  }), "thumbnail");
  frame();
  check(pane->property("selectionCount").toInt() == 5 &&
        cursor == grid->property("currentIndex").toInt() &&
        rect(row("photo.png")) == initial, "stable selection and thumbnail position");
  auto shot = w->grabWindow();
  check(shot.save("/work/icons.png"), "capture");
  auto center = shot.pixelColor((rect(file).center()*shot.devicePixelRatio()).toPoint());
  check(center.red()<20 && center.blue()>230 && center.green()>230, "theme pixels");
  const auto crop = shot.copy(rect(photo).toAlignedRect());
  QRect green;
  for (int y=0;y<crop.height();++y)
    for (int x=0;x<crop.width();++x) {
      auto c = crop.pixelColor(x,y);
      if (c.green()>220 && c.red()<40 && c.blue()<40) green |= QRect(x,y,1,1);
    }
  fprintf(stderr,"photo footprint %dx%d\n",green.width(),green.height());
  check(green.width() > 32 && qAbs(green.height()-green.width()*140.0/320) < 2, "photo aspect");
  fprintf(stderr,"PASS footer ux-icons\n");
  qApp->quit();
  return;
}
