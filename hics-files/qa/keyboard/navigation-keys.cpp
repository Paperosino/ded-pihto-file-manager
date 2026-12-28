// REQ-KBD-001/131. The packaged route never loads external QML. The source
// route exercises the edited manager in the application's registered engine.
#include <QDir>
#include <QFile>
#include <QGuiApplication>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTest>
#include <QTimer>

static QQuickWindow *loadManager(QQuickWindow *original, QQmlEngine *engine) {
  QFile source("/work/HicsFileManager.qml");
  if (!source.open(QIODevice::ReadOnly))
    std::exit(1);
  QQmlComponent component(engine);
  component.setData(source.readAll(),
                    QUrl("qrc:/hics/files/NavigationUnderTest.qml"));
  auto *w = qobject_cast<QQuickWindow *>(component.create());
  if (!w) {
    fprintf(stderr, "%s\n", qPrintable(component.errorString()));
    std::exit(1);
  }
  w->show();
  original->hide();
  w->requestActivate();
  return w;
}

static void probe(QQuickWindow *original, QQmlEngine *engine) {
  const bool source = QFile::exists("/work/HicsFileManager.qml");
  auto *w = source ? loadManager(original, engine) : original;
  auto *view = w->findChild<QQuickItem *>("folderView");
  auto *address = w->findChild<QQuickItem *>("addressField");
  auto *model = w->findChild<QObject *>("folderModel");
  auto *trash = w->findChild<QObject *>("trashPanel");
  if (!view || !model || !trash || !address)
    std::exit(1);
  auto tabs = [&] {
    return w->property("tabLocations")
        .value<QJSValue>()
        .property("length")
        .toInt();
  };
  auto index = [&] { return w->property("activeTab").toInt(); };
  auto path = [&] { return view->property("activeLocation").toString(); };
  auto wait = [&](auto fn, const char *label) {
    if (!QTest::qWaitFor(fn, 5000)) {
      fprintf(stderr, "FAIL %s tab=%d count=%d path=%s focus=%s\n", label,
              index(), tabs(), qPrintable(path()),
              w->activeFocusItem()
                  ? qPrintable(w->activeFocusItem()->objectName())
                  : "-");
      fprintf(stderr,
              "model rows=%d busy=%d refreshing=%d failure=%s error=%s "
              "viewFocus=%d\n",
              model->property("count").toInt(),
              model->property("busy").toBool(),
              model->property("refreshing").toBool(),
              qPrintable(model->property("listingFailure").toString()),
              qPrintable(model->property("error").toString()),
              view->hasActiveFocus());
      for (auto *empty : view->findChildren<QQuickItem *>("emptyState")) {
        auto *reason = empty->findChild<QQuickItem *>("emptyStateReason");
        fprintf(stderr,
                "placeholder visible=%d issue=%s action=%s reasonVisible=%d "
                "text=%s\n",
                empty->isVisible(),
                qPrintable(empty->property("issue").toString()),
                qPrintable(empty->property("action").toString()),
                reason && reason->isVisible(),
                reason ? qPrintable(reason->property("text").toString())
                       : "<missing label>");
      }
      for (auto *item = w->activeFocusItem(); item; item = item->parentItem())
        fprintf(stderr, "focus ancestor %s %s active=%d visible=%d\n",
                item->metaObject()->className(), qPrintable(item->objectName()),
                item->hasActiveFocus(), item->isVisible());
      std::exit(1);
    }
  };
  auto at = [&](int row, int count, const char *location, const char *label) {
    wait(
        [&] {
          return index() == row && tabs() == count && view->hasActiveFocus() &&
                 w->property("canReceiveTab").toBool() && path() == location &&
                 model->property("count").toInt() == 1 &&
                 model->property("listingFailure").toString().isEmpty() &&
                 model->property("error").toString().isEmpty();
        },
        label);
  };
  const auto ctrlAlt = Qt::ControlModifier | Qt::AltModifier;
  const auto ctrlShift = Qt::ControlModifier | Qt::ShiftModifier;
  const auto home = "/work/home";
  const auto child = "/work/home/child";
  at(0, 1, home, "start");
  QSignalSpy transfer(w, SIGNAL(pendingTransferChanged()));
  QSignalSpy paste(w, SIGNAL(pasteViewChanged()));
  if (!transfer.isValid() || !paste.isValid())
    qFatal("Missing transfer signals");
  auto *menu = view->findChild<QObject *>("keyboardPasteAsMenu");
  auto *picker = w->findChild<QObject *>("pastePicker");
  if (!menu || !picker)
    qFatal("Missing paste controls");
  auto opened = [](QObject *control) {
    return control->property("opened").toBool();
  };
  QTest::keyClick(w, Qt::Key_V, ctrlShift);
  wait([&] { return opened(menu) && menu->property("count").toInt() == 3 &&
                    menu->property("currentIndex").toInt() == 0; }, "paste modes");
  for (int i = 1; i < 3; ++i) {
    QTest::keyClick(w, Qt::Key_Down);
    wait([&] { return menu->property("currentIndex").toInt() == i; },
         "next paste mode");
  }
  QTest::keyClick(w, Qt::Key_Escape);
  wait([&] { return !menu->property("visible").toBool(); }, "close paste modes");
  at(0, 1, home, "return from paste modes");
  for (bool alternate : {false, true}) {
    QTest::keyClick(w, alternate ? Qt::Key_V : Qt::Key_Insert,
                    alternate ? ctrlAlt : ctrlShift);
    wait([&] { return opened(picker) && picker->property("foldersOnly").toBool() &&
                      picker->property("currentUri").toString() == "file:///work/home"; },
         "paste destination");
    QTest::keyClick(w, Qt::Key_Escape);
    wait([&] { return !picker->property("visible").toBool() &&
                      w->property("canPasteFiles").toBool(); }, "cancel paste destination");
    at(0, 1, home, "return from paste destination");
  }
  if (!transfer.empty() || !paste.empty())
    qFatal("Cancelled paste started a transfer");
  QTest::keyClick(w, Qt::Key_V, ctrlShift);
  wait([&] { return opened(menu); }, "reopen paste modes");
  QTest::keyClick(w, Qt::Key_Down);
  QTest::keyClick(w, Qt::Key_Return);
  wait([&] { return w->property("pasteMode").toString() == "copy" &&
                    !paste.empty() && w->property("canPasteFiles").toBool() &&
                    !menu->property("visible").toBool(); }, "choose copy");
  at(0, 1, home, "return after copy");
  fprintf(stderr, "PASS paste modes cancel copy focus\n");
  paste.clear();
  QTest::keyClick(w, Qt::Key_V, ctrlAlt);
  wait([&] { return opened(picker) && picker->property("settled").toBool(); },
       "choose paste folder");
  auto tabTo = [&](const char *name) {
    auto *item = picker->findChild<QQuickItem *>(name);
    if (!item)
      qFatal("Missing %s", name);
    for (int n = 0; n < 32 && !item->hasActiveFocus(); ++n)
      QTest::keyClick(w, Qt::Key_Tab);
    if (!item->hasActiveFocus())
      qFatal("Cannot Tab to %s", name);
  };
  tabTo("pasteFolderFolderList");
  QTest::keyClick(w, Qt::Key_Return);
  const QString target = "file:///work/home/child";
  wait([&] { return picker->property("settled").toBool() &&
                    picker->property("currentUri").toString() == target; },
       "enter paste destination");
  tabTo("pasteFolderConfirm");
  QTest::keyClick(w, Qt::Key_Space);
  wait([&] {
    auto gate = w->property("lastDropGate").value<QJSValue>();
    return !transfer.empty() && !paste.empty() &&
           gate.property("destination").toString() == target &&
           gate.property("canPasteFiles").toBool() &&
           w->property("canPasteFiles").toBool();
  }, "confirmed paste destination");
  at(0, 1, home, "return after folder");
  fprintf(stderr, "PASS paste destination cancel child focus\n");
  QTest::keyClick(w, Qt::Key_Home);
  QTest::keyClick(w, Qt::Key_Return);
  at(0, 1, child, "enter child");
  QTest::keyClick(w, Qt::Key_Up, ctrlAlt);
  at(1, 2, home, "parent tab");
  QTest::keyClick(w, Qt::Key_D, ctrlShift);
  at(2, 3, home, "duplicate");
  QTest::keyClick(w, Qt::Key_1, Qt::AltModifier);
  at(0, 3, child, "first of three");
  QTest::keyClick(w, Qt::Key_9, Qt::AltModifier);
  at(2, 3, home, "last of three");
  QTest::keyClick(w, Qt::Key_1, Qt::AltModifier);
  at(0, 3, child, "before close");
  QTest::keyClick(w, Qt::Key_W, Qt::ControlModifier);
  at(0, 2, home, "close first");
  QTest::keyClick(w, Qt::Key_Tab, Qt::ControlModifier);
  at(1, 2, home, "switch with parked history");
  QTest::keyClick(w, Qt::Key_T, ctrlShift);
  at(0, 3, child, "restore first");
  QTest::keyClick(w, Qt::Key_Left, Qt::AltModifier);
  at(0, 3, home, "restored history back");
  QTest::keyClick(w, Qt::Key_Right, Qt::AltModifier);
  at(0, 3, child, "restored history forward");
  QTest::keyClick(w, Qt::Key_9, Qt::AltModifier);
  at(2, 3, home, "last after restore");
  // Give the last tab its own history. Close it twice after the original
  // restore to rule out accidentally reusing the first closed tab.
  QTest::keyClick(w, Qt::Key_L, Qt::ControlModifier);
  wait([&] { return address->hasActiveFocus(); }, "edit last tab");
  for (char c : QByteArray("/work/gone"))
    QTest::keyClick(w, c);
  QTest::keyClick(w, Qt::Key_Return);
  at(2, 3, "/work/gone", "new address");
  QTest::keyClick(w, Qt::Key_W, Qt::ControlModifier);
  at(1, 2, home, "close last");
  QTest::keyClick(w, Qt::Key_T, ctrlShift);
  at(2, 3, "/work/gone", "reopen last");
  QTest::keyClick(w, Qt::Key_W, Qt::ControlModifier);
  at(1, 2, home, "close again");
  // An external change inside the isolated fixture, not an application action.
  if (!QDir().rename("/work/gone", "/work/moved") ||
      !QFile::exists("/work/moved/sentinel")) {
    fprintf(stderr, "FAIL fixture move\n");
    std::exit(1);
  }
  QTest::keyClick(w, Qt::Key_T, ctrlShift);
  // Initial ENOENT has no rows. A failed refresh of a provisional
  // snapshot retains the last listing and explains this in the banner.
  auto *banner = w->findChild<QQuickItem *>("folderErrorBanner");
  const auto missingText = QCoreApplication::translate(
      "FolderPlaceholder", "This folder no longer exists.");
  const char *failureRoute = nullptr;
  wait(
      [&] {
        if (index() != 2 || tabs() != 3 || path() != "/work/gone" ||
            model->property("busy").toBool() ||
            model->property("refreshing").toBool() ||
            model->property("listingFailure").toString() != "missing" ||
            model->property("error").toString().isEmpty() ||
            !view->hasActiveFocus())
          return false;
        const auto count = model->property("count").toInt();
        if (count == 0) {
          auto *empty = view->findChild<QQuickItem *>("emptyState");
          auto *reason =
              empty ? empty->findChild<QQuickItem *>("emptyStateReason")
                    : nullptr;
          if (!reason || !reason->isVisible() ||
              empty->property("issue").toString() != "missing" ||
              empty->property("action").toString() != "up" ||
              reason->property("text").toString() != missingText)
            return false;
          failureRoute = "empty";
          return true;
        }
        QString uri;
        const auto error = model->property("error").toString();
        if (count != 1 || !banner || !banner->isVisible() ||
            banner->property("text").toString() != error ||
            !error.startsWith("Could not refresh the folder. Showing the "
                              "previous listing. ") ||
            !QMetaObject::invokeMethod(
                model, "rowUri", Q_RETURN_ARG(QString, uri), Q_ARG(int, 0)) ||
            uri != "file:///work/gone/sentinel")
          return false;
        failureRoute = "cached";
        return true;
      },
      "missing address has a visible explanation");
  fprintf(stderr, "PASS missing tab route=%s\n", failureRoute);
  QTest::keyClick(w, Qt::Key_Left, Qt::AltModifier);
  at(2, 3, home, "history back from missing address");
  QString restoredUri;
  int staleReasons = 0;
  wait(
      [&] {
        staleReasons = banner && banner->isVisible() ? 1 : 0;
        for (auto *reason :
             view->findChildren<QQuickItem *>("emptyStateReason"))
          if (reason->isVisible() &&
              reason->property("text").toString() == missingText)
            ++staleReasons;
        return staleReasons == 0 && view->hasActiveFocus() &&
               QMetaObject::invokeMethod(model, "rowUri",
                                         Q_RETURN_ARG(QString, restoredUri),
                                         Q_ARG(int, 0)) &&
               restoredUri == "file:///work/home/child";
      },
      "home child restored and missing-folder explanation cleared");
  fprintf(
      stderr,
      "PASS tab recovery close reopen missing history focus row=%s stale=%d\n",
      qPrintable(restoredUri), staleReasons);
  for (int i = 3; i < 10; ++i) {
    QTest::keyClick(w, Qt::Key_T, Qt::ControlModifier);
    at(i, i + 1, home, "new tab");
  }
  for (int i = 0; i < 9; ++i) {
    QTest::keyClick(w, Qt::Key(Qt::Key_1 + i), Qt::AltModifier);
    at(i == 8 ? 9 : i, 10, i ? home : child, "numbered tab");
  }
  QTest::keyClick(w, Qt::Key_1, Qt::AltModifier);
  at(0, 10, child, "back to first");
  QTest::keyClick(w, Qt::Key_L, Qt::ControlModifier);
  wait([&] { return address->hasActiveFocus(); }, "edit address");
  QTest::keyClick(w, Qt::Key_3, Qt::ControlModifier);
  if (!address->hasActiveFocus())
    std::exit(1);
  QTest::keyClick(w, Qt::Key_H, ctrlAlt);
  QTest::keyClick(w, Qt::Key_Escape);
  at(0, 10, child, "cancel address");
  QTest::keyClick(w, Qt::Key_H, ctrlAlt);
  at(0, 10, home, "home");
  QTest::keyClick(w, Qt::Key_Delete, ctrlAlt);
  wait([&] { return trash->property("visible").toBool(); }, "trash");
  QTest::keyClick(w, Qt::Key_Escape);
  wait(
      [&] {
        return !trash->property("visible").toBool() && view->hasActiveFocus();
      },
      "escape trash");
  QTest::keyClick(w, Qt::Key_E, ctrlAlt);
  auto secondaryFocused = [&] {
    auto *other = w->findChild<QQuickItem *>("folderViewSecondary");
    return other && other->hasActiveFocus() &&
           w->property("secondaryActive").toBool();
  };
  wait([&] { return w->property("splitOpen").toBool() && secondaryFocused(); },
       "open split");
  auto placesFocused = [&] {
    // ListView is a focus scope. The keyboard receiver can be its delegate.
    for (auto *item = w->activeFocusItem(); item; item = item->parentItem()) {
      if (item->objectName() == "placesList")
        return item->isVisible() && item->isEnabled() && item->hasActiveFocus();
    }
    return false;
  };
  auto fromHeader = [&] {
    QTest::keyClick(w, Qt::Key_L, Qt::ControlModifier);
    wait([&] { return address->hasActiveFocus(); }, "focus address");
    for (int i = 0; i < 32; ++i) {
      QTest::keyClick(w, Qt::Key_Tab);
      auto *focus = w->activeFocusItem();
      if (focus && !placesFocused() &&
          !focus->property("inputMethodComposing").isValid() &&
          !view->hasActiveFocus() && !secondaryFocused())
        return;
    }
    fprintf(stderr, "FAIL Tab did not reach a control outside both views\n");
    std::exit(1);
  };
  fromHeader();
  QTest::keyClick(w, Qt::Key_3, Qt::ControlModifier);
  wait(placesFocused, "focus places");
  QTest::keyClick(w, Qt::Key_1, Qt::ControlModifier);
  wait(
      [&] {
        return view->hasActiveFocus() &&
               !w->property("secondaryActive").toBool();
      },
      "focus primary");
  fromHeader();
  QTest::keyClick(w, Qt::Key_2, Qt::ControlModifier);
  wait(secondaryFocused, "focus secondary");
  QTest::keyClick(w, Qt::Key_W, ctrlShift);
  wait([&] { return !w->property("splitOpen").toBool() && secondaryFocused(); },
       "close split");
  QTest::keyClick(w, Qt::Key_W, ctrlShift);
  QTest::qWait(100);
  if (w->property("splitOpen").toBool() || !secondaryFocused())
    std::exit(1);
  fprintf(stderr,
          "PASS navigation %s parent duplicate restore history "
          "Alt+1..9 address "
          "Escape home trash split Ctrl+1..3 focus\n",
          source ? "source" : "packaged");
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
