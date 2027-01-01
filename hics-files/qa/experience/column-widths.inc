if (qgetenv("FOOTER_MODE").startsWith("widths")) {
  const bool restart = qgetenv("FOOTER_MODE") == "widths-restart";
  const char *handles[] = {"nameResizeHandle", "sizeResizeHandle",
                           "modifiedResizeHandle", "typeResizeHandle"};
  const char *headers[] = {"headerNameSlot", "headerSizeSlot",
                           "headerModifiedSlot", "headerTypeSlot"};
  const char *cells[] = {"rowNameSlot", "fileSize", "fileModified", "fileType"};
  const int widths[] = {312, 116, 164, 174};
  w->resize(1366, 768);
  frame();
  check(QTest::qWaitFor([&] { return v->property("count").toInt() == 80; }),
        "width fixture");
  auto aligned = [&] {
    auto *content = v->property("contentItem").value<QQuickItem *>();
    check(content, "content");
    for (auto *r : content->childItems()) {
      if (!r->property("name").isValid() || r->property("index").toInt() != 0)
        continue;
      for (int i = 0; i < 4; ++i) {
        auto *cell = r->findChild<QQuickItem *>(cells[i]);
        check(cell && cell->isVisible(), cells[i]);
        auto h = rect(item(headers[i]));
        const QRectF c(cell->mapToScene(QPointF()), cell->size());
        fprintf(stderr, "%s header=%g,%g cell=%g,%g\n", cells[i],h.x(),h.width(),c.x(),c.width());
        check(qAbs(h.x() - c.x()) < 1 && qAbs(h.width() - c.width()) < 1,
              "header and row alignment");
      }
      return;
    }
    check(false, "first row");
  };
  for (int i = 0; i < 4; ++i) {
    auto *slot = item(headers[i]);
    if (!restart) {
      auto from = rect(item(handles[i])).center().toPoint();
      int delta = widths[i] - qRound(slot->width());
      QTest::mousePress(w, Qt::LeftButton, Qt::NoModifier, from);
      QTest::mouseMove(w, from + QPoint(delta / 2, 0));
      frame();
      QTest::mouseMove(w, from + QPoint(delta, 0));
      QTest::mouseRelease(w, Qt::LeftButton, Qt::NoModifier, from + QPoint(delta, 0));
      frame();
    }
    fprintf(stderr, "%s width=%g expected=%d\n", headers[i], slot->width(), widths[i]);
    check(qAbs(slot->width() - widths[i]) < 1, "column width");
    aligned();
  }
  w->resize(1916, 768);
  frame();
  aligned();
  for (int i = 0; i < 4; ++i)
    check(qAbs(item(headers[i])->width() - widths[i]) < 1, "kept after resize");
  check(w->grabWindow().save(restart ? "/work/reloaded.png" : "/work/resized.png"),
        "width capture");
  if (restart) {
    auto *grip = item(handles[0])->findChild<QQuickItem *>();
    for (auto *child : item(handles[0])->childItems())
      if (child->activeFocusOnTab()) grip = child;
    check(grip && grip->activeFocusOnTab(), "keyboard grip");
    grip->forceActiveFocus();
    QTest::keyClick(w, Qt::Key_Right);
    frame();
    check(item(headers[0])->width() == widths[0] + 8, "keyboard resize");
    QTest::keyClick(w, Qt::Key_Home);
    frame();
    check(item(headers[0])->width() > widths[0] + 8, "automatic width");
    aligned();
  }
  fprintf(stderr, "PASS footer widths restart=%d\n", restart);
  qApp->quit();
  return;
}
