#include <QAccessible>
#include <QMimeData>
#include <QDir>
#include <QDragEnterEvent>
#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QPointer>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTest>
#include <QTimer>
#include <array>
#include <cstdlib>
static void check(bool ok, const char *why) {
  if (!ok) {
    fprintf(stderr, "FAIL bookmarks %s\n", why);
    std::exit(1);
  }
}
#include "pin-drop.inc"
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
  auto side = item("widePlacesSidebar");
  auto d = side->findChild<QObject *>("bookmarkEditor");
  auto m = w->findChild<QObject *>("placesModel");
  check(d && m && side->isVisible(), "places");
  auto wait = [&](auto predicate, const char *what) {
    if (!QTest::qWaitFor(predicate, 6000)) {
      w->grabWindow().save("/work/failure.png");
      check(false, what);
    }
    frame();
  };
  auto ready = [&] {
    return m->property("ready").toBool() && !m->property("busy").toBool();
  };
  auto entries = [&] {
    return QJsonDocument::fromJson(m->property("entries").toByteArray())
        .array();
  };
  auto pin = item("pinCurrentFavorite");
  wait([&] { return ready() && pin->isEnabled(); }, "places loaded");
  auto field = side->findChild<QQuickItem *>("bookmarkName");
  auto section = side->findChild<QQuickItem *>("bookmarkSection");
  check(field && section && !side->findChild<QObject *>("addBookmarkButton") &&
            item("importBookmarksButton")->isVisible(),
        "single pin and import");
  auto opened = [&] { return ready() && d->property("opened").toBool(); };
  auto closed = [&] { return ready() && !d->property("visible").toBool(); };
  auto act = [&](const char *id) {
    auto i = side->findChild<QQuickItem *>(id);
    check(i && i->isEnabled() && i->isVisible() &&
              QRectF(0, 0, w->width(), w->height()).contains(rect(i)),
          id);
    click(i);
  };
  auto key = [&] {
    QTest::keyClick(w, Qt::Key_D, Qt::ControlModifier);
    wait(opened, "Ctrl+D");
  };
  auto save = [&] {
    act("bookmarkSave");
    wait(closed, "save");
  };
  auto text = [&] { return field->property("text").toString(); };
  auto phase = qgetenv("BOOKMARK_PHASE");
  wait([&] { return ready() && pin->isEnabled(); }, "ready");
  bool offline = false;
  for (auto row : entries()) {
    auto obj = row.toObject();
    if (obj["bookmarkId"] == "absent")
      offline = !obj["available"].toBool() && obj["label"] == "Offline";
  }
#include "repair.inc"
#include "groups.inc"
  check(offline, "offline bookmark");
#include "review.inc"
#include "anchor.inc"
#include "matches.inc"
#include "reorder.inc"
#include "missing-place.inc"
#include "pin-scenarios.inc"
  if (phase == "restart") {
    // Inject only the single-folder source classification. Deliver the drag
    // through the real Qt window and require a copy-only acknowledgement.
    const QString uri = "file:///work/home";
    check(w->setProperty("draggedFolderUri", uri), "folder offer");
    auto list = item("placesList");
    w->resize(1024, 1150);
    frame();
    auto findDrop = [](auto &self, QQuickItem *parent) -> QQuickItem * {
      if (parent->objectName() == "bookmarkHeaderDrop")
        return parent;
      for (auto *child : parent->childItems())
        if (auto *found = self(self, child))
          return found;
      return nullptr;
    };
    check(QMetaObject::invokeMethod(list, "positionViewAtEnd"), "scroll to end");
    frame();
    auto target = findDrop(findDrop, list);
    if (!target || !rect(list).contains(rect(target).center())) {
      qWarning() << "drop" << target << rect(list) << side->property("draggedFolder") << list->property("count");
      w->grabWindow().save("/work/failure.png");
    }
    check(target && rect(list).contains(rect(target).center()), "drop visible");
    auto pos = rect(target).center().toPoint();
    QMimeData mime;
    mime.setUrls({QUrl(uri)});
    const auto actions = Qt::CopyAction | Qt::MoveAction;
    QDragEnterEvent enter(pos, actions, &mime, Qt::LeftButton, Qt::NoModifier);
    QCoreApplication::sendEvent(w, &enter);
    QDropEvent drop(pos, actions, &mime, Qt::LeftButton, Qt::NoModifier);
    QCoreApplication::sendEvent(w, &drop);
    w->setProperty("draggedFolderUri", "");
    check(drop.isAccepted() && drop.dropAction() == Qt::CopyAction, "pin drop");
  } else {
    click(pin);
  }
  wait(opened, "address pin");
  if (phase == "edit") {
    check(text() == "home" && pin->property("checked").toBool() &&
              d->property("justPinned").toBool(),
          "quick label");
    check(w->grabWindow().save("/work/quick.png"), "quick frame");
    act("removeBinding");
    wait(closed, "undo");
    check(!pin->property("checked").toBool(), "undo state");
    key();
    field->setProperty("text", "");
    save();
    click(pin);
    wait(opened, "reopen");
    check(text() == "home", "default");
    act("removeBinding");
    wait(closed, "remove");
    click(pin);
    wait(opened, "re-add");
    const QString overBytes(150, QChar(0x0416));
    field->setProperty("text", overBytes);
    act("bookmarkSave");
    wait([&] { return opened() && d->property("problem") == "label"; },
         "UTF-8 length rejection");
    check(text() == overBytes, "invalid draft");
    field->setProperty("text", "Personal");
    save();
    key();
    check(text() == "Personal", "own title");
    section->setProperty("text", "Team");
    save();
    key();
    check(section->property("text") == "Team", "moved");
    section->setProperty("text", "");
    save();
    key();
    field->setProperty("text", "Project");
    section->setProperty("text", "Work");
    frame();
    act("copyBinding");
    wait(closed, "second group");
    key();
    section->setProperty("text", "Work");
    field->setProperty("text", "Collision");
    frame();
    act("bookmarkSave");
    wait([&] { return opened() && d->property("problem") == "duplicate"; },
         "duplicate");
    check(text() == "Collision" && w->grabWindow().save("/work/conflict.png"),
          "draft");
  } else if (phase == "limit") {
    section->setProperty("text", "Extra");
    field->setProperty("text", "Keep draft");
    frame();
    act("copyBinding");
    wait([&] { return opened() && d->property("problem") == "limit"; },
         "500 bindings");
    check(text() == "Keep draft", "limit draft");
  } else {
    check(text() == "Personal" && !d->property("justPinned").toBool(),
          "restart");
    if (phase == "readonly") {
      field->setProperty("text", "Unsaved");
      act("bookmarkSave");
      wait([&] { return opened() && d->property("problem") == "request"; },
           "readonly");
      check(text() == "Unsaved" && w->grabWindow().save("/work/readonly.png"),
            "write error draft");
    } else {
      act("showBookmark");
      wait(closed, "show");
      wait([&] { return item("placesList")->hasActiveFocus(); }, "show focus");
    }
  }
  fprintf(stderr, "PASS bookmarks %s\n", phase.constData());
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
