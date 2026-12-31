// HM-DPF-003. The only external mutation is a rename in the fixture.
#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QProcess>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>

static void run(QQuickWindow *w, QAbstractItemModel *model) {
  auto *view = w->findChild<QQuickItem *>("folderView");
  if (!view)
    qFatal("No folder view");
  auto menu = [&] { return w->findChild<QObject *>("fileContextMenu"); };
  auto key = [&](Qt::Key k, Qt::KeyboardModifiers m = Qt::NoModifier) {
    QTest::keyClick(w, k, m);
  };
  auto item = [&] {
    return view->property("currentItem").value<QQuickItem *>();
  };
  auto count = [&] { return model->property("selectedCount").toInt(); };
  auto wait = [&](auto check, const char *label) {
    if (QTest::qWaitFor(check, 5000))
      return;
    auto *m = menu();
    qCritical() << "FAIL" << label << view->property("mode")
                << view->property("currentIndex") << count()
                << w->activeFocusItem();
    if (m)
      qCritical() << m->property("opened") << m->property("targetUri")
                  << m->property("joined") << m->property("x")
                  << m->property("y") << m->property("width")
                  << m->property("height") << m->property("attachment");
    w->grabWindow().save("/work/failure.png");
    std::exit(1);
  };
  auto ready = [&] {
    return view->hasActiveFocus() && model->rowCount() == 2 && item() &&
           !view->property("switching").toBool() &&
           !model->property("busy").toBool();
  };
  auto close = [&] {
    key(Qt::Key_Escape);
    wait([&] { return ready() && !menu()->property("visible").toBool(); },
         "close");
  };
  auto open = [&](bool pointer, const QString &file, QString shot) {
    if (pointer)
      QTest::mouseClick(
          w, Qt::RightButton, Qt::NoModifier,
          item()
              ->mapToScene({item()->width() / 2, item()->height() / 2})
              .toPoint());
    else
      key(Qt::Key_Menu);
    wait(
        [&] {
          return menu() && menu()->property("opened").toBool() &&
                 menu()->property("targetUri").toString() ==
                     "file:///work/home/" + file &&
                 menu()->property("joined").toBool();
        },
        "joined menu");
    auto *surface = w->findChild<QQuickItem *>("fileMenuMembrane");
    if (!surface || !surface->isVisible())
      qFatal("No surface");
    const auto layout = surface->property("placement").toMap();
    const auto neck = layout["join"].toRectF(), body = layout["body"].toRectF();
    if (neck.isEmpty() || body.isEmpty())
      qFatal("Detached menu");
    const auto frame = w->grabWindow();
    const auto center =
        view->mapToScene(neck.center()) * frame.devicePixelRatio();
    if (!frame.save("/work/" + shot + ".png") ||
        frame.pixelColor(center.toPoint()) !=
            surface->property("color").value<QColor>())
      qFatal("No painted contact");
  };
  wait(ready, "initial");
  for (bool grid : {false, true}) {
    if (grid)
      key(Qt::Key_1, Qt::ControlModifier);
    wait(
        [&] {
          return ready() && view->property("iconsActive").toBool() == grid;
        },
        "mode");
    key(Qt::Key_Home);
    wait(
        [&] {
          return ready() && count() == 1 &&
                 view->property("currentIndex").toInt() == 0;
        },
        "first");
    open(true, "a.txt", grid ? "grid" : "list");
    close();
    key(Qt::Key_End, Qt::ShiftModifier);
    wait(
        [&] {
          return count() == 2 && view->property("currentIndex").toInt() == 1;
        },
        "selection");
    open(false, "b.txt", grid ? "grid-key" : "list-key");
    QQuickItem *first = nullptr;
    auto *list = menu()->property("contentItem").value<QQuickItem *>();
    if (!list ||
        !QMetaObject::invokeMethod(list, "itemAtIndex", qReturnArg(first),
                                   Q_ARG(int, 0)) ||
        !first || first->property("actionId").toString() != "open" ||
        first->isEnabled() ||
        first->property("disabledReason").toString().isEmpty() || count() != 2)
      qFatal("Disabled Open");
    QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier,
                      first->mapToScene({20, first->height() / 2}).toPoint());
    if (!menu()->property("opened").toBool() || count() != 2)
      qFatal("Disabled command activated");
    if (!grid)
      close();
  }
  if (QProcess::execute("/usr/bin/mv",
                        {"/work/home/b.txt", "/work/home/c.txt"}) != 0)
    qFatal("rename");
  const int role = model->roleNames().key("entryUri", -1);
  wait(
      [&] {
        return ready() && !menu()->property("visible").toBool() &&
               menu()->property("targetRow").toInt() < 0 && role >= 0 &&
               model->index(1, 0).data(role).toString() ==
                   "file:///work/home/c.txt";
      },
      "external rename");
  fprintf(stderr,
          "PASS menu motion pointer key list grid multi disabled rename\n");
  qApp->quit();
}
static void start() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      if (!w || !w->isVisible())
        continue;
      auto *m = w->findChild<QAbstractItemModel *>("folderModel");
      if (!m || m->property("busy").toBool() || !m->rowCount())
        continue;
      timer->stop();
      run(w, m);
      return;
    }
  });
  timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(start)
