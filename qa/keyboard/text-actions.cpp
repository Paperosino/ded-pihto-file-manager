// REQ-KBD-001. Window input only. Read the editor, clipboard and current file.
#include <QAbstractItemModel>
#include <QClipboard>
#include <QGuiApplication>
#include <QMimeData>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <QUrl>

static void run(QQuickWindow *w, QAbstractItemModel *model) {
  auto *view = w->findChild<QQuickItem *>("folderView");
  auto *palette = w->findChild<QObject *>("commandPalette");
  const int role = model->roleNames().key("entryUri", -1);
  if (!view || !palette || role < 0)
    std::exit(2);
  auto wait = [&](auto condition, const char *step) {
    if (QTest::qWaitFor(condition, 5000))
      return;
    auto *focus = w->activeFocusItem();
    fprintf(stderr, "FAIL text-actions %s focus=%s rows=%d\n", step,
            focus ? qPrintable(focus->objectName()) : "-", model->rowCount());
    w->grabWindow().save("/work/timeout.png");
    std::exit(1);
  };
  auto key = [w](Qt::Key k, Qt::KeyboardModifiers mods = Qt::NoModifier) {
    QTest::keyClick(w, k, mods);
  };
  auto listing = [&] {
    return view->hasActiveFocus() &&
           !view->property("newFolderEditing").toBool() &&
           !palette->property("visible").toBool() &&
           !model->property("busy").toBool() &&
           !model->property("trashing").toBool() && model->rowCount() == 1 &&
           model->index(0, 0).data(role).toUrl().toLocalFile() ==
               "/work/home/origin.txt";
  };
  auto selected = [&] {
    return listing() && model->property("selectedCount").toInt() == 1 &&
           view->property("currentIndex").toInt() == 0;
  };
  auto exercise = [&](const char *id, QString initial, QString copied,
                      QString cut) {
    auto *field = w->findChild<QQuickItem *>(id);
    if (!field)
      std::exit(3);
    auto text = [&](const QString &expected) {
      return field->hasActiveFocus() && field->isVisible() &&
             field->isEnabled() &&
             field->property("text").toString() == expected;
    };
    auto clipboard = [&](const QString &expected) {
      const auto *mime = QGuiApplication::clipboard()->mimeData();
      return mime && mime->hasText() && !mime->hasUrls() &&
             mime->text() == expected;
    };
    auto all = [&](const QString &expected) {
      key(Qt::Key_A, Qt::ControlModifier);
      wait(
          [&] {
            return text(expected) &&
                   field->property("selectionStart").toInt() == 0 &&
                   field->property("selectionEnd").toInt() == expected.size() &&
                   field->property("selectedText").toString() == expected;
          },
          "select all");
    };
    auto type = [&](const QString &value) {
      for (char c : value.toLatin1())
        QTest::keyClick(w, c);
      wait([&] { return text(value); }, "type");
    };
    wait([&] { return text(initial); }, id);
    if (!initial.isEmpty())
      all(initial);
    type(copied);
    all(copied);
    key(Qt::Key_C, Qt::ControlModifier);
    wait([&] { return text(copied) && clipboard(copied); }, "copy");
    all(copied);
    type(cut);
    all(cut);
    key(Qt::Key_X, Qt::ControlModifier);
    wait([&] { return text("") && clipboard(cut); }, "cut");
    key(Qt::Key_V, Qt::ControlModifier);
    wait([&] { return text(cut) && clipboard(cut); }, "paste");
    all(cut);
    key(Qt::Key_Delete);
    wait(
        [&] {
          return text("") && clipboard(cut) &&
                 field->property("canUndo").toBool();
        },
        "delete selection");
    key(Qt::Key_Z, Qt::ControlModifier);
    wait(
        [&] {
          return text(cut) && clipboard(cut) &&
                 field->property("canRedo").toBool();
        },
        "undo deletion");
    key(Qt::Key_Z, Qt::ControlModifier | Qt::ShiftModifier);
    wait(
        [&] {
          return text("") && clipboard(cut) &&
                 !field->property("canRedo").toBool();
        },
        "redo deletion");
    key(Qt::Key_Escape);
    wait(selected, "return to selected file");
    fprintf(
        stderr,
        "PASS text-actions %s select copy cut paste delete undo redo escape\n",
        id);
  };
  wait(listing, "fixture");
  key(Qt::Key_Home);
  wait(selected, "select file");
  key(Qt::Key_F2);
  exercise("newFolderName", "origin.txt", "alpha", "bravo");
  key(Qt::Key_K, Qt::ControlModifier);
  wait([&] { return palette->property("opened").toBool(); }, "palette");
  exercise("commandQuery", "", "cedar", "maple");
  qApp->quit();
}
static void start() {
  qunsetenv("LD_PRELOAD");
  auto *timer = new QTimer(qApp);
  QObject::connect(timer, &QTimer::timeout, timer, [timer] {
    for (auto *window : QGuiApplication::allWindows()) {
      auto *w = qobject_cast<QQuickWindow *>(window);
      if (!w || !w->isVisible())
        continue;
      auto *m = w->findChild<QAbstractItemModel *>("folderModel");
      if (!m || m->property("busy").toBool() || !m->rowCount())
        continue;
      timer->stop();
      run(w, m);
      return;
    }
  });
  timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(start)
