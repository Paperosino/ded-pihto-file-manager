// REQ-KBD-131 / VIEW-102,108. Only key events may change the window.
#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <cstdio>
#include <cstdlib>

static void exercise(QQuickWindow *w, QAbstractItemModel *folder, QQuickItem *view) {
    auto item = [&](const char *name) { return w->findChild<QQuickItem *>(name); };
    auto *address = item("addressField"), *query = item("commandQuery"), *needle = item("filterNeedle");
    auto *palette = w->findChild<QObject *>("commandPalette");
    const int role = folder->roleNames().key("name", -1);
    if (!address || !query || !needle || !palette || role < 0) {
        fprintf(stderr, "FAIL missing keyboard controls or name role\n");
        std::exit(1);
    }
    auto names = [&] {
        QStringList result;
        for (int i = 0; i < folder->rowCount(); ++i)
            result << folder->index(i, 0).data(role).toString().remove(QChar(0x2068)).remove(QChar(0x2069));
        return result.join(",");
    };
    auto location = [&] { return folder->property("location").toString(); };
    auto mode = [&] { return view->property("mode").toString(); };
    auto size = [&] { return view->property("iconSize").toInt(); };
    auto stable = [&] {
        return w->isActive() && !folder->property("busy").toBool() &&
               !folder->property("sorting").toBool() && !folder->property("refreshing").toBool() &&
               !view->property("switching").toBool() && folder->property("error").toString().isEmpty() &&
               folder->property("listingFailure").toString().isEmpty() &&
               folder->property("filterError").toString().isEmpty();
    };
    auto expect = [&](auto condition, const char *why) {
        if (QTest::qWaitFor(condition, 5000)) return;
        fprintf(stderr, "FAIL %s location=%s focus=%s ready=%d command=%s mode=%s zoom=%d mask=%d "
                        "sort=%d filter=%s rows=%s\n", why, qPrintable(location()),
                w->activeFocusItem() ? qPrintable(w->activeFocusItem()->objectName()) : "-",
                int(stable()), qPrintable(palette->property("selectedCode").toString()),
                qPrintable(mode()), size(), view->property("detailMask").toInt(),
                folder->property("sortField").toInt(), qPrintable(needle->property("text").toString()),
                qPrintable(names()));
        fflush(stderr);
        std::exit(1);
    };
    auto type = [&](const QByteArray &text) {
        for (char c : text) QTest::keyClick(w, c);
    };
    auto open = [&](const QByteArray &path) {
        QTest::keyClick(w, Qt::Key_L, Qt::ControlModifier);
        expect([&] { return address->hasActiveFocus(); }, "address focus");
        QTest::keyClick(w, Qt::Key_A, Qt::ControlModifier);
        type(path);
        QTest::keyClick(w, Qt::Key_Return);
        expect([&] {
            return stable() && view->hasActiveFocus() && location() == QString::fromLatin1(path) &&
                   view->property("appliedLocation").toString() == location() && folder->rowCount() > 0;
        }, path.constData());
    };
    auto execute = [&](const char *text, const char *code) {
        QTest::keyClick(w, Qt::Key_P, Qt::ControlModifier | Qt::ShiftModifier);
        expect([&] { return palette->property("opened").toBool() && query->hasActiveFocus(); }, "palette");
        type(text);
        expect([&] { return palette->property("selectedCode").toString() == code; }, code);
        QTest::keyClick(w, Qt::Key_Return);
        expect([&] { return !palette->property("visible").toBool() && view->hasActiveFocus() && stable(); }, code);
    };
    auto columns = [&](int mask) {
        auto *owner = item("headingowner"), *target = item("headingtarget");
        return mode() == "list" && view->property("detailMask").toInt() == mask &&
               owner && target && owner->isVisible() == bool(mask & 1) &&
               target->isVisible() == bool(mask & 2);
    };
    auto check = [&](bool first) {
        expect([&] {
            return stable() && view->hasActiveFocus() && columns(first ? 1 : 2) &&
                   size() == (first ? 40 : 24) && !folder->property("sortDescending").toBool() &&
                   folder->property("sortField").toInt() == (first ? 1 : 0) &&
                   needle->property("text").toString() == (first ? "keep" : "") &&
                   names() == (first ? "zkeep,akeep" : "akeep,drop,zkeep");
        }, first ? "A owner size filter" : "B target name unfiltered");
    };
    expect([&] { return stable() && view->hasActiveFocus(); }, "startup");
    const QByteArray phase = qgetenv("CASE");
    if (phase == "configure") {
        for (bool first : {true, false}) {
            open(first ? "/work/home/a" : "/work/home/b");
            expect([&] {
                return size() == 32 && folder->rowCount() == 3 && view->property("detailMask").toInt() == 0 &&
                       needle->property("text").toString().isEmpty();
            }, "isolated defaults");
            QTest::keyClick(w, Qt::Key_2, Qt::ControlModifier);
            expect([&] { return stable() && columns(0); }, "details");
            if (first) {
                execute("owner column", "ownerColumn");
                execute("size", "sortSize");
                execute("increase icon size", "zoomIn");
                QTest::keyClick(w, Qt::Key_F, Qt::ControlModifier);
                expect([&] { return needle->hasActiveFocus(); }, "filter");
                type("keep");
                expect([&] { return stable() && names() == "zkeep,akeep"; }, "filtered size order");
            } else {
                execute("link target column", "targetColumn");
                execute("name", "sortName");
                execute("decrease icon size", "zoomOut");
            }
            execute("remember view for this folder", "rememberView");
            check(first);
        }
    } else if (phase != "restart") {
        std::exit(2);
    }
    // Enter from a different mode so a retained list cannot fake restoration.
    for (bool first : {true, false}) {
        QTest::keyClick(w, Qt::Key_1, Qt::ControlModifier);
        expect([&] { return stable() && mode() == "icons"; }, "leave details");
        open(first ? "/work/home/a" : "/work/home/b");
        check(first);
    }
    open("/work/home");
    expect([&] {
        return mode() == "icons" && size() == 32 && view->property("detailMask").toInt() == 0 &&
               folder->property("sortField").toInt() == 2 && folder->rowCount() == 2 &&
               needle->property("text").toString().isEmpty();
    }, "unchanged global defaults");
    fprintf(stderr, "view-restore verified %s\n", phase.constData());
    qApp->quit();
}

static void start() {
    auto *timer = new QTimer(qApp);
    QObject::connect(timer, &QTimer::timeout, timer, [timer] {
        for (auto *window : QGuiApplication::allWindows()) {
            auto *w = qobject_cast<QQuickWindow *>(window);
            if (!w || !w->isVisible()) continue;
            auto *folder = w->findChild<QAbstractItemModel *>("folderModel");
            auto *view = w->findChild<QQuickItem *>("folderView");
            if (!folder || !view || !folder->rowCount() || folder->property("busy").toBool()) continue;
            timer->stop();
            exercise(w, folder, view);
            return;
        }
    });
    timer->start(100);
}
Q_COREAPP_STARTUP_FUNCTION(start)
