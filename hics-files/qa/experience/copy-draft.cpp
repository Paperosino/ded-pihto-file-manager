#include "../choose-folder.hpp"
#include <QAbstractItemModel>
#include <QClipboard>
#include <QDir>
#include <QGuiApplication>
#include <QJSValue>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <sys/stat.h>

#include <QInputMethodEvent>
static void probe(QQuickWindow *w, QQuickItem *) {
  auto item = [&](const char *id) { return w->findChild<QQuickItem *>(id); };
  auto *dialog = w->findChild<QObject *>("copyDialog");
  auto *job = w->findChild<QObject *>("copyJob");
  if (!dialog || !job)
    qFatal("missing copy controls");
  auto check = [&](bool ok, const char *reason) {
    if (ok)
      return;
    auto *path = item("copyDestinationPath");
    qWarning() << reason << (path ? path->property("text") : QVariant())
               << dialog->property("conflictsLeft")
               << job->property("conflictExceptions")
               << dialog->property("decisionNotice")
               << dialog->property("visible") << w->activeFocusItem();
    w->grabWindow().save("/work/failure.png");
    std::exit(1);
  };
  auto press = [&](const char *id) {
    auto *i = item(id);
    check(i &&
              QTest::qWaitFor([&] { return i->isVisible() && i->isEnabled(); }),
          id);
    i->forceActiveFocus();
    QTest::keyClick(w, Qt::Key_Space);
  };
  QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
  auto *command = item("copyToButton");
  check(command && QTest::qWaitFor([&] { return command->isEnabled(); }),
        "copy command available");
  if (command->isVisible()) {
    press("copyToButton");
  } else {
    press("toolbarMore");
    auto *menu = w->findChild<QObject *>("toolbarMoreMenu");
    check(menu && QTest::qWaitFor(
                      [&] { return menu->property("opened").toBool(); }),
          "overflow opened");
    auto selected = [&] {
      auto *list = menu->property("contentItem").value<QQuickItem *>();
      auto *row =
          list ? list->property("currentItem").value<QQuickItem *>() : nullptr;
      return row && row->property("text") == command->property("text");
    };
    for (int i = 0; i <= menu->property("count").toInt() && !selected(); ++i)
      QTest::keyClick(w, Qt::Key_Down);
    check(selected(), "copy command reachable in overflow");
    QTest::keyClick(w, Qt::Key_Return);
  }
  check(chooseFolder(w, nullptr, "/work", "copyTo"), "initial destination");
  auto *field = item("copyDestinationPath");
  check(field, "loaded copy destination");
  check(QTest::qWaitFor([&] { return dialog->property("opened").toBool(); }),
        "opened");
  auto enter = [&](QString text) {
    check(chooseFolder(w,field,text),"choose folder");
    check(QTest::qWaitFor([&]{return field->property("text")==text;}),"confirmed folder");
  };
  auto wait = [&](int n, const char *why) {
    check(QTest::qWaitFor([&] {
            return dialog->property("visible").toBool() &&
                   dialog->property("conflictsLeft").toInt() == 2 &&
                   QJsonDocument::fromJson(
                       job->property("conflictExceptions").toByteArray())
                           .array()
                           .size() == n;
          }),
          why);
  };
  enter("/work/out");
  wait(0, "initial");
  press("copyCompare");
  press("copyPairDecision");
  wait(1, "first");
  press("copyNextConflict");
  press("copyPairDecision");
  wait(2, "second");
  check(chooseFolder(w,field,"/work/other","copyFolder",true),"cancel edit");
  wait(2,"cancel retains decisions");
  const auto mode = qgetenv("DRAFT_MODE");
  if (mode == "other") {
    enter("/work/other");
    wait(0, "new directory");
  } else {

    QFile f(mode == "source" ? "/work/home/a.txt" : "/work/out/a.txt");
    check(QFile::rename(f.fileName(), "/work/old") &&
              f.open(QIODevice::WriteOnly | QIODevice::NewOnly) &&
              f.write("changed") == 7,
          "swap");
    f.close();
    enter("/work/out");
    wait(1, "changed");
    const auto sources =
        QJsonDocument::fromJson(dialog->property("sourcesJson").toByteArray())
            .array();
    int retained = QJsonDocument::fromJson(
                       job->property("conflictExceptions").toByteArray())
                       .array()
                       .at(0)
                       .toInt(-1);
    check(sources.size() == 2 && retained >= 0 && retained < 2 &&
              QUrl(sources.at(retained).toObject()["uri"].toString())
                      .toLocalFile() == "/work/home/b.txt",
          "sibling");
  }
  check(item("copyDecisionNotice")->isVisible() &&
            !job->property("busy").toBool(),
        "notice");
  for (QString dir : {"home", "out", "other"}) {
    for (QString name : {"a", "b"}) {
      QFile f("/work/" + dir + "/" + name + ".txt");
      bool changed = name == "a" && ((dir == "home" && mode == "source") ||
                                     (dir == "out" && mode == "target"));
      check(f.open(QIODevice::ReadOnly) &&
                f.readAll() ==
                    (changed ? QString("changed") : dir + "-" + name).toUtf8(),
            "disk");
    }
  }
  fprintf(stderr, "PASS copy draft %s\n", mode.constData());
  qApp->quit();
}
static void setup() {
  qunsetenv("LD_PRELOAD");
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      auto *view = w ? w->findChild<QQuickItem *>("folderView") : nullptr;
      auto *folder =
          w ? w->findChild<QAbstractItemModel *>("folderModel") : nullptr;
      if (!folder || folder->property("busy").toBool() ||
          folder->property("sorting").toBool() ||
          folder->property("refreshing").toBool() ||
          folder->rowCount() !=
              QDir("/work/home").entryList({"*.txt"}, QDir::Files).size())
        continue;
      if (view && w->isVisible() && view->hasActiveFocus()) {
        timer->stop();
        probe(w, view);
        return;
      }
    }
  });
  timer->start(50);
}
Q_COREAPP_STARTUP_FUNCTION(setup)
