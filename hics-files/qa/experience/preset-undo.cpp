#include <QAbstractItemModel>
#include <QClipboard>
#include <QDir>
#include <QGuiApplication>
#include <QJSValue>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <sys/stat.h>

#include <QInputMethodEvent>
static void probe(QQuickWindow *w, QQuickItem *) {
  const auto mode = qgetenv("PRESET_MODE");
  auto item = [&](const char *id) { return w->findChild<QQuickItem *>(id); };
  auto check = [&](bool ok, const char *reason) {
    if (ok)
      return;
    w->grabWindow().save("/work/failure.png");
    qFatal("FAIL %s", reason);
  };
  auto press = [&](const char *id) {
    check(QTest::qWaitFor([&] {
            return item(id) && item(id)->isVisible() && item(id)->isEnabled();
          }),
          id);
    item(id)->forceActiveFocus();
    QTest::keyClick(w, Qt::Key_Space);
  };
  QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
  QTest::keyClick(w, Qt::Key_R, Qt::ControlModifier | Qt::ShiftModifier);
  auto *dialog = w->findChild<QObject *>("batchRenameDialog");
  auto count = [&] {
    return item("batchRenamePresets")->property("count").toInt();
  };
  check(dialog && QTest::qWaitFor([&] {
          return dialog->property("opened").toBool() && count() == 1;
        }),
        "loaded");
  auto *pattern = item("batchRenamePattern"),
       *name = item("batchRenamePresetName"),
       *undo = item("batchRenameRestorePreset"),
       *error = item("batchPresetError");
  press("batchRenamePresets");
  QTest::keyClick(w, Qt::Key_Home);
  QTest::keyClick(w, Qt::Key_Return);
  check(QTest::qWaitFor([&] {
          return pattern->property("text").toString() ==
                 (mode == "copy"                            ? "draft-{nn}"
                  : (mode == "update" || mode == "failure") ? "new-{nn}"
                                                            : "original-{nn}");
        }),
        "pattern");
  const QString config = "/work/config/hics-fm/config.toml";
  if (mode == "restore" || mode == "race") {
    press("batchRenameDeletePreset");
    check(QTest::qWaitFor([&] {
            return !count() && undo->isVisible() &&
                   undo->property("text").toString().contains("First");
          }),
          "deleted");
    w->grabWindow().save("/work/undo.png");
    if (mode == "race") {
      QFile f(config);
      check(f.open(QIODevice::Append) && f.write("\n") > 0, "config");
      f.close();
      check(f.open(QIODevice::ReadOnly), "read");
      auto bytes = f.readAll();
      f.close();
      int start = bytes.indexOf("rename_presets");
      check(start > 0 && f.open(QIODevice::WriteOnly | QIODevice::Truncate),
            "external edit");
      bytes.truncate(start);
      bytes += "rename_presets=[{name='First',spec={mode='Pattern',pattern='"
               "new-{nn}',scope='Name'}}]\n";
      check(f.write(bytes) == bytes.size(), "external write");
      f.close();
    }
    press("batchRenameRestorePreset");
    if (mode == "race") {
      check(QTest::qWaitFor([&] {
              return error->isVisible() &&
                     item("batchReloadPresets")->isVisible();
            }),
            "stale rejection");
      press("batchReloadPresets");
    }
    check(QTest::qWaitFor([&] {
            return count() == 1 && !undo->isVisible() && !error->isVisible();
          }),
          "restored or refreshed");
  } else if (mode != "restart") {
    auto edit = [&](QQuickItem *f, QString text) {
      f->forceActiveFocus();
      QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
      QInputMethodEvent ime;
      ime.setCommitString(text);
      QCoreApplication::sendEvent(f, &ime);
      check(f->property("text") == text, "edit");
    };
    edit(pattern, mode == "copy" ? "copy-{nn}" : "draft-{nn}");
    edit(name, "First");
    auto *save = item("batchRenameSavePreset");
    const auto update = save->property("text");
    press("batchRenameSaveCopy");
    check(name->property("text") == "First (2)" &&
              save->property("text") != update,
          "separate actions");
    if (mode != "copy")
      edit(name, "First");
    if (mode == "failure")
      check(::chmod("/work/config/hics-fm", 0500) == 0, "read only");
    press("batchRenameSavePreset");
    if (mode == "failure") {
      check(QTest::qWaitFor([&] { return error->isVisible(); }), "error");
      check(::chmod("/work/config/hics-fm", 0700) == 0 &&
                pattern->property("text") == "draft-{nn}" &&
                name->property("text") == "First" && !undo->isVisible(),
            "retained");
    } else if (mode == "copy") {
      check(QTest::qWaitFor([&] { return count() == 2; }), "copy");
    } else {
      check(QTest::qWaitFor([&] {
              QFile f(config);
              return f.open(QIODevice::ReadOnly) &&
                     f.readAll().contains("draft-{nn}") && save->isEnabled();
            }),
            "update");
    }
  }
  w->grabWindow().save("/work/" + QString::fromUtf8(mode) + "-final.png");
  fprintf(stderr, "PASS preset undo %s\n", mode.constData());
  qApp->quit();
}
static void setup() {
  qunsetenv("LD_PRELOAD");
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      auto *view = w ? w->findChild<QQuickItem *>("folderView") : nullptr;
      auto *folder =
          w ? w->findChild<QAbstractItemModel *>("folderModel") : nullptr;
      if (!folder || folder->property("busy").toBool() ||
          folder->property("sorting").toBool() ||
          folder->property("refreshing").toBool() ||
          folder->rowCount() !=
              QDir("/work/home").entryList({"*.txt"}, QDir::Files).size())
        continue;
      if (view && w->isVisible() && view->hasActiveFocus()) {
        timer->stop();
        probe(w, view);
        return;
      }
    }
  });
  timer->start(50);
}
Q_COREAPP_STARTUP_FUNCTION(setup)
