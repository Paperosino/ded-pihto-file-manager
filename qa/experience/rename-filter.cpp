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
  auto check = [&](bool ok, const char *reason) {
    if (ok)
      return;
    w->grabWindow().save("/work/failure.png");
    qFatal("FAIL %s", reason);
  };
  auto press = [&](const char *id) {
    check(QTest::qWaitFor([&] {
            return item(id) && item(id)->isVisible() && item(id)->isEnabled();
          }),
          id);
    item(id)->forceActiveFocus();
    QTest::keyClick(w, Qt::Key_Space);
  };
  QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
  QTest::keyClick(w, Qt::Key_R, Qt::ControlModifier | Qt::ShiftModifier);
  auto *dialog = w->findChild<QObject *>("batchRenameDialog");
  auto *batch = w->findChild<QObject *>("batchRenameModel");
  auto *preview = item("batchRenamePreview"),
       *field = item("batchRenamePattern");
  check(dialog && batch && preview && field, "controls");
  auto json = [&] { return batch->property("previewJson").toByteArray(); };
  auto rows = [&] {
    return QJsonDocument::fromJson(json()).object().value("rows").toArray();
  };
  auto ready = [&] {
    return dialog->property("opened").toBool() &&
           !batch->property("busy").toBool() && rows().size() == 500;
  };
  check(QTest::qWaitFor(ready, 15000), "500 rows");
  auto edit = [&](QString text, QString verdict) {
    field->forceActiveFocus();
    QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
    QInputMethodEvent ime;
    ime.setCommitString(text);
    QCoreApplication::sendEvent(field, &ime);
    auto valid = QTest::qWaitFor(
        [&] {
          return ready() && rows().first().toObject()["verdict"] == verdict &&
                 rows().last().toObject()["verdict"] == verdict;
        },
        5000);
    if (!valid)
      qWarning() << text << rows().first() << rows().last()
                 << field->property("text");
    check(valid, "boundary verdicts");
  };
  auto visible = [&] {
    return dialog->property("visibleRows")
        .value<QJSValue>()
        .toVariant()
        .toList();
  };
  auto jump = [&](int page, int row) {
    press("batchNextProblem");
    check(QTest::qWaitFor([&] {
            return dialog->property("page") == page &&
                   preview->property("currentIndex") == row &&
                   preview->property("count") == (page == 2 ? 100 : 200);
          }),
          "jump");
  };
  for (bool conflict : {true, false}) {
    edit(conflict ? ".{name}" : "{name:1-5}-{n}",
         conflict ? "Conflict" : "Error");
    auto original = json();
    check(!batch->property("canApply").toBool(), "invalid plan");
    press("batchFilterProblems");
    check(visible().size() == 2 && dialog->property("changeCount").toInt() == 498
              && json() == original && !batch->property("canApply").toBool(),
          "problems only must preserve all 500 verdicts");
    press("batchFilterProblems");
    jump(0, 0);
    jump(2, 99);
    jump(0, 0);
    press(conflict ? "batchFilterConflicts" : "batchFilterErrors");
    auto filtered = visible();
    auto old = [&](int i) {
      return filtered[i].toMap().value("old").toString();
    };
    check(preview->property("count") == 2 && filtered.size() == 2 &&
              old(0) == rows().first().toObject()["old"].toString() &&
              old(1) == rows().last().toObject()["old"].toString(),
          "only endpoints");
    press("batchNextProblem");
    press("batchNextProblem");
    check(preview->property("currentIndex") == 1, "filtered next");
    w->grabWindow().save(conflict ? "/work/conflicts.png" : "/work/errors.png");
    press("batchFilterAll");
    check(visible().size() == 500 && json() == original &&
              !batch->property("canApply").toBool() &&
              preview->property("count") == 200,
          "same plan and numbers");
  }
  edit("{name}", "Unchanged");
  press("batchFilterUnchanged");
  check(dialog->property("rowFilter") == "Unchanged" &&
            visible().size() == 500 && !item("batchNextProblem")->isEnabled(),
        "unchanged");
  press("batchFilterUnchanged");
  check(dialog->property("rowFilter") == "", "toggle");
  check(dialog->property("changeCount").toInt() == 0, "unchanged count");
  edit("{name}-{n}", "Changed");
  check(dialog->property("changeCount").toInt() == 500, "change count");
  check(batch->property("canApply").toBool() &&
            rows().first().toObject()["new"].toString().endsWith("-1.txt") &&
            rows().last().toObject()["new"].toString().endsWith("-500.txt"),
        "valid numbering");
  fprintf(stderr, "PASS rename filter 500\n");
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
