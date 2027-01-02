// REQ-KBD-131: execute real palette commands and check ordering from model
// rows.
#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>

static void run(QQuickWindow *w, QAbstractItemModel *model) {
  auto *query = w->findChild<QQuickItem *>("commandQuery");
  auto *palette = w->findChild<QObject *>("commandPalette");
  auto *view = w->findChild<QQuickItem *>("folderView");
  const auto role = model->roleNames().key("name", -1);
  auto fail = [&](const char *why) {
    fprintf(stderr, "FAIL grouping %s selected=%s group=%d sort=%d\n", why,
            qPrintable(palette ? palette->property("selectedCode").toString()
                               : QString()),
            model->property("groupField").toInt(),
            model->property("sortField").toInt());
    exit(1);
  };
  if (!query || !palette || !view || role < 0)
    fail("controls");
  auto choose = [&](QByteArray term, QString code, int group) {
    QTest::keyClick(w, Qt::Key_P, Qt::ControlModifier | Qt::ShiftModifier);
    if (!QTest::qWaitFor([&] { return query->hasActiveFocus(); }))
      fail("focus");
    for (char c : term)
      QTest::keyClick(w, c);
    if (!QTest::qWaitFor(
            [&] {
              return palette->property("selectedCode").toString() == code;
            },
            2000))
      fail(term.constData());
    if (group == 2) {
      if (!QTest::qWaitFor(
              [&] { return palette->property("opened").toBool(); }) ||
          !w->grabWindow().save("/work/grouping.png"))
        fail("grouping palette capture");
    }
    QTest::keyClick(w, Qt::Key_Return);
    if (!QTest::qWaitFor([&] {
          return view->hasActiveFocus() &&
                 !model->property("sorting").toBool() &&
                 model->property("groupField").toInt() == group &&
                 model->property("sortField").toInt() == 1;
        }))
      fail(qPrintable(code));
  };
  auto order = [&] {
    QStringList names;
    for (int i = 0; i < model->rowCount(); ++i)
      names << model->index(i, 0)
                   .data(role)
                   .toString()
                   .remove(QChar(0x2068))
                   .remove(QChar(0x2069));
    return names.join(" ");
  };
  choose("size", "sortSize", 0);
  if (order() != "b.txt d.jpg c.jpg a.txt")
    fail(qPrintable(order()));
  const QList<QByteArray> terms = {
      "no grouping", "same as sort", "file extension", "first letter",
      "size range",  "modified day", "modified month", "modified year",
      "tag",         "mime type"};
  for (int n : {2, 3, 4, 5, 6, 7, 8, 9, 1, 0}) {
    choose(terms.at(n), "groupBy-" + QString::number(n), n);
    if (n == 2 && order() != "d.jpg c.jpg b.txt a.txt")
      fail(qPrintable(order()));
    if (!n && order() != "b.txt d.jpg c.jpg a.txt")
      fail(qPrintable(order()));
  }
  auto *menu = w->findChild<QObject *>("keyboardGroupMenu");
  const auto modifiers = Qt::ControlModifier | Qt::ShiftModifier;
  auto show = [&] {
    QTest::keyClick(w, Qt::Key_G, modifiers);
    if (!menu || !QTest::qWaitFor([&] {
          return menu->property("opened").toBool() &&
                 menu->property("currentIndex").toInt() == 0;
        }))
      fail("group menu");
  };
  auto closed = [&](int expected) {
    if (!QTest::qWaitFor([&] {
          return !menu->property("visible").toBool() && view->hasActiveFocus() &&
                 !model->property("sorting").toBool() &&
                 model->property("groupField").toInt() == expected;
        }))
      fail("group menu result or focus");
  };
  QTest::keyClick(w, Qt::Key_A);
  if (!QTest::qWaitFor([&] {
        return view->property("typeAheadText").toString() == "a";
      }))
    fail("prefix");
  QTest::keyClick(w, Qt::Key_G, modifiers);
  if (!menu || menu->property("visible").toBool() ||
      view->property("typeAheadText").toString() != "a")
    fail("group shortcut intercepted type-ahead");
  QTest::keyClick(w, Qt::Key_Escape);
  closed(0);
  show();
  QTest::keyClick(w, Qt::Key_Escape);
  closed(0);
  show();
  for (int i = 0; i < 4; ++i)
    QTest::keyClick(w, Qt::Key_Down);
  if (!w->grabWindow().save("/work/group-menu.png"))
    fail("group menu capture");
  QTest::keyClick(w, Qt::Key_Return);
  closed(2);
  if (order() != "d.jpg c.jpg b.txt a.txt")
    fail("group menu ordering");
  // REQ-KBD-001. Reach the actual strip without assigning focus in the probe.
  auto fold = [&](const char *name, const QString &expected) {
    auto *button = view->findChild<QQuickItem *>(name);
    if (!button || !QTest::qWaitFor([&] {
          return button->isVisible() && button->isEnabled();
        }))
      fail(name);
    for (int n = 0; n < 128 && !button->hasActiveFocus(); ++n) {
      QTest::keyClick(w, Qt::Key_Tab);
      QCoreApplication::processEvents();
    }
    if (!button->hasActiveFocus())
      fail("Tab did not reach group action");
    QTest::keyClick(w, Qt::Key_Space);
    if (!QTest::qWaitFor([&] { return order() == expected; }))
      fail("group contents after Space");
  };
  fold("collapseGroup", "b.txt a.txt");
  fold("collapseGroup", "");
  fold("expandGroup", "b.txt a.txt");
  fold("expandGroup", "d.jpg c.jpg b.txt a.txt");
  QTest::keyClick(w, Qt::Key_Tab);
  if (!w->activeFocusItem() || !w->activeFocusItem()->isVisible())
    fail("focus lost after restoring groups");
  fprintf(stderr, "PASS keyboard group fold and LIFO restore\n");
  fprintf(stderr, "PASS grouping shortcut context cancel extension focus\n");
  fprintf(stderr, "PASS grouping ten criteria and independent size order\n");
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
      run(w, m);
      return;
    }
  });
  timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(start)
