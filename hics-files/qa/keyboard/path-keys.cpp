// REQ-KBD-131/132. Type a routed Home path, then verify both address and rows.
#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QKeyEvent>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <cstdio>

static void exercise(QQuickWindow *w, QAbstractItemModel *folder, QQuickItem *view) {
    auto *palette = w->findChild<QObject *>("commandPalette");
    auto *query = w->findChild<QQuickItem *>("commandQuery");
    auto *address = w->findChild<QQuickItem *>("addressField");
    const int role = folder->roleNames().key("entryUri", -1);
    if (!palette || !query || !address || role < 0) qFatal("Missing palette, address or URI role");
    const QString home = "/work/home", target = home + "/projects/field notes";
    const QString term = "~/projects/field notes";
    auto key = [&](Qt::Key code, Qt::KeyboardModifiers mods = Qt::NoModifier) {
        QTest::keyClick(w, code, mods);
    };
    auto wait = [&](auto condition, const char *why) {
        if (!QTest::qWaitFor(condition, 6000))
            qFatal("Path %s: location=%s address=%s rows=%d query=%s focus=%s", why,
                   qPrintable(folder->property("location").toString()),
                   qPrintable(address->property("text").toString()), folder->rowCount(),
                   qPrintable(query->property("text").toString()),
                   w->activeFocusItem() ? qPrintable(w->activeFocusItem()->objectName()) : "-");
    };
    auto listing = [&](const QString &path) {
        if (folder->property("location").toString() != path || address->property("text").toString() != path ||
            folder->property("busy").toBool() || folder->property("refreshing").toBool() ||
            folder->property("sorting").toBool() || !folder->property("error").toString().isEmpty() ||
            !folder->property("listingFailure").toString().isEmpty() || folder->rowCount() != 2)
            return false;
        QStringList actual;
        for (int i = 0; i < folder->rowCount(); ++i)
            actual << folder->index(i, 0).data(role).toUrl().toLocalFile();
        actual.sort();
        return actual == (path == home ? QStringList{home + "/origin.txt", home + "/projects"}
                                       : QStringList{target + "/alpha.txt", target + "/two words.txt"});
    };
    auto check = [&](const QString &path, const QString &frame) {
        wait([&] { return !palette->property("visible").toBool() && view->hasActiveFocus() &&
                          listing(path); }, "files");
        key(Qt::Key_L, Qt::ControlModifier);
        wait([&] { return address->hasActiveFocus() && address->isVisible() &&
                          address->opacity() > 0 && listing(path); }, "visible address");
        if (!w->grabWindow().save("/work/" + frame + ".png")) qFatal("Missing address frame");
        key(Qt::Key_Escape);
        wait([&] { return view->hasActiveFocus() && listing(path); }, "address Escape");
    };
    wait([&] { return view->hasActiveFocus() && listing(home); }, "initial home");
    for (bool accept : {false, true}) {
        key(Qt::Key_K, Qt::ControlModifier);
        wait([&] { return palette->property("opened").toBool() && query->hasActiveFocus() &&
                          query->property("text").toString().isEmpty(); }, "palette");
        for (const auto ch : term) {
            for (auto type : {QEvent::KeyPress, QEvent::KeyRelease}) {
                QKeyEvent event(type, ch.toUpper().unicode(), Qt::NoModifier, QString(ch));
                QCoreApplication::sendEvent(w, &event);
            }
        }
        wait([&] { return query->hasActiveFocus() && query->property("text").toString() == term &&
                          palette->property("selectedCode").toString() == "path" && listing(home); },
             "route without premature navigation");
        if (accept && !w->grabWindow().save("/work/palette.png")) qFatal("Missing palette frame");
        key(accept ? Qt::Key_Return : Qt::Key_Escape);
        check(accept ? target : home, accept ? "destination" : "cancel");
    }
    key(Qt::Key_Left, Qt::AltModifier);
    check(home, "back");
    fprintf(stderr, "palette path verified\n");
    qApp->quit();
}

static void setup() {
    qunsetenv("LD_PRELOAD");
    auto *timer = new QTimer(qApp);
    QObject::connect(timer, &QTimer::timeout, timer, [timer] {
        for (auto *window : QGuiApplication::allWindows()) {
            auto *w = qobject_cast<QQuickWindow *>(window);
            auto *view = w ? w->findChild<QQuickItem *>("folderView") : nullptr;
            auto *model = w ? w->findChild<QAbstractItemModel *>("folderModel") : nullptr;
            if (!view || !view->hasActiveFocus() || !model) continue;
            timer->stop();
            exercise(w, model, view);
            return;
        }
    });
    timer->start(50);
}
Q_COREAPP_STARTUP_FUNCTION(setup)
