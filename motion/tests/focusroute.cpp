#include <QGuiApplication>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <memory>

int main(int argc, char **argv) {
    QGuiApplication app(argc, argv);
    QQmlEngine engine;
    engine.addImportPath(argv[1]);
    bool warned = false;
    QObject::connect(&engine, &QQmlEngine::warnings, &app, [&](const auto &) { warned = true; });
    QQmlComponent example(&engine);
    example.setData(R"(
        import QtQuick
        import QtQuick.Controls.Basic
        import Hics.Motion 1.0
        Window {
            id: win
            visible: true; width: 400; height: 320
            property bool opened: false
            property var origin
            function snapshot(): var {
                const entries = []
                for (let i=0; i<rows.count; ++i) {
                    const item = rows.itemAt(i)
                    entries.push({key: item.modelData, control: item})
                }
                return entries
            }
            function show(key: string): void {
                origin = route.remember(snapshot(), key)
                opened = true
                closeButton.forceActiveFocus()
            }
            function back(): void {
                opened = false
                const target = route.resolve(origin, snapshot())
                origin = null
                if (target)
                    target.control.forceActiveFocus()
                else
                    fallback.forceActiveFocus()
            }
            function reorder(): void { rows.model = ["D","A","B","C"] }
            function remove(): void { rows.model = ["A","D","C"] }
            function disable(): void { rows.model = ["A","X","Y","D"] }
            function empty(): void { rows.model = [] }
            MotionFocusRoute { id: route; scope: column }
            Column {
                id: column
                visible: !win.opened
                Repeater {
                    id: rows
                    model: ["A","B","C","D"]
                    Button {
                        required property string modelData
                        objectName: modelData; text: modelData
                        activeFocusOnTab: true
                        visible: modelData !== "Y"
                        enabled: modelData !== "X"
                        onClicked: win.show(modelData)
                    }
                }
            }
            Button {
                id: fallback; objectName: "fallback"; text: "Exit"
                anchors.bottom: parent.bottom
                visible: !win.opened
                activeFocusOnTab: true
            }
            Button {
                id: closeButton; objectName: "close"; text: "Close"
                visible: win.opened
                activeFocusOnTab: true
                Keys.onEscapePressed: win.back()
            }
            function start(): void { rows.itemAt(0).forceActiveFocus() }
        }
    )",QUrl("qrc:/focusroute.qml"));
    std::unique_ptr<QObject> window(example.create());
    auto *win=qobject_cast<QQuickWindow *>(window.get());
    if (!win || !QTest::qWaitForWindowActive(win)) {
        qWarning() << example.errors();
        return 1;
    }
    auto check=[&](const char *name) {
        auto *item=win->activeFocusItem();
        qInfo() << name << item;
        return item && item->objectName()==name && item->isVisible() && item->isEnabled();
    };
    auto key=[&](Qt::Key k,const char *name,Qt::KeyboardModifiers mods=Qt::NoModifier) {
        QTest::keyClick(win,k,mods);
        return check(name);
    };
    auto update=[&](const char *method,const char *name) {
        return key(Qt::Key_Space,"close") && QMetaObject::invokeMethod(win,method)
            && check("close") && key(Qt::Key_Escape,name);
    };
    if (!QMetaObject::invokeMethod(win,"start") || !check("A") || !key(Qt::Key_Tab,"B")
        || !key(Qt::Key_Tab,"C") || !key(Qt::Key_Tab,"B",Qt::ShiftModifier)) return 2;
    if (!update("reorder","B") || !key(Qt::Key_Tab,"C")
        || !key(Qt::Key_Tab,"B",Qt::ShiftModifier)) return 3;
    if (!update("remove","C") || !key(Qt::Key_Tab,"fallback")
        || !key(Qt::Key_Tab,"C",Qt::ShiftModifier)) return 4;
    if (!update("disable","D") || !key(Qt::Key_Tab,"A",Qt::ShiftModifier)
        || !key(Qt::Key_Tab,"D")) return 5;
    if (!update("empty","fallback")) return 6;
    return warned ? 7 : 0;
}
