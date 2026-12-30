#include <QClipboard>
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
  wait([&] { return count() == 2 && !model->property("busy").toBool(); },
       "listing");

  for (int n = 0; n < 2; ++n) {
    const QString mid = n ? "Север" : "Юг";
    const QString expected = "/work/home/Очень длинное название проекта/" +
                             mid +
                             "/Документы%20и отчёты/Общий архив/отчёт.txt";
    const auto suffix = QString::number(n);
    auto *button = item("trashCopyPath-" + suffix);
    auto *path = item("trashPath-" + suffix);
    auto *hint = item("trashHint-" + suffix);
    if (!button || !path || !hint || text("trashPath-" + suffix) != expected ||
        text("trashHint-" + suffix) != mid ||
        !hint->property("font").value<QFont>().bold())
      qFatal("Missing path or distinct fragment");
    button->forceActiveFocus();
    wait(
        [&] {
          return button->hasActiveFocus() &&
                 path->height() >=
                     path->property("contentHeight").toReal() - 1 &&
                 path->width() >= path->property("contentWidth").toReal() - 1;
        },
        "focused path");
    if (n)
      QTest::keyClick(w, Qt::Key_Space);
    else
      click("trashCopyPath-0");
    wait([&] { return QGuiApplication::clipboard()->text() == expected; },
         "clipboard");
  }
  click("trashChoose-1");
  wait(
      [&] {
        return item("trashChoose-1")->property("checked").toBool() &&
               !item("trashChoose-0")->property("checked").toBool() &&
               text("restoreChosen").contains("(1)");
      },
      "choice");
  if (!w->grabWindow().save("/work/choice.png"))
    qFatal("Missing capture");
  fprintf(stderr, "PASS trash path focus copy literal selection\n");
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
