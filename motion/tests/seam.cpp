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
            visible: true; width: 400; height: 320
            property bool fractional: false
            property bool dark: false
            property bool shadows: true
            property bool narrow: false
            property int edge: Qt.BottomEdge
            color: dark ? "#37383c" : "#dfdee2"
            readonly property color ink: dark ? "#242328" : "#fffafb"
            Rectangle {
                id: button
                x: (win.fractional ? 200.25 : 200)-width/2; y: (win.fractional ? 160.375 : 160)-height/2
                width: win.narrow ? 40 : 144
                height: 40
                color: win.ink
                Rectangle { anchors.centerIn: parent; width: 8; height: 8; color: "red" }
            }
            MotionBlob {
                anchors.fill: parent
                anchor: Qt.rect(button.x,button.y,button.width,button.height)
                surfaceColor: win.ink
                shadowRadius: win.shadows ? 10 : 0
                expanded: true
                preferredEdge: win.edge
                contentItem: Item { implicitWidth: 112; implicitHeight: 88 }
            }
        }
    )",QUrl("qrc:/seam.qml"));
    std::unique_ptr<QObject> window(example.create());
    auto *win=qobject_cast<QQuickWindow *>(window.get());
    if (!win || !QTest::qWaitForWindowExposed(win)) {
        qWarning() << example.errors();
        return 1;
    }
    const double scale=win->devicePixelRatio();
    for (bool fractional : {false,true}) for (bool dark : {false,true}) for (bool narrow : {false,true})
        for (auto edge : {Qt::TopEdge,Qt::BottomEdge,Qt::RightEdge,Qt::LeftEdge}) {
            win->setProperty("fractional",fractional);
            win->setProperty("dark",dark);
            win->setProperty("narrow",narrow);
            win->setProperty("edge",int(edge));
            win->setProperty("shadows",false);
            const auto plain=win->grabWindow();
            win->setProperty("shadows",true);
            const auto frame=win->grabWindow();
            if (plain.isNull() || frame.isNull()) return 2;
            if (argc>2 && fractional && edge==Qt::BottomEdge)
                frame.save(QString::fromLocal8Bit(argv[2])+QString("-%1-%2.png").arg(dark).arg(narrow));
            const auto ink=win->property("ink").value<QColor>();
            const auto bg=win->color();
            const bool vertical=edge==Qt::TopEdge || edge==Qt::BottomEdge;
            const int sign=edge==Qt::TopEdge || edge==Qt::LeftEdge ? -1 : 1;
            const int extent=vertical || narrow ? 20 : 72;
            const auto at=[&](double along, double across) {
                return QPoint(int(((fractional ? 200.25 : 200)+(vertical ? across : sign*along))*scale),
                              int(((fractional ? 160.375 : 160)+(vertical ? sign*along : across))*scale));
            };
            if (frame.pixelColor(at(0,0))!=QColor(Qt::red)) return 3;
            const int span=vertical && !narrow ? 54 : 18;
            for (int u=-(span*scale);u<=span*scale;++u)
                for (int v=-int(4*scale);v<=16*scale;++v) {
                    auto point=at(extent+v/scale,u/scale);
                    if (frame.pixelColor(point)!=ink || plain.pixelColor(point)!=ink) {
                        qWarning() << dark << narrow << edge << point << frame.pixelColor(point) << plain.pixelColor(point) << ink;
                        return 4;
                    }
                }
            for (const auto point : {at(-extent-3,0),at(extent+30,(vertical ? 56 : 44)+3)}) {
                if (plain.pixelColor(point)!=bg || frame.pixelColor(point).lightness()>=bg.lightness()) {
                    qWarning() << "shadow" << dark << narrow << edge << point << frame.pixelColor(point);
                    return 5;
                }
            }
        }
    return warned;
}
