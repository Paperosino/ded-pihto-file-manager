// REQ-KBD-001 §13 96/98/99. Drive only the window and compare actual URI sets.
#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QJsonArray>
#include <QJsonDocument>
#include <QKeyEvent>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <QUrl>

static void run(QQuickWindow *w, QAbstractItemModel *model) {
    auto *view = w->findChild<QQuickItem *>("folderView");
    auto *palette = w->findChild<QObject *>("commandPalette");
    auto *query = w->findChild<QQuickItem *>("commandQuery");
    auto *address = w->findChild<QQuickItem *>("addressField");
    const int role = model->roleNames().key("entryUri", -1);
    if (!view || !palette || !query || !address || role < 0)
        std::exit(2);
    auto wait = [&](auto condition, const char *step) {
        if (!QTest::qWaitFor(condition, 6000)) {
            QString selected;
            QMetaObject::invokeMethod(model, "selectedUrisJson", Q_RETURN_ARG(QString, selected));
            QString report;
            QDebug(&report) << "FAIL vim-keys" << step << w->activeFocusItem()
                        << model->property("location") << view->property("cursorRow")
                        << model->property("selectedCount") << view->property("columns")
                        << selected << view->property("currentIndex") << model->property("refreshing")
                        << model->property("sorting") << model->property("listingFailure");
            fprintf(stderr, "%s\n", qPrintable(report));
            w->grabWindow().save("/work/timeout.png");
            std::exit(1);
        }
    };
    auto ready = [&](const QString &path, int size) {
        return view->hasActiveFocus() && model->property("location").toString() == path &&
               model->rowCount() == size && !model->property("busy").toBool() &&
               !model->property("refreshing").toBool() && !model->property("sorting").toBool() &&
               !view->property("switching").toBool();
    };
    auto key = [w](Qt::Key k, Qt::KeyboardModifiers mods = Qt::NoModifier) {
        QTest::keyClick(w, k, mods);
    };
    auto home = [&] { return ready("/work/home", 96); };
    wait(home, "fixture");
    key(Qt::Key_1, Qt::ControlModifier);
    wait([&] { return home() && view->property("icons").toBool() &&
                      view->property("columns").toInt() >= 3; }, "Icons");
    key(Qt::Key_K, Qt::ControlModifier);
    wait([&] { return query->hasActiveFocus(); }, "palette");
    for (char c : QByteArray("vim"))
        QTest::keyClick(w, c);
    wait([&] { return palette->property("selectedCode").toString() == "vim"; }, "vim command");
    key(Qt::Key_Return);
    wait([&] { return home() && w->property("vimMode").toBool(); }, "vim focus");
    int stride = view->property("columns").toInt();
    QStringList uris;
    for (int i = 0; i < 96; ++i)
        uris << model->index(i, 0).data(role).toString();
    if (stride + 1 >= uris.size() || uris.contains("") || uris.removeDuplicates())
        std::exit(3);
    auto check = [&](int cursor, QList<int> rows, const char *step) {
        QStringList expected;
        for (int row : rows)
            expected << uris.at(row);
        expected.sort();
        wait([&] {
            QString json;
            if (!home() || view->property("cursorRow").toInt() != cursor ||
                !QMetaObject::invokeMethod(model, "selectedUrisJson", Q_RETURN_ARG(QString, json)))
                return false;
            QStringList actual;
            for (auto v : QJsonDocument::fromJson(json.toUtf8()).array())
                actual << v.toString();
            actual.sort();
            return actual == expected;
        }, step);
    };
    auto first = [&] { key(Qt::Key_G); key(Qt::Key_G); check(0, {0}, "gg"); };
    auto jump = [&] { key(Qt::Key_QuoteLeft); key(Qt::Key_D); };
    first();
    key(Qt::Key_V, Qt::ControlModifier);
    // Russian О on physical J.
    for (auto type : {QEvent::KeyPress, QEvent::KeyRelease}) {
        QKeyEvent event(type, 0x041e, Qt::NoModifier, 44, 0, 0);
        QCoreApplication::sendEvent(w, &event);
    }
    key(Qt::Key_L);
    check(stride + 1, {0, 1, stride, stride + 1}, "rectangle");
    key(Qt::Key_H);
    check(stride, {0, stride}, "shrink");
    key(Qt::Key_V, Qt::ControlModifier);
    key(Qt::Key_M);
    key(Qt::Key_D);
    first();
    jump();
    check(stride, {stride}, "local mark");
    first();
    key(Qt::Key_L, Qt::ControlModifier);
    wait([&] { return address->hasActiveFocus(); }, "address");
    key(Qt::Key_A, Qt::ControlModifier);
    for (char c : QByteArray("/work/other"))
        QTest::keyClick(w, c);
    key(Qt::Key_Return);
    wait([&] { return ready("/work/other", 1); }, "away");
    key(Qt::Key_QuoteLeft);
    key(Qt::Key_X);
    wait([&] { return ready("/work/other", 1); }, "unassigned mark");
    jump();
    check(stride, {stride}, "return to marked file");
    // A queued history restore must not replace the explicit jump on the next turn.
    bool drained = false;
    QMetaObject::invokeMethod(w, [&] { drained = true; }, Qt::QueuedConnection);
    wait([&] { return drained; }, "queued restoration");
    check(stride, {stride}, "stable marked file");
    fprintf(stderr, "PASS vim-keys rectangle shrink mark local return\n");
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
