// Isolate timing from grabWindow(), PNG encoding and explicit window updates.
if (qEnvironmentVariableIsSet("HICS_FLIGHT_TIMING")) {
  const bool reduced = qEnvironmentVariableIntValue("HICS_FM_REDUCED_MOTION") == 1;
  auto dispatchKey = [&](Qt::Key k) {
    for (auto type : {QEvent::KeyPress, QEvent::KeyRelease}) {
      QKeyEvent event(type, k, Qt::NoModifier);
      QElapsedTimer timer;
      timer.start();
      QCoreApplication::sendEvent(w, &event);
      fprintf(stderr, "UX dispatch %lld %d %d\n", timer.nsecsElapsed(), int(k),
              int(type));
    }
  };
  auto row = [&] { return view->property("currentItem").value<QQuickItem *>(); };
  auto bounds = [&] { return row()->mapRectToScene(row()->boundingRect()); };
  expect([&] { return row() && row()->isVisible(); }, "source row");
  const auto initial = bounds();
  for (int pass = 0; pass < 3; ++pass) {
    dispatchKey(Qt::Key_Space);
    if (!reduced)
      expect([&] { return moving() && rect().height() > initial.height() + 40 &&
                         rect().height() < flight->property("targetRect").toRectF().height() - 10; },
             "interruptible");
    else if (moving())
      qFatal("Unexpected reduced flight");
    dispatchKey(Qt::Key_Space);
    if (preview->property("visible").toBool() || !view->hasActiveFocus() ||
        moving() == reduced)
      qFatal("Reverse did not return focus synchronously");
    dispatchKey(Qt::Key_Space);
    if (!preview->property("opened").toBool())
      qFatal("Restart delayed");
    dispatchKey(Qt::Key_Right);
    expect([&] { return uri().endsWith("/b.txt") && body("Beta") && !moving(); },
           "latest preview");
    dispatchKey(Qt::Key_Left);
    expect([&] { return uri().endsWith("/a.txt") && body("Alpha") &&
                        preview->property("activeFocus").toBool(); }, "back");
    dispatchKey(Qt::Key_Escape);
    expect([&] { return !moving() && !preview->property("visible").toBool() &&
                        view->hasActiveFocus() && row() && row()->isVisible() &&
                        row()->opacity() > 0 && bounds() == initial &&
                        view->property("currentIndex").toInt() == 0; }, "return");
  }
  QTest::mouseClick(w, Qt::RightButton, Qt::NoModifier, initial.center().toPoint());
  expect([&] {
    auto *menu = w->findChild<QObject *>("fileContextMenu");
    return menu && menu->property("opened").toBool() &&
           menu->property("targetUri").toString() == "file:///work/home/a.txt";
  }, "restored hit target");
  dispatchKey(Qt::Key_Escape);
  expect([&] { return view->hasActiveFocus(); }, "final focus");
  fprintf(stderr,"PASS preview timed reverse restart identity geometry click focus x3\n");
  qApp->quit();
  return;
}
