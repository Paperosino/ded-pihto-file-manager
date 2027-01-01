if (qgetenv("FOOTER_MODE").startsWith("ux-gallery")) {
  const auto mode = qgetenv("FOOTER_MODE");
  w->resize(1366, 800);
  frame();
  auto *pane = item("folderView");
  auto change = [&](Qt::Key key, const char *name) {
    QTest::keyClick(w, key, Qt::ControlModifier);
    check(QTest::qWaitFor([&] {
      return pane->property("mode").toString() == name &&
             !pane->property("switching").toBool();
    }), name);
    frame();
  };
  if (mode == "ux-gallery-tree") {
    change(Qt::Key_4, "tree");
    auto *tree = item("treeViewport");
    check(QTest::qWaitFor([&] { return tree->property("count").toInt() == 146; }), "tree root");
    frame();
    auto *content = tree->property("contentItem").value<QQuickItem *>();
    auto twisty = [&] {
      for (auto *row : content->childItems())
        if (auto *hit = row->findChild<QQuickItem *>("treeTwisty-0"); hit && hit->isVisible())
          return hit;
      return static_cast<QQuickItem *>(nullptr);
    };
    check(twisty(), "folder disclosure");
    auto point = rect(twisty()).center();
    point.rx() += 92;
    QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier, point.toPoint());
    frame();
    auto selected = [&] {
      return tree->property("currentName").toString() == "album" &&
             tree->property("selectedCount").toInt() == 1;
    };
    check(selected() && tree->property("count").toInt() == 146, "select without expanding");
    click(twisty());
    check(QTest::qWaitFor([&] { return tree->property("count").toInt() == 147; }) &&
          selected(), "expand without selection change");
    frame();
    check(w->grabWindow().save("/work/tree.png"), "tree frame");
    check(twisty(), "expanded disclosure");
    click(twisty());
    check(QTest::qWaitFor([&] { return tree->property("count").toInt() == 146; }) &&
          selected(), "collapse without selection change");
    fprintf(stderr, "PASS footer ux-gallery tree\n");
    qApp->quit();
    return;
  }
  if (mode == "ux-gallery-columns") {
    change(Qt::Key_3, "columns");
    auto *hint = item("columnsNextStep");
    check(hint->isVisible() && hint->width() >= 200 &&
          rect(pane).contains(rect(hint).center()), "column hint");
    check(w->grabWindow().save("/work/columns.png"), "column frame");
    fprintf(stderr, "PASS footer ux-gallery columns\n");
    qApp->quit();
    return;
  }
  change(Qt::Key_5, "gallery");
  auto *gallery = item("galleryView");
  auto *first = item("galleryFirstImage");
  check(QTest::qWaitFor([&] { return first->isVisible() && first->isEnabled() &&
    gallery->property("entryName").toString() == "album"; }), "folder first");
  frame();
  check(w->grabWindow().save("/work/folder.png"), "folder frame");
  click(first);
  if (mode == "ux-gallery-none") {
    check(QTest::qWaitFor([&] { return !first->isVisible(); }) &&
          gallery->property("entryName").toString() == "album", "no image keeps folder");
  } else {
    check(QTest::qWaitFor([&] {
      return gallery->property("entryName").toString() == "z1.png";
    }), "first image after 145 text files");
    check(!first->isVisible(), "action hidden after selection");
    if (mode == "ux-gallery")
      check(QTest::qWaitFor([&] { return gallery->property("imageReady").toBool(); }),
            "visible image");
    else {
      check(QTest::qWaitFor([&] {
        for (auto *i : gallery->findChildren<QQuickItem *>())
          if (i->isVisible() && i->property("text").toString() ==
              QCoreApplication::translate("GalleryView", "Retry")) return true;
        return false;
      }) && !gallery->property("imageReady").toBool(), "broken image offers retry");
      bool decoded = false;
      for (auto *i : gallery->findChildren<QQuickItem *>())
        decoded |= i->isVisible() && i->property("text").toString() ==
                   QCoreApplication::translate("GalleryView", "The image could not be decoded.");
      check(decoded, "invalid header must not report pixel budget");
    }
  }
  frame();
  check(w->grabWindow().save("/work/result.png"), "gallery frame");
  fprintf(stderr, "PASS footer ux-gallery\n");
  qApp->quit();
  return;
}
