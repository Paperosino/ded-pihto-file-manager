// REQ-KBD-131, REQ-NAV-103. Only key events change application state.
#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <QUrl>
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
      fprintf(stderr, "FAIL split expected=%d secondary=%d left=%s right=%s actual=%d/%d %s %s focus=%s\n",
              split, second, qPrintable(firstPath), qPrintable(secondPath),
              w->property("splitOpen").toBool(), w->property("secondaryActive").toBool(),
              qPrintable(left->property("activeLocation").toString()),
              qPrintable(right->property("activeLocation").toString()),
              w->activeFocusItem() ? qPrintable(w->activeFocusItem()->objectName()) : "-");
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
  // Keep the single-child Ctrl+A fixtures above. Exercise different row
  // numbers and identities in their children, with the panes now reversed.
  const QString first = b + "/child", second = a + "/child";
  open(first);
  check(false, first, second);
  auto cursor = [](QQuickItem *pane, int count) -> QString {
    auto *model = qobject_cast<QAbstractItemModel *>(
        pane->property("directoryModel").value<QObject *>());
    if (!model || model->rowCount() != count)
      return {};
    const int role = model->roleNames().key("entryUri", -1);
    const int row = pane->property("currentIndex").toInt();
    return role < 0 ? QString()
                    : model->index(row, 0).data(role).toUrl().toLocalFile();
  };
  auto cursors = [&](bool secondaryFocus, int l, int r) {
    check(secondaryFocus, first, second);
    const auto expectedLeft = first + QString("/right-%1.txt").arg(l);
    const auto expectedRight = second + QString("/left-%1.txt").arg(r);
    if (!QTest::qWaitFor([&] {
          return left->property("currentIndex").toInt() == l - 1 &&
                 right->property("currentIndex").toInt() == r - 1 &&
                 cursor(left, 4) == expectedLeft &&
                 cursor(right, 3) == expectedRight;
        }, 3000)) {
      fprintf(stderr, "FAIL split cursors expected=%s/%s actual indices=%d/%d\n", qPrintable(expectedLeft), qPrintable(expectedRight),
              left->property("currentIndex").toInt(), right->property("currentIndex").toInt());
      qCritical() << "FAIL split cursors expected" << expectedLeft << expectedRight
                  << "actual" << left->property("currentIndex") << cursor(left, 4)
                  << right->property("currentIndex") << cursor(right, 3);
      std::exit(1);
    }
    qInfo() << "split cursors secondary focus" << secondaryFocus
            << "left" << l - 1 << cursor(left, 4)
            << "right" << r - 1 << cursor(right, 3);
  };
  key(Qt::Key_End);
  key(Qt::Key_F6);
  check(true, first, second);
  key(Qt::Key_Home);
  cursors(true, 4, 1);
  key(Qt::Key_End);
  cursors(true, 4, 3);
  key(Qt::Key_F6, Qt::ShiftModifier);
  cursors(false, 4, 3);
  key(Qt::Key_Home);
  cursors(false, 1, 3);
  key(Qt::Key_F6);
  cursors(true, 1, 3);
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
