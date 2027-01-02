// REQ-KBD-131, REQ-VIEW-106. Drive only the window, observe the actual model.
#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <QUrl>

static void run(QQuickWindow *w, QAbstractItemModel *model) {
  auto item = [w](const char *name) {
    auto *control = w->findChild<QQuickItem *>(name);
    if (!control)
      qFatal("Missing %s", name);
    return control;
  };
  auto *needle = item("filterNeedle");
  auto *toggle = item("filterCase");
  auto *mode = item("filterMode");
  auto *error = item("filterError");
  auto *underline = item("filterErrorUnderline");
  auto *view = item("folderView");
  const auto role = model->roleNames().key("entryUri", -1);
  if (role < 0)
    qFatal("Missing URI role");
  auto rows = [&] {
    QStringList names;
    for (int i = 0; i < model->rowCount(); ++i)
      names << model->index(i, 0).data(role).toUrl().fileName();
    return names;
  };
  auto expect = [&](auto condition, const char *step) {
    if (!QTest::qWaitFor(condition, 3000)) {
      fprintf(stderr, "FAIL %s rows=%s text=%s error=%s range=%d,%d\n", step,
              qPrintable(rows().join(",")),
              qPrintable(needle->property("text").toString()),
              qPrintable(error->property("text").toString()),
              model->property("filterErrorStart").toInt(),
              model->property("filterErrorLength").toInt());
      if (auto *focused = w->activeFocusItem())
        fprintf(stderr, "focus=%s type=%s\n", qPrintable(focused->objectName()),
                focused->metaObject()->className());
      qCritical() << "FAIL regex" << step << w->activeFocusItem()
                  << mode->property("currentIndex") << needle->property("text")
                  << error->property("text") << rows();
      std::exit(1);
    }
  };
  auto key = [w](Qt::Key k, Qt::KeyboardModifiers m = Qt::NoModifier) {
    QTest::keyClick(w, k, m);
  };
  auto tab = [&](QQuickItem *target, Qt::KeyboardModifiers m = Qt::NoModifier) {
    key(m == Qt::ShiftModifier ? Qt::Key_Backtab : Qt::Key_Tab, m);
    expect([&] { return target->hasActiveFocus(); },
           qPrintable(target->objectName()));
  };
  const QStringList all{"alpha", "alpine", "beta"};
  expect([&] { return rows() == all && view->hasActiveFocus(); }, "fixture");
  key(Qt::Key_F, Qt::ControlModifier);
  expect([&] { return needle->hasActiveFocus(); }, "Ctrl+F");
  tab(toggle);
  tab(mode);
  key(Qt::Key_Down);
  key(Qt::Key_Down);
  expect([&] { return mode->property("currentIndex").toInt() == 2; }, "Regex");
  tab(toggle, Qt::ShiftModifier);
  tab(needle, Qt::ShiftModifier);
  for (char c : QByteArray("alp"))
    QTest::keyClick(w, c);
  expect(
      [&] {
        return rows() == QStringList{"alpha", "alpine"} && !error->isVisible();
      },
      "valid subset");
  const auto previous = rows();
  QTest::keyClick(w, '[');
  expect(
      [&] {
        return needle->property("text").toString() == "alp[" &&
               error->isVisible() &&
               !error->property("text").toString().isEmpty() &&
               underline->isVisible() && underline->width() > 0 &&
               underline->height() > 0 &&
               model->property("filterErrorStart").toInt() == 3 &&
               model->property("filterErrorLength").toInt() == 1 &&
               rows() == previous;
      },
      "invalid bracket highlighted, previous rows preserved");
  fprintf(stderr, "regex alp[ error=%s rows=%s\n",
          qPrintable(error->property("text").toString()),
          qPrintable(previous.join(",")));
  tab(toggle);
  tab(mode);
  tab(error);
  key(Qt::Key_Return);
  expect(
      [&] {
        return needle->hasActiveFocus() &&
               needle->property("selectedText").toString() == "[" &&
               rows() == previous;
      },
      "select invalid bracket");
  QTest::keyClick(w, 'h');
  expect(
      [&] {
        return needle->property("text").toString() == "alph" &&
               !error->isVisible() && !underline->isVisible() &&
               rows() == QStringList{"alpha"};
      },
      "corrected expression");
  key(Qt::Key_Escape);
  expect(
      [&] {
        return !needle->isVisible() && view->hasActiveFocus() && rows() == all;
      },
      "Escape");
  fprintf(stderr, "PASS regex alp -> alp[ retained alpha,alpine -> alph "
                  "matched alpha -> Escape restored all rows and focus\n");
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
