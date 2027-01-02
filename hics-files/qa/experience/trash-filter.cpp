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
  const QString unknown =
      ru ? "Дата удаления неизвестна" : "Deletion date unknown";
  if (ru)
    w->setWidth(550);
  QTest::keyClick(w, Qt::Key_Delete, Qt::ControlModifier | Qt::AltModifier);
  wait(
      [&] {
        return !model->property("busy").toBool() && count() == 3 &&
               text("trashDate-0").contains("2026-03-15 12:23:34") &&
               text("trashVolume-0").contains("/diskB") &&
               text("trashDate-1").contains("2024-02-29") &&
               text("trashVolume-1").contains("/diskA") &&
               text("trashDate-2") == unknown;
      },
      "newest and unknown");
  auto *panel = w->findChild<QObject *>("trashPanel");
  auto *content =
      panel ? panel->property("contentItem").value<QQuickItem *>() : nullptr;
  if (!content || filter->mapToItem(content, QPointF()).x() <= 0 ||
      filter->height() < 44 || filter->width() <= 0)
    qFatal("Filter geometry");
  if (!w->grabWindow().save("/work/list.png"))
    std::exit(1);
  click("trashDateOrder");
  wait(
      [&] {
        return text("trashVolume-0").contains("/diskA") &&
               text("trashDate-2") == unknown;
      },
      "oldest");
  click("trashFilter");
  auto type = [&](QString value) {
    QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
    QInputMethodEvent ime;
    ime.setCommitString(value);
    QCoreApplication::sendEvent(w, &ime);
  };
  type("REPORT");
  wait([&] { return count() == 2; }, "name");
  list->forceActiveFocus();
  QTest::keyClick(w, Qt::Key_F, Qt::ControlModifier);
  wait([&] { return filter->hasActiveFocus() &&
                    filter->property("selectedText") == "REPORT"; }, "refocus filter");
  type("Projects");
  wait([&] { return count() == 1 && text("trashVolume-0").contains("/diskB"); },
       "folder");
  click("trashEmptyButton");
  wait(
      [&] {
        return text("trashEmptyScope")
                   .contains(ru ? "включая скрытые фильтром"
                                : "including items hidden by the filter") &&
               item("trashEmptyCancel") &&
               item("trashEmptyCancel")->hasActiveFocus();
      },
      "scope");
  if (!w->grabWindow().save("/work/warning.png"))
    std::exit(1);
  click("trashEmptyCancel");
  wait([&] { return !item("trashEmptyScope"); }, "cancel");
  click("trashRestore-0");
  wait(
      [&] {
        return count() == 0 && model->property("count") == 2 &&
               !model->property("busy").toBool() &&
               filter->property("text") == "Projects";
      },
      "restore filtered");
  click("trashFilterReset");
  wait([&] { return count() == 2 && text("trashVolume-0").contains("/diskA"); },
       "reset");
  fprintf(
      stderr,
      "PASS trash filter name folder dates volumes confirm restore reset\n");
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
