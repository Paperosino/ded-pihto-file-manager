// REQ-KBD-001 §13 102. Verify actual clipboard URLs, named bytes and Trash entries.
#include <QAbstractItemModel>
#include <QClipboard>
#include <QFile>
#include <QGuiApplication>
#include <QKeyEvent>
#include <QMimeData>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTest>
#include <QTimer>
#include <QUrl>

static bool contents(const QString &path, const QByteArray &expected) {
    QFile f(path);
    return f.open(QIODevice::ReadOnly) && f.readAll() == expected;
}

static void run(QQuickWindow *w, QAbstractItemModel *model) {
    auto *view = w->findChild<QQuickItem *>("folderView");
    auto *palette = w->findChild<QObject *>("commandPalette");
    auto *query = w->findChild<QQuickItem *>("commandQuery");
    auto *name = w->findChild<QQuickItem *>("newFolderName");
    QSignalSpy renames(model, SIGNAL(renameCommitted(QString,QString)));
    const int role = model->roleNames().key("entryUri", -1);
    if (!view || !palette || !query || !name || role < 0 || !renames.isValid())
        std::exit(2);
    const QString home = "/work/home/", bin = "/work/data/Trash/files/";
    auto wait = [&](auto condition, const char *step) {
        if (!QTest::qWaitFor(condition, 6000)) {
            fprintf(stderr, "FAIL vim-dot %s rows=%d focus=%s\n", step, model->rowCount(),
                    w->activeFocusItem() ? qPrintable(w->activeFocusItem()->objectName()) : "-");
            qCritical() << "FAIL vim-dot" << step << w->activeFocusItem()
                        << model->property("selectedCount") << model->property("trashError")
                        << model->property("creationError") << model->property("clipboardError");
            std::exit(1);
        }
    };
    auto key = [w](Qt::Key k, Qt::KeyboardModifiers mods = Qt::NoModifier) {
        QTest::keyClick(w, k, mods);
    };
    auto ready = [&](int count) {
        return view->hasActiveFocus() && model->rowCount() == count &&
               !model->property("busy").toBool() && !model->property("trashing").toBool() &&
               !model->property("refreshing").toBool() && !model->property("sorting").toBool() &&
               !model->property("clipboardBusy").toBool() && !view->property("newFolderEditing").toBool();
    };
    auto select = [&](const QString &file, int row, int count) {
        key(Qt::Key_Home);
        if (row)
            key(view->property("icons").toBool() ? Qt::Key_Right : Qt::Key_Down);
        wait([&] {
            return ready(count) && view->property("currentIndex").toInt() == row &&
                   model->index(row, 0).data(role).toUrl().toLocalFile() == home + file &&
                   model->property("selectedCount").toInt() == 1;
        }, qPrintable("select " + file));
    };
    auto copied = [&](const QString &file) {
        wait([&] {
            auto *mime = QGuiApplication::clipboard()->mimeData();
            return ready(3) && mime && mime->urls() == QList<QUrl>{QUrl::fromLocalFile(home + file)}
                   && mime->data("application/x-kde-cutselection") == "0";
        }, qPrintable("clipboard " + file));
    };
    wait([&] { return ready(3); }, "fixture");
    key(Qt::Key_K, Qt::ControlModifier);
    wait([&] { return query->hasActiveFocus(); }, "palette");
    for (char c : QByteArray("vim"))
        QTest::keyClick(w, c);
    wait([&] { return palette->property("selectedCode").toString() == "vim"; }, "vim command");
    key(Qt::Key_Return);
    wait([&] { return ready(3) && w->property("vimMode").toBool(); }, "vim focus");
    select("a", 0, 3);
    key(Qt::Key_Y);
    key(Qt::Key_Y);
    copied("a");
    select("b", 1, 3);
    key(Qt::Key_Period);
    copied("b");
    auto rename = [&](const QString &from, char to) {
        const int before = renames.count();
        wait([&] { return name->hasActiveFocus() && name->property("text").toString() == from; },
             "current rename target");
        key(Qt::Key_A, Qt::ControlModifier);
        QTest::keyClick(w, to);
        key(Qt::Key_Return);
        wait([&] {
            return renames.count() == before + 1 && ready(3) && !QFile::exists(home + from) &&
                   contents(home + QChar(to), from.toUtf8());
        }, "renamed bytes");
    };
    select("a", 0, 3);
    key(Qt::Key_R, Qt::ShiftModifier);
    rename("a", 'x');
    select("b", 0, 3);
    key(Qt::Key_Period);
    rename("b", 'y');
    select("c", 0, 3);
    key(Qt::Key_D);
    key(Qt::Key_D);
    wait([&] { return ready(2) && contents(bin + "c", "c") && !QFile::exists(home + "c"); }, "dd c");
    select("x", 0, 2);
    QKeyEvent held(QEvent::KeyPress, Qt::Key_Period, Qt::NoModifier, 60, 0, 0, ".", true);
    QCoreApplication::sendEvent(w, &held);
    if (!ready(2) || !contents(home + "x", "a"))
        std::exit(3);
    key(Qt::Key_Period);
    wait([&] {
        return ready(1) && contents(bin + "x", "a") && !QFile::exists(home + "x") &&
               contents(home + "y", "b");
    }, "dot x");
    key(Qt::Key_Z, Qt::ControlModifier);
    wait([&] {
        return ready(2) && contents(home + "x", "a") && !QFile::exists(bin + "x") &&
               contents(bin + "c", "c") && contents(home + "y", "b");
    }, "undo only x");
    fprintf(stderr, "PASS vim-dot copy rename trash autorepeat undo\n");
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
