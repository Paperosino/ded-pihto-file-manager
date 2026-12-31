#include <QAbstractItemModel>
#include <QAccessible>
#include <QClipboard>
#include <QDir>
#include <QGuiApplication>
#include <QJSValue>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQuickItem>
#include <QQuickTextDocument>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTest>
#include <QTextBlock>
#include <QTextLayout>
#include <QTimer>
#include <sys/stat.h>

#include <QInputMethodEvent>
static void probe(QQuickWindow *w, QQuickItem *) {
  auto item = [&](const char *id) {
    auto visit = [&](auto &&self, QQuickItem *parent) -> QQuickItem * {
      if (parent->objectName() == id)
        return parent;
      for (auto *child : parent->childItems())
        if (auto *result = self(self, child))
          return result;
      return nullptr;
    };
    return visit(visit, w->contentItem());
  };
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
  auto idle = [&] {
    return dialog->property("opened").toBool() &&
           !batch->property("busy").toBool() && preview->property("count") == 2;
  };
  check(QTest::qWaitFor(idle), "initial");
#include "rename-table.inc"
#include "rename-tags.inc"
  const QString before = "<b>X é 👍🏽.txt";
  press("batchRenameScope");
  QTest::keyClick(w, Qt::Key_End);
  QTest::keyClick(w, Qt::Key_Return);
  check(QTest::qWaitFor([&] {
          return item("batchRenameScope")->property("currentIndex") == 2;
        }),
        "scope");
  auto run = [&](QString tag, QString after, QString from, QString to) {
    field->forceActiveFocus();
    QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
    QInputMethodEvent ime;
    ime.setCommitString(after);
    QCoreApplication::sendEvent(field, &ime);
    QQuickItem *label = nullptr;
    auto find = [&](auto &&self, QQuickItem *parent) -> QQuickItem * {
      if (parent->objectName() == "batchNameChange" &&
          parent->property("before") == before &&
          parent->property("after") == after && parent->isVisible())
        return parent;
      for (auto *child : parent->childItems())
        if (auto *result = self(self, child))
          return result;
      return nullptr;
    };
    check(QTest::qWaitFor([&] {
            label = find(find, preview);
            return idle() && label;
          }),
          "names");
    auto *left = label->findChild<QQuickItem *>("batchBefore");
    auto *right = label->findChild<QQuickItem *>("batchAfter");
    check(left && right, "columns");
    auto document = [&](QQuickItem *side) {
      auto *quick =
          side->property("textDocument").value<QQuickTextDocument *>();
      check(quick, "document");
      return quick->textDocument();
    };
    auto *doc = document(left);
    auto *result = document(right);
    auto *a = QAccessible::queryAccessibleInterface(label);
    check(a && a->text(QAccessible::Name).contains(before) &&
              a->text(QAccessible::Name).contains(after),
          "spoken names");
    QString marked, italic;
    bool ok = QTest::qWaitFor(
        [&] {
          marked.clear();
          italic.clear();
          for (auto *side : {doc, result})
            for (auto b = side->begin(); b.isValid(); b = b.next()) {
              for (const auto &r : b.layout()->formats()) {
                if (r.format.fontUnderline() &&
                    r.format.fontWeight() >= QFont::Bold &&
                    r.format.foreground().style() != Qt::NoBrush &&
                    r.format.background().style() == Qt::NoBrush)
                  marked += b.text().mid(r.start, r.length);
                if (r.format.fontItalic())
                  italic += b.text().mid(r.start, r.length);
              }
            }
          return marked == from + to && italic == ".txt" + after.right(4);
        },
        2000);
    if (!ok)
      qWarning() << tag << doc->toPlainText() << marked << italic;
    check(ok, "ranges");
    check(doc->toPlainText().contains(before) &&
              result->toPlainText().contains(after),
          "literal");
    auto rect = [](QQuickItem *i) {
      return i->mapRectToScene(i->boundingRect());
    };
    auto *issue =
        label->parentItem()->findChild<QQuickItem *>("batchNameIssue");
    check(issue && QTest::qWaitFor([&] {
            return issue->isVisible() &&
                   rect(issue).top() >= rect(label).bottom() - 0.5;
          }),
          "separate error");
    check(QTest::qWaitFor([&] {
            const auto list = rect(preview);
            const auto next = rect(item("batchNextProblem"));
            const auto apply = rect(item("batchRenameApply"));
            const auto close = rect(item("batchRenameClose"));
            const QRectF screen(0, 0, w->width(), w->height());
            return screen.contains(list) && list.contains(rect(label)) &&
                   list.contains(rect(issue)) && screen.contains(next) &&
                   next.bottom() <= list.top() + 0.5 &&
                   list.bottom() <= std::min(apply.top(), close.top()) + 0.5;
          }),
          "preview and controls within window");
    if (tag == "extension")
      check(rect(left).bottom() <= rect(right).top(), "stacked");
    else
      check(rect(left).right() <= rect(right).left(), "columns apart");
    w->grabWindow().save("/work/" + tag + ".png");
  };
  run("one", "<b>Y é 👍🏽.txt", "X", "Y");
  run("islands", "<b>Y é 👍🏽!.txt", "X", "Y!");
  run("case", "<b>x é 👍🏽.txt", "X", "x");
  run("space", "<b>Xé 👍🏽.txt", " ", "");
  run("accent", "<b>X è 👍🏽.txt", "é", "è");
  run("emoji", "<b>X é 👍🏻.txt", "👍🏽", "👍🏻");
  w->resize(480, 700);
  run("extension", "<b>X é 👍🏽.txz", "t", "z");
  fprintf(stderr, "PASS rename highlight\n");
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
              QDir("/work/home").entryList(QDir::Files).size())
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
