#include <QAbstractItemModel>
#include <QAccessible>
#include <QGuiApplication>
#include <QQmlContext>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTest>
#include <QTimer>

namespace {
void exercise(QQuickWindow *w) {
  const auto profile = qgetenv("UX_PROFILE").split(':');
  auto *context = QQmlEngine::contextForObject(w);
  auto *prefs = context->contextProperty("hicsPreferences").value<QObject *>();
  if (!prefs || prefs->property("uiScale").toInt() != profile[1].toInt() ||
      prefs->property("themeMode").toInt() != profile[2].toInt() ||
      prefs->property("highContrast").toBool() != bool(profile[3].toInt()) ||
      context->contextProperty("hicsReducedMotion").toBool() !=
          bool(profile[4].toInt()) ||
      (qGuiApp->layoutDirection() == Qt::RightToLeft) != (profile[0] == "ar"))
    qFatal("profile mismatch %s", qgetenv("UX_PROFILE").constData());
  auto *view = w->findChild<QQuickItem *>("folderView");
  auto *button = w->findChild<QQuickItem *>("applicationMenuButton");
  auto *path = w->findChild<QQuickItem *>("navigationPathBar");
  auto *address = w->findChild<QQuickItem *>("addressField");
  if (!view || !button || !path)
    qFatal("missing primary controls");
  for (auto size : {QSize(1366, 768), QSize(1100, 760), QSize(760, 520),
                    QSize(640, 520), QSize(480, 520)}) {
    QSignalSpy swapped(w, &QQuickWindow::frameSwapped);
    w->resize(size);
    if (!QTest::qWaitFor([&] {
          return !swapped.isEmpty() &&
                 w->contentItem()->size() == QSizeF(size) &&
                 w->size() == size && view->hasActiveFocus();
        }))
      qFatal("resize or view focus");
    swapped.clear();
    w->update();
    if (!QTest::qWaitFor([&] { return !swapped.isEmpty(); }))
      qFatal("layout frame");
    auto grab = [&](QString tag) {
      auto frame = w->grabWindow();
      if (frame.size() != size ||
          !frame.save("/work/" + QString::number(size.width()) + "-" + tag +
                      ".png"))
        qFatal("frame");
    };
    grab("main");
    auto *places = w->findChild<QQuickItem *>("widePlacesSidebar");
    if (!places)
      qFatal("missing places sidebar");
    if (size == QSize(760, 520)) {
      const bool compact = profile[1].toInt() >= 150;
      if (places->isVisible() == compact ||
          (compact && view->width() < size.width() * .9))
        qCritical() << "FAIL places crowd file pane" << size << view->width();
      if (compact) {
        if (!w->property("narrowPlaces").toBool())
          qFatal("places drawer unavailable");
        QTest::keyClick(w, Qt::Key_F9);
        if (!QTest::qWaitFor([&] {
              auto *drawer = w->findChild<QQuickItem *>("narrowPlacesSidebar");
              return drawer && drawer->isVisible() && w->activeFocusItem() &&
                     drawer->isAncestorOf(w->activeFocusItem());
            }))
          qFatal("places drawer focus");
        grab("places");
        QTest::keyClick(w, Qt::Key_Escape);
        if (!QTest::qWaitFor([&] { return view->hasActiveFocus(); }))
          qFatal("places drawer return");
      }
    }
    for (auto *item : {button, path, view}) {
      auto bounds = item->mapRectToScene(item->boundingRect());
      qInfo() << size << item->objectName() << bounds << item->isVisible();
      if (!item->isVisible() || bounds.isEmpty() ||
          !QRectF(QPointF(), size).adjusted(-1, -1, 1, 1).contains(bounds))
        qCritical() << "FAIL bounds" << item->objectName() << size;
    }
    if (size.width() <= 640 && profile[1] == "200") {
      for (QPointF hit : {QPointF(.5, .5), QPointF(.1, .5), QPointF(.9, .5),
                          QPointF(.5, .1), QPointF(.5, .9)}) {
        auto *more = w->findChild<QQuickItem *>("toolbarMore");
        auto *overflow = w->findChild<QObject *>("toolbarMoreMenu");
        if (more)
          qInfo() << "more" << more->mapRectToScene(more->boundingRect())
                  << more->isVisible() << overflow;
        if (!more || !overflow || !more->isVisible() ||
            !QRectF(QPointF(), size)
                 .contains(more->mapRectToScene(more->boundingRect())))
          qFatal("overflow clipped");
        QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier,
                          more->mapToScene({more->width() * hit.x(),
                                            more->height() * hit.y()})
                              .toPoint());
        if (!QTest::qWaitFor(
                [&] { return overflow->property("opened").toBool(); }))
          qFatal("overflow click");
        auto *tab = w->findChild<QQuickItem *>("firstLocationTab");
        auto *action = w->findChild<QObject *>("more-firstLocationTab");
        if (!tab || (!tab->isVisible() &&
                     (!action || !action->property("enabled").toBool())))
          qFatal("new tab lost");
        if (hit == QPointF(.5, .5))
          grab("more");
        QTest::keyClick(w, Qt::Key_Escape);
        if (!QTest::qWaitFor(
                [&] { return !overflow->property("visible").toBool(); }))
          qFatal("overflow dismissal");
      }
    }
    auto *accessible = QAccessible::queryAccessibleInterface(button);
    if (!accessible || accessible->text(QAccessible::Name).trimmed().isEmpty())
      qFatal("menu accessible name");
    qInfo() << "name" << accessible->text(QAccessible::Name);
    QTest::mouseClick(
        w, Qt::LeftButton, Qt::NoModifier,
        button->mapToScene(button->boundingRect().center()).toPoint());
    auto *menu = w->findChild<QObject *>("applicationMenu");
    if (!menu ||
        !QTest::qWaitFor([&] { return menu->property("opened").toBool(); }))
      qFatal("menu click");
    grab("menu");
    QTest::keyClick(w, Qt::Key_Escape);
    if (!QTest::qWaitFor([&] { return !menu->property("visible").toBool(); }))
      qFatal("dismiss");
    QTest::keyClick(w, Qt::Key_L, Qt::ControlModifier);
    if (!QTest::qWaitFor([&] { return address && address->hasActiveFocus(); }))
      qFatal("address");
    QTest::keyClick(w, Qt::Key_Escape);
  }
  fprintf(stderr, "PASS %s\n", qgetenv("UX_PROFILE").constData());
  qApp->quit();
}
void start() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      if (!w || !w->isVisible())
        continue;
      auto *model = w->findChild<QAbstractItemModel *>("folderModel");
      if (!model || model->property("busy").toBool() || model->rowCount() != 2)
        continue;
      timer->stop();
      exercise(w);
      return;
    }
  });
  timer->start(100);
}
} // namespace
Q_COREAPP_STARTUP_FUNCTION(start)
