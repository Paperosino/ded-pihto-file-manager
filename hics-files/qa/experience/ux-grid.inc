if (qgetenv("FOOTER_MODE").startsWith("ux-grid")) {
  check((QGuiApplication::layoutDirection() == Qt::RightToLeft) == qgetenv("FOOTER_MODE").endsWith("rtl"), "direction");
  QTest::keyClick(w, Qt::Key_1, Qt::ControlModifier);
  auto *grid = item("gridViewport");
  check(QTest::qWaitFor([&] { return grid->isVisible() && grid->property("count").toInt() == 6; }), "grid");
  for (int width : {760, 1100}) {
    w->resize(width, width == 760 ? 520 : 760);
    frame();
    QSet<QString> captions;
    for (auto *r : grid->property("contentItem").value<QQuickItem *>()->childItems()) {
      if (!r->isVisible() || r->property("entryUri").toString().isEmpty()) continue;
      for (auto *c : r->findChildren<QQuickItem *>("cutVisualName")) {
        if (!c->isVisible()) continue;
        auto text = c->property("text").toString();
        fprintf(stderr, "%d %s\n", width, qPrintable(text));
        check(c->property("contentHeight").toReal() <= c->height()+1 &&
                  c->property("contentWidth").toReal() <= c->width()+1 &&
                  rect(grid).contains(rect(c)), "unclipped caption");
        auto name = r->property("name").toString();
        check(text.contains("👩") == text.contains("💻") && !text.contains("👩\u2069\n"), "intact emoji");
        auto clean = text.remove(QChar(0x2068)).remove(QChar(0x2069)).remove('\n');
        auto suffix = name.contains(".tar.gz") ? ".tar.gz" : name.contains(".txt") ? ".txt" : ".pdf";
        check(clean.endsWith(suffix) && clean.contains(name.contains("-3") ? "3" : "2"),
              "extension and distinguishing digit");
        captions.insert(clean);
      }
    }
    check(w->grabWindow().save(QString("/work/grid-%1.png").arg(width)), "frame");
    check(captions.size() == 6, "distinct captions");
  }
  w->resize(1366, 800);
  frame();
  auto *pane = item("folderView");
  QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
  frame();
  const auto current = grid->property("currentIndex").toInt();
  const int pixels[] = {32, 44, 56, 72, 88, 128};
  const int minimum[] = {88, 104, 120, 140, 160, 208};
  for (int level : {1, 0, 1, 2, 3, 4, 5}) {
    auto *button = item(level < pane->property("zoomLevel").toInt() ? "statusZoomOut" : "statusZoomIn");
    check(button->isVisible() && button->isEnabled() && button->width() >= 24 &&
          button->height() >= 24 && rect(button).left() >= 0 && rect(button).right() <= w->width(), "zoom target");
    click(button);
    frame();
    fprintf(stderr, "zoom=%d icon=%d cell=%g selected=%d\n", level, pane->property("gridPixels").toInt(),
            grid->property("cellWidth").toReal(), pane->property("selectionCount").toInt());
    check(pane->property("gridPixels").toInt() == pixels[level] &&
          grid->property("cellWidth").toReal() >= minimum[level] &&
          grid->property("currentIndex").toInt() == current &&
          pane->property("selectionCount").toInt() == 6, "grid scale and state");
    check(w->grabWindow().save(QString("/work/zoom-%1.png").arg(level)), "zoom frame");
  }
  fprintf(stderr, "PASS footer ux-grid\n");
  qApp->quit();
  return;
}
if (qgetenv("FOOTER_MODE").startsWith("ux-views")) {
  auto *view = item("folderView");
  check((QGuiApplication::layoutDirection() == Qt::RightToLeft) == qgetenv("FOOTER_MODE").endsWith("rtl"), "view direction");
  bool passed = true;
  auto labels = [&] {
    QList<QQuickItem *> found;
    auto collect = [&](auto &&self, QQuickItem *i) -> void {
      if (!i->isVisible() || i->opacity() < 0.999) return;
      if (i->objectName() == "cutVisualName" && rect(view).contains(rect(i).center()))
        found.append(i);
      for (auto *child : i->childItems()) self(self, child);
    };
    if (view->property("mode").toString() == "gallery") {
      if (auto *ribbon = view->findChild<QQuickItem *>("galleryRibbon"))
        collect(collect, ribbon);
    } else collect(collect, view);
    return found;
  };
  int key = Qt::Key_2;
  for (auto name : {"list", "columns", "tree", "gallery"}) {
    w->resize(760, 520);
    frame();
    QTest::keyClick(w, Qt::Key(key++), Qt::ControlModifier);
    check(QTest::qWaitFor([&] {
      return view->property("mode").toString() == name &&
             !view->property("switching").toBool() && labels().size() == 2;
    }), name);
    for (int width : {760, 1100}) {
      w->resize(width, width == 760 ? 520 : 760);
      frame();
      QSet<QString> digits;
      if (QString(name) == "gallery" && width == 1100) {
        auto fullName = [&](auto &&self, QQuickItem *i) -> bool {
          if (!i->isVisible()) return false;
          if (i->objectName() == "cutVisualName" &&
              i->property("text").toString().contains("для проверки различимости версии-") &&
              !i->property("truncated").toBool()) return true;
          for (auto *child : i->childItems()) if (self(self, child)) return true;
          return false;
        };
        check(fullName(fullName, view), "full gallery name");
      }
      check(QTest::qWaitFor([&] { return labels().size() == 2; }), "visible names");
      for (auto *i : labels()) {
        auto text = i->property("text").toString().remove(QChar(0x2068)).remove(QChar(0x2069));
        fprintf(stderr, "%s %d clipped=%d %s\n", name, width,
                i->property("truncated").toBool(), qPrintable(text));
        if (!i->property("truncated").toBool() && text.endsWith(".tar.gz"))
          for (auto d : {"2", "3"})
            if (text.contains(d)) digits.insert(d);
      }
      passed &= digits.size() == 2;
      check(w->grabWindow().save(QString("/work/%1-%2.png").arg(name).arg(width)), "view frame");
    }
  }
  check(passed, "distinguish middle versions");
  fprintf(stderr, "PASS footer ux-views\n");
  qApp->quit();
  return;
}
