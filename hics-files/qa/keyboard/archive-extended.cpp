// REQ-KBD-131 §8.2.4. Drive only the active application window with key events.
#include <QAbstractItemModel>
#include <QDir>
#include <QFile>
#include <QGuiApplication>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <cstdio>
#include <cstdlib>

[[noreturn]] static void fail(const char *label) {
  fprintf(stderr, "FAIL archive %s: %s\n", qgetenv("CASE").constData(), label);
  std::exit(1);
}

static void record(const QString &path, const QByteArray &data) {
  QFile out(path);
  if (!out.open(QIODevice::NewOnly | QIODevice::WriteOnly) ||
      out.write(data) != data.size() || !out.flush())
    fail("cannot save archive evidence");
}

static void exercise(QQuickWindow *w, QQuickItem *view,
                     QAbstractItemModel *model) {
  const auto mode = qgetenv("CASE");
  auto focus = [&] {
    return w->activeFocusItem() ? w->activeFocusItem()->objectName()
                                : QString();
  };
  auto location = [&] { return model->property("location").toString(); };
  auto trace = [&](const char *label) {
    fprintf(stderr,
            "archive %s %s focus=%s view=%d location=%s rows=%d busy=%d "
            "refreshing=%d\n",
            mode.constData(), label, qPrintable(focus()),
            int(view->hasActiveFocus()), qPrintable(location()),
            model->rowCount(), model->property("busy").toInt(),
            model->property("refreshing").toInt());
  };
  auto wait = [&](auto predicate, const char *label) {
    trace(label);
    if (!QTest::qWaitFor(predicate, 8000)) {
      trace("timeout");
      fail(label);
    }
  };
  auto key = [&](Qt::Key code, Qt::KeyboardModifiers mods = Qt::NoModifier) {
    QTest::keyClick(w, code, mods);
  };
  auto settled = [&] {
    return w->isActive() && model->property("error").toString().isEmpty() &&
           !model->property("busy").toBool() &&
           !model->property("refreshing").toBool() &&
           !model->property("sorting").toBool();
  };
  auto ready = [&] { return settled() && view->hasActiveFocus(); };
  auto uri = [&] {
    return model->index(0, 0)
        .data(model->roleNames().key("entryUri"))
        .toString();
  };
  auto select = [&] {
    key(Qt::Key_Home);
    key(Qt::Key_A, Qt::ControlModifier);
    wait(
        [&] {
          return ready() && view->property("selectionCount").toInt() == 1 &&
                 view->property("currentIndex").toInt() == 0;
        },
        "keyboard selection");
  };
  const QString home = "/work/home";
  const bool rar = mode == "rar4" || mode == "rar5";
  const auto ext = rar                                 ? QByteArray("rar")
                   : mode == "7z" || mode == "tar.zst" ? mode
                                                       : QByteArray("zip");
  const auto file = home + "/bundle." + QString::fromLatin1(ext);
  auto local = [&] {
    return ready() && location() == home && model->rowCount() == 1 &&
           uri() == "file://" + file;
  };
  wait(local, "single local archive");
  select();
  if (rar || mode == "zip" || mode == "7z" || mode == "tar.zst") {
    const auto root = "archive://" + file + "!/";
    const auto nested = root + "nested";
    auto inside = [&] {
      auto *notice = w->findChild<QQuickItem *>("volumeReadOnlyNotice");
      return ready() && model->rowCount() == 1 && notice && notice->isVisible();
    };
    auto archive = [&] {
      return inside() && location() == root &&
             (uri() == nested || uri() == nested + "/");
    };
    key(Qt::Key_Return);
    wait(archive, "archive root and read-only notice");
    select();
    key(Qt::Key_Return);
    wait(
        [&] {
          return inside() &&
                 (location() == nested || location() == nested + "/") &&
                 uri() == nested + "/data.bin";
        },
        "nested member URI");
    key(Qt::Key_Up, Qt::AltModifier);
    wait(archive, "back to archive root");
    key(Qt::Key_Backspace);
    wait(local, "back to containing directory");
    return;
  }
  auto *panel = w->findChild<QQuickItem *>("extractionPanel");
  auto *status = w->findChild<QQuickItem *>("extractStatus");
  if (!panel || !status)
    fail("missing extraction panel");
  if (mode == "temporary") {
    wait([&] { return model->property("fuseUnavailable").toBool(); },
         "sandbox without FUSE");
    key(Qt::Key_P, Qt::ControlModifier | Qt::ShiftModifier);
    wait([&] { return focus() == "commandQuery"; }, "palette focus");
    for (char c : QByteArray("extract to temporary folder"))
      QTest::keyClick(w, c);
    auto *palette = w->findChild<QObject *>("commandPalette");
    wait(
        [&] {
          return palette && palette->property("selectedCode").toString() ==
                                "extractTemporary";
        },
        "temporary extraction command");
    key(Qt::Key_Return);
  } else {
    key(Qt::Key_E, Qt::ControlModifier | Qt::ShiftModifier);
  }
  if (mode == "cancel" || mode == "confirm") {
    wait(
        [&] {
          return panel->isVisible() && panel->property("challenge").toBool() &&
                 focus() == "archivePassword";
        },
        "password prompt");
    if (QFile::exists(home + "/bundle"))
      fail("published before confirmation");
    auto *field = w->activeFocusItem();
    if (field->property("echoMode").toInt() != 2 ||
        field->property("length").toInt() != 0)
      fail("expected empty masked password field");
    for (char c : QByteArray("keytest")) {
      if (w->activeFocusItem() != field)
        fail("lost password focus");
      QTest::keyClick(w, c);
    }
    if (field->property("length").toInt() != 7 || w->activeFocusItem() != field)
      fail("incomplete fixture input");
    key(mode == "cancel" ? Qt::Key_Escape : Qt::Key_Return);
    wait(
        [&] {
          return !panel->property("challenge").toBool() &&
                 field->property("length").toInt() == 0;
        },
        "clear secret");
    if (mode == "cancel") {
      wait([&] { return settled() && !panel->isVisible(); },
           "cancel password prompt");
      wait(local, "original directory after cancel");
      return;
    }
  }
  wait(
      [&] {
        return status->isVisible() &&
               status->property("text").toString() == "Extraction complete." &&
               !panel->property("running").toBool();
      },
      "completed extraction");
  if (mode == "temporary") {
    auto *button = w->findChild<QQuickItem *>("openTemporaryExtraction");
    wait([&] { return button && button->isVisible() && button->isEnabled(); },
         "temporary action available");
    for (bool reverse : {false, true}) {
      for (int i = 0; i < 128 && w->activeFocusItem() != button; ++i) {
        auto *before = w->activeFocusItem();
        key(Qt::Key_Tab, reverse ? Qt::ShiftModifier : Qt::NoModifier);
        if (w->activeFocusItem() == before)
          break;
      }
      if (w->activeFocusItem() == button)
        break;
      trace("Tab traversal ended");
    }
    wait([&] { return focus() == "openTemporaryExtraction"; },
         "open temporary folder by Tab");
    key(Qt::Key_Space);
    wait(
        [&] {
          return settled() && location().startsWith("/var/tmp/hics-extract-") &&
                 model->rowCount() == 1 &&
                 (uri() == "file://" + location() + "/nested" ||
                  uri() == "file://" + location() + "/nested/");
        },
        "temporary extraction opened");
    wait(ready, "focus in temporary folder");
    record("/work/opened", location().toUtf8());
    return;
  }
  wait(
      [&] {
        return settled() && location() == home && model->rowCount() == 2 &&
               QFile::exists(home + "/bundle/nested/data.bin");
      },
      "published tree");
  wait(ready, "focus after publication");
  if (mode == "undo" || mode == "undo-replaced") {
    QFile payload(home + "/bundle/nested/data.bin");
    if (!payload.open(QIODevice::ReadOnly) || payload.size() > 4096)
      fail("missing pre-undo payload");
    record("/work/before-undo", payload.readAll());
    payload.close();
    if (mode == "undo-replaced") {
      // External fixture mutation only. The product still receives Ctrl+Z.
      QDir dir(home);
      if (!dir.rename("bundle", "saved") || !dir.mkdir("bundle"))
        fail("prepare replacement directory");
      record(home + "/bundle/keep", "replacement");
      wait([&] { return ready() && model->rowCount() == 3; },
           "observe replacement");
    }
    auto *batch = w->findChild<QObject *>("batchRenameModel");
    fprintf(stderr, "Ctrl+Z after extraction: canUndo=%d focus=%s\n",
            batch ? int(batch->property("canUndo").toBool()) : -1,
            qPrintable(focus()));
    key(Qt::Key_Z, Qt::ControlModifier);
    if (mode == "undo-replaced") {
      wait(
          [&] {
            return !model->property("trashing").toBool() &&
                   !model->property("trashError").toString().isEmpty() &&
                   model->property("trashDone").toInt() == 0;
          },
          "replacement refused with visible error");
      return;
    }
    wait(
        [&] {
          return local() && !QFile::exists(home + "/bundle") &&
                 model->property("trashDone").toInt() == 1 &&
                 model->property("trashError").toString().isEmpty();
        },
        "Ctrl+Z after extraction");
  }
}

static void setup() {
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      if (!w || !w->isVisible())
        continue;
      auto *view = w->findChild<QQuickItem *>("folderView");
      auto *model = w->findChild<QAbstractItemModel *>("folderModel");
      if (view && model && view->hasActiveFocus()) {
        timer->stop();
        exercise(w, view, model);
        fprintf(stderr, "PASS keyboard archive %s\n",
                qgetenv("CASE").constData());
        qApp->quit();
        return;
      }
    }
  });
  timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(setup)
