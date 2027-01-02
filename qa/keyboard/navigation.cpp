// REQ-KBD-092, §15. Only QTest key events change application state.
#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QJsonArray>
#include <QJsonDocument>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <algorithm>
#include <cstdlib>

static void run(QQuickWindow *w, QAbstractItemModel *model) {
  auto item = [w](const char *name) {
    return w->findChild<QQuickItem *>(name);
  };
  auto *view = item("folderView"), *address = item("addressField"),
       *status = item("statusLabel"), *crumbs = item("addressCrumbs");
  if (!view || !address || !status || !crumbs)
    std::exit(2);
  auto key = [w](Qt::Key k, Qt::KeyboardModifiers m = Qt::NoModifier) {
    QTest::keyClick(w, k, m);
  };
  auto cursor = [&] { return view->property("currentIndex").toInt(); };
  auto location = [&] { return model->property("location").toString(); };
  bool failed = false;
  auto check = [&](bool ok, const QString &label) {
    fprintf(stderr, "%s %s\n", ok ? "PASS" : "FAIL", qPrintable(label));
    if (!ok) {
      failed = true;
      fprintf(stderr, "%s cursor=%d %s focus=%d\n", qPrintable(location()),
              cursor(), qPrintable(status->property("text").toString()),
              view->hasActiveFocus());
    }
  };
  auto at = [&](QString path) {
    QStringList parts = path.split('/', Qt::SkipEmptyParts);
    std::reverse(parts.begin(), parts.end());
    parts << "/";
    return QTest::qWaitFor(
        [&] {
          if (location() != path || model->property("busy").toBool() ||
              model->property("sorting").toBool() || !view->hasActiveFocus() ||
              !crumbs->isVisible())
            return false;
          auto labels = crumbs->property("model").toStringList();
          return labels == parts;
        },
        3000);
  };
  const QString leaf = "/work/home/a/b/c/d/e/f/g";
  auto open = [&] {
    key(Qt::Key_L, Qt::ControlModifier);
    if (!QTest::qWaitFor([&] { return address->hasActiveFocus(); }))
      return false;
    for (char c : leaf.toLatin1())
      QTest::keyClick(w, c);
    key(Qt::Key_Return);
    return at(leaf) && model->rowCount() == 8;
  };
  check(open() && cursor() == 0, "1 Ctrl+L path Enter opens g at row 0");
  QString path = leaf;
  bool up = true;
  for (int i = 0; i < 5; i++) {
    if (i < 3)
      key(Qt::Key_Up, Qt::AltModifier);
    else
      key(Qt::Key_Backspace);
    path.truncate(path.lastIndexOf('/'));
    up &= at(path);
  }
  check(up, "2 Alt+Up x3 and Backspace x2 match every breadcrumb");
  key(Qt::Key_Left, Qt::AltModifier);
  bool history = at(path + "/c");
  key(Qt::Key_Left, Qt::AltModifier);
  history &= at(path + "/c/d");
  key(Qt::Key_Right, Qt::AltModifier);
  history &= at(path + "/c");
  check(history, "3 back twice and forward returns to c via d");
  if (!open())
    std::exit(3);
  key(Qt::Key_2, Qt::ControlModifier);
  if (!QTest::qWaitFor([&] {
        auto *list = item("listViewport");
        return list && list->isVisible() &&
               !view->property("switching").toBool();
      }))
    std::exit(4);
  auto selected = [&](int count) {
    QString json;
    if (!QMetaObject::invokeMethod(model, "selectedUrisJson",
                                   Q_RETURN_ARG(QString, json)))
      return false;
    QJsonArray expected;
    for (int i = 1; i <= count; i++)
      expected.append(
          QUrl::fromLocalFile(leaf + QString("/%1.txt").arg(i)).toString());
    if (QJsonDocument::fromJson(json.toUtf8()).array() != expected)
      fprintf(stderr, "Expected first %d files, selected %s\n", count,
              qPrintable(json));
    return model->property("selectedCount").toInt() == count &&
           QJsonDocument::fromJson(json.toUtf8()).array() == expected &&
           status->isVisible() &&
           status->property("text").toString().contains(
               QString("Selected: %1 of 8").arg(count));
  };
  key(Qt::Key_Home);
  for (int i = 0; i < 5; i++)
    key(Qt::Key_Down, Qt::ShiftModifier);
  check(cursor() == 5 && selected(6),
        "4 Shift+Down x5 selects files 1–6 in status and model");
  key(Qt::Key_Home);
  key(Qt::Key_Space, Qt::ShiftModifier | Qt::ControlModifier);
  bool set = cursor() == 0 && selected(0);
  key(Qt::Key_Space, Qt::ControlModifier);
  set &= selected(1);
  key(Qt::Key_Down);
  set &= cursor() == 1 && selected(1);
  key(Qt::Key_Space, Qt::ControlModifier);
  check(selected(2) && set && cursor() == 1,
        "5 Ctrl+Space Down Ctrl+Space selects files 1 and 2");
  key(Qt::Key_A, Qt::ControlModifier);
  bool all = selected(8);
  key(Qt::Key_A, Qt::ControlModifier | Qt::ShiftModifier);
  check(all && selected(0),
        "6 Ctrl+A selects all eight, Ctrl+Shift+A leaves none");
  key(Qt::Key_End, Qt::ControlModifier);
  const bool last = cursor() == 7 && selected(0);
  key(Qt::Key_Home, Qt::ControlModifier);
  check(last && cursor() == 0 && selected(0),
        "7 Ctrl+End and Ctrl+Home move without selecting rows");
  const int step = view->property("pageStep").toInt();
  key(Qt::Key_PageDown);
  const bool down = step > 0 && cursor() == std::min(7, step);
  key(Qt::Key_PageUp);
  check(down && cursor() == 0,
        "8 PageDown and PageUp follow the viewport step and clamp at bounds");
  if (failed)
    std::exit(1);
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
