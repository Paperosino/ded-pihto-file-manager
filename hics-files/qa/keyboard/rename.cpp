// REQ-KBD-092 §15. Only key events change application state.
#include <QAbstractItemModel>
#include <QDir>
#include <QFile>
#include <QGuiApplication>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>

static bool content(const QString &path, const QByteArray &expected) {
  QFile f(path);
  return f.open(QIODevice::ReadOnly) && f.readAll() == expected;
}
static bool shows(QQuickItem *item, const QString &before,
                  const QString &after) {
  if (!item->isVisible())
    return false;
  if (item->objectName() == "batchNameChange") {
    auto matches = [&](const char *name, const QString &expected) {
      auto *side = item->findChild<QQuickItem *>(name);
      return side && side->isVisible() && side->width() > 0 && side->height() > 0 &&
             side->property("text").toString() == QChar(0x2068) + expected + QChar(0x2069);
    };
    return matches("batchBefore", before) && matches("batchAfter", after);
  }
  for (auto *child : item->childItems())
    if (shows(child, before, after))
      return true;
  return false;
}
static void run(QQuickWindow *w, QAbstractItemModel *model) {
  auto *view = w->findChild<QQuickItem *>("folderView");
  auto *batch = w->findChild<QObject *>("batchRenameModel");
  if (!view || !batch)
    std::exit(2);
  const int mode = qEnvironmentVariableIntValue("CASE");
  auto wait = [&](auto condition, const char *label) {
    if (!QTest::qWaitFor(condition, 4000)) {
      fprintf(stderr, "FAIL %d %s, selected=%d, preview=%s\n", mode, label,
              view->property("selectionCount").toInt(),
              qPrintable(batch->property("previewJson").toString()));
      std::exit(1);
    }
  };
  auto press = [&](Qt::Key key, Qt::KeyboardModifiers mods = Qt::NoModifier) {
    QTest::keyClick(w, key, mods);
  };
  auto focused = [&](QString name) {
    return w->activeFocusItem() && w->activeFocusItem()->objectName() == name;
  };
  auto cursor = [&](QString name) {
    int row = view->property("currentIndex").toInt();
    return view->hasActiveFocus() &&
           model->index(row, 0)
               .data(model->roleNames().key("entryUri"))
               .toString()
               .endsWith("/" + name);
  };
  auto undo = [&] { return batch->property("canUndo").toBool(); };
  auto originals = [] {
    return content("a.txt", "visible\n") && content("b.txt", "hidden\n");
  };
  wait([&] { return originals() && view->hasActiveFocus() && !undo(); },
       "fresh folder");
  if (mode == 11)
    press(Qt::Key_A, Qt::ControlModifier);
  else
    press(Qt::Key_Home);
  wait(
      [&] {
        return view->property("selectionCount").toInt() ==
                   (mode == 11 ? 2 : 1) &&
               (mode == 11 || cursor("a.txt"));
      },
      "selection");
  const char *result;
  if (mode == 9) {
    QDir bin("/work/data/Trash/files");
    press(Qt::Key_Delete);
    wait(
        [&] {
          auto names = bin.entryList(QDir::Files);
          return !QFile::exists("a.txt") && names.size() == 1 &&
                 content(bin.filePath(names.first()), "visible\n") && undo() &&
                 batch->property("trashUndo").toBool();
        },
        "trash entry and undo offer");
    press(Qt::Key_Z, Qt::ControlModifier);
    wait([&] { return originals() && bin.entryList(QDir::Files).isEmpty(); },
         "restore original bytes");
    result = "Delete moved a.txt to Trash, Ctrl+Z restored original bytes";
  } else if (mode == 10) {
    const bool alternate = qgetenv("RENAME_KEY") == "alt-r";
    if (alternate)
      press(Qt::Key_R, Qt::AltModifier);
    else
      press(Qt::Key_F2);
    wait([&] { return focused("newFolderName"); }, "inline editor");
    QTest::keyClick(w, 'z');
    press(Qt::Key_Return);
    wait(
        [&] {
          return !QFile::exists("a.txt") && content("z.txt", "visible\n") &&
                 content("b.txt", "hidden\n") && cursor("z.txt");
        },
        "renamed file and focus after resort");
    result = alternate
                 ? "Alt+R z Enter renamed a.txt to z.txt and kept focus on z.txt"
                 : "F2 z Enter renamed a.txt to z.txt and kept focus on z.txt";
  } else {
    press(Qt::Key_R, Qt::ControlModifier | Qt::ShiftModifier);
    wait([&] { return focused("batchRenamePattern"); }, "batch pattern focus");
    auto *dialog = w->findChild<QObject *>("batchRenameDialog");
    wait([&] { return dialog && dialog->property("opened").toBool(); }, "batch dialog opened");
    press(Qt::Key_A, Qt::ControlModifier);
    for (char c : QByteArray("doc##"))
      QTest::keyClick(w, c);
    auto *preview = w->findChild<QQuickItem *>("batchRenamePreview");
    wait(
        [&] {
          return preview && preview->property("count").toInt() == 2 &&
                 batch->property("canApply").toBool() &&
                 shows(preview, "a.txt", "doc01.txt") &&
                 shows(preview, "b.txt", "doc02.txt");
        },
        "visible preview of both names");
    if (!w->grabWindow().save("/work/preview.png"))
      std::exit(3);
    press(Qt::Key_Return);
    wait(
        [&] {
          return content("doc01.txt", "visible\n") &&
                 content("doc02.txt", "hidden\n") && !QFile::exists("a.txt") &&
                 !QFile::exists("b.txt") && undo() &&
                 !batch->property("busy").toBool();
        },
        "Enter applied both previewed names");
    if (dialog->property("visible").toBool())
      press(Qt::Key_Escape);
    wait([&] { return view->hasActiveFocus(); }, "folder focus after batch");
    press(Qt::Key_Z, Qt::ControlModifier);
    wait(
        [&] {
          return originals() && !QFile::exists("doc01.txt") &&
                 !QFile::exists("doc02.txt") &&
                 !batch->property("busy").toBool() && !undo();
        },
        "single undo restored both files and exhausted history");
    result = "Ctrl+A Ctrl+Shift+R doc## Enter previewed and renamed both "
             "files, one Ctrl+Z exhausted undo";
  }
  fprintf(stderr, "PASS %d %s\n", mode, result);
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
      if (!m || m->property("busy").toBool() || m->rowCount() != 2)
        continue;
      timer->stop();
      run(w, m);
      return;
    }
  });
  timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(start)
