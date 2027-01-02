// REQ-KBD-001. Drive the open Basic.ComboBox popup only through key events.
#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QJSValue>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <cstdio>
#include <cstdlib>

static void exercise(QQuickWindow *w, QQuickItem *view, QAbstractItemModel *folder) {
    auto item = [&](const char *name) { return w->findChild<QQuickItem *>(name); };
    auto *needle = item("filterNeedle"), *toggle = item("filterCase"), *box = item("filterMode");
    const int role = folder->roleNames().key("entryUri", -1);
    if (!needle || !toggle || !box || role < 0) {
        std::fprintf(stderr, "FAIL missing filter controls or URI role\n");
        std::exit(1);
    }
    auto popup = [&]() -> QObject * {
        auto value = box->property("popup");
        if (auto *obj = value.value<QObject *>()) return obj;
        return value.value<QJSValue>().toQObject();
    };
    auto index = [&] { return box->property("currentIndex").toInt(); };
    auto highlighted = [&] { return box->property("highlightedIndex").toInt(); };
    auto rows = [&] {
        QStringList found;
        for (int i = 0; i < folder->rowCount(); ++i)
            found << folder->index(i, 0).data(role).toUrl().toLocalFile();
        found.sort();
        return found;
    };
    auto wait = [&](auto condition, const char *why) {
        if (QTest::qWaitFor(condition, 6000)) return;
        std::fprintf(stderr, "FAIL combo %s focus=%s current=%d highlighted=%d rows=%s\n", why,
                     w->activeFocusItem() ? qPrintable(w->activeFocusItem()->objectName()) : "-",
                     index(), highlighted(), qPrintable(rows().join(",")));
        std::exit(1);
    };
    auto key = [&](Qt::Key code, Qt::KeyboardModifiers mods = Qt::NoModifier) {
        QTest::keyClick(w, code, mods);
    };
    const QStringList all{"/work/home/a1b", "/work/home/ab", "/work/home/cab", "/work/home/other"};
    const QStringList plain{"/work/home/ab", "/work/home/cab"};
    const QStringList glob{"/work/home/ab"};
    const QStringList fuzzy{"/work/home/a1b", "/work/home/ab", "/work/home/cab"};
    auto matches = [&](const QStringList &expected) {
        return !folder->property("busy").toBool() && !folder->property("refreshing").toBool() &&
               folder->property("filterError").toString().isEmpty() &&
               folder->property("listingFailure").toString().isEmpty() && rows() == expected;
    };
    wait([&] { return view->hasActiveFocus() && matches(all); }, "initial listing");
    key(Qt::Key_F, Qt::ControlModifier);
    wait([&] { return needle->hasActiveFocus() && index() == 0; }, "plain focus");
    QTest::keyClick(w, 'a');
    QTest::keyClick(w, 'b');
    wait([&] { return matches(plain); }, "plain substring");
    key(Qt::Key_Tab);
    wait([&] { return toggle->hasActiveFocus(); }, "case");
    key(Qt::Key_Tab);
    wait([&] { return box->hasActiveFocus(); }, "mode");
    auto choose = [&](int to, bool cancel, const QStringList &expected) {
        const int from = index();
        const auto before = rows();
        key(Qt::Key_Space);
        wait([&] { return popup() && popup()->property("opened").toBool() &&
                          highlighted() == from && box->hasActiveFocus(); }, "open popup");
        for (int i = from; i != to;) {
            i += to > from ? 1 : -1;
            key(to > from ? Qt::Key_Down : Qt::Key_Up);
            wait([&] { return popup()->property("opened").toBool() && highlighted() == i &&
                              index() == from && matches(before); }, "highlight without apply");
        }
        if (cancel && !w->grabWindow().save("/work/highlight.png")) std::exit(1);
        key(cancel ? Qt::Key_Escape : Qt::Key_Return);
        wait([&] {
            return !popup()->property("visible").toBool() && box->hasActiveFocus() &&
                   index() == (cancel ? from : to) && needle->isVisible() &&
                   needle->property("text").toString() == "ab" && matches(expected);
        }, cancel ? "dismiss popup only" : "apply to existing query");
    };
    choose(1, true, plain);
    choose(1, false, glob);
    choose(2, false, plain);
    choose(3, false, fuzzy);
    if (!w->grabWindow().save("/work/fuzzy.png")) std::exit(1);
    choose(0, false, plain);
    key(Qt::Key_Backtab, Qt::ShiftModifier);
    wait([&] { return toggle->hasActiveFocus(); }, "return to case");
    key(Qt::Key_Backtab, Qt::ShiftModifier);
    wait([&] { return needle->hasActiveFocus(); }, "return to query");
    key(Qt::Key_Escape);
    wait([&] { return !needle->isVisible() && view->hasActiveFocus() && matches(all); }, "clear");
    if (!w->grabWindow().save("/work/reset.png")) std::exit(1);
    key(Qt::Key_F, Qt::ControlModifier);
    wait([&] { return needle->hasActiveFocus() && needle->property("text").toString().isEmpty() &&
                      index() == 0 && matches(all); }, "reopen cleared filter");
    key(Qt::Key_Escape);
    wait([&] { return view->hasActiveFocus() && matches(all); }, "final focus");
    std::fprintf(stderr, "filter combo verified\n");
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
            exercise(w, view, model);
            return;
        }
    });
    timer->start(50);
}
Q_COREAPP_STARTUP_FUNCTION(setup)
