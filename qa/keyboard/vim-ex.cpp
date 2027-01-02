// REQ-KBD-001 §13 97. Window input only. Read back the filesystem and model.
#include <QAbstractItemModel>
#include <QFileInfo>
#include <QGuiApplication>
#include <QInputMethodEvent>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>

static void run(QQuickWindow *w, QAbstractItemModel *model) {
    auto *view = w->findChild<QQuickItem *>("folderView");
    auto *palette = w->findChild<QObject *>("commandPalette");
    auto *query = w->findChild<QQuickItem *>("commandQuery");
    auto *address = w->findChild<QQuickItem *>("addressField");
    if (!view || !palette || !query || !address)
        std::exit(2);
    auto wait = [&](auto condition, const char *step) {
        if (!QTest::qWaitFor(condition, 6000)) {
            qCritical() << "FAIL vim-ex" << step << w->activeFocusItem()
                        << model->property("location") << model->property("creationError")
                        << query->property("text") << palette->property("selectedCode");
            std::exit(1);
        }
    };
    auto key = [w](Qt::Key k, Qt::KeyboardModifiers mods = Qt::NoModifier) {
        QTest::keyClick(w, k, mods);
    };
    auto type = [w](const QByteArray &text) {
        for (char c : text)
            QTest::keyClick(w, c);
    };
    auto ready = [&](const QString &path, int rows) {
        return view->hasActiveFocus() && model->property("location").toString() == path &&
               model->rowCount() == rows && !model->property("busy").toBool() &&
               !model->property("refreshing").toBool() && !model->property("sorting").toBool() &&
               !view->property("newFolderEditing").toBool();
    };
    auto open = [&] { return palette->property("opened").toBool() && query->hasActiveFocus(); };
    auto colon = [&] {
        for (auto kind : {QEvent::KeyPress, QEvent::KeyRelease}) {
            QKeyEvent e(kind, Qt::Key_Colon, Qt::ShiftModifier, 47, 0, 0, ":");
            QCoreApplication::sendEvent(w, &e);
        }
    };
    auto ex = [&](const char *verb, const QString &code) {
        colon();
        wait([&] { return open() && query->property("text").toString() == ":"; }, "colon");
        type(verb);
        wait([&] { return open() && query->property("text").toString() == QString(":") + verb &&
                          palette->property("selectedCode").toString() == code; }, verb);
        key(Qt::Key_Return);
        if (code.isEmpty()) {
            wait([&] { return open() && palette->property("pending").toString().isEmpty(); }, "reject");
            key(Qt::Key_Escape);
        }
        wait([&] { return !palette->property("visible").toBool(); }, "closed");
    };
    const QString home = "/work/home", dir = home + "/two words";
    wait([&] { return ready(home, 1); }, "fixture");
    key(Qt::Key_K, Qt::ControlModifier);
    wait(open, "palette");
    type("vim");
    wait([&] { return palette->property("selectedCode").toString() == "vim"; }, "vim");
    key(Qt::Key_Return);
    wait([&] { return ready(home, 1) && w->property("vimMode").toBool(); }, "vim focus");
    key(Qt::Key_L, Qt::ControlModifier);
    wait([&] { return address->hasActiveFocus(); }, "address");
    key(Qt::Key_A, Qt::ControlModifier);
    colon();
    wait([&] { return address->hasActiveFocus() && address->property("text").toString() == ":" &&
                      !palette->property("visible").toBool(); }, "literal colon");
    key(Qt::Key_Escape);
    wait([&] { return ready(home, 1); }, "view");
    QInputMethodEvent compose("preedit", {});
    QCoreApplication::sendEvent(w, &compose);
    wait([&] { return w->activeFocusItem() &&
                      w->activeFocusItem()->property("inputMethodComposing").toBool(); }, "preedit");
    colon();
    if (palette->property("visible").toBool())
        std::exit(3);
    QInputMethodEvent clear;
    QCoreApplication::sendEvent(w, &clear);
    key(Qt::Key_K, Qt::ControlModifier);
    wait(open, "reset type ahead");
    key(Qt::Key_Escape);
    wait([&] { return ready(home, 1); }, "restored");
    ex("showterminal", "");
    wait([&] { return ready(home, 1); }, "rejected command");
    ex("mkdir two words", "newFolder");
    wait([&] { return ready(home, 2) && QFileInfo(dir).isDir(); }, "directory");
    ex("cd two words", "address");
    wait([&] { return ready(dir, 0); }, "cd");
    ex("touch draft", "newFile");
    wait([&] { return ready(dir, 1) && QFileInfo(dir + "/draft").isFile(); }, "file");
    auto select = [&] {
        key(Qt::Key_Home);
        wait([&] { return model->property("selectedCount").toInt() == 1; }, "selection");
    };
    select();
    ex("rename final", "rename");
    const QString target = dir + "/final", bin = "/work/data/Trash/files/final";
    wait([&] { return ready(dir, 1) && !QFileInfo::exists(dir + "/draft") &&
                      QFileInfo(target).isFile(); }, "renamed");
    select();
    ex("rm final", "");
    wait([&] { return ready(dir, 1) && QFileInfo::exists(target); }, "reject rm path");
    ex("rm", "trash");
    wait([&] { return ready(dir, 0) && !QFileInfo::exists(target) && QFileInfo(bin).isFile(); }, "trash");
    key(Qt::Key_Z, Qt::ControlModifier);
    wait([&] { return ready(dir, 1) && QFileInfo(target).isFile() && !QFileInfo::exists(bin); }, "undo");
    fprintf(stderr, "PASS vim-ex fields ime reject mkdir cd touch rename trash undo\n");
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
