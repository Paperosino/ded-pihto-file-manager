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
#include <sys/inotify.h>
#include <unistd.h>
static void check(bool ok, const char *why) {
  if (!ok) {
    fprintf(stderr, "FAIL properties %s\n", why);
    std::exit(1);
  }
}
static void probe(QQuickWindow *w, QQmlEngine *) {
  auto item = [&](const char *name) {
    auto i = w->findChild<QQuickItem *>(name);
    check(i, name);
    return i;
  };
  auto frame = [&] {
    for (int n = 0; n < 3; n++) {
      QSignalSpy spy(w, &QQuickWindow::frameSwapped);
      w->update();
      check(QTest::qWaitFor([&] { return spy.count() > 0; }, 2000), "frame");
    }
  };
  auto rect = [](QQuickItem *i) {
    return i->mapRectToScene(i->boundingRect());
  };
  auto click = [&](QQuickItem *i) {
    QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier,
                      rect(i).center().toPoint());
    frame();
  };
  w->resize(1024, 600);
  frame();
  auto d = w->findChild<QObject *>("propertiesDialog");
  auto m = w->findChild<QObject *>("propertiesModel");
  check(d && m && w->size() == QSize(1024, 600), "dialog/window");
  auto wait = [&](auto predicate, const char *what) {
    check(QTest::qWaitFor(predicate, 5000), what);
    frame();
  };
  auto grab = [&](QString label) {
    auto close = item("propertiesClose");
    check(close->isVisible() && close->isEnabled() &&
              QRectF(0, 0, 1024, 600).contains(rect(close)),
          "close");
    check(w->grabWindow().save("/work/" + label + ".png"), "grab");
  };
  auto close = [&] {
    click(item("propertiesClose"));
    wait([&] { return !d->property("visible").toBool(); }, "closed");
  };
  auto *model = w->findChild<QAbstractItemModel *>("folderModel");
  auto *view = item("folderView");
  wait([&] { return model && model->rowCount() == 105; }, "listing");
  const auto watch = inotify_init1(IN_NONBLOCK | IN_CLOEXEC);
  check(watch >= 0 && inotify_add_watch(watch, qgetenv("HOME").constData(),
                                        IN_ACCESS | IN_OPEN) >= 0,
        "watch");
  auto noRead = [&] {
    alignas(inotify_event) char events[16384];
    for (;;) {
      auto len = read(watch, events, sizeof events);
      if (len < 0) {
        check(errno == EAGAIN, "inotify");
        break;
      }
      for (ssize_t i = 0; i < len;) {
        auto *e = reinterpret_cast<inotify_event *>(events + i);
        check(!(e->mask & IN_Q_OVERFLOW), "queue overflow");
        if (e->len && QByteArray(e->name).endsWith(".png"))
          qFatal("unexpected access %s", e->name);
        i += sizeof(inotify_event) + e->len;
      }
    }
  };
  const QStringList states{"cloud", "local", "conflict", "error", "unknown"};
  auto badges = [&](QString mode) {
    auto inspect = [&](auto &&self, QQuickItem *node, QStringList &found) -> void {
      if (!node->isVisible())
        return;
      if (node->objectName() == "fileSyncBadge") {
        auto *row = node->parentItem();
        while (row && !row->property("accessibilityItemDescription").isValid())
          row = row->parentItem();
        check(row, "badge belongs to a file");
        const auto name = row->property("entryUri").toString().section(QLatin1Char(47), -1);
        const int n = name.left(3).toInt() - 1;
        const auto state = node->property("stateCode").toString();
        const auto description = node->property("description").toString();
        if (n >= 0 && n < states.size() && state == states[n] && !description.isEmpty()
            && row->property("accessibilityItemDescription").toString().contains(description)
            && rect(row).intersects(rect(node)) && w->contentItem()->boundingRect().contains(rect(node)))
          found << state;
      }
      for (auto *child : node->childItems())
        self(self, child, found);
    };
    const auto ready = QTest::qWaitFor([&] {
      QStringList found;
      inspect(inspect, view, found);
      found.removeDuplicates();
      return found.size() == states.size();
    }, 5000);
    frame();
    if (!ready) {
      auto dump = [&](auto &&self, QQuickItem *node) -> void {
        if (node->property("accessibilityItemDescription").isValid() ||
            node->objectName() == "fileSyncBadge")
          qWarning() << node->property("name") << node->property("description") << node->property("entryUri") << node->property("stateCode")
                     << node->property("accessibilityItemDescription") << node->isVisible() << rect(node);
        for (auto *child : node->childItems())
          self(self, child);
      };
      dump(dump, view);
      w->grabWindow().save("/work/failed.png");
      qFatal("Missing badges in %s", qPrintable(mode));
    }
    check(w->grabWindow().save("/work/badges-" + mode + ".png"), "badge frame");
    noRead();
    fprintf(stderr, "PASS %s five sync badges without content access\n", qPrintable(mode));
  };
  badges("initial");
  QTest::keyClick(w, Qt::Key_End);
  wait([&] { return view->property("currentIndex").toInt() == 104; }, "end");
  QTest::keyClick(w, Qt::Key_Home);
  wait([&] { return view->property("currentIndex").toInt() == 0; }, "home");
  // Exercise the real deferred thumbnail request before inspecting properties.
  auto protectedPreview = [](auto &&self, QQuickItem *node) -> bool {
    if (!node->isVisible())
      return false;
    if (node->objectName() == "listCachedThumbnail" ||
        node->objectName() == "gridCachedThumbnail") {
      for (auto *obj : node->parentItem()->children())
        if (obj->property("requestedUri").toString().contains(".png") &&
            obj->property("errorCode").toString() == "unsupported")
          return true;
    }
    for (auto *c : node->childItems())
      if (self(self, c))
        return true;
    return false;
  };
  wait([&] { return protectedPreview(protectedPreview, w->contentItem()); },
       "no thumbnail");
  noRead();
  w->resize(1540, 920);
  frame();
  for (QString mode : {"icons", "gallery", "columns", "list"}) {
    check(QMetaObject::invokeMethod(view, "setMode", Q_ARG(QVariant, mode)),
          "setMode");
    wait([&] { return view->property("mode").toString() == mode; }, "mode");
    QTest::keyClick(w, Qt::Key_Home);
    if (mode == "icons" || mode == "list") {
      badges(mode);
    } else {
      wait(
          [&] {
            auto *preview = w->findChild<QObject *>(mode + "PreviewModel");
            return preview &&
                   preview->property("errorCode").toString() == "cloud" &&
                   !preview->property("busy").toBool();
          },
          "explicit cloud preview");
      wait([&] {
        auto *status = w->findChild<QQuickItem *>(mode + "PreviewStatus");
        return status && status->isVisible() &&
               status->property("text").toString().simplified().contains("· 7 Б.");
      }, "cloud file size before loading");
      bool reachable = false;
      for (auto *button : w->findChildren<QQuickItem *>())
        if (button->isVisible() && button->isEnabled() &&
            button->property("text").toString() == "Загрузить просмотр" &&
            QRectF(0, 0, w->width(), w->height()).contains(rect(button)))
          reachable = true;
      check(reachable, "load control");
      check(w->grabWindow().save("/work/" + mode + ".png"), "preview frame");
    }
    noRead();
    fprintf(stderr, "PASS %s no implicit file reads\n", qPrintable(mode));
  }
  wait(
      [&] {
        return view->hasActiveFocus() &&
               view->property("currentIndex").toInt() == 0;
      },
      "restore focus");
  w->resize(1024, 600);
  frame();
  for (QString state : {"cloud", "local", "conflict", "error", "unknown"}) {
    QTest::keyClick(w, Qt::Key_Return, Qt::AltModifier);
    wait(
        [&] {
          return d->property("opened").toBool() &&
                 !m->property("busy").toBool();
        },
        "ready");
    fprintf(stderr, "uri=%s status=%s error=%s read=%d\n",
            qPrintable(m->property("requestedUri").toString()),
            qPrintable(m->property("cloudState").toString()),
            qPrintable(m->property("error").toString()),
            m->property("cloudReadable").toBool());
    check(m->property("cloudState").toString() == state, "status");
    check(item("cloudStatus")->isVisible() &&
              item("cloudDownload")->isVisible(),
          "capabilities");
    grab(state);
    if (state == "unknown") {
      click(item("cloudRefresh"));
      wait(
          [&] {
            return !m->property("busy").toBool() &&
                   m->property("cloudState").toString() == "unknown";
          },
          "refresh");
      click(item("cloudDownload"));
      wait(
          [&] {
            auto *copy = w->findChild<QObject *>("copyDialog");
            return copy && copy->property("opened").toBool();
          },
          "copy handoff");
      break;
    }
    close();
    QTest::keyClick(w, Qt::Key_Down);
  }
  ::close(watch);
  fprintf(stderr, "PASS E06 statuses refresh copy and passive scrolling\n");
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
