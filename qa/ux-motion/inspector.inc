if (qEnvironmentVariableIsSet("HICS_INSPECTOR_TIMING")) {
  const int width = w->width();
  const auto original = view->width();
  auto panel = [&] { return w->findChild<QQuickItem *>("sidePreviewPanel"); };
  for (int i = 0; i < 3; ++i) {
    QTest::keyClick(w, Qt::Key_O, Qt::ControlModifier | Qt::AltModifier);
    expect([&] { return panel() && panel()->isVisible() && panel()->width() > 0 &&
                        view->width() < original; }, "side inspector");
    auto bounds = panel()->mapRectToScene(panel()->boundingRect());
    auto files = view->mapRectToScene(view->boundingRect());
    fprintf(stderr, "UX inspector %d %.1f %.1f %.1f\n", width, original,
            view->width(), bounds.width());
    if (w->width() != width || bounds.right() > width + 1 ||
        files.intersects(bounds) || !view->hasActiveFocus())
      qFatal("Inspector overlaps files, resizes window or steals focus");
    QTest::keyClick(w, Qt::Key_O, Qt::ControlModifier | Qt::AltModifier);
    expect([&] { return (!panel() || !panel()->isVisible()) &&
                        view->width() == original && view->hasActiveFocus() &&
                        w->width() == width; }, "restore width and focus");
  }
  fprintf(stderr,"PASS preview inspector width focus x3\n");
  qApp->quit();
  return;
}
