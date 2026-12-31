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
            visible: true; width: 580; height: 360
            property bool rtl: false
            property int protectedMoves: 0
            property int switches: 0
            property int exits: 0
            property bool entered: false
            readonly property rect rootBox: menu.bodyRect
            readonly property rect childBox: child.bodyRect
            readonly property bool opened: child.expanded
            readonly property bool rootOpen: menu.expanded
            function start(): void {
                owner.forceActiveFocus()
                win.entered = false
            }
            MotionBlob {
                id: menu; anchors.fill: parent
                anchor: Qt.rect(260, 74, 60, 36)
                expanded: true
                onDismissRequested: expanded = false
                contentItem: Column {
                    Button {
                        id: owner; objectName: "owner"
                        width: 160; height: 40; text: "Actions"
                        Keys.onPressed: event => {
                            event.accepted = child.submenuKey(event.key, false)
                            if (event.key === Qt.Key_Escape) {
                                menu.dismissRequested()
                                event.accepted = true
                            }
                        }
                    }
                    Button { width: 160; height: 40; text: "Other" }
                }
            }
            MouseArea {
                x: menu.bodyRect.x; y: menu.bodyRect.y
                width: menu.bodyRect.width; height: menu.bodyRect.height
                hoverEnabled: true
                property point apex
                property point prior
                onPositionChanged: mouse => {
                    const p = mapToItem(child, mouse.x, mouse.y)
                    if (mouse.y < 40)
                        apex = p
                    else if (child.towardSubmenu(apex, prior, p))
                        win.protectedMoves++
                    else {
                        win.switches++
                        child.expanded = false
                    }
                    prior = p
                }
            }
            MotionBlob {
                id: child; anchors.fill: parent
                layoutDirection: win.rtl ? Qt.RightToLeft : Qt.LeftToRight
                preferredEdge: MotionBlob.End
                anchor: Qt.rect(menu.bodyRect.x, menu.bodyRect.y, 160, 40)
                onSubmenuEnterRequested: {
                    expanded = true
                    first.forceActiveFocus()
                }
                onDismissRequested: {
                    win.exits++
                    expanded = false
                    owner.forceActiveFocus()
                }
                contentItem: Column {
                    HoverHandler { onHoveredChanged: if (hovered) win.entered = true }
                    Button {
                        id: first; objectName: "first"
                        width: 142; height: 48; text: "Open"
                        Keys.onPressed: event => event.accepted = child.submenuKey(event.key, true)
                    }
                    Repeater {
                        model: 4
                        Button { required property int index; width: 142; height: 48; text: "Action " + index }
                    }
                }
            }
        }
    )", QUrl("qrc:/submenu.qml"));
    std::unique_ptr<QObject> window(example.create());
    auto *win=qobject_cast<QQuickWindow *>(window.get());
    if (!win || !QTest::qWaitForWindowExposed(win)) {
        qWarning() << example.errors();
        return 1;
    }
    auto key=[&](Qt::Key k) {
        QTest::keyClick(win,k);
        QCoreApplication::processEvents();
    };
    auto focus=[&](const char *name) {
        return win->activeFocusItem() && win->activeFocusItem()->objectName()==name;
    };
    for (int rtl : {0,1}) {
        win->setProperty("rtl",bool(rtl));
        if (!QMetaObject::invokeMethod(win,"start")) return 2;
        auto forward=rtl ? Qt::Key_Left : Qt::Key_Right;
        auto back=rtl ? Qt::Key_Right : Qt::Key_Left;
        key(back);
        if (!focus("owner") || win->property("opened").toBool()) return 3;
        key(forward);
        const auto frame=win->grabWindow();
        const auto root=win->property("rootBox").toRectF();
        const auto child=win->property("childBox").toRectF();
        qInfo() << rtl << root << child << win->activeFocusItem();
        if (argc>2) frame.save(QString::fromLocal8Bit(argv[2])+QString::number(rtl)+".png");
        if (!focus("first") || (rtl ? child.right()>root.left() : child.left()<root.right())) return 4;
        auto move=[&](int x,int y) {
            QTest::mouseMove(win,QPoint(int(root.center().x())+(rtl ? -x : x),int(root.y())+y));
        };
        move(-40,20);
        move(24,52);
        move(66,72);
        if (win->property("protectedMoves").toInt()!=2*(rtl+1)
            || win->property("switches").toInt()!=2*rtl) return 5;
        QTest::mouseMove(win,child.center().toPoint());
        if (!win->property("entered").toBool()) return 6;
        key(Qt::Key_Escape);
        if (!focus("owner") || win->property("opened").toBool()
            || !win->property("rootOpen").toBool() || win->property("exits").toInt()!=2*rtl+1) return 7;
        key(forward);
        key(back);
        if (!focus("owner") || win->property("opened").toBool()) return 8;
        key(forward);
        move(-40,20);
        move(-50,56);
        if (win->property("switches").toInt()!=2*rtl+1 || win->property("opened").toBool()) return 9;
        QMetaObject::invokeMethod(win,"start");
        key(forward);
        move(-40,20);
        move(-36,70); // Forward but outside the triangle.
        if (win->property("switches").toInt()!=2*rtl+2 || win->property("opened").toBool()) return 11;
    }
    QMetaObject::invokeMethod(win,"start");
    key(Qt::Key_Escape);
    return warned || win->property("rootOpen").toBool() ? 10 : 0;
}
