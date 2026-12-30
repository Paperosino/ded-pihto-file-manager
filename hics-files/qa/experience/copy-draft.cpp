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
  auto *field = item("copyDestinationPath");
  if (!dialog || !job || !field)
    qFatal("missing copy controls");
  auto check = [&](bool ok, const char *reason) {
    if (ok)
      return;
    qWarning() << reason << field->property("text")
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
  press("copyToButton");
  check(QTest::qWaitFor([&] { return field->isVisible(); }), "open");
  auto enter = [&](QString text) {
    field->forceActiveFocus();
    QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
    QInputMethodEvent ime;
    ime.setCommitString(text);
    QCoreApplication::sendEvent(field, &ime);
    check(field->property("text") == text, "address");
    QTest::keyClick(w, Qt::Key_Return);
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
  auto typo = [&] {
    field->forceActiveFocus();
    field->setProperty("cursorPosition",
                       field->property("text").toString().size());
    QTest::keyClick(w, Qt::Key_X);
    check(job->property("conflictExceptions").toString() == "[]" &&
              field->property("text").toString().endsWith("x"),
          "paused");
  };
  typo();
  QTest::keyClick(w, Qt::Key_Backspace);
  wait(2, "backspace");
  typo();
  QTest::keyClick(w, Qt::Key_Escape);
  wait(2, "escape");
  const auto mode = qgetenv("DRAFT_MODE");
  if (mode == "other") {
    enter("/work/other");
    wait(0, "new directory");
  } else {
    typo();
    QFile f(mode == "source" ? "/work/home/a.txt" : "/work/out/a.txt");
    check(QFile::rename(f.fileName(), "/work/old") &&
              f.open(QIODevice::WriteOnly | QIODevice::NewOnly) &&
              f.write("changed") == 7,
          "swap");
    f.close();
    QTest::keyClick(w, Qt::Key_Backspace);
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
