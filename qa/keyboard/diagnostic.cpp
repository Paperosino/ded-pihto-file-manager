// REQ-KBD-001. Reach the diagnostic without a pointer and return via Backtab.
#include <QAccessible>
#include <QAbstractItemModel>
#include <QGuiApplication>
#include <QKeyEvent>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <cstdio>

static bool shown(QQuickItem *item, const QString &detail) {
    if (!item || !item->isVisible() || item->opacity() < 0.999) return false;
    if (item->width() > 0 && item->height() > 0 &&
        item->property("text").toString() == detail) return true;
    for (auto *child : item->childItems())
        if (shown(child, detail)) return true;
    return false;
}

static void exercise(QQuickWindow *w, QAbstractItemModel *, QQuickItem *) {
    auto *label = w->findChild<QQuickItem *>("preferencesErrorLabel");
    if (!label || !QTest::qWaitFor([&]{ return label->isVisible(); }, 3000))
        qFatal("Missing preference diagnostic");
    for (int i = 0; i < 160 && !label->hasActiveFocus(); ++i) {
        QTest::keyClick(w, Qt::Key_Tab);
        QCoreApplication::processEvents();
    }
    if (!label->hasActiveFocus() || label->property("hovered").toBool())
        qFatal("Diagnostic not reached by Tab alone");
    auto *accessible = QAccessible::queryAccessibleInterface(label);
    const auto detail = accessible ? accessible->text(QAccessible::Description) : QString();
    if (detail.isEmpty()) qFatal("Missing accessible diagnostic");
    auto tooltip = [&] {
        for (auto *window : QGuiApplication::allWindows()) {
            auto *quick = qobject_cast<QQuickWindow *>(window);
            if (quick && quick->isVisible() && shown(quick->contentItem(), detail)) return true;
        }
        return false;
    };
    if (!QTest::qWaitFor(tooltip, 3000)) {
        w->grabWindow().save("/work/no-tip.png");
        qFatal("No keyboard tooltip");
    }
    if (!w->grabWindow().save("/work/details.png")) qFatal("No diagnostic frame");
    QTest::keyClick(w, Qt::Key_Tab);
    if (label->hasActiveFocus()) qFatal("Tab trapped");
    if (!QTest::qWaitFor([&]{ return !tooltip(); }, 3000)) qFatal("Stale tooltip");
    QTest::keyClick(w, Qt::Key_Backtab, Qt::ShiftModifier);
    if (!label->hasActiveFocus()) qFatal("Backtab failed");
    fprintf(stderr, "diagnostic verified\n");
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
