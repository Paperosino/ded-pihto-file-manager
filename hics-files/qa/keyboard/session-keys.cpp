// REQ-KBD-131 / NAV-105. Only keys change the live window.
#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QJSValue>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <QUrl>

static void run(QQuickWindow *w) {
  auto *left = w->findChild<QQuickItem *>("folderView");
  auto *field = w->findChild<QQuickItem *>("addressField");
  auto *divider = w->findChild<QQuickItem *>("panelDivider");
  if (!left || !field || !divider)
    qFatal("Missing session controls");
  auto key = [w](Qt::Key k, Qt::KeyboardModifiers m = Qt::NoModifier) {
    QTest::keyClick(w, k, m);
  };
  auto expect = [&](auto predicate, const char *step) {
    if (!QTest::qWaitFor(predicate, 5000)) {
      qCritical() << "FAIL session-keys" << step << w->activeFocusItem()
                  << w->property("activeTab")
                  << left->property("activeLocation")
                  << divider->property("percent");
      std::exit(1);
    }
  };
  auto at = [](QQuickItem *pane, const QString &path) {
    if (!pane || !pane->isVisible() || pane->width() <= 0)
      return false;
    auto *model = pane->property("directoryModel").value<QObject *>();
    return model && !model->property("busy").toBool() &&
           !model->property("refreshing").toBool() &&
           model->property("error").toString().isEmpty() &&
           pane->property("activeLocation").toString() == path;
  };
  auto right = [&] {
    return w->findChild<QQuickItem *>("folderViewSecondary");
  };
  auto open = [&](QQuickItem *pane, const QString &path) {
    key(Qt::Key_L, Qt::ControlModifier);
    expect([&] { return field->hasActiveFocus(); }, "address focus");
    key(Qt::Key_A, Qt::ControlModifier);
    for (char c : path.toLatin1())
      QTest::keyClick(w, c);
    key(Qt::Key_Return);
    expect([&] { return at(pane, path) && pane->hasActiveFocus(); },
           "navigate");
  };
  const QString home = "/work/home", a = home + "/left", b = home + "/right";
  const bool restart = qApp->arguments().contains("--new-window");
  if (!restart) {
    expect([&] { return at(left, home) && left->hasActiveFocus(); }, "home");
    key(Qt::Key_T, Qt::ControlModifier);
    expect(
        [&] { return w->property("activeTab").toInt() == 1 && at(left, home); },
        "duplicate home");
    open(left, a);
    key(Qt::Key_E, Qt::ControlModifier | Qt::AltModifier);
    expect(
        [&] { return right() && right()->hasActiveFocus() && at(right(), a); },
        "split");
    open(right(), b);
    for (int i = 0; i < 100 && !divider->hasActiveFocus(); ++i)
      key(Qt::Key_Backtab, Qt::ShiftModifier);
    expect([&] { return divider->hasActiveFocus(); }, "divider focus");
    key(Qt::Key_Right);
    key(Qt::Key_Right);
    key(Qt::Key_Escape);
  }
  auto session = [&](int index) {
    const auto tabs = w->property("tabLocations")
                          .value<QJSValue>()
                          .toVariant()
                          .toStringList();
    return tabs.size() == 2 && QUrl(tabs[0]).path() == home &&
           QUrl(tabs[1]).path() == a &&
           w->property("activeTab").toInt() == index &&
           w->property("splitOpen").toBool() && at(left, index ? a : home) &&
           at(right(), b) && divider->isVisible() &&
           divider->property("percent").toInt() == 60 &&
           left->width() > right()->width();
  };
  expect([&] { return session(1); }, "two tabs, split and divider");
  if (!restart) {
    puts("READY session-keys");
    fflush(stdout);
    return;
  }
  key(Qt::Key_F6);
  expect([&] { return right()->hasActiveFocus() && session(1); },
         "secondary focus");
  key(Qt::Key_F6, Qt::ShiftModifier);
  expect([&] { return left->hasActiveFocus() && session(1); }, "primary focus");
  for (int index : {0, 1}) {
    key(Qt::Key_Tab, Qt::ControlModifier);
    expect([&] { return session(index) && left->hasActiveFocus(); },
           "cycle restored tabs");
  }
  puts("RESTORED session-keys");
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
      if (m && !m->property("busy").toBool() && m->rowCount()) {
        timer->stop();
        run(w);
        return;
      }
    }
  });
  timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(start)
