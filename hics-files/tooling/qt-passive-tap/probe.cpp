#include "passive_tap_observer.h"
#include <QGuiApplication>
#include <QQmlApplicationEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QMouseEvent>
#include <QStyleHints>
#include <QTimer>
#include <QDebug>

int main(int argc, char **argv) {
    QGuiApplication app(argc, argv);
    const auto args = app.arguments();
    const QString mode = args.value(1);
    if (!QStringList{"control", "observer", "drag", "consume", "context"}.contains(mode))
        return 2;
    qInfo() << "Qt build/runtime" << QT_VERSION_STR << qVersion() << mode;
    qmlRegisterRevision<QQuickPointerHandler, QT_VERSION_MINOR>("Hics.Native", QT_VERSION_MAJOR, 0);
    qmlRegisterRevision<QQuickPointerDeviceHandler, QT_VERSION_MINOR>("Hics.Native", QT_VERSION_MAJOR, 0);
    qmlRegisterRevision<QQuickSinglePointHandler, QT_VERSION_MINOR>("Hics.Native", QT_VERSION_MAJOR, 0);
    qmlRegisterRevision<QQuickTapHandler, QT_VERSION_MINOR>("Hics.Native", QT_VERSION_MAJOR, 0);
    qmlRegisterType<hics::PassiveTapObserver>("Hics.Native", QT_VERSION_MAJOR, QT_VERSION_MINOR, "PassiveTapObserver");
    QQmlApplicationEngine engine;
    engine.load(QUrl::fromLocalFile(QStringLiteral(PROBE_QML)));
    if (engine.rootObjects().isEmpty()) return 3;
    auto *window = qobject_cast<QQuickWindow *>(engine.rootObjects().first());
    auto *source = window->findChild<QQuickItem *>("source");
    auto *lower = window->findChild<QQuickItem *>("lower");
    auto *editor = window->findChild<QQuickItem *>("editor");
    if (!source || !lower || !editor) {
        qCritical() << "FAIL missing initial items" << "source" << bool(source)
                    << "lower" << bool(lower) << "editor" << bool(editor);
        return 3;
    }
    window->setProperty("observerEnabled", mode != "control");
    window->setProperty("baseline", args.contains("--baseline"));
    window->setProperty("consume", mode == "consume");
    int stage = 0;
    quint64 timestamp = 0;
    bool pressFocusedLower = false;
    auto send = [&](QEvent::Type type, QPointF position, Qt::MouseButton button, Qt::MouseButtons buttons) {
        QMouseEvent event(type, position, window->mapToGlobal(position), button, buttons, Qt::NoModifier);
        event.setTimestamp(++timestamp);
        QCoreApplication::sendEvent(window, &event);
    };
    QObject::connect(window, &QQuickWindow::frameSwapped, &app, [&] {
        if (!window->isActive()) { window->requestActivate(); window->update(); return; }
        if (stage == 0) {
            (mode == "context" ? editor : source)->forceActiveFocus();
            stage = 1;
            window->update();
            return;
        }
        if (stage == 1) {
            auto *initial = mode == "context" ? editor : source;
            if (!initial->hasActiveFocus()) { app.exit(5); return; }
            stage = 2;
            const auto button = mode == "context" ? Qt::RightButton : Qt::LeftButton;
            QPointF point = mode == "context" ? QPointF(200, 180) : QPointF(200, 120);
            send(QEvent::MouseMove, point, Qt::NoButton, Qt::NoButton);
            send(QEvent::MouseButtonPress, point, button, button);
            pressFocusedLower = lower->hasActiveFocus();
            if (mode == "drag") {
                point.rx() += app.styleHints()->startDragDistance() + 20;
                send(QEvent::MouseMove, point, Qt::NoButton, button);
            }
            send(QEvent::MouseButtonRelease, point, button, Qt::NoButton);
            window->update();
            return;
        }
        const int taps = window->property("taps").toInt();
        const int cancels = window->property("cancels").toInt();
        const int presses = window->property("presses").toInt();
        // ContextMenu.menu is deferred until the real right-click request.
        auto *menu = mode == "context" ? window->findChild<QObject *>("fieldMenu") : nullptr;
        const bool menuVisible = menu && menu->property("visible").toBool();
        const bool passed = mode == "context" ? menuVisible && taps == 0
            : mode == "consume" ? !pressFocusedLower && source->hasActiveFocus() && presses == 1 && taps == 0
            : pressFocusedLower && lower->hasActiveFocus() && presses == 0
                && taps == (mode == "observer" ? 1 : 0) && (mode != "drag" || cancels == 1);
        qInfo() << (passed ? "PASS" : "FAIL") << mode << "pressFocus" << pressFocusedLower
                << "taps" << taps << "cancels" << cancels << "presses" << presses
                << "menuFound" << bool(menu) << "menuVisible" << menuVisible;
        app.exit(passed ? 0 : 1);
    }, Qt::QueuedConnection);
    QTimer::singleShot(5000, &app, [&] { qCritical() << "FAIL readiness/frame deadline" << stage; app.exit(4); });
    window->requestActivate();
    window->update();
    return app.exec();
}
