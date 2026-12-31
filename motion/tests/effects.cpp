#include "effects.h"
#include <QGuiApplication>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickWindow>
#include <QTest>
#include <memory>

int main(int argc, char **argv) {
    QGuiApplication app(argc,argv);
    QQmlEngine engine;
    engine.addImportPath(argv[1]);
    bool warned = false;
    QObject::connect(&engine,&QQmlEngine::warnings,&app,[&](const auto &) { warned = true; });
    QQmlComponent example(&engine);
    example.setData(R"(
        import QtQuick
        import QtQuick.Controls.Basic
        import Hics.Motion 1.0
        Window {
            id: root
            visible: true; width: 440; height: 300; color: "white"
            property int clicks: 0
            property bool opened: false
            readonly property bool endpoint: morph.targetVisible
            readonly property rect body: menu.bodyRect
            MotionHost {
                id: stage
                anchors.fill: parent
                MotionBlob {
                    id: menu
                    host: stage
                    anchors.fill: parent
                    anchor: Qt.rect(80,30,40,30)
                    surfaceColor: "#202020"
                    shadowColor: "black"
                    shadowRadius: 16
                    expanded: true
                    contentItem: Item {
                        implicitWidth: 180; implicitHeight: 100
                        width: implicitWidth; height: implicitHeight
                        Button {
                            objectName: "command"
                            anchors.centerIn: parent
                            width: 120; height: 40
                            text: "Open file"
                            background: Rectangle { color: "transparent" }
                            contentItem: Text { text: parent.text; color: "white"; horizontalAlignment: Text.AlignHCenter }
                            onClicked: root.clicks++
                        }
                    }
                    Component.onCompleted: effects.objectName = "menuEffects"
                }
                MotionMorph {
                    id: morph
                    host: stage
                    motionKey: "card"
                    sourceRect: Qt.rect(250,20,50,50)
                    targetRect: Qt.rect(260,90,120,100)
                    expanded: root.opened
                    sourceMask: Qt.rect(0.1,0.1,0.8,0.8)
                    targetMask: sourceMask
                    Component.onCompleted: effects.objectName = "morphEffects"
                }
            }
        }
    )",QUrl("qrc:/effects.qml"));
    std::unique_ptr<QQuickWindow> win(qobject_cast<QQuickWindow *>(example.create()));
    if (!win || !QTest::qWaitForWindowActive(win.get())) return 1;
    auto *menu = win->findChild<MotionEffects *>("menuEffects");
    auto *morph = win->findChild<MotionEffects *>("morphEffects");
    QPointer<QQuickItem> button = win->findChild<QQuickItem *>("command");
    if (!menu || !morph || !button) return 2;
    button->forceActiveFocus();
    const auto body = win->property("body").toRectF();
    const auto center = button->mapToScene(button->boundingRect().center()).toPoint();
    int count = 0;
    QImage original;
    auto check = [&](MotionEffects::Level level) {
        if (!button || win->activeFocusItem()!=button || button->property("text")!="Open file"
            || menu->level()!=level || win->property("body").toRectF()!=body) return false;
        const auto frame = win->grabWindow();
        const auto scale = frame.devicePixelRatio();
        if (frame.isNull() || !body.contains(center)) return false;
        const auto label = frame.copy(QRectF((center-QPoint(54,16))*scale,QSizeF(108,32)*scale).toRect());
        const auto side = frame.pixelColor(((body.topRight()+QPointF(5,45))*scale).toPoint());
        const auto corner = frame.pixelColor(((body.bottomRight()+QPointF(-3,-3))*scale).toPoint());
        qInfo()<<body<<"level"<<level<<"side"<<side<<"corner"<<corner;
        if (original.isNull()) {
            int light=0;
            for (int y=0;y<label.height();++y)
                for (int x=0;x<label.width();++x)
                    if (label.pixelColor(x,y).red()>160) ++light;
            if (light<20) return false;
            original=label;
        }
        qInfo()<<"match"<<(label==original)<<"background"<<frame.pixelColor(100,100);
        if (label!=original || (side==Qt::white)!=(level!=MotionEffects::Full)
            || (corner==QColor("#202020"))!=(level==MotionEffects::Plain)) return false;
        QTest::keyClick(win.get(),Qt::Key_Space);
        QTest::mouseClick(win.get(),Qt::LeftButton,{},center);
        count+=2;
        return button && win->activeFocusItem()==button && win->property("clicks")==count;
    };
    if (!check(MotionEffects::Full)) return 3;
    auto readable = [&] {
        const auto frame = win->grabWindow();
        const auto scale = frame.devicePixelRatio();
        return !frame.isNull() && frame.copy(QRectF((center-QPoint(54,16))*scale,
            QSizeF(108,32)*scale).toRect())==original;
    };
    menu->setBudget(110000); // 180x100 fits without the 16px shadow at DPR 1
    if (!readable() || !QTest::qWaitFor([&]{return menu->level()!=MotionEffects::Full;},1200)
        || !check(MotionEffects::NoShadow)) return 4;
    menu->setBudget(1);
    if (!readable() || !QTest::qWaitFor([&]{return menu->level()==MotionEffects::SimpleMask;},1200)
        || !check(MotionEffects::SimpleMask)) return 5;
    menu->unavailable();
    menu->unavailable();
    if (!check(MotionEffects::Plain)) return 6;
    menu->setBudget(0);
    menu->retry();
    if (!check(MotionEffects::Full)) return 7;
    morph->setBudget(1);
    win->setProperty("opened",true);
    if (!QTest::qWaitFor([&]{return morph->level()==MotionEffects::SimpleMask;},1200)
        || !win->property("endpoint").toBool() || !check(MotionEffects::Full)) return 8;
    return warned;
}
