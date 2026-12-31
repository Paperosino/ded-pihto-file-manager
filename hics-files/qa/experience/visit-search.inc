openVisits();
countVisits(2);
key(Qt::Key_Slash);
key(Qt::Key_A);
countVisits(1);
QSignalSpy rendered(window, &QQuickWindow::frameSwapped);
window->update();
wait([&] { return !rendered.isEmpty(); }, "search frame");
if (!window->grabWindow().save("/work/visit.png"))
  qFatal("no capture");
key(Qt::Key_Return);
at(1);
snapshot(1);
openVisits();
countVisits(2);
key(Qt::Key_Slash);
key(Qt::Key_B);
countVisits(1);
key(Qt::Key_Delete, Qt::ControlModifier);
countVisits(0);
if (view->property("canNavigateForward").toBool() ||
    !view->property("canNavigateBack").toBool())
  qFatal("removed wrong branch");
auto *clear = entryNamed(window->contentItem(), "clearVisits");
if (!clear || !clear->isEnabled())
  qFatal("no clear");
QTest::mouseClick(window, Qt::LeftButton, Qt::NoModifier,
                  clear->mapToScene(clear->boundingRect().center()).toPoint());
wait(
    [&] {
      return !view->property("canNavigateForward").toBool() &&
             !view->property("canNavigateBack").toBool();
    },
    "clear both");
key(Qt::Key_Escape);
at(1);
key(Qt::Key_Home);
key(columns ? Qt::Key_Right : Qt::Key_Return);
at(2);
openVisits();
countVisits(1);
key(Qt::Key_Escape);
at(2);
fprintf(stderr, "PASS visit filter seek forget clear new branch\n");
qApp->quit();
return;
