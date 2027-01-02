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
  const auto prefix = QString("/work/sets");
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
                  eval("JSON.stringify([namedSets.issue,namedSets.preview,"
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
  auto select = [&](const char *name, bool extra) {
    auto code = QString("for(let i=0;i<primaryFolder.count;i++) {"
                        "if(primaryFolder.rowName(i)==='%1')primaryFolder."
                        "selectRow(i,%2); }")
                    .arg(name)
                    .arg(extra ? 1 : 0);
    eval(code);
  };
  auto selected = [&]() {
    const auto json =
        eval("primaryFolder.selectedSourcesJson()").toString().toUtf8();
    QStringList names;
    for (auto v : QJsonDocument::fromJson(json).array())
      names << v.toObject()["uri"].toString().section('/', -1);
    names.sort();
    return names.join("");
  };
  auto open = [&] {
    eval("registry.dispatch('namedSelections')");
    wait([&] { return eval("namedSets.opened").toBool(); }, "open");
  };
  auto save = [&](QString name) {
    auto *entry = find(w->contentItem(), "selectionName");
    if (!entry || !entry->setProperty("text", name))
      std::exit(2);
    hit("saveNamedSelection");
    wait([&] { return entry->property("text").toString().isEmpty(); }, "save");
    QTest::keyClick(w, Qt::Key_Escape);
    wait([&] { return !eval("namedSets.visible").toBool(); }, "close");
  };
  select("a", false);
  select("b", true);
  open();
  save("First");
  select("b", false);
  select("c", true);
  open();
  save("Second");
  auto preview = [&](int set, int op) {
    open();
    hit(set ? "chooseSet1" : "chooseSet0");
    wait(
        [&] {
          return find(w->contentItem(), set ? "chooseSet1" : "chooseSet0")
              ->property("checked")
              .toBool();
        },
        "highlight");
    hit(qPrintable(QString("compareSet%1").arg(op)));
    wait(
        [&] {
          return eval("!!namedSets.preview && !namedSets.pending").toBool();
        },
        "preview");
  };
  auto apply = [&](QString names) {
    hit("applyNamedSelection");
    wait(
        [&] {
          return !eval("namedSets.visible").toBool() && selected() == names;
        },
        "apply");
  };
  preview(0, 1);
  apply("abc");
  preview(0, 2);
  apply("c");
  preview(0, 0);
  apply("ab");
  preview(1, 3);
  apply("b");
  preview(0, 0);
  if (!QFile::rename("/work/home/a", "/work/home/renamed") ||
      !QFile::rename("/work/home/b", "/work/old") ||
      !QFile::copy("/work/home/c", "/work/home/b"))
    std::exit(3);
  hit("applyNamedSelection");
  wait(
      [&] {
        return eval(
                   "namedSets.visible && !namedSets.pending && "
                   "namedSets.preview?.changes.length===2 && !!namedSets.issue")
            .toBool();
      },
      "stale review");
  if (selected().contains("renamed") ||
      !eval("namedSets.preview.changes.some(v=>v[0]==='renamed') && "
            "namedSets.preview.changes.some(v=>v[0]==='replaced')")
           .toBool())
    std::exit(4);
  QSignalSpy frame(w, &QQuickWindow::frameSwapped);
  w->update();
  wait([&] { return !frame.isEmpty(); }, "render");
  if (!w->grabWindow().save("/work/changes.png"))
    std::exit(5);
  apply("renamed");
  open();
  hit("forgetSet0");
  wait(
      [&] {
        return eval("namedSets.saved.length===1 && "
                    "namedSets.saved[0].name==='Second'")
            .toBool();
      },
      "forget");
  fprintf(stderr, "PASS named selections union difference intersection rename "
                  "replace stale\n");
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
