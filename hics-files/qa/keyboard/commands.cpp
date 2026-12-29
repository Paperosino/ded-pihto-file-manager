// REQ-KBD-001/131. Exercise commands through the real packaged shortcuts.
#include <cstdio>
#include <QFile>
#include <QKeySequence>
#include <QGuiApplication>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQmlContext>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>

static void exercise(QQuickWindow *w, QQuickItem *view, QObject *prefs) {
  auto focus = [&] {
    return w->activeFocusItem() ? w->activeFocusItem()->objectName() : QString();
  };
  // Keep the last focus transition even if a key handler never returns.
  QObject scope;
  QObject::connect(w, &QQuickWindow::activeFocusItemChanged, &scope, [w] {
    auto *item = w->activeFocusItem();
    fprintf(stderr, "commands focus=%s class=%s\n",
            item ? qPrintable(item->objectName()) : "-", item ? item->metaObject()->className() : "-");
    fflush(stderr);
  });
  auto bindings = [&] {
    return QJsonDocument::fromJson(prefs->property("bindingsJson").toString().toUtf8()).object();
  };
  auto trace = [&](const char *event, const char *label) {
    auto *active = w->activeFocusItem();
    auto *editor = w->findChild<QObject *>("keyEditor");
    auto *reset = w->findChild<QObject *>("keyResetConfirm");
    auto *list = w->findChild<QObject *>("shortcutList");
    auto flag = [](QObject *item, const char *name) {
      return item ? int(item->property(name).toBool()) : -1;
    };
    const auto message = editor ? editor->property("message").toString().simplified().left(160) : QString();
    const auto profile = bindings();
    fprintf(stderr, "commands %s [%s] active=%d focus=%s class=%s view=%d "
                    "ready=%d busy=%d error=%s editor=%d reset=%d listFocus=%d "
                    "scheme=%s bindings=%d message=%s\n",
            event, label, int(w->isActive()), qPrintable(focus()),
            active ? active->metaObject()->className() : "-", int(view->hasActiveFocus()),
            flag(prefs, "ready"), flag(prefs, "busy"), qPrintable(prefs->property("error").toString()),
            flag(editor, "opened"), flag(reset, "opened"), flag(list, "activeFocus"),
            qPrintable(profile.value("_scheme").toString()), int(profile.size()), qPrintable(message));
    fflush(stderr);
  };
  auto fail = [&](const char *label) {
    fprintf(stderr, "commands FAIL [%s]\n", label);
    fflush(stderr);
    trace("state", label);
    qFatal("Keyboard command failed: %s", label);
  };
  auto object = [&](const char *name) {
    auto *item = w->findChild<QObject *>(name);
    if (!item) fail(name);
    return item;
  };
  auto key = [&](Qt::Key code, Qt::KeyboardModifiers mods = Qt::NoModifier) {
    const auto chord = QKeySequence(QKeyCombination(mods, code)).toString(QKeySequence::PortableText);
    trace("key", qPrintable(chord));
    QTest::keyClick(w, code, mods);
  };
  auto wait = [&](auto condition, const char *label) {
    trace("wait", label);
    if (!QTest::qWaitFor(condition, 5000)) fail(label);
    trace("done", label);
  };
  auto confirm = [&](const char *name) {
    trace("confirm", name);
    for (int i = 0; i < 12 && focus() != name; ++i) key(Qt::Key_Tab);
    if (focus() != name) fail(name);
    key(Qt::Key_Space);
  };
  auto *folder = object("folderModel");
  auto idle = [&] {
    return w->isActive() && view->hasActiveFocus() && !folder->property("busy").toBool() &&
           !folder->property("refreshing").toBool() && folder->property("error").toString().isEmpty();
  };
  auto saved = [&] {
    return prefs->property("ready").toBool() && !prefs->property("busy").toBool() &&
           prefs->property("error").toString().isEmpty();
  };
  auto close = [&](QObject *popup) {
    key(Qt::Key_Escape);
    wait([&] { return !popup->property("visible").toBool() && idle(); }, "return to files");
  };
  const auto ctrlAlt = Qt::ControlModifier | Qt::AltModifier;
  const auto profileKeys = ctrlAlt | Qt::ShiftModifier;
  const auto clear = Qt::ControlModifier | Qt::ShiftModifier;
  wait([&] { return saved() && idle() && folder->property("count").toInt() == 1; }, "fixture");
  if (prefs->property("themeMode").toInt() != 0 || prefs->property("compactRows").toBool())
    fail("Unexpected initial preferences");
  key(Qt::Key_K, ctrlAlt);
  wait([&] { return saved() && prefs->property("themeMode").toInt() == 1; }, "theme change");
  const int height = view->property("rowHeight").toInt();
  key(Qt::Key_D, ctrlAlt);
  wait([&] { return saved() && prefs->property("compactRows").toBool() &&
                    view->property("rowHeight").toInt() < height; }, "compact file rows");
  fprintf(stderr, "PASS settings theme and compact rows\n");

  auto *editor = object("keyEditor");
  auto *reset = object("keyResetConfirm");
  const auto original = bindings();
  if (original.value("_scheme").toString() != "dolphin" || !original.contains("fullscreen"))
    fail("No custom bindings to reset");
  const QString config = "/work/config/hics-fm/";
  key(Qt::Key_E, profileKeys);
  wait([&] { return editor->property("opened").toBool() && saved() &&
                    QFile::exists(config + "shortcuts.json"); }, "export profile");
  for (bool apply : {false, true}) {
    trace("stage", apply ? "reset apply" : "reset cancel");
    key(Qt::Key_R, profileKeys);
    wait([&] { return reset->property("opened").toBool() && focus() == "keyResetCancel"; },
         "reset confirmation defaults to cancel");
    if (bindings() != original) fail("Reset before confirmation");
    if (apply) confirm("keyResetConfirmButton");
    else key(Qt::Key_Escape);
    wait([&] { return !reset->property("visible").toBool() && saved() &&
                      editor->property("opened").toBool() && object("shortcutList")->property("activeFocus").toBool(); },
         "return from reset confirmation");
    if (apply) {
      if (bindings().size() != 1 || bindings().value("_scheme").toString() != "default")
        fail("Reset retained custom shortcuts");
    } else if (bindings() != original) fail("Cancelled reset changed bindings");
  }
  key(Qt::Key_I, profileKeys);
  wait([&] { return saved() && focus() == "applyKeyImport"; }, "preview exported profile");
  if (bindings().contains("fullscreen")) fail("Import applied before confirmation");
  key(Qt::Key_Space);
  wait([&] { return saved() && bindings() == original; }, "restore exported bindings");
  key(Qt::Key_P, Qt::ControlModifier);
  wait([&] { return saved() && QFile::exists(config + "shortcuts.pdf"); }, "write PDF");
  close(editor);
  fprintf(stderr, "PASS keys export cancel reset import PDF focus\n");

  auto *tar = object("tarDialog");
  key(Qt::Key_A, Qt::ControlModifier);
  wait([&] { return view->property("selectionCount").toInt() == 1; }, "select source");
  key(Qt::Key_A, ctrlAlt);
  wait([&] { return tar->property("opened").toBool() && focus() == "tarCancel" &&
                    tar->property("filename").toString() == "source.txt.tar"; }, "create TAR");
  if (QFile::exists("/work/home/source.txt.tar")) fail("Archive before confirmation");
  confirm("tarConfirm");
  wait([&] { return idle() && !tar->property("visible").toBool() &&
                    !tar->property("running").toBool() && folder->property("count").toInt() == 2 &&
                    QFile::exists("/work/home/source.txt.tar"); }, "archive listing");
  fprintf(stderr, "PASS archive TAR selection confirmation focus\n");

  auto *panel = object("trashPanel");
  auto *trash = object("trashModel");
  auto *dialog = object("trashEmptyConfirm");
  auto full = [&] {
    return panel->property("opened").toBool() && !trash->property("busy").toBool() &&
           trash->property("count").toInt() == 1 && QFile::exists("/work/data/Trash/files/discard");
  };
  key(Qt::Key_Delete, clear);
  wait(full, "open trash without clearing");
  if (dialog->property("visible").toBool()) fail("Unexpected automatic confirmation");
  for (bool apply : {false, true}) {
    trace("stage", apply ? "trash apply" : "trash cancel");
    key(Qt::Key_Delete, clear);
    wait([&] { return dialog->property("opened").toBool() && focus() == "trashEmptyCancel"; },
         "trash confirmation defaults to cancel");
    if (!full()) fail("Premature purge");
    if (apply) {
      confirm("trashEmptyConfirmButton");
      wait([&] { return !dialog->property("visible").toBool() && !trash->property("busy").toBool()
                        && !trash->property("purgeActive").toBool() &&
                        trash->property("count").toInt() == 0 &&
                        !QFile::exists("/work/data/Trash/files/discard"); }, "confirmed purge");
    } else {
      key(Qt::Key_Escape);
      wait([&] { return !dialog->property("visible").toBool() && full() &&
                        focus() == "trashEmptyButton"; }, "preserve cancelled trash");
    }
  }
  close(panel);
  fprintf(stderr, "PASS trash cancel confirm purge focus\n");
  qApp->quit();
}

static void setup() {
  qunsetenv("LD_PRELOAD");
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      auto *view = w ? w->findChild<QQuickItem *>("folderView") : nullptr;
      if (!view || !w->isVisible() || !view->hasActiveFocus() || !qmlEngine(view)) continue;
      auto *prefs = qmlEngine(view)->rootContext()->contextProperty("hicsPreferences").value<QObject *>();
      if (!prefs) {
        fprintf(stderr, "commands FAIL [Missing preferences]\n");
        fflush(stderr);
        qFatal("Missing preferences");
      }
      timer->stop();
      exercise(w, view, prefs);
      return;
    }
  });
  timer->start(50);
}
Q_COREAPP_STARTUP_FUNCTION(setup)
