#include <QDBusInterface>
#include <QGuiApplication>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>

static void probe(QQuickWindow *w, QQmlEngine *) {
  auto *view = w->findChild<QQuickItem *>("folderView");
  auto *places = w->findChild<QObject *>("placesModel");
  if (!places)
    qFatal("missing model");
  auto path = [&] { return view->property("activeLocation").toString(); };
  auto wait = [&](auto fn, const char *description) {
    if (!QTest::qWaitFor(fn, 8000)) {
      w->grabWindow().save("/work/failure.png");
      fprintf(stderr, "failed %s at %s rows=%s\n", description,
              qPrintable(path()),
              places->property("volumes").toByteArray().constData());
      std::exit(1);
    }
  };
  auto volumes = [&](int expected) {
    return QJsonDocument::fromJson(places->property("volumes").toByteArray())
               .array()
               .size() == expected;
  };
  auto button = [&](QString name) { return w->findChild<QQuickItem *>(name); };
  auto click = [&](QQuickItem *item) {
    const auto point =
        item->mapToScene(item->boundingRect().center()).toPoint();
    if (!item->isVisible() || !item->isEnabled() ||
        !w->geometry().translated(-w->position()).contains(point))
      qFatal("unreachable control");
    QTest::mouseClick(w, Qt::LeftButton, {}, point);
  };
  bool narrow = false;
  auto device = [&](QString name) -> QQuickItem * {
    auto *bar = button(narrow ? "narrowPlacesSidebar" : "widePlacesSidebar");
    if (!bar || !bar->isVisible())
      return nullptr;
    auto *list = bar->property("navigationItem").value<QQuickItem *>();
    if (!list)
      return nullptr;
    auto *content = list->property("contentItem").value<QQuickItem *>();
    if (!content)
      return nullptr;
    const QString key =
        "place-volume//org/freedesktop/UDisks2/block_devices/" + name;
    for (auto *child : content->childItems()) {
      auto *item = child->findChild<QQuickItem *>(key);
      if (item && item->isVisible() &&
          item->property("text").toString().contains("Data") &&
          item->property("text").toString().contains(name))
        return item;
    }
    return nullptr;
  };
  auto open = [&](QString name) {
    wait([&] { return device(name) != nullptr; }, "button");
    click(device(name));
    wait([&] { return path() == "/work/" + name; }, "opened");
  };
  wait([&] { return volumes(2) && path() == "/work/home"; }, "startup");
  if (w->property("storageDialogRef").value<QObject *>())
    qFatal("dialog initialized without explicit request");
  open("alpha");
  open("beta");
  QDBusInterface service("org.freedesktop.UDisks2", "/org/freedesktop/UDisks2",
                         "test.Storage", QDBusConnection::systemBus());
  auto change = [&](bool mounted) {
    if (service.call("External", mounted).type() != QDBusMessage::ReplyMessage)
      qFatal("signal");
    wait([&] { return volumes(mounted ? 3 : 2); }, "hotplug");
  };
  change(true);
  wait([&] { return device("external") != nullptr; }, "first arrival");
  if (path() != "/work/beta")
    qFatal("arrival changed location");
  change(false);
  wait([&] { return device("external") == nullptr; }, "departure");
  if (path() != "/work/beta")
    qFatal("departure changed location");
  change(true);
  if (path() != "/work/beta")
    qFatal("reset");
  wait([&] { return device("external") != nullptr; }, "third");
  w->grabWindow().save("/work/wide.png");
  w->resize(640, 620);
  narrow = true;
  wait([&] { return w->property("narrowPlaces").toBool(); }, "width");
  if (!QMetaObject::invokeMethod(w, "focusPlaces"))
    qFatal("drawer");
  wait(
      [&] {
        return device("external") &&
               device("external")->mapToScene(QPointF()).x() >= 0;
      },
      "drawer");
  w->grabWindow().save("/work/narrow.png");
  open("external");
  wait(
      [&] {
        auto *drawer = w->findChild<QObject *>("placesDrawer");
        return drawer && !drawer->property("visible").toBool();
      },
      "drawer closed");
  change(false);
  wait(
      [&] {
        auto *home = button("removedVolumeHome");
        return home && home->height() > 0 && home->width() > 0 &&
               home->isVisible() && home->isEnabled();
      },
      "exit");
  click(button("removedVolumeHome"));
  wait([&] { return path() == "/work/home"; }, "home");
  w->resize(1100, 760);
  wait([&] { return !w->property("narrowPlaces").toBool(); }, "wide again");
  auto *bar = button("widePlacesSidebar");
  auto *entry = bar->findChild<QQuickItem *>("storageButton");
  if (!entry)
    qFatal("missing storage button");
  click(entry);
  auto dialogMatches = [&](QString uri) {
    auto *dialog = w->property("storageDialogRef").value<QObject *>();
    if (!dialog || !dialog->property("opened").toBool())
      return false;
    auto *model = dialog->findChild<QObject *>("storageModel");
    if (!model || model->property("busy").toBool())
      return false;
    auto rows =
        QJsonDocument::fromJson(model->property("devices").toByteArray())
            .array();
    for (const auto &row : rows) {
      auto obj = row.toObject();
      if (obj["uuid"] == "external")
        return obj["uri"] == uri;
    }
    return false;
  };
  wait([&] { return dialogMatches(""); }, "dialog unmounted");
  change(true);
  wait([&] { return dialogMatches("file:///work/external"); },
       "dialog attached");
  change(false);
  wait([&] { return dialogMatches(""); }, "dialog detached");
  fprintf(stderr, "PASS devices dialog startup twins external detach reattach "
                  "narrow home\n");
  qApp->quit();
}
static void setup() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      if (!w || !w->isVisible())
        continue;
      auto *view = w->findChild<QQuickItem *>("folderView");
      if (view && view->hasActiveFocus() && qmlEngine(view)) {
        timer->stop();
        probe(w, qmlEngine(view));
        return;
      }
    }
  });
  timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(setup)
