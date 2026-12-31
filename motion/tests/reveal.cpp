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
    bool warned=false;
    QObject::connect(&engine,&QQmlEngine::warnings,&app,[&](const auto &) { warned=true; });
    QQmlComponent example(&engine);
    example.setData(R"(
        import QtQuick
        import Hics.Motion 1.0
        Window {
            id: win
            visible: true; width: 360; height: 640; color: "#222222"
            property bool reverse: false
            property bool show: false
            property real fraction: 1
            readonly property rect exposed: menu.exposedBody
            readonly property rect full: menu.bodyRect
            readonly property real mask: menu.maskLength
            readonly property bool moving: menu.running
            readonly property bool shown: menu.visible
            MotionHost { id: clock; anchors.fill: parent }
            Rectangle { x: 120; y: 300; width: 120; height: 40; color: "#505050" }
            MotionBlob {
                id: menu; anchors.fill: parent
                host: clock
                anchor: Qt.rect(120,300,120,40)
                preferredEdge: win.reverse ? Qt.TopEdge : Qt.BottomEdge
                expanded: win.show
                surfaceColor: "#505050"
                revealStep: 32
                contentItem: Item {
                    implicitWidth: 216; implicitHeight: 256
                    anchors.fill: parent
                    Repeater {
                        model: 8
                        Text {
                            required property int index
                            x: 22; y: index * 32 + 4
                            text: "Menu " + (index+1)
                            font.pixelSize: 17; color: "white"
                        }
                    }
                }
            }
            Binding {
                target: menu; property: "revealProgress"
                when: win.fraction >= 0; value: win.fraction
            }
        }
    )",QUrl("qrc:/reveal.qml"));
    std::unique_ptr<QObject> window(example.create());
    auto *win=qobject_cast<QQuickWindow *>(window.get());
    if (!win || !QTest::qWaitForWindowExposed(win)) {
        qWarning() << example.errors();
        return 1;
    }
    for (bool reverse : {false,true}) {
        win->setProperty("reverse",reverse);
        win->setProperty("fraction",1.);
        const auto reference=win->grabWindow();
        const auto full=win->property("full").toRectF();
        if (reference.isNull() || full.size()!=QSizeF(216,256)) return 2;
        win->setProperty("fraction",0.05);
        const auto start=win->property("exposed").toRectF();
        if (start.height()!=0 || start.width()!=108 || win->property("mask").toDouble()!=0) return 3;
        const auto contact=win->grabWindow();
        if (contact.pixelColor(180,reverse ? 298 : 342)!=QColor("#505050")) return 4;
        double previous=0;
        for (int quarter=1;quarter<=3;++quarter) {
            win->setProperty("fraction",quarter/4.);
            const auto frame=win->grabWindow();
            if (argc>2 && !reverse)
                frame.save(QString::fromLocal8Bit(argv[2])+QString("-%1.png").arg(quarter));
            const auto body=win->property("exposed").toRectF();
            const auto mask=win->property("mask").toDouble();
            if (body.height()<=previous || body.height()>=full.height() || mask!=quarter*64
                || mask>body.height() || win->property("full").toRectF()!=full) return 5;
            previous=body.height();
            int ink=0;
            for (int y=0;y<frame.height();++y) {
                const int dy=reverse ? int(full.bottom())-1-y : y-int(full.top());
                for (int x=0;x<frame.width();++x) {
                    const auto actual=frame.pixelColor(x,y);
                    const auto expected=reference.pixelColor(x,y);
                    if (dy>=0 && dy<mask && (actual.red()>90 || expected.red()>90)) {
                        if (actual!=expected) return 6;
                        ++ink;
                    } else if (actual.red()>90) return 7;
                }
            }
            if (ink<quarter*100) return 8;
            qInfo() << reverse << quarter << body << mask << ink;
        }
    }
    win->setProperty("fraction",-1.);
    win->setProperty("show",true);
    if (!win->property("moving").toBool()
        || !QTest::qWaitFor([&]{return !win->property("moving").toBool();},1500)
        || win->property("mask").toDouble()!=256) return 9;
    win->setProperty("show",false);
    if (!QTest::qWaitFor([&]{return !win->property("shown").toBool();},1500)) return 10;
    return warned;
}
