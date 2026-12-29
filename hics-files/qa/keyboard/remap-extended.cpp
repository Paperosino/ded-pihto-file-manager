// REQ-KBD-001/131, §8.2.6. Observe the packaged application without invoking QML actions.
#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQmlContext>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <cstdio>

static void exercise(QQuickWindow *w, QQuickItem *view, QObject *prefs) {
  const auto phase = qEnvironmentVariable("CASE");
  auto wait = [&](auto condition, const char *label) {
    if (!QTest::qWaitFor(condition, 5000))
      qFatal("remap %s: %s", qPrintable(phase), label);
  };
  auto key = [&](Qt::Key code, Qt::KeyboardModifiers mods = Qt::NoModifier) {
    QTest::keyClick(w, code, mods);
  };
  auto *model = w->findChild<QAbstractItemModel *>("folderModel");
  auto *editor = w->findChild<QObject *>("keyEditor");
  auto *list = w->findChild<QQuickItem *>("shortcutList");
  auto *reset = w->findChild<QObject *>("keyResetConfirm");
  if (!model || !editor || !list || !reset || !model->roleNames().values().contains("entryUri"))
    qFatal("Missing keyboard fixture objects");
  const auto role = model->roleNames().key("entryUri");
  auto folder = [&](bool hidden) {
    if (model->property("busy").toBool() || model->property("refreshing").toBool() ||
        !model->property("error").toString().isEmpty() ||
        model->property("showHidden").toBool() != hidden || model->rowCount() != 1 + int(hidden))
      return false;
    bool regular = false, secret = false;
    for (int row = 0; row < model->rowCount(); ++row) {
      auto uri = model->index(row, 0).data(role).toString();
      regular |= uri.endsWith("/a.txt");
      secret |= uri.endsWith("/.secret");
    }
    return regular && secret == hidden;
  };
  const QJsonObject defaults{{"_scheme", "default"}};
  const QJsonObject moved{{"_scheme", "default"}, {"fullscreen", QJsonArray{"Ctrl+H"}},
                          {"hidden", QJsonArray{"Ctrl+Shift+H"}}};
  auto saved = [&](const QJsonObject &expected) {
    return prefs->property("ready").toBool() && !prefs->property("busy").toBool() &&
           prefs->property("error").toString().isEmpty() &&
           QJsonDocument::fromJson(prefs->property("bindingsJson").toString().toUtf8()).object() == expected;
  };
  auto focus = [&] {
    return w->activeFocusItem() ? w->activeFocusItem()->objectName() : QString();
  };
  auto files = [&] { return w->isActive() && view->hasActiveFocus() && folder(false); };
  auto full = [&] { return w->visibility() == QWindow::FullScreen; };
  auto capture = [&](const QString &name) {
    if (!w->grabWindow().save("/work/" + phase + "-" + name + ".png"))
      qFatal("Missing remap frame");
  };
  auto close = [&] {
    key(Qt::Key_Escape);
    wait([&] { return !editor->property("visible").toBool() && files(); }, "return to files");
  };
  auto checkKeys = [&](bool transferred) {
    if (full()) qFatal("Unexpected initial fullscreen");
    if (transferred) {
      key(Qt::Key_F11);
      if (full()) qFatal("Retired F11 still active");
    }
    auto toggle = [&] {
      if (transferred) key(Qt::Key_H, Qt::ControlModifier);
      else key(Qt::Key_F11);
    };
    toggle();
    wait([&] { return full() && files(); }, "enter fullscreen without revealing files");
    toggle();
    wait([&] { return !full() && files(); }, "leave fullscreen");
    auto hidden = [&](Qt::KeyboardModifiers mods) {
      key(Qt::Key_H, mods);
      wait([&] { return folder(true) && !full(); }, "show .secret without fullscreen");
      key(Qt::Key_H, mods);
      wait([&] { return files() && !full(); }, "hide .secret");
    };
    hidden(Qt::ControlModifier | Qt::ShiftModifier);
    if (!transferred) hidden(Qt::ControlModifier);
  };

  wait([&] { return files() && saved(phase == "reset" ? moved : defaults); }, "startup profile");
  if (phase == "transfer") {
    checkKeys(false);
    key(Qt::Key_K, Qt::ControlModifier);
    auto *query = w->findChild<QQuickItem *>("commandQuery");
    auto *palette = w->findChild<QObject *>("commandPalette");
    wait([&] { return query && palette && query->hasActiveFocus(); }, "palette");
    for (char c : QByteArray("keyboardedit")) QTest::keyClick(w, c);
    wait([&] { return palette->property("selectedCode").toString() == "keyboardEdit"; }, "edit command");
    key(Qt::Key_Return);
    wait([&] { return editor->property("opened").toBool() && list->hasActiveFocus(); }, "editor");
    key(Qt::Key_Return);
    wait([&] { return editor->property("recording").toString() == "fullscreen"; }, "record fullscreen");
    key(Qt::Key_H, Qt::ControlModifier);
    wait([&] {
      auto *status = w->findChild<QQuickItem *>("shortcutStatus");
      return focus() == "replaceShortcut" && editor->property("conflict").toString() == "hidden" &&
             editor->property("target").toString() == "fullscreen" && status && status->isVisible() &&
             status->property("text").toString().contains("Ctrl+H") &&
             status->property("text").toString().contains("Show hidden files");
    }, "conflict warning and keyboard focus");
    capture("warning");
    if (!saved(defaults) || full() || !folder(false)) qFatal("Applied before confirmation");
    key(Qt::Key_Space);
    wait([&] { return saved(moved) && list->hasActiveFocus() &&
                      editor->property("conflict").toString().isEmpty(); }, "transfer one alias");
    capture("assigned");
    close();
    checkKeys(true);
  } else if (phase == "reset") {
    checkKeys(true);
    key(Qt::Key_R, Qt::ControlModifier | Qt::AltModifier | Qt::ShiftModifier);
    wait([&] { return reset->property("opened").toBool() && focus() == "keyResetCancel"; }, "reset dialog");
    for (int i = 0; i < 12 && focus() != "keyResetConfirmButton"; ++i) key(Qt::Key_Tab);
    if (focus() != "keyResetConfirmButton" || !saved(moved)) qFatal("Unsafe reset");
    key(Qt::Key_Space);
    wait([&] { return saved(defaults) && !reset->property("visible").toBool() &&
                      list->hasActiveFocus(); }, "reset defaults");
    capture("defaults");
    close();
    checkKeys(false);
  } else if (phase == "restart") {
    checkKeys(false);
  } else {
    qFatal("Unknown remap case");
  }
  fprintf(stderr, "remap verified %s\n", qPrintable(phase));
  qApp->quit();
}

static void setup() {
  qunsetenv("LD_PRELOAD");
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      auto *view = w ? w->findChild<QQuickItem *>("folderView") : nullptr;
      if (!view || !view->hasActiveFocus() || !qmlEngine(view)) continue;
      auto *prefs = qmlEngine(view)->rootContext()->contextProperty("hicsPreferences").value<QObject *>();
      if (!prefs) qFatal("Missing preferences");
      timer->stop();
      exercise(w, view, prefs);
      return;
    }
  });
  timer->start(50);
}
Q_COREAPP_STARTUP_FUNCTION(setup)
