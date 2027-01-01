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
  fprintf(stderr, "PASS footer ux-grid\n");
  qApp->quit();
  return;
}
