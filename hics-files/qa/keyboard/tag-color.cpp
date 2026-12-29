// REQ-KBD-131 / META-141. Send real input to the window only.
#include <QAbstractItemModel>
#include <QColor>
#include <QGuiApplication>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTest>
#include <QTimer>
#include <cstdio>
#include <cstdlib>

static QQuickItem *visual(QQuickItem *parent, const QString &name) {
  if (!parent || !parent->isVisible())
    return nullptr;
  if (parent->objectName() == name)
    return parent;
  for (auto *child : parent->childItems())
    if (auto *found = visual(child, name))
      return found;
  return nullptr;
}

static void exercise(QQuickWindow *w, QQuickItem *view,
                     QAbstractItemModel *model) {
  const auto stage = qgetenv("STAGE");
  auto object = [&](const QString &name) {
    return w->findChild<QObject *>(name);
  };
  auto opened = [&](const QString &name) {
    auto *popup = object(name);
    return popup && popup->property("opened").toBool();
  };
  auto focus = [&] {
    return w->activeFocusItem() ? w->activeFocusItem()->objectName()
                                : QString();
  };
  auto fail = [&](const QString &label) {
    auto *meta = object("propertiesModel");
    w->grabWindow().save("/work/" + QString::fromLatin1(stage) + "-failure.png");

    fprintf(stderr, "FAIL tag color %s %s focus=%s status=%d\n",
            stage.constData(), qPrintable(label), qPrintable(focus()),
            meta ? meta->property("annotationStatus").toInt() : -1);
    std::fflush(stderr);
    std::_Exit(EXIT_FAILURE);
  };
  auto wait = [&](auto condition, const QString &label) {
    if (!QTest::qWaitFor(condition, 8000))
      fail(label);
  };
  auto key = [&](Qt::Key k, Qt::KeyboardModifiers m = Qt::NoModifier) {
    QTest::keyClick(w, k, m);
  };
  auto seek = [&](const QString &name, Qt::Key direction = Qt::Key_Tab) {
    for (int i = 0; i < 80; i++) {
      if (focus() == name && w->activeFocusItem()->isEnabled() &&
          w->activeFocusItem()->isVisible())
        return;
      key(direction);
    }
    fail("unreachable " + name);
  };
  auto ready = [&] {
    return view->hasActiveFocus() && model->rowCount() == 1 &&
           !model->property("busy").toBool() &&
           !model->property("refreshing").toBool();
  };
  auto properties = [&] {
    wait(ready, "file view");
    key(Qt::Key_Home);
    wait([&] { return view->property("selectionCount").toInt() == 1; },
         "selected file");
    key(Qt::Key_Return, Qt::AltModifier);
    wait([&] { return opened("propertiesDialog"); }, "properties");
  };
  const bool pointer = stage == "pointer";
  auto activate = [&](const QString &name, Qt::Key direction = Qt::Key_Tab) {
    if (!pointer) {
      seek(name, direction);
      key(Qt::Key_Space);
      return;
    }
    QPoint point;
    QSignalSpy frames(w, &QQuickWindow::frameSwapped);
    int lastFrame = -1;
    int stable = 0;
    wait(
        [&] {
          auto *item = visual(w->contentItem(), name);
          if (!item || !item->isEnabled() || item->width() <= 0 ||
              item->height() <= 0)
            return false;
          const auto center = item->mapToScene(item->boundingRect().center());
          for (auto *parent = item->parentItem(); parent;
               parent = parent->parentItem())
            if (parent->clip() &&
                !parent->contains(parent->mapFromScene(center)))
              return false;
          w->update();
          if (frames.count() == lastFrame) return false;
          lastFrame = frames.count();
          stable = point == center.toPoint() ? stable + 1 : 0;
          point = center.toPoint();
          return stable >= 2 && w->contentItem()->contains(center);
        },
        "pointer target " + name);
    QTest::mouseMove(w, point);
    QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier, point);
  };
  auto readback = [&](const QString &tone) {
    wait(
        [&] {
          auto *flow = visual(w->contentItem(), "propertiesTagFlow");
          if (!flow)
            return false;
          for (auto *chip : flow->childItems()) {
            if (chip->property("modelData").toString() != "orchid" ||
                chip->property("tone").toString() != tone)
              continue;
            if (tone.isEmpty())
              return true;
            for (auto *dot : chip->childItems())
              if (dot->isVisible() && dot->width() > 0 &&
                  dot->property("color").value<QColor>() == QColor(tone))
                return true;
          }
          return false;
        },
        "chip " + tone);
  };
  const QString before = pointer            ? "purple"
                         : stage == "clear" ? "green"
                                            : "blue";
  const QString after = pointer ? "green" : stage == "clear" ? "" : "purple";
  properties();
  readback(before);
  wait(
      [&] {
        auto *edit = visual(w->contentItem(), "editMetadata");
        return edit && edit->isEnabled();
      },
      "editable metadata");
  activate("editMetadata");
  wait(
      [&] {
        return opened("annotationEditor") && focus() == "annotationFirst";
      },
      "editor");
  activate("annotationAction3", Qt::Key_Backtab);
  wait([&] { return visual(w->contentItem(), "annotationTag1") != nullptr; },
       "tag list");
  activate("annotationTag1");
  auto checked = [&](const QString &color) {
    auto *button = visual(w->contentItem(), "annotationColor-" + color);
    return button && button->property("checked").toBool();
  };
  wait([&] { return checked(before); }, "current color");
  const QString choice = after.isEmpty() ? "none" : after;
  activate("annotationColor-" + choice);
  wait([&] { return checked(choice); }, "selected color");
  if (stage == "cancel")
    key(Qt::Key_Escape);
  else
    activate("annotationSave");
  wait([&] { return !opened("annotationEditor"); }, "editor closed");
  readback(stage == "cancel" ? before : after);
  key(Qt::Key_Escape);
  wait([&] { return !opened("propertiesDialog") && ready(); },
       "close properties");
  fprintf(stderr, "PASS tag color %s\n", stage.constData());
  qApp->quit();
}
static void setup() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *surface : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(surface);
      if (!w || !w->isVisible())
        continue;
      auto *view = w->findChild<QQuickItem *>("folderView");
      auto *model = w->findChild<QAbstractItemModel *>("folderModel");
      if (view && model && view->hasActiveFocus()) {
        timer->stop();
        exercise(w, view, model);
        return;
      }
    }
  });
  timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(setup)
