#include <QAccessible>
#include <QFile>
#include <QGuiApplication>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>

static QByteArray speech() {
  QFile f(qEnvironmentVariable("HICS_ORCA_SPEECH_LOG"));
  return f.open(QIODevice::ReadOnly) ? f.readAll() : QByteArray();
}

static void probe(QQuickWindow *w) {
  auto wait = [](auto predicate, const char *why) {
    if (!QTest::qWaitFor(predicate, 10000))
      qFatal("%s", why);
  };
  auto focus = [w](const char *name) {
    return w->activeFocusItem() && w->activeFocusItem()->objectName() == name;
  };
  wait([&] { return focus("tile") && speech().contains("Open"); }, "initial");
  auto *layer = w->property("layers").value<QQuickItem *>();
  if (!layer)
    qFatal("no overlay");
  auto audit = [&](const QString &name) {
    QMap<QString, int> counts;
    auto visit = [&](auto &&self, QAccessibleInterface *a) -> void {
      if (!a || !a->isValid())
        qFatal("invalid interface");
      for (auto *item = qobject_cast<QQuickItem *>(a->object()); item;
           item = item->parentItem())
        if (item == layer)
          qFatal("decorative layer exposed");
      const auto label = a->text(QAccessible::Name);
      if (a->role() == QAccessible::Button && label.isEmpty())
        qFatal("unnamed button");
      if (!label.isEmpty())
        ++counts[label];
      for (int i = 0; i < a->childCount(); ++i)
        self(self, a->child(i));
    };
    visit(visit, QAccessible::queryAccessibleInterface(w));
    qInfo() << counts;
    if (w->property("moving").toBool() && layer->childItems().isEmpty())
      qFatal("no visual proxy");
    for (const auto &key : {QString("Open preview"), QString("Close preview"),
                            QString("Show details"), QString("Back to preview"),
                            QString("Your preview note")}) {
      int depth = w->property("depth").toInt();
      int expected = key == "Open preview"      ? 0
                     : key == "Back to preview" ? 2
                                                : 1;
      if (counts.value(key) != (depth == expected ? 1 : 0))
        qFatal("wrong action count");
    }
    if (counts[name] != 1)
      qFatal("missing or duplicate %s", qPrintable(name));
  };
  auto action = [&](QQuickItem *item, const QString &name) {
    auto *iface = QAccessible::queryAccessibleInterface(item);
    auto *actions = iface ? iface->actionInterface() : nullptr;
    if (!actions || !actions->actionNames().contains(name))
      qFatal("no action");
    actions->doAction(name);
  };
  audit("Open preview");
  action(w->activeFocusItem(), QAccessibleActionInterface::pressAction());
  wait([&] { return focus("note"); }, "preview focus");
  if (!w->property("moving").toBool())
    qFatal("preview not moving");
  audit("Show details");
  wait(
      [&] {
        return !w->property("moving").toBool() && speech().contains("note");
      },
      "preview speech");
  action(w->findChild<QQuickItem *>("details"),
         QAccessibleActionInterface::setFocusAction());
  wait([&] { return focus("details"); }, "selection focus");
  wait([] { return speech().contains("Show"); }, "selection speech");
  action(w->activeFocusItem(), QAccessibleActionInterface::pressAction());
  wait([&] { return focus("dismiss"); }, "dialog focus");
  if (!w->property("moving").toBool())
    qFatal("dialog not moving");
  audit("Back to preview");
  wait(
      [&] {
        return !w->property("moving").toBool() && speech().contains("Back");
      },
      "dialog speech");
  audit("Back to preview");
  // Allow delayed AT-SPI utterances to reach the recorder after the last frame.
  QTest::qWait(750);
  qInfo() << "PASS nested accessible";
  qApp->quit();
}
static void setup() {
  qunsetenv("LD_PRELOAD");
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    auto *w = qobject_cast<QQuickWindow *>(QGuiApplication::focusWindow());
    if (!w || !w->isActive())
      return;
    timer->stop();
    probe(w);
  });
  timer->start(50);
}
Q_COREAPP_STARTUP_FUNCTION(setup)
