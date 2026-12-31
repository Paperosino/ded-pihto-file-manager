#include <QGuiApplication>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QtTest/QTest>
#include <memory>

int main(int argc, char **argv) {
    QGuiApplication app(argc, argv);
    QQmlEngine engine;
    bool warned = false;
    QObject::connect(&engine, &QQmlEngine::warnings, &app, [&](const auto &) { warned = true; });
    engine.addImportPath(argv[1]);
    QQmlComponent example(&engine);
    example.setData(R"(
        import QtQuick
        import Hics.Motion 1.0
        Window {
            id: win
            visible: true; width: 240; height: 100
            property string selected: "A"
            property string invoked: ""
            property bool authorized: true
            property bool dragging: true
            property bool command: true
            property int policy: MotionPolicy.Off
            readonly property real result: priority.value
            readonly property bool hoveredB: hover?.hovered ?? false
            MotionPriority {
                id: priority
                recipient: target
                authorized: win.authorized
                policy: win.policy
                gestureActive: win.dragging
                commandActive: win.command
                modelValue: 0.125
                gestureValue: 0.25
                commandValue: 0.5
                decorationValue: (hover?.hovered ?? false) ? 1 : 0
            }
            Rectangle {
                objectName: "A"
                width: 100; height: 100; focus: true
                Keys.onReturnPressed: win.invoked += "A"
            }
            Rectangle {
                id: target
                objectName: "B"
                x: 120; width: 100; height: 100
                opacity: 0.5 + priority.value / 2
                HoverHandler { id: hover }
                TapHandler { onTapped: { target.forceActiveFocus(); win.selected = "B" } }
                Keys.onReturnPressed: win.invoked += "B"
            }
        }
    )", QUrl());
    std::unique_ptr<QObject> root(example.create());
    auto *win = qobject_cast<QQuickWindow *>(root.get());
    if (!win) {
        qCritical().noquote() << example.errorString();
        return 1;
    }
    win->requestActivate();
    if (!QTest::qWaitForWindowActive(win))
        return 2;
    auto *a = win->findChild<QQuickItem *>("A");
    auto *b = win->findChild<QQuickItem *>("B");
    if (!a || !b || !a->hasActiveFocus())
        return 3;
    QTest::mouseMove(win, {160, 50});
    if (!QTest::qWaitFor([&] { return win->property("hoveredB").toBool(); }, 1000))
        return 4;
    auto value = [&] { return win->property("result").toDouble(); };
    if (value() != 0.125)
        return 5;
    win->setProperty("authorized", false);
    if (warned || value() != 0)
        return 6;
    win->setProperty("authorized", true);
    win->setProperty("policy", 1);
    if (value() != 0.125)
        return 7;
    win->setProperty("policy", 0);
    if (value() != 0.25)
        return 8;
    win->setProperty("dragging", false);
    if (value() != 0.5)
        return 9;
    win->setProperty("command", false);
    if (value() != 1 || !a->hasActiveFocus() || win->property("selected") != "A")
        return 10;
    QTest::keyClick(win, Qt::Key_Return);
    if (win->property("invoked") != "A" || win->property("selected") != "A")
        return 11;
    QTest::mouseClick(win, Qt::LeftButton, Qt::NoModifier, {160, 50});
    QTest::keyClick(win, Qt::Key_Return);
    if (!b->hasActiveFocus() || win->property("selected") != "B" || win->property("invoked") != "AB")
        return 12;
    win->setProperty("dragging", true);
    delete b;
    if (warned || value() != 0)
        return 13;
    qInfo() << "PASS revoke, policy, gesture, command, hover B / Return A, click B / Return B, removal";
}
