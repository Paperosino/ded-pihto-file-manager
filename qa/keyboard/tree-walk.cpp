// REQ-KBD-001 §13 #113/114. Only key events change tree state.
#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QImage>
#include <QJSValue>
#include <QJsonArray>
#include <QJsonDocument>
#include <QKeyEvent>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <cstdio>
#include <cstdlib>

static void run(QQuickWindow *w, QAbstractItemModel *model) {
    auto *view = w->findChild<QQuickItem *>("folderView");
    auto tree = [&] { return w->findChild<QQuickItem *>("treeViewport"); };
    auto cursor = [&] {
        return tree() ? tree()->property("currentUri").toString() : QString();
    };
    auto expanded = [&] {
        QString json;
        if (!QMetaObject::invokeMethod(model, "treeExpandedPathsJson", Q_RETURN_ARG(QString, json)))
            return QStringList{"<missing>"};
        const auto doc = QJsonDocument::fromJson(json.toUtf8());
        if (!doc.isArray())
            return QStringList{"<invalid>"};
        QStringList result;
        for (const auto &path : doc.array())
            result << path.toString();
        result.sort();
        return result;
    };
    auto check = [&](bool ok, const char *step) {
        if (ok)
            return;
        fprintf(stderr, "FAIL tree-walk %s cursor=%s expanded=%s rows=%d vim=%d focus=%s\n",
                step, qPrintable(cursor()), qPrintable(expanded().join("|")),
                tree() ? tree()->property("count").toInt() : -1,
                w->property("vimMode").toBool(),
                w->activeFocusItem() ? qPrintable(w->activeFocusItem()->objectName()) : "-");
        w->grabWindow().save("/work/failure.png");
        std::exit(1);
    };
    auto wait = [&](auto condition, const char *step) {
        check(QTest::qWaitFor(condition, 8000), step);
    };
    auto key = [&](Qt::Key code, Qt::KeyboardModifiers mods = Qt::NoModifier) {
        QTest::keyClick(w, code, mods);
    };
    wait([&] { return model->rowCount() == 3 && view && view->hasActiveFocus(); }, "fixture");
    key(Qt::Key_4, Qt::ControlModifier);
    wait([&] { return tree() && tree()->isVisible() && tree()->property("count").toInt() == 3; },
         "lazy root");
    auto *walk = tree()->findChild<QObject *>("treeExpansion");
    check(walk && walk->metaObject()->indexOfProperty("plan") >= 0, "walk controller");
    auto walking = [&] {
        const auto plan = walk->property("plan");
        return plan.value<QJSValue>().isObject() || !plan.toMap().isEmpty();
    };
    const QString first = "file:///work/home/a";
    const auto both = Qt::ControlModifier | Qt::AltModifier;
    const QStringList branch{"a", "a/sub", "a/sub/deep"};
    const QStringList all{"a", "a/sub", "a/sub/deep", "ab", "ab/side"};
    auto state = [&](int count, const QStringList &paths, const QString &uri) {
        return !walking() && tree()->property("count").toInt() == count &&
               expanded() == paths && cursor() == uri && view->hasActiveFocus();
    };
    key(Qt::Key_Home);
    wait([&] { return state(3, {}, first); }, "initial cursor");
    // QTest::keyClick pumps events on each modifier release. Deliver this
    // pair in one turn so it tests cancellation before any worker starts.
    auto immediate = [&](Qt::Key code, Qt::KeyboardModifiers mods) {
        for (auto type : {QEvent::KeyPress, QEvent::KeyRelease}) {
            QKeyEvent event(type, code, mods);
            QCoreApplication::sendEvent(w, &event);
        }
    };
    immediate(Qt::Key_Right, both);
    check(walking(), "asynchronous start");
    immediate(Qt::Key_Escape, Qt::NoModifier);
    wait([&] { return state(3, {}, first); }, "Escape before first turn");
    key(Qt::Key_Right, Qt::ControlModifier);
    wait([&] { return state(6, branch, first); }, "subtree excludes ab");
    key(Qt::Key_Right, both);
    wait([&] { return state(8, all, first); }, "both branches, no symlink traversal");
    check(w->grabWindow().save("/work/open.png"), "open frame");
    key(Qt::Key_Left);
    wait([&] { return state(5, {"a/sub", "a/sub/deep", "ab", "ab/side"}, first); },
         "ordinary Left preserves hidden descendants");
    key(Qt::Key_Down);
    key(Qt::Key_Down);
    wait([&] { return cursor() == "file:///work/home/ab/side"; }, "nested cursor");
    key(Qt::Key_Left, both);
    wait([&] { return state(3, {}, "file:///work/home/ab"); }, "collapse includes hidden paths");
    check(w->grabWindow().save("/work/closed.png"), "closed frame");
    key(Qt::Key_Home);
    key(Qt::Key_Right);
    wait([&] { return state(4, {"a"}, first); }, "no hidden descendant reopens");
    key(Qt::Key_Left, Qt::ControlModifier);
    wait([&] { return state(3, {}, first); }, "Ctrl Left");
    // Start from the same collapsed tree, using the public palette command.
    auto *palette = w->findChild<QObject *>("commandPalette");
    auto *query = w->findChild<QQuickItem *>("commandQuery");
    auto vim = [&] { return w->property("vimMode").toBool(); };
    check(palette && query && w->property("vimMode").isValid() && !vim(), "Vim initially off");
    key(Qt::Key_K, Qt::ControlModifier);
    wait([&] { return palette->property("opened").toBool() && query->hasActiveFocus(); },
         "command palette");
    for (char c : QByteArray("vim"))
        QTest::keyClick(w, c);
    wait([&] { return palette->property("selectedCode").toString() == "vim"; }, "Vim command");
    key(Qt::Key_Return);
    wait([&] {
        return vim() && !palette->property("visible").toBool() && state(3, {}, first) &&
               tree()->hasActiveFocus();
    }, "Vim tree focus");
    key(Qt::Key_Asterisk, Qt::ShiftModifier);
    wait([&] {
        return vim() && state(8, all, first) && tree()->hasActiveFocus() &&
               view->property("typeAheadText").toString().isEmpty();
    }, "Vim star expands both branches");
    check(w->grabWindow().save("/work/vim-star.png"), "Vim star frame");
    fprintf(stderr, "CHECK tree-walk Vim star five directories eight rows\n");
    fprintf(stderr, "PASS tree-walk Escape subtree all hidden collapse cursor\n");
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
