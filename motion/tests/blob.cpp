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
    QQmlComponent example(&engine);
    example.setData(R"(
        import QtQuick
        import QtQuick.Controls.Basic
        import Hics.Motion 1.0
        Window {
            id: win
            visible: true; width: 480; height: 320; color: "white"
            property bool opened: false
            property bool shown: true
            property real level: 0
            Rectangle { x: 80; y: 30; width: 40; height: 30; color: "#394c68" }
            MotionBlob {
                id: menu; anchors.fill: parent
                anchor: Qt.rect(80,30,40,30)
                joinRadius: 12; cornerRadius: 16
                surfaceColor: "#394c68"
                expanded: win.shown
                contentItem: Column {
                    leftPadding: 10; rightPadding: 10; topPadding: 8; bottomPadding: 8
                    Button { width: 140; height: 40; text: "Open file"; onClicked: win.opened = true }
                    Button { width: 140; height: 40; text: "Properties" }
                }
            }
            Rectangle { x: 235; y: 270; width: 230; height: 32; color: "#394c68" }
            MotionBlob {
                id: audio; anchors.fill: parent
                anchor: Qt.rect(235,270,230,32)
                preferredEdge: Qt.BottomEdge
                availableRect: Qt.rect(10,10,460,300)
                gap: 0; joinRadius: 10; cornerRadius: 20
                expanded: win.shown
                surfaceColor: "#394c68"
                contentItem: Column {
                    leftPadding: 10; rightPadding: 10; topPadding: 8; bottomPadding: 8
                    Label { text: "Output device"; height: 24; color: "white" }
                    Slider { width: 160; height: 40; onMoved: win.level = value }
                }
            }
            readonly property bool placed: menu.actualEdge === Qt.BottomEdge
                && menu.bodyRect === Qt.rect(20,72,160,96)
                && menu.attachmentRect === Qt.rect(80,60,40,12)
                && audio.actualEdge === Qt.TopEdge
                && audio.bodyRect === Qt.rect(260,180,180,80)
                && audio.attachmentRect === Qt.rect(250,260,200,10)
        }
    )", QUrl("qrc:/blob.qml"));
    std::unique_ptr<QObject> root(example.create());
    auto *win = qobject_cast<QQuickWindow *>(root.get());
    if (!win || !QTest::qWaitForWindowExposed(win) || !win->property("placed").toBool()) {
        qWarning() << example.errors();
        return 1;
    }
    const auto frame = win->grabWindow();
    if (argc > 2)
        frame.save(argv[2]);
    for (int y=59; y<=73; ++y)
        if (frame.pixelColor(100,y) != QColor("#394c68"))
            return 2;
    for (int y=259; y<=271; ++y)
        if (frame.pixelColor(350,y) != QColor("#394c68"))
            return 3;
    QTest::mouseClick(win, Qt::LeftButton, Qt::NoModifier, QPoint(100,100));
    QTest::mouseClick(win, Qt::LeftButton, Qt::NoModifier, QPoint(400,232));
    if (!win->property("opened").toBool() || win->property("level").toDouble() < 0.6)
        return 4;
    win->setProperty("shown", false);
    win->setProperty("opened", false);
    QTest::mouseClick(win, Qt::LeftButton, Qt::NoModifier, QPoint(100,100));
    return warned || win->property("opened").toBool();
}
