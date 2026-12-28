// REQ-KBD-131, REQ-NAV-103. Only key events change application state.
#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <cstdlib>

static void run(QQuickWindow *w) {
  auto *left = w->findChild<QQuickItem *>("folderView");
  auto *address = w->findChild<QQuickItem *>("addressField");
  if (!left || !address)
    qFatal("Missing primary view or address field");
  auto key = [w](Qt::Key k, Qt::KeyboardModifiers m = Qt::NoModifier) {
    QTest::keyClick(w, k, m);
  };
  auto open = [&](const QString &path) {
    key(Qt::Key_L, Qt::ControlModifier);
    if (!QTest::qWaitFor([&] { return address->hasActiveFocus(); }, 3000))
      qFatal("Missing address focus");
    for (char c : path.toLatin1())
      QTest::keyClick(w, c);
    key(Qt::Key_Return);
  };
  const QString home = "/work/home", a = home + "/left", b = home + "/right";
  if (!QTest::qWaitFor([&] { return left->hasActiveFocus(); }, 3000))
    qFatal("Missing primary focus");
  // Default profile. F3 is specific to the Dolphin preset.
  key(Qt::Key_E, Qt::ControlModifier | Qt::AltModifier);
  auto secondary = [w] {
    return w->findChild<QQuickItem *>("folderViewSecondary");
  };
  if (!QTest::qWaitFor([&] { return secondary() != nullptr; }, 3000))
    qFatal("Missing secondary view");
  auto *right = secondary();
  auto at = [](QQuickItem *pane, const QString &path) {
    auto *model = pane->property("directoryModel").value<QObject *>();
    return model && !model->property("busy").toBool() &&
           !model->property("refreshing").toBool() &&
           pane->property("activeLocation").toString() == path;
  };
  auto check = [&](bool second, const QString &firstPath,
                   const QString &secondPath, bool split = true) {
    if (!QTest::qWaitFor(
            [&] {
              return w->property("splitOpen").toBool() == split &&
                     w->property("secondaryActive").toBool() == second &&
                     left->isVisible() == (split || !second) &&
                     right->isVisible() == (split || second) &&
                     left->hasActiveFocus() == !second &&
                     right->hasActiveFocus() == second && at(left, firstPath) &&
                     at(right, secondPath);
            },
            3000)) {
      qCritical() << "FAIL expected split, secondary focus and paths" << split
                  << second << firstPath << secondPath << "actual"
                  << w->property("splitOpen") << w->property("secondaryActive")
                  << left->property("activeLocation")
                  << right->property("activeLocation") << w->activeFocusItem();
      std::exit(1);
    }
    qInfo() << "split" << split << "secondary focus" << second << firstPath
            << secondPath;
  };
  check(true, home, home);
  open(b);
  check(true, home, b);
  key(Qt::Key_F6, Qt::ShiftModifier);
  check(false, home, b);
  open(a);
  check(false, a, b);
  key(Qt::Key_Left, Qt::AltModifier);
  check(false, home, b);
  key(Qt::Key_F6);
  check(true, home, b);
  key(Qt::Key_Left, Qt::AltModifier);
  check(true, home, home);
  key(Qt::Key_F6, Qt::ShiftModifier);
  check(false, home, home);
  key(Qt::Key_Right, Qt::AltModifier);
  check(false, a, home);
  key(Qt::Key_F6);
  check(true, a, home);
  key(Qt::Key_Right, Qt::AltModifier);
  check(true, a, b);
  key(Qt::Key_E, Qt::ControlModifier | Qt::AltModifier);
  check(true, a, b, false);
  key(Qt::Key_E, Qt::ControlModifier | Qt::AltModifier);
  check(true, a, b);
  // Both active directories have just one child. Test each direction and
  // both Qt key codes without changing focus in the destination.
  auto openAcross = [&](QQuickItem *pane, Qt::Key enter) {
    key(Qt::Key_Home);
    key(Qt::Key_A, Qt::ControlModifier);
    if (!QTest::qWaitFor([&] {
          return pane->property("selectionCount").toInt() == 1 &&
                 pane->property("currentIndex").toInt() == 0;
        }))
      qFatal("Missing single selection in split");
    key(enter, Qt::ControlModifier | Qt::ShiftModifier);
  };
  openAcross(right, Qt::Key_Enter);
  check(true, b + "/child", b);
  key(Qt::Key_F6, Qt::ShiftModifier);
  check(false, b + "/child", b);
  key(Qt::Key_Left, Qt::AltModifier);
  check(false, a, b);
  openAcross(left, Qt::Key_Return);
  check(false, a, a + "/child");
  fprintf(stderr, "PASS split Enter and Return open across with source focus\n");
  fprintf(stderr, "PASS split Ctrl+Alt+E, Shift+F6/F6, independent back and "
                  "forward, retained active pane after reopening\n");
  qApp->quit();
}
static void start() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      if (!w || !w->isVisible())
        continue;
      auto *m = w->findChild<QAbstractItemModel *>("folderModel");
      if (!m || m->property("busy").toBool() || !m->rowCount())
        continue;
      timer->stop();
      run(w);
      return;
    }
  });
  timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(start)
