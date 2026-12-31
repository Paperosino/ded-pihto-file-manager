#include <QGuiApplication>
#include <QQmlApplicationEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>

int main(int argc, char **argv) {
    QGuiApplication app(argc, argv);
    QQmlApplicationEngine engine;
    engine.addImportPath(argv[1]);
    bool warned = false;
    QObject::connect(&engine, &QQmlEngine::warnings, &app, [&](const auto &) { warned = true; });
    engine.load(QUrl::fromLocalFile(QString::fromLocal8Bit(argv[2])));
    auto *win = qobject_cast<QQuickWindow *>(engine.rootObjects().value(0));
    if (!win || !QTest::qWaitForWindowActive(win)) return 1;
    auto state = [&](int depth, const char *name) {
        const auto *focus = win->activeFocusItem();
        qInfo() << win->property("depth") << focus << win->property("note");
        return win->property("depth").toInt() == depth && focus && focus->objectName() == name;
    };
    auto settled = [&](int depth) {
        return QTest::qWaitFor([&] { return !win->property("moving").toBool(); }, 1500)
            && win->property("previewVisible").toBool() == (depth >= 1)
            && win->property("dialogVisible").toBool() == (depth == 2);
    };
    for (int mode : {0, 1, 2}) {
        win->setProperty("mode",mode);
        if (!state(0,"tile")) return 2;
        QTest::keyClick(win,Qt::Key_Space);
        if (!state(1,"note") || !settled(1)) return 3;
        QTest::keyClick(win,Qt::Key_A);
        const auto expected = QString(mode+1,'a');
        if (win->property("note").toString() != expected) return 4;
        QTest::keyClick(win,Qt::Key_Tab);
        if (!state(1,"details")) return 5;
        QTest::keyClick(win,Qt::Key_Space);
        if (!state(2,"dismiss") || !win->property("previewVisible").toBool()) return 6;
        if (!mode && !win->property("moving").toBool()) return 7;
        if (!settled(2)) return 8;
        if (!mode && argc>3) win->grabWindow().save(QString::fromLocal8Bit(argv[3]));
        QTest::keyClick(win,Qt::Key_Escape);
        if (!state(1,"details") || !settled(1) || win->property("note").toString()!=expected) return 9;
        QTest::keyClick(win,Qt::Key_Space);
        if (!settled(2)) return 14;
        // This assertion samples both close transitions before their first tick.
        // QTest::keyClick pumps the event loop and can advance the upper proxy.
        auto escape = [win] {
            for (auto type : {QEvent::KeyPress, QEvent::KeyRelease}) {
                QKeyEvent key(type, Qt::Key_Escape, Qt::NoModifier);
                QCoreApplication::sendEvent(win, &key);
            }
        };
        escape();
        if (!state(1,"details")) return 10;
        escape();
        if (!mode) {
            const auto *layer = win->property("layers").value<QQuickItem *>();
            if (!layer) return 13;
            int visible = 0;
            for (auto *proxy : layer->childItems()) {
                qInfo() << proxy << proxy->z() << proxy->isVisible() << proxy->size();
                if (proxy->isVisible() && proxy->width()>0 && proxy->height()>0) {
                    if (proxy->z()==1 && proxy->height()==160) visible |= 1;
                    if (proxy->z()==0 && proxy->height()>160) visible |= 2;
                }
            }
            if (visible!=3 || !win->property("stacked").toBool()) return 15;
        }
        if (!state(0,"tile") || !settled(0) || win->property("note").toString()!=expected) return 11;
    }
    return warned ? 12 : 0;
}
