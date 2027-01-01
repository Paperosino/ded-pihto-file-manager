#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QPointer>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTest>
#include <QTimer>
#include <array>
#include <cstdlib>

static void check(bool ok, const char *reason) {
  if (!ok) {
    fprintf(stderr, "FAIL sections %s\n", reason);
    std::exit(1);
  }
}

static void probe(QQuickWindow *w, QQmlEngine *) {
  auto *bar = w->findChild<QQuickItem *>("widePlacesSidebar");
  auto *places = w->findChild<QObject *>("placesModel");
  check(bar && places, "sidebar");
  auto *list = bar->property("navigationItem").value<QQuickItem *>();
  check(list, "list");
  auto *content = list->property("contentItem").value<QQuickItem *>();
  auto *model = qobject_cast<QAbstractItemModel *>(
      list->property("model").value<QObject *>());
  check(content && model, "model");
  auto wait = [&](auto fn, const char *label) {
    if (!QTest::qWaitFor(fn, 6000)) {
      w->grabWindow().save("/work/failure.png");
      check(false, label);
    }
  };
  wait(
      [&] {
        return places->property("ready").toBool() && model->rowCount() > 74;
      },
      "long fixture");
  const auto id = model->roleNames().key("id", -1);
  check(id >= 0, "identity role");
  const auto key = [&](int row) {
    return model->index(row, 0).data(id).toString();
  };
  int header = 0;
  while (header < model->rowCount() && key(header) != "section/recent")
    ++header;
  check(header > 20 && header < model->rowCount() - 40 &&
            key(header + 1) == "recent/action",
        "middle");
  auto find = [&](QString name) -> QQuickItem * {
    for (auto *child : content->childItems()) {
      auto *item = child->findChild<QQuickItem *>("place-" + name);
      if (item && item->isVisible())
        return item;
    }
    return nullptr;
  };
  QSignalSpy initial(w, &QQuickWindow::frameSwapped);
  w->update();
  wait([&] { return !initial.isEmpty() && !places->property("busy").toBool(); },
       "initial layout");
  list->setProperty("currentIndex", header);
  check(QMetaObject::invokeMethod(list, "positionViewAtIndex",
                                  Q_ARG(int, header + 1), Q_ARG(int, 1)),
        "center");
  const std::array<QString, 4> names{key(header - 1), key(header),
                                     "section/places", "home"};
  auto inside = [&](QQuickItem *item) {
    if (!item || !item->isVisible() || item->opacity() <= 0 ||
        item->height() <= 0)
      return false;
    const auto bounds = item->mapRectToItem(list, item->boundingRect());
    return bounds.top() >= -0.5 && bounds.bottom() <= list->height() + 0.5;
  };
  wait(
      [&] {
        return std::all_of(names.begin(), names.end(),
                           [&](auto name) { return inside(find(name)); });
      },
      "visible neighbors");
  // Positioning schedules polish. Establish the baseline after the first real
  // swap.
  QSignalSpy swaps(w, &QQuickWindow::frameSwapped);
  w->update();
  wait([&] { return !swaps.isEmpty(); }, "baseline frame");
  QObject scope;
  int createdRows = 0, destroyedRows = 0;
  QSet<QQuickItem *> observed;
  auto observe = [&] {
    for (auto *delegate : content->childItems()) {
      if (observed.contains(delegate) ||
          delegate->metaObject()->indexOfProperty("record") < 0)
        continue;
      observed.insert(delegate);
      ++createdRows;
      QObject::connect(delegate, &QObject::destroyed, &scope, [&, delegate] {
        observed.remove(delegate);
        ++destroyedRows;
      });
    }
  };
  observe();
  check(!observed.isEmpty(), "delegate lifetime instrumentation");
  createdRows = 0;
  QObject::connect(content, &QQuickItem::childrenChanged, &scope, observe);
  std::array<QPointer<QQuickItem>, 4> original;
  int destroyed = 0, replacements = 0, changed = 0, resets = 0, moved = 0,
      added = 0, removed = 0, frames = 0;
  for (int i = 0; i < 4; i++) {
    original[i] = find(names[i]);
    QObject::connect(original[i], &QObject::destroyed, &scope,
                     [&] { ++destroyed; });
  }
  const auto y = list->property("contentY").toDouble();
  const auto center =
      original[1]->mapToScene(original[1]->boundingRect().center()).toPoint();
  check(y > 100 && original[3]->property("checked").toBool(), "selection");
  QObject::connect(model, &QAbstractItemModel::dataChanged, &scope,
                   [&] { ++changed; });
  QObject::connect(model, &QAbstractItemModel::modelReset, &scope,
                   [&] { ++resets; });
  QObject::connect(model, &QAbstractItemModel::rowsMoved, &scope,
                   [&] { ++moved; });
  auto range = [&](int start, int end) {
    check(start == header + 1 && end == start + 1, "wrong interval");
  };
  QObject::connect(model, &QAbstractItemModel::rowsInserted, &scope,
                   [&](QModelIndex, int a, int b) {
                     range(a, b);
                     ++added;
                   });
  QObject::connect(model, &QAbstractItemModel::rowsRemoved, &scope,
                   [&](QModelIndex, int a, int b) {
                     range(a, b);
                     ++removed;
                   });
  QObject::connect(
      w, &QQuickWindow::afterSynchronizing, &scope,
      [&] {
        ++frames;
        observe();
        for (int i = 0; i < 4; i++) {
          auto *item = find(names[i]);
          if (item && item != original[i])
            ++replacements;
          if (!inside(item) || item != original[i])
            fprintf(stderr,
                    "name=%s y=%.1f h=%.1f vh=%.1f old=%p new=%p frame=%d "
                    "updates=%d\n",
                    qPrintable(names[i]),
                    item ? item->mapToItem(list, QPointF()).y() : -1.,
                    item ? item->height() : 0., list->height(),
                    (void *)original[i].data(), (void *)item, frames,
                    added + removed);
          check(inside(item) && item == original[i],
                "neighbor lost during frame");
        }
        check(original[3]->property("checked").toBool(), "home lost");
        check(std::abs(list->property("contentY").toDouble() - y) < 0.51,
              "scroll drift");
        const auto now = original[1]
                             ->mapToScene(original[1]->boundingRect().center())
                             .toPoint();
        if (now != center)
          fprintf(stderr, "center %d %d -> %d %d frame %d updates %d\n",
                  center.x(), center.y(), now.x(), now.y(), frames,
                  added + removed);
        check(original[1]
                      ->mapToScene(original[1]->boundingRect().center())
                      .toPoint() == center,
              "anchor drift");
      },
      Qt::DirectConnection);
  const int count = model->rowCount();
  std::array<QImage, 4> reference;
  for (int i = 0; i <= 20; i++) {
    if (i) {
      QTest::mouseClick(w, Qt::LeftButton, {}, center);
      wait(
          [&] {
            return !places->property("busy").toBool() &&
                   model->rowCount() == count - 2 * (i % 2);
          },
          "toggle");
    }
    const int before = frames;
    w->update();
    wait([&] { return frames > before; }, "frame");
    const auto frame = w->grabWindow();
    check(frame.save(QString("/work/%1.png").arg(i)), "capture");
    // The header changes icon and focus, but neighbors must retain glyphs.
    for (int j : {0, 2, 3}) {
      const auto crop = original[j]
                            ->mapRectToScene(original[j]->boundingRect())
                            .toAlignedRect();
      auto image = frame.copy(crop);
      int bright = 0;
      for (int y = 0; y < image.height(); ++y)
        for (int x = 0; x < image.width(); ++x)
          bright += qGray(image.pixel(x, y)) > 130;
      check(bright > 20, "blank neighbor");
      if (!i)
        reference[j] = image;
      else
        check(reference[j] == image, "neighbor pixels changed");
    }
    check(list->property("currentIndex").toInt() == header, "focus index");
  }
  fprintf(stderr,
          "sections created-replacements=%d destroyed=%d roles=%d resets=%d "
          "moves=%d insert=%d remove=%d frames=%d\n",
          replacements, destroyed, changed, resets, moved, added, removed,
          frames);
  fprintf(stderr, "all delegates created=%d destroyed=%d\n", createdRows,
          destroyedRows);
  check(!replacements && !destroyed && !changed && !resets && !moved &&
            added == 10 && removed == 10,
        "counters");
  fprintf(stderr, "PASS sections 10 cycles\n");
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
