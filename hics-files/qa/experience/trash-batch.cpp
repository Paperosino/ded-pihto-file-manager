#include <QDir>
#include <QFile>
#include <QGuiApplication>
#include <QInputMethodEvent>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>

// Delegates and popups can have a different QObject and visual parent.
static QQuickItem *entryNamed(QQuickItem *item, const QString &name) {
  if (!item || !item->isVisible())
    return nullptr;
  if (item->objectName() == name)
    return item;
  for (auto *child : item->childItems())
    if (auto *match = entryNamed(child, name))
      return match;
  return nullptr;
}
static void probe(QQuickWindow *w, QQuickItem *view) {
  auto *list = w->findChild<QQuickItem *>("trashPanelList");
  auto *model = w->findChild<QObject *>("trashModel");
  auto *filter = w->findChild<QQuickItem *>("trashFilter");
  if (!view || !list || !model || !filter)
    qFatal("Missing panel");
  auto count = [&] { return list->property("count").toInt(); };
  auto item = [&](QString name) { return entryNamed(w->contentItem(), name); };
  auto text = [&](QString name) {
    auto *i = item(name);
    return i ? i->property("text")
                   .toString()
                   .remove(QChar(0x2066))
                   .remove(QChar(0x2068))
                   .remove(QChar(0x2069))
             : QString();
  };
  auto wait = [&](auto fn, const char *label) {
    if (!QTest::qWaitFor(fn, 6000)) {
      for (int n = 0; n < count(); n++)
        fprintf(stderr, "row %d [%s] [%s] busy=%d\n", n,
                qPrintable(text("trashDate-" + QString::number(n))),
                qPrintable(text("trashVolume-" + QString::number(n))),
                model->property("busy").toBool());
      fprintf(stderr, "FAIL %s count=%d error=%s entries=%s\n", label, count(),
              qPrintable(model->property("error").toString()),
              qPrintable(model->property("entries").toString().left(600)));
      w->grabWindow().save("/work/fail.png");
      std::exit(1);
    }
  };
  auto click = [&](const char *name) {
    wait([&] { return item(name) && item(name)->isEnabled(); }, name);
    auto *i = item(name);
    QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier,
                      i->mapToScene(i->boundingRect().center()).toPoint());
  };
  const bool ru = qgetenv("HICS_FM_UI_LANGUAGE") == "ru";
  if (ru)
    w->setWidth(550);
  QTest::keyClick(w, Qt::Key_Delete, Qt::ControlModifier | Qt::AltModifier);
  wait([&] { return count() == 3 && !model->property("busy").toBool(); },
       "listing");
  auto read = [](QString path) {
    QFile f(path);
    if (!f.open(QIODevice::ReadOnly))
      qFatal("Missing fixture");
    return f.readAll();
  };
  auto selected = [&](int n) {
    for (int i = 0; i < n; ++i) {
      auto *button = item("trashChoose-" + QString::number(i));
      if (!button || !button->property("checked").toBool())
        return false;
    }
    return text("restoreChosen").contains("(" + QString::number(n) + ")");
  };
  click("trashChoose-0");
  click("trashChoose-1");
  click("trashChoose-2");
  wait([&] { return selected(3); }, "selection");
  if (!w->grabWindow().save("/work/selected.png"))
    std::exit(1);
  click("restoreChosen");
  wait(
      [&] {
        return item("trashConflictCancel") &&
               item("trashConflictCancel")->hasActiveFocus();
      },
      "conflict");
  if (read("/work/home/a.txt") != "original-a.txt" ||
      read("/work/home/b.txt") != "occupied" ||
      read("/work/data/Trash/files/c.txt") != "original-c.txt")
    qFatal("Wrong prefix");
  QTest::keyClick(w, Qt::Key_Escape);
  wait(
      [&] {
        return text("trashReceipt-0")
                   .contains(ru ? "Восстановлено" : "Restored") &&
               text("trashReceipt-1").contains(ru ? "Отменено" : "Cancelled") &&
               text("trashReceipt-2")
                   .contains(ru ? "Не выполнялось" : "Not attempted");
      },
      "cancel report");
  if (!w->grabWindow().save("/work/cancel.png"))
    std::exit(1);
  click("trashReportClose");
  wait([&] { return !item("trashReportClose") && count() == 2 && selected(2); },
       "retain two");
  click("restoreChosen");
  click("trashRestoreAlternative");
  wait(
      [&] {
        return text("trashReceipt-0")
                   .contains(ru ? "под новым именем" : "under a new name") &&
               text("trashReceipt-1").contains("c.txt") &&
               text("trashReceipt-1")
                   .contains(ru ? "Доступ запрещён" : "Access denied") &&
               !model->property("error").toString().isEmpty();
      },
      "partial report");
  if (!w->grabWindow().save("/work/partial.png"))
    std::exit(1);
  if (read("/work/home/b.txt") != "occupied" ||
      read("/work/home/b (restored).txt") != "original-b.txt" ||
      read("/work/data/Trash/files/c.txt") != "original-c.txt")
    qFatal("Unexpected partial output");
  click("trashReportClose");
  wait([&] { return !item("trashReportClose") && count() == 1 && selected(1); },
       "retain failed");
  if (!QFile::setPermissions("/work/home/blocked", QFile::ReadOwner |
                                                       QFile::WriteOwner |
                                                       QFile::ExeOwner))
    qFatal("Repair fixture");
  click("restoreChosen");
  wait(
      [&] {
        return count() == 0 && text("trashReceipt-0").contains("c.txt") &&
               text("trashReceipt-0")
                   .contains(ru ? "Восстановлено" : "Restored") &&
               !item("restoreChosen");
      },
      "retry");
  fprintf(
      stderr,
      "PASS trash batch cancel prefix alternative failure retained retry\n");
  qApp->quit();
}
static void setup() {
  qunsetenv("LD_PRELOAD");
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      auto *view = w ? w->findChild<QQuickItem *>("folderView") : nullptr;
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
