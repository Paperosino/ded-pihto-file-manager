#include <QFile>
#include <QGuiApplication>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQmlEngine>
#include <QQmlExpression>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTest>
#include <QTimer>

static QQuickItem *find(QQuickItem *root, const QString &name) {
  if (!root || !root->isVisible())
    return nullptr;
  if (root->objectName() == name)
    return root;
  for (auto *child : root->childItems())
    if (auto *item = find(child, name))
      return item;
  return nullptr;
}
static void exercise(QQuickWindow *w) {
  const auto prefix = QString("/work/result");
  auto *left = w->findChild<QObject *>("folderModel");
  auto *view = w->findChild<QQuickItem *>("folderView");
  auto eval = [&](QString code) {
    QQmlExpression expr(qmlContext(view), view, code);
    auto result = expr.evaluate();
    if (expr.hasError())
      qFatal("%s", qPrintable(expr.error().toString()));
    return result;
  };
  auto wait = [&](auto fn, const char *label) {
    if (!QTest::qWaitFor(fn, 15000)) {
      w->grabWindow().save(prefix + "-fail.png");
      QFile err(prefix + "-fail.txt");
      if (err.open(QFile::WriteOnly))
        err.write(QByteArray(label) + " " +
                  eval("JSON.stringify([searchDialog.returning,searchDialog."
                       "selectedHit,"
                       "primaryFolder.selectedSourcesJson()])")
                      .toString()
                      .toUtf8());
      err.close();
      fprintf(stderr, "FAIL %s %s\n", qPrintable(prefix), label);
      std::exit(1);
    }
  };
  auto ready = [&](QObject *folder, QString path) {
    return folder && folder->property("location") == path &&
           !folder->property("busy").toBool() &&
           !folder->property("refreshing").toBool() &&
           folder->property("error").toString().isEmpty();
  };
  auto hit = [&](const char *name) {
    auto item = [&] { return find(w->contentItem(), name); };
    wait([&] { return item() && item()->isVisible() && item()->isEnabled(); },
         name);
    QSignalSpy frame(w, &QQuickWindow::frameSwapped);
    w->update();
    wait([&] { return !frame.isEmpty(); }, "layout");
    auto *button = item();
    QTest::mouseClick(
        w, Qt::LeftButton, Qt::NoModifier,
        button->mapToScene(button->boundingRect().center()).toPoint());
  };
  wait([&] { return ready(left, "/work/home") && view->hasActiveFocus(); },
       "home");
  auto mode = qgetenv("RESULT_MODE");
  const bool basket = mode == "basket";
  const bool recent = mode == "recent";
  auto *input = w->findChild<QQuickItem *>("searchQuery");
  auto *list =
      w->findChild<QQuickItem *>(basket ? "collectionList" : "searchResults");
  auto *dialog =
      w->findChild<QObject *>(basket ? "collectionDialog" : "searchDialog");
  auto opened = [&] { return dialog->property("opened").toBool(); };
  auto count = [&] { return list->property("count").toInt(); };
  auto index = [&] { return list->property("currentIndex").toInt(); };
  auto offset = [&] {
    return list->property("contentY").toDouble() -
           list->property("originY").toDouble();
  };
  if (basket) {
    eval("window.activeFileView.navigateTo('file:///work/home/sub')");
    wait(
        [&] {
          return ready(left, "/work/home/sub") && left->property("count") == 40;
        },
        "source");
    eval("primaryFolder.selectAll(); "
         "collection.append(primaryFolder.selectedSourcesJson()); "
         "collection.open()");
    wait(
        [&] {
          return opened() && count() == 40 &&
                 dialog->property("ready").toBool();
        },
        "collection");
    QTest::keyClick(w, Qt::Key_Escape);
    wait([&] { return !dialog->property("visible").toBool(); }, "close");
    eval("window.activeFileView.navigateTo('file:///work/home')");
    wait([&] { return ready(left, "/work/home"); }, "depart");
    eval("collection.open()");
  } else {
    if (recent)
      eval("registry.dispatch('recentFiles')");
    else
      QTest::keyClick(w, Qt::Key_F, Qt::ControlModifier | Qt::ShiftModifier);
    wait(opened, "search");
    input->setProperty("text", "needle");
    if (!recent)
      QTest::keyClick(w, Qt::Key_Return);
  }
  wait(
      [&] {
        return opened() && count() == 40 &&
               (!basket || dialog->property("ready").toBool());
      },
      "results");
  list->setProperty("currentIndex", 25);
  QMetaObject::invokeMethod(list, "positionViewAtIndex", Q_ARG(int, 25),
                            Q_ARG(int, 1));
  wait([&] { return index() == 25 && offset() > 0; }, "scroll");
  auto current = [&] {
    return eval(basket ? "collection.records[25].uri"
                       : "searchDialog.selectedHit.uri")
        .toString();
  };
  const auto original = current();
  if (!original.startsWith("file:///work/home/sub/needle"))
    qFatal("bad result");
  const double y = offset();
  hit(basket ? "collectionReveal25" : "revealSearchResult");
  wait(
      [&] {
        return !dialog->property("visible").toBool() &&
               ready(left, "/work/home/sub") &&
               eval("JSON.parse(primaryFolder.selectedSourcesJson())[0]?.uri")
                       .toString() == original;
      },
      "parent selection");
  const bool gone = mode == "gone" || basket;
  if (gone && !QFile::remove(original.mid(7)))
    qFatal("fixture");
  hit("returnToResults");
  wait(
      [&] {
        return opened() && count() == (mode == "gone" ? 39 : 40) &&
               index() == 25 && qAbs(offset() - y) <= 1 &&
               (basket ? eval("!collection.checking && "
                              "collection.broken.includes(25)")
                             .toBool()
                       : input->property("text") == "needle");
      },
      "restored");
  if (current().isEmpty() || (mode == "gone") == (current() == original))
    qFatal("wrong cursor");
  fprintf(stderr, "PASS result %s before=%.1f after=%.1f cursor=%d\n",
          mode.constData(), y, offset(), index());
  if (!w->grabWindow().save("/work/return.png"))
    qFatal("capture");
  qApp->quit();
}
static void start() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      if (!w || !w->isVisible() || !w->findChild<QObject *>("folderModel"))
        continue;
      timer->stop();
      exercise(w);
      return;
    }
  });
  timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(start)
