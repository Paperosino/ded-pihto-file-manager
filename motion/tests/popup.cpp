#include <QGuiApplication>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickWindow>
#include <QTest>
#include <memory>

int main(int argc, char **argv) {
    QGuiApplication app(argc, argv);
    QQmlEngine engine;
    engine.addImportPath(argv[1]);
    bool warned = false;
    QObject::connect(&engine, &QQmlEngine::warnings, &app, [&](const auto &) { warned = true; });
    QQmlComponent component(&engine);
    component.setData(R"(
        import QtQuick
        import QtQuick.Controls.Basic
        import Hics.Motion 1.0
        Window {
            id: win
            visible: true
            width: 360
            height: 260
            property int behind: 0
            property int chosen: 0
            property int openings: 0
            readonly property bool shown: menu.opened
            readonly property bool hiddenMenu: !menu.visible
            readonly property bool shared: policy.localSurface(back) === menu.contentItem
            readonly property bool separate: menu.contentItem.Window.window !== win
            readonly property bool delegated: !policy.surface && !policy.localSurface(back)
            Button { id: back; anchors.fill: parent; onClicked: ++win.behind }
            MotionPopupPolicy { id: policy; popup: menu }
            Menu {
                id: menu
                popupType: policy.placement
                modal: true
                focus: true
                closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside
                x: 90; y: 80; width: 170
                onOpened: ++win.openings
                MenuItem { text: "Choose"; onTriggered: ++win.chosen }
            }
            function local(): void { menu.open() }
            function separateWindow(): void { policy.placement = Popup.Window; menu.open() }
            function systemMenu(): void { policy.placement = Popup.Native; menu.open() }
            function dismiss(): void { menu.close() }
        }
    )", QUrl("qrc:/popup.qml"));
    std::unique_ptr<QQuickWindow> win(qobject_cast<QQuickWindow *>(component.create()));
    if (!win || !QTest::qWaitForWindowExposed(win.get())) {
        qWarning() << component.errors();
        return 1;
    }
    auto get = [&](const char *name) { return win->property(name).toInt(); };
    auto wait = [&](const char *name) { return QTest::qWaitFor([&]{return get(name)!=0;},1500); };
    auto open = [&](const char *name) {
        return QMetaObject::invokeMethod(win.get(),name) && wait("shown");
    };
    auto click = [&]{ QTest::mouseClick(win.get(),Qt::LeftButton,Qt::NoModifier,{20,20}); };
    click();
    if (get("behind")!=1 || !open("local") || !get("shared") || get("separate")) return 2;
    click();
    if (!wait("hiddenMenu") || get("behind")!=1 || !get("delegated")) return 3;
    if (!open("local")) return 4;
    QTest::keyClick(win.get(),Qt::Key_Down);
    QTest::keyClick(win.get(),Qt::Key_Return);
    if (!wait("hiddenMenu") || get("chosen")!=1) return 5;
    if (!open("separateWindow") || !get("separate") || !get("delegated")) return 6;
    QWindow *popup = nullptr;
    for (auto *w : app.topLevelWindows()) {
        if (!w->isVisible() || w==win.get()) continue;
        if (popup || w->type()!=Qt::Popup) return 12;
        popup = w;
    }
    if (!popup || popup==win.get()) return 7;
    QTest::keyClick(popup,Qt::Key_Escape);
    if (!wait("hiddenMenu") || get("chosen")!=1) return 8;
    if (!open("systemMenu") || !get("delegated") || get("openings")!=4) return 9;
    int visible = 0;
    for (auto *w : app.topLevelWindows()) visible += w->isVisible();
    qInfo()<<"Native requested, visible windows"<<visible;
    if (visible>2 || !QMetaObject::invokeMethod(win.get(),"dismiss") || !wait("hiddenMenu")) return 10;
    click();
    if (get("behind")!=2 || get("chosen")!=1 || get("openings")!=4) return 11;
    return warned;
}
