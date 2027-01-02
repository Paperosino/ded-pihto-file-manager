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
  check(chooseFolder(w,field,"/small","copyFolder",true),"cancel unchanged");
  enter("/small");
  press("copyStart");
  check(QTest::qWaitFor([&] {
          auto *button = item("copyChooseVolume");
          return button && button->isVisible() && button->isEnabled();
        }),
        "shortage");
  check(w->grabWindow().save("/work/short.png"), "capture shortage");
  press("copyChooseVolume");
  check(QTest::qWaitFor([&] { return field->isEnabled(); }), "editable");
  enter("/work/other");
  auto *preview = item("copyRemainingPaths");
  check(preview && QTest::qWaitFor([&] {
          return preview->isVisible() &&
                 preview->property("count").toInt() == 2 &&
                 preview->property("folder").toString() == "file:///work/other";
        }),
        "preview");
  check(QDir("/work/other").isEmpty() && QDir("/small").isEmpty(),
        "premature copy");
  check(w->grabWindow().save("/work/review.png"), "capture review");
  press("copyStart");
  check(QTest::qWaitFor([&] {
          auto state =
              QJsonDocument::fromJson(job->property("snapshot").toByteArray())
                  .object();
          return state["phase"].toInt() == 3 && state["copied"].toInt() == 2 &&
                 state["directCopies"].toInt(-1) == 0;
        }),
        "safe copy");
  for (QString name : {"a", "b"}) {
    QFile src("/work/home/" + name + ".txt"),
        dst("/work/other/" + name + ".txt");
    check(src.open(QIODevice::ReadOnly) && dst.open(QIODevice::ReadOnly) &&
              src.size() == 1048576 && src.readAll() == dst.readAll(),
          "contents");
  }
  check(QDir("/small").isEmpty(), "original volume");
  fprintf(stderr, "PASS remaining safe copy\n");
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
