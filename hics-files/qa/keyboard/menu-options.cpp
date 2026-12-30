// REQ-KBD-001. Drive the nested menu without dispatching callbacks from the test.
#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QKeyEvent>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <cstdio>
#include <QFile>
#include <QSignalSpy>

static void exercise(QQuickWindow *w, QAbstractItemModel *, QQuickItem *) {
    auto *button = w->findChild<QQuickItem *>("viewButton");
    auto *menu = w->findChild<QObject *>("viewMenu");
    const auto path = qEnvironmentVariable("MENU_PATH").split('>');
    if (!button || !menu || path.size() < 3) qFatal("Missing view menu or path");
    auto key = [&](Qt::Key k) {
        QTest::keyClick(w, k);
        QCoreApplication::processEvents();
    };
    for (int i = 0; i < 128 && !button->hasActiveFocus(); ++i) key(Qt::Key_Tab);
    if (!button->hasActiveFocus()) qFatal("Tab missed view button");
    key(Qt::Key_Space);
    auto text = [&]() {
        auto *item = w->activeFocusItem();
        return item ? item->property("text").toString().simplified() : QString();
    };
    for (int level = 0; level < path.size(); ++level) {
        if (!menu || !QTest::qWaitFor([&] { return menu->property("opened").toBool(); }))
            qFatal("Closed menu at %d", level);
        key(Qt::Key_Home);
        const auto count = menu->property("count").toInt();
        for (int i = 0; i < count && text() != path[level]; ++i) {
            qInfo() << level << text();
            key(Qt::Key_Down);
        }
        if (text() != path[level]) qFatal("Missing %s", qPrintable(path[level]));
        auto *item = w->activeFocusItem();
        if (level + 1 < path.size()) {
            menu = item->property("subMenu").value<QObject *>();
            key(Qt::Key_Right);
            continue;
        }
        QSignalSpy action(item, SIGNAL(triggered()));
        if (!action.isValid() || item->property("checked").toBool())
            qFatal("Expected an unchecked menu option");
        key(Qt::Key_Return);
        if (!QTest::qWaitFor([&] {
            QFile config("/work/config/hics-fm/config.toml");
            return !menu->property("visible").toBool() && config.open(QIODevice::ReadOnly) &&
                   config.readAll().split('\n').contains(qgetenv("MENU_SETTING")) &&
                   w->activeFocusItem() && w->activeFocusItem()->isVisible();
        }) || action.size() != 1) qFatal("Commit or focus failed");
    }
    fprintf(stderr, "PASS menu %s\n", qgetenv("MENU_SETTING").constData());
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
